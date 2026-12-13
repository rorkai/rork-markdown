//! Reads the inline syntax in the text of a paragraph or a heading while the text streams in.
//!
//! The model shows a construct once the bytes that decide it have arrived, which for a run of
//! backticks includes the byte after the run. Until then the construct's bytes show as text. A
//! construct that later bytes can still complete keeps a checkpoint of the model from just before
//! its first byte, so that it can take that text back and show the construct in its place.
//!
//! Code spans, autolinks and raw HTML take precedence by where they start. So a construct that
//! completes drops every pending construct that starts inside it, while a pending construct that
//! starts before it can still replace it later. Each byte is read once, and each pending tag
//! reads it too through a small state machine. A tag that could only end where an earlier
//! pending tag ends is dropped, so few tags are ever pending at once. At most [`OPENER_LIMIT`] runs
//! of backticks wait for a closing run, so a completed code span shows a byte again only a bounded
//! number of times.
//!
//! The bytes that this reads are the inline content of `CommonMark`. Each line starts at its first
//! byte that is not a space or a tab, and the line endings between lines are part of it.

use std::collections::VecDeque;

use crate::characters;
use crate::document::Kind;
use crate::memory;
use crate::model::{Checkpoint, Model, Run, at, record, text};
use crate::source::Source;

/// The most runs of backticks that wait for a closing run at once.
///
/// A closing run shows its code span again, together with the text of any span inside it that
/// closed before. Without a limit, runs of many different lengths that close from the innermost
/// out would show the same text once for each run. With it, a byte shows again at most this many
/// times, at the cost of reading a run as text when more runs of other lengths follow it before
/// it closes.
const OPENER_LIMIT: usize = 8;

/// The longest name of a named character reference that the HTML Standard defines.
const NAME_LIMIT: u8 = 31;

/// One line of a paragraph.
#[derive(Clone, Copy, Debug)]
pub struct Span {
    /// The first byte that is not a space or a tab.
    pub first: usize,
    /// The end of the line's last byte that is not a space or a tab.
    pub content_end: usize,
    /// The end of the line before its line ending.
    pub end: usize,
    /// The end of the line's line ending, which equals `end` while it has none.
    pub ending_end: usize,
}

/// The inline content of a paragraph or a heading, with the constructs that are still pending.
#[derive(Clone, Debug)]
pub struct Inlines {
    /// The lines before the current one that a pending construct may still cover.
    lines: VecDeque<Span>,
    /// The first byte of the current line.
    first: usize,
    /// The end of the bytes read so far.
    read: usize,
    /// What the model shows. The bytes from its end up to `read` are text that the model shows
    /// at the next call to [`Inlines::show`].
    run: Run,
    tail: Tail,
    /// The backtick runs that a later run of the same length would close, at most one for each
    /// length and at most [`OPENER_LIMIT`] in all, in the order they start.
    openers: Vec<Opener>,
    /// The autolinks and HTML tags that started with a `<` and may still end, in the order they
    /// start.
    tags: Vec<Tag>,
}

/// A construct at the end of the bytes read so far, which the next byte decides.
#[derive(Clone, Copy, Debug)]
enum Tail {
    None,
    /// A backslash, which escapes the next byte if that byte is ASCII punctuation, and which
    /// turns the line ending right after it into a hard break.
    Backslash {
        at: usize,
        checkpoint: Checkpoint,
    },
    /// A run of backticks, which ends at the first other byte. `escaped` marks a run that a
    /// backslash comes right before, and the checkpoint then lies before the backslash.
    Ticks {
        start: usize,
        checkpoint: Checkpoint,
        escaped: bool,
    },
    /// A named or numeric character reference.
    Reference {
        start: usize,
        checkpoint: Checkpoint,
        state: Reference,
    },
}

/// A run of backticks that opens a code span if a run of the same length follows it.
#[derive(Clone, Copy, Debug)]
struct Opener {
    start: usize,
    length: usize,
    checkpoint: Checkpoint,
}

/// A `<` that may start an autolink or a piece of raw HTML.
#[derive(Clone, Copy, Debug)]
struct Tag {
    start: usize,
    checkpoint: Checkpoint,
    uri: Uri,
    email: Email,
    html: Html,
}

/// What a state machine makes of one more byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Continue,
    Fail,
    Done,
}

/// What a tag turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Uri,
    Email,
    Html,
}

/// A character reference after its `&`.
#[derive(Clone, Copy, Debug)]
enum Reference {
    Start,
    /// A name of the given length so far.
    Name(u8),
    Hash,
    HexStart,
    Decimal {
        digits: u8,
        value: u32,
    },
    Hex {
        digits: u8,
        value: u32,
    },
}

/// A URI autolink after its `<`.
#[derive(Clone, Copy, Debug)]
enum Uri {
    Scheme(u8),
    Rest,
    Failed,
}

/// An email autolink after its `<`.
#[derive(Clone, Copy, Debug)]
enum Email {
    Local { any: bool },
    Domain { label: u8, hyphen: bool },
    Failed,
}

/// A piece of raw HTML after its `<`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Html {
    Start,
    OpenName,
    /// Right after a quoted attribute value.
    AfterValue,
    /// Spaces, tabs and line endings after a tag name or an attribute value.
    Space,
    AttributeName,
    AfterAttributeName,
    BeforeValue,
    Unquoted,
    Quoted(u8),
    SelfClosing,
    Slash,
    CloseName,
    CloseSpace,
    Bang,
    BangDash,
    /// The text of a comment. `dashes` counts the dashes that end it so far, and `fresh` holds
    /// while nothing but one dash follows the `<!--`, when `>` ends the comment at once.
    Comment {
        dashes: u8,
        fresh: bool,
    },
    /// The bytes of `CDATA[` that a CDATA section matched so far.
    CdataStart(u8),
    /// The text of a CDATA section, with the number of `]` that end it so far.
    Cdata(u8),
    Declaration,
    /// The text of a processing instruction, with whether a `?` ends it so far.
    Instruction(bool),
    Failed,
}

/// The part of one line that a code span or an HTML tag covers.
#[derive(Clone, Copy, Debug)]
struct Piece {
    start: usize,
    end: usize,
    /// The line ending after the piece, when the construct goes on past it.
    ending: Option<(usize, usize)>,
}

impl Inlines {
    /// Starts the inline content at its first byte.
    pub fn new(first: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            first,
            read: first,
            run: Run::new(first),
            tail: Tail::None,
            openers: Vec::new(),
            tags: Vec::new(),
        }
    }

    /// Returns the bytes that the pending constructs and the lines they cover reserve on the heap.
    pub fn memory(&self) -> usize {
        self.lines.capacity() * size_of::<Span>()
            + memory::reserved(&self.openers)
            + memory::reserved(&self.tags)
    }

    /// Reads the current line up to `to` and lets the model show it.
    pub fn feed(&mut self, model: &mut Model, source: &Source, to: usize) {
        let bytes = source.text().as_bytes();
        while self.read < to {
            if matches!(self.tail, Tail::None) && self.tags.is_empty() {
                self.read = bytes[self.read..to]
                    .iter()
                    .position(|&byte| matches!(byte, b'\\' | b'`' | b'&' | b'<'))
                    .map_or(to, |index| self.read + index);
                if self.read == to {
                    break;
                }
            }
            let offset = self.read;
            self.step(model, source, bytes[offset], offset);
            self.read = offset + 1;
        }
        self.show(model, source, self.read);
    }

    /// Ends the current line where the bytes read so far end, which ends a run of backticks or a
    /// character reference at the end of the line.
    pub fn end_line(&mut self, model: &mut Model, source: &Source) {
        if matches!(self.tail, Tail::Ticks { .. } | Tail::Reference { .. }) {
            self.close_tail(model, source, self.read);
        }
        self.show(model, source, self.read);
    }

    /// Shows the line ending of `line` as a soft or a hard break, and starts the next line at
    /// `next`.
    pub fn line_break(&mut self, model: &mut Model, source: &Source, line: Span, next: usize) {
        self.end_line(model, source);
        let bytes = source.text().as_bytes();
        let backslash = match self.tail {
            Tail::Backslash { at, checkpoint } if at + 1 == line.end => Some(checkpoint),
            _ => None,
        };
        self.tail = Tail::None;
        let spaces = line.end >= line.content_end + 2 && bytes[line.end - 2..line.end] == *b"  ";
        if let Some(checkpoint) = backslash {
            self.restore(model, source, checkpoint);
        }
        if backslash.is_some() || spaces {
            let mut replaced = record(
                Kind::Replaced,
                at(source, line.end),
                at(source, line.ending_end),
            );
            replaced.values[0] = model.intern("\n");
            model.push(replaced);
        } else if line.content_end == line.end {
            model.show(source, &mut self.run, line.ending_end);
        } else {
            model.push(text(source, line.end, line.ending_end));
        }
        for (offset, &byte) in bytes
            .iter()
            .enumerate()
            .take(line.ending_end)
            .skip(line.content_end)
        {
            self.feed_tags(model, source, byte, offset);
        }
        self.lines.push_back(Span {
            first: self.first,
            ..line
        });
        self.first = next;
        self.read = next;
        self.run = Run::new(next);
        let earliest = [
            self.openers.first().map(|opener| opener.start),
            self.tags.first().map(|tag| tag.start),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(next);
        while self
            .lines
            .front()
            .is_some_and(|line| line.ending_end <= earliest)
        {
            self.lines.pop_front();
        }
    }

    /// Ends the inline content, so that every construct that is still pending stays text.
    pub fn finish(&mut self, model: &mut Model, source: &Source) {
        self.end_line(model, source);
        self.tail = Tail::None;
        self.openers = Vec::new();
        self.tags = Vec::new();
        self.lines = VecDeque::new();
    }

    /// Reads the byte at `offset`, which may be special.
    fn step(&mut self, model: &mut Model, source: &Source, byte: u8, offset: usize) {
        if !self.tail_takes(byte) {
            self.close_tail(model, source, offset);
        }
        if self.feed_tags(model, source, byte, offset) {
            return;
        }
        match self.tail {
            Tail::None => {}
            Tail::Backslash { checkpoint, .. } => {
                if byte == b'`' {
                    self.tail = Tail::Ticks {
                        start: offset,
                        checkpoint,
                        escaped: true,
                    };
                } else {
                    self.tail = Tail::None;
                    self.restore(model, source, checkpoint);
                    self.run = Run::new(offset);
                }
                return;
            }
            Tail::Ticks { .. } => return,
            Tail::Reference {
                start,
                checkpoint,
                mut state,
            } => {
                if state.step(byte) == Step::Done {
                    self.tail = Tail::None;
                    self.reference(model, source, start, offset + 1, checkpoint, state);
                } else {
                    self.tail = Tail::Reference {
                        start,
                        checkpoint,
                        state,
                    };
                }
                return;
            }
        }
        match byte {
            b'\\' => {
                let checkpoint = self.checkpoint(model, source, offset);
                self.tail = Tail::Backslash {
                    at: offset,
                    checkpoint,
                };
            }
            b'`' => {
                let checkpoint = self.checkpoint(model, source, offset);
                self.tail = Tail::Ticks {
                    start: offset,
                    checkpoint,
                    escaped: false,
                };
            }
            b'&' => {
                let checkpoint = self.checkpoint(model, source, offset);
                self.tail = Tail::Reference {
                    start: offset,
                    checkpoint,
                    state: Reference::Start,
                };
            }
            b'<' if !self.tags.iter().any(|tag| tag.html == Html::Declaration) => {
                let checkpoint = self.checkpoint(model, source, offset);
                self.tags.push(Tag {
                    start: offset,
                    checkpoint,
                    uri: Uri::Scheme(0),
                    email: Email::Local { any: false },
                    html: Html::Start,
                });
            }
            _ => {}
        }
    }

    /// Returns whether the construct at the end of the bytes read so far goes on with `byte`.
    fn tail_takes(&self, byte: u8) -> bool {
        match self.tail {
            Tail::None => true,
            Tail::Backslash { .. } => byte.is_ascii_punctuation(),
            Tail::Ticks { .. } => byte == b'`',
            Tail::Reference { mut state, .. } => state.step(byte) != Step::Fail,
        }
    }

    /// Ends the construct at the end of the bytes read so far, before the byte at `end`.
    fn close_tail(&mut self, model: &mut Model, source: &Source, end: usize) {
        let tail = std::mem::replace(&mut self.tail, Tail::None);
        if let Tail::Ticks {
            start,
            checkpoint,
            escaped,
        } = tail
        {
            self.ticks(model, source, start..end, checkpoint, escaped);
        }
    }

    /// Settles a run of backticks, which closes a code span, or else opens one that a later run
    /// may close.
    fn ticks(
        &mut self,
        model: &mut Model,
        source: &Source,
        run: std::ops::Range<usize>,
        checkpoint: Checkpoint,
        escaped: bool,
    ) {
        let length = run.len();
        if let Some(index) = self
            .openers
            .iter()
            .position(|opener| opener.length == length)
        {
            let opener = self.openers[index];
            self.openers.truncate(index);
            let kept = self.tags.partition_point(|tag| tag.start < opener.start);
            self.tags.truncate(kept);
            self.restore(model, source, opener.checkpoint);
            self.code_span(model, source, opener.start..run.end, opener.length);
            self.run = Run::new(run.end);
        } else if escaped {
            self.restore(model, source, checkpoint);
            self.run = Run::new(run.start);
            if length > 1
                && !self
                    .openers
                    .iter()
                    .any(|opener| opener.length == length - 1)
            {
                let checkpoint = self.checkpoint(model, source, run.start + 1);
                self.open(Opener {
                    start: run.start + 1,
                    length: length - 1,
                    checkpoint,
                });
            }
        } else {
            self.open(Opener {
                start: run.start,
                length,
                checkpoint,
            });
        }
    }

    /// Lets a run of backticks wait for a closing run, which makes the earliest waiting run stay
    /// text once [`OPENER_LIMIT`] runs wait.
    fn open(&mut self, opener: Opener) {
        if self.openers.len() == OPENER_LIMIT {
            self.openers.remove(0);
        }
        self.openers.push(opener);
    }

    /// Hands one byte to every pending tag, and shows the first tag that it completes.
    ///
    /// Returns whether a tag took the byte as its last one.
    fn feed_tags(&mut self, model: &mut Model, source: &Source, byte: u8, offset: usize) -> bool {
        let mut index = 0;
        while index < self.tags.len() {
            match self.tags[index].step(byte) {
                Some(found) => {
                    let tag = self.tags[index];
                    self.tags.truncate(index);
                    let kept = self
                        .openers
                        .partition_point(|opener| opener.start < tag.start);
                    self.openers.truncate(kept);
                    self.tail = Tail::None;
                    self.restore(model, source, tag.checkpoint);
                    self.tag(model, source, tag.start..offset + 1, found);
                    self.run = Run::new(offset + 1);
                    return true;
                }
                None if self.tags[index].failed() => {
                    self.tags.remove(index);
                }
                None => {
                    let body = self.tags[index].html.body();
                    if body.is_some()
                        && self.tags[..index]
                            .iter()
                            .any(|earlier| earlier.html.body() == body)
                    {
                        self.tags.remove(index);
                    } else {
                        index += 1;
                    }
                }
            }
        }
        false
    }

    /// Shows the text that was read up to `to` and returns a checkpoint from right after it.
    fn checkpoint(&mut self, model: &mut Model, source: &Source, to: usize) -> Checkpoint {
        self.show(model, source, to);
        model.checkpoint(self.run)
    }

    fn restore(&mut self, model: &mut Model, source: &Source, checkpoint: Checkpoint) {
        model.restore(source, checkpoint);
        self.run = checkpoint.run;
    }

    /// Shows the text from the end of the run up to `to`.
    fn show(&mut self, model: &mut Model, source: &Source, to: usize) {
        model.show(source, &mut self.run, to);
    }

    /// Returns the parts of the lines that the bytes from `range.start` up to `range.end` cover,
    /// where `range.end` lies in the current line.
    fn pieces(&self, range: std::ops::Range<usize>) -> Vec<Piece> {
        let first = self
            .lines
            .partition_point(|line| line.ending_end <= range.start);
        let mut pieces: Vec<Piece> = self
            .lines
            .range(first..)
            .map(|line| Piece {
                start: line.first.max(range.start),
                end: line.end,
                ending: Some((line.end, line.ending_end)),
            })
            .collect();
        pieces.push(Piece {
            start: self.first.max(range.start),
            end: range.end,
            ending: None,
        });
        pieces
    }

    /// Shows a code span whose backtick runs are `length` long and which covers `range`.
    ///
    /// Each line ending inside the span shows as a space. When the content both starts and ends
    /// with a space and holds more than spaces, the first and the last space stay uncovered.
    fn code_span(
        &mut self,
        model: &mut Model,
        source: &Source,
        range: std::ops::Range<usize>,
        length: usize,
    ) {
        let bytes = source.text().as_bytes();
        let mut pieces = self.pieces(range.start + length..range.end - length);
        let units = |piece: &Piece| {
            bytes[piece.start..piece.end]
                .iter()
                .map(|&byte| byte == b' ')
                .chain(piece.ending.map(|_| true))
        };
        let first = pieces.iter().flat_map(units).next();
        let last = pieces.iter().flat_map(units).next_back();
        let blank = pieces.iter().flat_map(units).all(|space| space);
        if first == Some(true) && last == Some(true) && !blank {
            if let Some(index) = pieces
                .iter()
                .position(|piece| piece.start < piece.end || piece.ending.is_some())
            {
                let piece = &mut pieces[index];
                if piece.start < piece.end {
                    piece.start += 1;
                } else {
                    piece.ending = None;
                }
            }
            if let Some(index) = pieces
                .iter()
                .rposition(|piece| piece.start < piece.end || piece.ending.is_some())
            {
                let piece = &mut pieces[index];
                if piece.ending.is_some() {
                    piece.ending = None;
                } else {
                    piece.end -= 1;
                }
            }
        }
        let depth = model.depth();
        model.open(record(
            Kind::CodeSpan,
            at(source, range.start),
            at(source, range.end),
        ));
        for piece in pieces {
            let mut run = Run::new(piece.start);
            model.show(source, &mut run, piece.end);
            if let Some((end, ending_end)) = piece.ending {
                let mut space = record(Kind::Replaced, at(source, end), at(source, ending_end));
                space.values[0] = model.intern(" ");
                model.push(space);
            }
        }
        model.close(depth);
    }

    /// Shows an autolink or a piece of raw HTML that covers `range`.
    fn tag(
        &mut self,
        model: &mut Model,
        source: &Source,
        range: std::ops::Range<usize>,
        found: Found,
    ) {
        let depth = model.depth();
        let start = at(source, range.start);
        let end = at(source, range.end);
        if found == Found::Html {
            model.open(record(Kind::InlineHtml, start, end));
            for piece in self.pieces(range) {
                let mut run = Run::new(piece.start);
                model.show(
                    source,
                    &mut run,
                    piece.ending.map_or(piece.end, |(_, ending_end)| ending_end),
                );
            }
        } else {
            let address = &source.text()[range.start + 1..range.end - 1];
            let mut link = record(Kind::Link, start, end);
            link.flags = 1;
            link.values[0] = if found == Found::Email {
                model.intern(&format!("mailto:{address}"))
            } else {
                model.intern(address)
            };
            model.open(link);
            model.push(text(source, range.start + 1, range.end - 1));
        }
        model.close(depth);
    }

    /// Shows a character reference that covers `start..end` as the text it stands for, or leaves
    /// it as text when the HTML Standard defines no reference with its name.
    fn reference(
        &mut self,
        model: &mut Model,
        source: &Source,
        start: usize,
        end: usize,
        checkpoint: Checkpoint,
        reference: Reference,
    ) {
        let mut buffer = [0; 4];
        let Some(shown) = reference.text(&source.text()[start + 1..end - 1], &mut buffer) else {
            return;
        };
        self.restore(model, source, checkpoint);
        let mut replaced = record(Kind::Replaced, at(source, start), at(source, end));
        replaced.values[0] = model.intern(shown);
        model.push(replaced);
        self.run = Run::new(end);
    }
}

impl Tag {
    /// Hands the tag one more byte and returns what it found if the byte completes it.
    fn step(&mut self, byte: u8) -> Option<Found> {
        let uri = self.uri.step(byte);
        let email = self.email.step(byte);
        let html = self.html.step(byte);
        if uri == Step::Done {
            Some(Found::Uri)
        } else if email == Step::Done {
            Some(Found::Email)
        } else if html == Step::Done {
            Some(Found::Html)
        } else {
            None
        }
    }

    fn failed(&self) -> bool {
        matches!(self.uri, Uri::Failed)
            && matches!(self.email, Email::Failed)
            && self.html == Html::Failed
    }
}

impl Reference {
    fn step(&mut self, byte: u8) -> Step {
        let next = match (*self, byte) {
            (Self::Start, b'#') => Self::Hash,
            (Self::Start, _) if byte.is_ascii_alphabetic() => Self::Name(1),
            (Self::Name(length), _) if length < NAME_LIMIT && byte.is_ascii_alphanumeric() => {
                Self::Name(length + 1)
            }
            (Self::Hash, b'x' | b'X') => Self::HexStart,
            (Self::Hash, b'0'..=b'9') => Self::Decimal {
                digits: 1,
                value: u32::from(byte - b'0'),
            },
            (Self::Decimal { digits, value }, b'0'..=b'9') if digits < 7 => Self::Decimal {
                digits: digits + 1,
                value: value * 10 + u32::from(byte - b'0'),
            },
            (Self::HexStart, _) if byte.is_ascii_hexdigit() => Self::Hex {
                digits: 1,
                value: hex(byte),
            },
            (Self::Hex { digits, value }, _) if digits < 6 && byte.is_ascii_hexdigit() => {
                Self::Hex {
                    digits: digits + 1,
                    value: value * 16 + hex(byte),
                }
            }
            (Self::Name(_) | Self::Decimal { .. } | Self::Hex { .. }, b';') => return Step::Done,
            _ => return Step::Fail,
        };
        *self = next;
        Step::Continue
    }

    /// Returns the text that a complete reference stands for, with `name` the bytes between its
    /// `&` and its `;`, or `None` for a name that the HTML Standard does not define.
    ///
    /// A number stands for U+FFFD when it is 0 or names no Unicode scalar value.
    fn text<'a>(self, name: &str, buffer: &'a mut [u8; 4]) -> Option<&'a str> {
        let value = match self {
            Self::Name(_) => return characters::entity(name),
            Self::Decimal { value, .. } | Self::Hex { value, .. } => value,
            _ => 0,
        };
        let character = char::from_u32(value)
            .filter(|&character| character != '\0')
            .unwrap_or('\u{FFFD}');
        Some(character.encode_utf8(buffer))
    }
}

/// Returns the value of an ASCII hexadecimal digit.
fn hex(byte: u8) -> u32 {
    char::from(byte).to_digit(16).unwrap_or(0)
}

impl Uri {
    fn step(&mut self, byte: u8) -> Step {
        let step = match *self {
            Self::Scheme(length) if byte == b':' && length >= 2 => {
                *self = Self::Rest;
                Step::Continue
            }
            Self::Scheme(0) if byte.is_ascii_alphabetic() => {
                *self = Self::Scheme(1);
                Step::Continue
            }
            Self::Scheme(length)
                if length > 0
                    && length < 32
                    && (byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-')) =>
            {
                *self = Self::Scheme(length + 1);
                Step::Continue
            }
            Self::Rest => match byte {
                b'>' => Step::Done,
                b'<' | b' ' | 0x7f | 0..=0x1f => Step::Fail,
                _ => Step::Continue,
            },
            _ => Step::Fail,
        };
        if step == Step::Fail {
            *self = Self::Failed;
        }
        step
    }
}

impl Email {
    fn step(&mut self, byte: u8) -> Step {
        let next = match *self {
            Self::Local { any: true } if byte == b'@' => Self::Domain {
                label: 0,
                hyphen: false,
            },
            Self::Local { .. }
                if byte.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&byte) =>
            {
                Self::Local { any: true }
            }
            Self::Domain { label, hyphen } => match byte {
                b'>' if label > 0 && !hyphen => return Step::Done,
                b'.' if label > 0 && !hyphen => Self::Domain {
                    label: 0,
                    hyphen: false,
                },
                b'-' if label > 0 && label < 63 => Self::Domain {
                    label: label + 1,
                    hyphen: true,
                },
                _ if byte.is_ascii_alphanumeric() && label < 63 => Self::Domain {
                    label: label + 1,
                    hyphen: false,
                },
                _ => Self::Failed,
            },
            _ => Self::Failed,
        };
        *self = next;
        if matches!(next, Self::Failed) {
            Step::Fail
        } else {
            Step::Continue
        }
    }
}

impl Html {
    fn step(&mut self, byte: u8) -> Step {
        let space = matches!(byte, b' ' | b'\t' | b'\n' | b'\r');
        let name_start = byte.is_ascii_alphabetic() || matches!(byte, b'_' | b':');
        let name = byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-');
        let unquoted = !space && !matches!(byte, b'"' | b'\'' | b'=' | b'<' | b'>' | b'`');
        if byte == b'>' && self.ends_at_bracket() {
            return Step::Done;
        }
        let next = match (*self, byte) {
            (Self::Start, b'/') => Self::Slash,
            (Self::Start, b'!') => Self::Bang,
            (Self::Start, b'?') => Self::Instruction(false),
            (Self::Start, _) if byte.is_ascii_alphabetic() => Self::OpenName,
            (Self::OpenName, _) if byte.is_ascii_alphanumeric() || byte == b'-' => Self::OpenName,
            (Self::OpenName | Self::AfterValue | Self::Unquoted | Self::Space, _) if space => {
                Self::Space
            }
            (
                Self::OpenName
                | Self::AfterValue
                | Self::Space
                | Self::AttributeName
                | Self::AfterAttributeName,
                b'/',
            ) => Self::SelfClosing,
            (Self::Space | Self::AfterAttributeName, _) if name_start => Self::AttributeName,
            (Self::AttributeName, _) if name => Self::AttributeName,
            (Self::AttributeName | Self::AfterAttributeName, _) if space => {
                Self::AfterAttributeName
            }
            (Self::AttributeName | Self::AfterAttributeName, b'=') => Self::BeforeValue,
            (Self::BeforeValue, _) if space => Self::BeforeValue,
            (Self::BeforeValue, b'"' | b'\'') => Self::Quoted(byte),
            (Self::BeforeValue | Self::Unquoted, _) if unquoted => Self::Unquoted,
            (Self::Quoted(quote), _) if byte == quote => Self::AfterValue,
            (Self::Quoted(quote), _) => Self::Quoted(quote),
            (Self::Slash, _) if byte.is_ascii_alphabetic() => Self::CloseName,
            (Self::CloseName, _) if byte.is_ascii_alphanumeric() || byte == b'-' => Self::CloseName,
            (Self::CloseName | Self::CloseSpace, _) if space => Self::CloseSpace,
            (Self::Bang, b'-') => Self::BangDash,
            (Self::Bang, b'[') => Self::CdataStart(0),
            (Self::Bang, _) if byte.is_ascii_alphabetic() => Self::Declaration,
            (Self::BangDash, b'-') => Self::Comment {
                dashes: 0,
                fresh: true,
            },
            (Self::Comment { dashes, fresh }, b'-') => Self::Comment {
                dashes: dashes.saturating_add(1),
                fresh: fresh && dashes == 0,
            },
            (Self::Comment { .. }, _) => Self::Comment {
                dashes: 0,
                fresh: false,
            },
            (Self::CdataStart(matched), _) if b"CDATA["[usize::from(matched)] == byte => {
                if matched == 5 {
                    Self::Cdata(0)
                } else {
                    Self::CdataStart(matched + 1)
                }
            }
            (Self::Cdata(brackets), b']') => Self::Cdata((brackets + 1).min(2)),
            (Self::Cdata(_), _) => Self::Cdata(0),
            (Self::Declaration, _) => Self::Declaration,
            (Self::Instruction(_), _) => Self::Instruction(byte == b'?'),
            _ => Self::Failed,
        };
        *self = next;
        if next == Self::Failed {
            Step::Fail
        } else {
            Step::Continue
        }
    }

    /// Returns whether a `>` completes the piece of HTML.
    fn ends_at_bracket(self) -> bool {
        match self {
            Self::Comment { dashes, fresh } => fresh || dashes >= 2,
            Self::Cdata(brackets) => brackets == 2,
            Self::Instruction(question) => question,
            Self::OpenName
            | Self::AfterValue
            | Self::Space
            | Self::AttributeName
            | Self::AfterAttributeName
            | Self::Unquoted
            | Self::SelfClosing
            | Self::CloseName
            | Self::CloseSpace
            | Self::Declaration => true,
            _ => false,
        }
    }

    /// Returns the kind of text that ends only at a fixed string, such as `-->` for a comment,
    /// once the piece of HTML is inside such text.
    ///
    /// A later tag inside text of the same kind ends no earlier than this one, so it never shows.
    fn body(self) -> Option<u8> {
        match self {
            Self::Comment { .. } => Some(0),
            Self::Cdata(_) => Some(1),
            Self::Instruction(_) => Some(2),
            _ => None,
        }
    }
}
