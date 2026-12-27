//! Reads the inline syntax in the text of a paragraph or a heading while the text streams in.
//!
//! A cursor reads the text in order, as `CommonMark` describes it, and the model shows what lies
//! before the cursor. A construct whose deciding bytes have not arrived, such as an HTML tag
//! before its `>`, holds the cursor at its first byte, and the text after the cursor shows as it
//! is until those bytes arrive. A run of delimiters or a backslash that is the last byte shows
//! nothing until the next one arrives. A state machine reads each byte that arrives once, so a
//! construct that waits costs nothing more than its length. A construct that fails leaves its
//! first byte as text, and the cursor reads the bytes after that byte again. At the end of the
//! content, tables of where each kind of closing text last occurs let a construct that cannot end
//! fail at once, so that the cursor does not read to the end again and again.
//!
//! Runs of `*`, `_` and `~` and brackets wait in [`delimiters`] for a match. Once two runs match,
//! or a bracket and the text after its `]` make a link, the model puts the records between them
//! in a container. A run of more than two `~` is text. Emphasis, strikethrough and code spans
//! that most likely close show their style before they do, as [`early`] describes.
//!
//! A URL or an email address without angle brackets becomes a link, as [`bare`] reads them,
//! unless a bracket waits. The local part of an email address arrives before its `@`, so the
//! model takes back the text that showed it. The local part starts after the last record and
//! after the last run of `_` that could open or that closed emphasis. comrak 1.4.0 looks for
//! email addresses only once the paragraph has ended (2026-12-13). So it keeps a run of `_` that
//! never matched in the address, and it can link an address inside brackets that turned into
//! text.
//!
//! The bytes that this reads are the inline content of `CommonMark`. Each line starts at its first
//! byte that is not a space or a tab, and the line endings between lines are part of it.

mod bare;
mod delimiters;
mod early;
mod formula;
mod link;
mod tag;
mod tail;

use std::collections::{HashMap, VecDeque};

use crate::characters;
use crate::definition::LABEL_LIMIT;
use crate::document::RecordKind;
use crate::escape::{self, Reference, Step};
use crate::math::{MathDelimiters, Opener};
use crate::model::{DEPTH_LIMIT, Model, Run, Wrap, at, record, text};
use crate::reference::{References, normalize};
use crate::source::Source;
use bare::{Email, Mail, Read, Url, character_before, joins, mailbox_byte, mailbox_character};
use delimiters::{Delimiters, Match};
use early::UnclosedStyles;
use formula::{Formula, FormulaPreview};
pub use link::TEXT_LIMIT;
use link::{Opening, Preview};
use tag::{Tag, TagKind};
use tail::Tail;

/// The class of each byte for a run of text, which ends before a byte that starts an inline
/// construct and may end before a byte where a URL or an email address starts.
const CLASSES: [u8; 256] = classes();
const WITH_MATH: [u8; 256] = {
    let mut classes = CLASSES;
    classes[b'$' as usize] = STARTS;
    classes
};

/// The class of a byte that starts an inline construct.
const STARTS: u8 = 1;

/// The class of a byte where a URL or an email address without angle brackets may start.
const BARE: u8 = 2;

/// Returns the table of [`CLASSES`].
const fn classes() -> [u8; 256] {
    let mut classes = [0; 256];
    let starts = b"\\!&]`*_~<[";
    let mut index = 0;
    while index < starts.len() {
        classes[starts[index] as usize] = STARTS;
        index += 1;
    }
    let bare = b"whHfF@";
    let mut index = 0;
    while index < bare.len() {
        classes[bare[index] as usize] = BARE;
        index += 1;
    }
    classes
}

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

/// The inline content of a paragraph or a heading, read up to a cursor.
#[derive(Clone, Debug)]
pub struct Inlines {
    /// The lines that ended, from the one that holds the cursor on.
    lines: VecDeque<Span>,
    /// The first byte of the current line.
    first: usize,
    /// The end of the content of the current line received so far, before any spaces and tabs
    /// at its end.
    read: usize,
    /// The end of the bytes of the current line received so far, after the spaces and tabs that
    /// end it. Those bytes do not show while the line is the last one that arrived, but they can
    /// already decide a construct.
    received: usize,
    /// Whether the current line ended, so that no more of its bytes arrive.
    ended: bool,
    /// The bytes before the cursor are read, and the model shows them.
    cursor: usize,
    /// The run that shows the text before the cursor.
    run: Run,
    /// The run that shows the text after the cursor while a construct holds the cursor, or the
    /// text after a formula's record when a formula holds it.
    tail: Option<Run>,
    /// What the model shows of a formula or a code span that holds the cursor.
    shown: Option<FormulaPreview>,
    /// The link that shows while its address arrives.
    preview: Preview,
    /// The construct at the cursor that waits for more bytes.
    pending: Pending,
    /// Whether the backslash before the cursor's line ending makes it a hard break.
    hard: bool,
    delimiters: Delimiters,
    /// The runs whose styles are open before a run closes them, the innermost last. Two runs
    /// never open styles of one kind, so there are at most three.
    early: Vec<UnclosedStyles>,
    /// The text inside the latest bracket, which a link may look up as a label.
    label: Label,
    /// The end of the latest search for the `]` of a bracket. A bracket before it starts no search
    /// of its own, so no byte is read twice.
    searched: usize,
    /// Where the text before the cursor that the local part of an email address may start in
    /// begins.
    plain: usize,
    /// The end of the latest construct that may show a character of a mailbox name right before
    /// an email address. That is an escape, a character reference or a code span that shows such
    /// a character last, or any link, image or autolink. It is also a run of delimiters after
    /// such a character on its line, whether or not the run shows, and a run of `_` that could
    /// open and closed nothing, along with any runs right after it. A run of `_` that can neither
    /// open nor close is text that a local part may hold, so it changes nothing here.
    ///
    /// An address that starts at this offset would read as part of a longer one, so it shows as
    /// text rather than as a link to part of what the reader sees. comrak 1.4.0 links all of
    /// `first._last@example.com` when the run of `_` never matches, and only the part after the
    /// run when it does (2026-12-13), and only later text decides that.
    joined: usize,
    /// The length of the run of `_` that ends at `joined` when no character of a mailbox name
    /// comes right before the run, or 0 for anything else. An address after such a run still
    /// links when a run of `_` of this length ends its domain and closes emphasis, because the
    /// two runs then match and neither shows.
    joined_run: usize,
    /// The end of the latest run of delimiters that can open or close, or that is not made of
    /// `_`. A run that starts where another ends comes after a character of a mailbox name when
    /// that run does, because the runs show nothing or only delimiters.
    run_end: usize,
    /// The end of the domain of the last `www.` URL that failed. Every `www.` that starts inside
    /// that domain fails too, so the cursor does not read the domain again for each of them.
    failed: usize,
    /// The tables that the end of the content gives.
    terminators: Option<Terminators>,
    /// Whether a table reads the content, where `\|` stands for `|` in every construct, so that
    /// its backslash shows nothing even inside a code span.
    pipes: bool,
    /// Buffers that each step empties and reuses, so matching allocates only as it grows.
    matches: Vec<Match>,
    wraps: Vec<Wrap>,
    /// The buffer that each link without angle brackets builds its destination in, so that
    /// building one allocates only as the buffer grows.
    destination: String,
}

/// A position in the inline content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct At {
    /// The index of the line in [`Inlines::lines`], or the number of those lines for the current
    /// line.
    line: usize,
    offset: usize,
}

impl At {
    /// Returns the position of an offset in the cursor's line.
    fn on_cursor_line(offset: usize) -> Self {
        Self { line: 0, offset }
    }
}

/// A construct at the cursor that waits for more bytes.
#[derive(Clone, Debug)]
enum Pending {
    None,
    /// A backslash, a `!`, a `&` or a `]`, which the cursor reads again from its start once more
    /// bytes arrive.
    Again,
    /// A run of the byte at the cursor, of which `length` bytes arrived, followed by `tildes`
    /// bytes of `~` once the run has ended.
    Run {
        length: usize,
        tildes: usize,
    },
    /// A code span whose opening run of `length` backticks starts at the cursor, while it looks
    /// for a closing run. `count` is the length of the run of backticks that ends at `at`.
    Code {
        length: usize,
        at: At,
        count: usize,
    },
    /// An inline formula that opens at the cursor.
    Formula(Formula),
    /// An autolink or a piece of raw HTML whose `<` is at the cursor.
    Tag {
        tag: Tag,
        at: At,
    },
    /// The text after the `[` or the `![` at the cursor.
    Bracket(Opening),
    /// The text after the `]` at the cursor.
    Tail {
        tail: Tail,
        at: At,
    },
    /// A URL without angle brackets that starts at the cursor.
    Url(Url),
    /// An email address without angle brackets whose `@` is at the cursor.
    Email(Email),
}

/// The text inside the brackets of the latest bracket.
///
/// The buffer outlives each bracket, so a document with many brackets reuses one allocation.
#[derive(Clone, Debug, Default)]
struct Label {
    /// The index of the bracket that the text follows, or `None` when the latest bracket cannot
    /// be a label.
    bracket: Option<usize>,
    text: Vec<u8>,
    /// The characters of the text, which can no longer be a label once they pass
    /// [`LABEL_LIMIT`].
    characters: usize,
}

/// What reading at the cursor led to.
enum Outcome {
    /// The cursor reached the end of the bytes received so far.
    Idle,
    /// A construct at the cursor waits for more bytes.
    Blocked,
    /// The construct at the cursor changed what it waits for.
    Moved,
    /// The construct at the cursor is decided.
    Act(Act),
}

/// What the cursor does with a decided construct.
enum Act {
    /// The bytes from the cursor up to an offset in its line show as text.
    Text(usize),
    /// A backslash escapes the byte after it.
    Escape,
    /// A backslash makes the line ending after it a hard break.
    Hard,
    /// The line ending after the cursor's line.
    Break,
    Reference {
        end: usize,
        shown: String,
    },
    Code {
        length: usize,
        end: At,
    },
    /// A formula that the delimiter at the cursor opens and that ends at `end`.
    Formula {
        opener: Opener,
        end: At,
    },
    Tag {
        found: TagKind,
        end: At,
    },
    Run {
        byte: u8,
        end: usize,
        open: bool,
        close: bool,
    },
    Bracket {
        image: bool,
    },
    /// A `]`, which either shows as text or ends a link.
    Close(Close),
    /// A URL or an email address without angle brackets from `start` to `end`. An email address
    /// starts before the cursor at its local part.
    Bare {
        start: usize,
        end: usize,
        link: BareLink,
    },
}

/// How the destination of a link without angle brackets follows from the text that it shows.
#[derive(Clone, Copy)]
enum BareLink {
    /// A URL, whose character references the destination resolves. A `www.` URL gains
    /// `http://`.
    Url { www: bool },
    /// An email address, which gains `mailto:` unless the text it shows holds a `mailto:` or
    /// `xmpp:` of its own.
    Email { prefixed: bool },
}

enum Close {
    Text,
    Link {
        destination: String,
        title: String,
        end: At,
    },
}

/// Where each kind of closing text last occurs in the content after the cursor, once the content
/// has ended.
#[derive(Clone, Debug, Default)]
struct Terminators {
    /// For each length of a run of backticks, where the last run of that length starts.
    ticks: HashMap<usize, usize>,
    double: Option<usize>,
    single: Option<usize>,
    parenthesis: Option<usize>,
    angle: Option<usize>,
    /// Where the `>` of the last `-->` is.
    comment: Option<usize>,
    /// Where the `>` of the last `]]>` is.
    cdata: Option<usize>,
    /// Where the `>` of the last `?>` is.
    instruction: Option<usize>,
    /// Where the `)` of the last `\)` is that no backslash escapes.
    formula: Option<usize>,
}

impl Inlines {
    /// Starts the inline content at its first byte.
    pub fn new(first: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            first,
            read: first,
            received: first,
            ended: false,
            cursor: first,
            run: Run::new(first),
            tail: None,
            shown: None,
            preview: Preview::None,
            pending: Pending::None,
            hard: false,
            delimiters: Delimiters::new(),
            early: Vec::new(),
            label: Label::default(),
            searched: first,
            plain: first,
            joined: usize::MAX,
            joined_run: 0,
            run_end: usize::MAX,
            failed: first,
            terminators: None,
            pipes: false,
            matches: Vec::new(),
            wraps: Vec::new(),
            destination: String::new(),
        }
    }

    /// Starts inline content that a table reads at its first byte, which is a table cell or the
    /// paragraph before the table's header row.
    pub fn table(first: usize) -> Self {
        Self {
            pipes: true,
            ..Self::new(first)
        }
    }

    /// Starts the content of another table cell at its first byte.
    ///
    /// The content keeps the buffers that the content before it grew, so that the cells of a
    /// table share them instead of growing their own.
    pub fn restart(&mut self, first: usize) {
        let Self {
            lines,
            first: line_first,
            read,
            received,
            ended,
            cursor,
            run,
            tail,
            shown,
            preview,
            pending,
            hard,
            delimiters,
            early,
            label,
            searched,
            plain,
            joined,
            joined_run,
            run_end,
            failed,
            terminators,
            pipes,
            matches,
            wraps,
            destination: _,
        } = self;
        lines.clear();
        *line_first = first;
        *read = first;
        *received = first;
        *ended = false;
        *cursor = first;
        *run = Run::new(first);
        *tail = None;
        *shown = None;
        *preview = Preview::None;
        *pending = Pending::None;
        *hard = false;
        delimiters.clear();
        early.clear();
        label.bracket = None;
        label.text.clear();
        label.characters = 0;
        *searched = first;
        *plain = first;
        *joined = usize::MAX;
        *joined_run = 0;
        *run_end = usize::MAX;
        *failed = first;
        *terminators = None;
        *pipes = true;
        matches.clear();
        wraps.clear();
    }

    /// Returns the bytes that the lines, the waiting constructs and the tables reserve on the
    /// heap.
    pub fn memory(&self) -> usize {
        self.lines.capacity() * size_of::<Span>()
            + self.delimiters.memory()
            + self.early.capacity() * size_of::<UnclosedStyles>()
            + self.label.text.capacity()
            + self.preview.memory()
            + self.matches.capacity() * size_of::<Match>()
            + self.wraps.capacity() * size_of::<Wrap>()
            + self.destination.capacity()
            + match &self.pending {
                Pending::Tail { tail, .. } => tail.memory(),
                _ => 0,
            }
            + self.terminators.as_ref().map_or(0, |terminators| {
                terminators.ticks.capacity() * size_of::<(usize, usize)>()
            })
    }

    /// Reads the content of the current line up to `to` and lets the model show it. The bytes
    /// of the line that arrived end at `received`, after any spaces and tabs that follow the
    /// content.
    pub fn feed(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        to: usize,
        received: usize,
    ) {
        self.read = self.read.max(to);
        self.received = self.received.max(received).max(self.read);
        self.scan(model, source, references);
    }

    /// Ends the current line where the bytes read so far end.
    pub fn end_line(&mut self, model: &mut Model, source: &Source, references: &mut References) {
        self.ended = true;
        if !matches!(self.pending, Pending::None) {
            self.scan(model, source, references);
        }
    }

    /// Reads the line ending of `line`, and starts the next line at `next`.
    pub fn line_break(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        line: Span,
        next: usize,
    ) {
        if !self.ended {
            self.end_line(model, source, references);
        }
        let line = Span {
            first: self.first,
            ..line
        };
        self.lines.push_back(line);
        self.first = next;
        self.read = next;
        self.received = next;
        self.ended = false;
        if let Some(mut tail) = self.tail {
            soft_break(model, source, &mut tail, line);
            self.tail = Some(Run::new(next));
        }
        self.scan(model, source, references);
    }

    /// Ends the inline content, which decides every construct that still waits.
    ///
    /// The content keeps the buffers that it grew, for [`restart`](Self::restart) to reuse.
    pub fn finish(&mut self, model: &mut Model, source: &Source, references: &mut References) {
        self.ended = true;
        if !matches!(self.pending, Pending::None) {
            self.terminators = Some(self.terminators(source));
            self.scan(model, source, references);
        }
        let mut matches = std::mem::take(&mut self.matches);
        self.delimiters
            .drop_brackets(nesting(self.outside(model)), &mut matches);
        self.apply(model, source, &mut matches, None, usize::MAX);
        self.take_back_all(model);
        self.matches = matches;
        self.lines.clear();
        self.label.text.clear();
        self.label.bracket = None;
        self.label.characters = 0;
        self.terminators = None;
        self.delimiters.clear();
        self.wraps.clear();
    }

    /// Reads from the cursor until a construct waits or the bytes received so far end.
    fn scan(&mut self, model: &mut Model, source: &Source, references: &mut References) {
        loop {
            let outcome = if matches!(self.pending, Pending::None) {
                self.start(source, model)
            } else {
                let pending = std::mem::replace(&mut self.pending, Pending::None);
                self.resume(source, references, pending, model.math)
            };
            match outcome {
                Outcome::Idle | Outcome::Blocked => break,
                Outcome::Moved => {}
                Outcome::Act(act) => {
                    if let Preview::Shown(kept) = std::mem::take(&mut self.preview) {
                        model.restore(kept);
                    }
                    if self.tail.take().is_some() | self.shown.take().is_some() {
                        model.cut(at(source, self.cursor));
                    }
                    self.act(model, source, act);
                }
            }
        }
        match self.pending {
            Pending::None | Pending::Run { .. } => {}
            Pending::Bracket(_) => {
                if self.tail.take().is_some() {
                    model.cut(at(source, self.cursor));
                }
            }
            Pending::Again if matches!(source.text().as_bytes()[self.cursor], b'\\' | b']') => {}
            Pending::Formula(formula) => self.show_waiting_formula(model, source, formula),
            Pending::Code { length, at, count } => {
                self.show_waiting_code(model, source, length, at, count);
            }
            Pending::Tail {
                tail: Tail::Inline(_),
                ..
            } => self.show_waiting_link(model, source),
            _ => self.show_tail(model, source),
        }
        self.reach_early(model);
    }

    /// Reads the byte at the cursor when no construct waits there.
    fn start(&mut self, source: &Source, model: &Model) -> Outcome {
        let math = model.math;
        let bytes = source.text().as_bytes();
        let limit = self.limit();
        if self.cursor >= limit {
            return if self.lines.is_empty() {
                Outcome::Idle
            } else {
                Outcome::Act(Act::Break)
            };
        }
        match bytes[self.cursor] {
            b'$' if math.contains(MathDelimiters::DOLLAR) => self.begin_dollar(source, model),
            b'\\' if math.contains(MathDelimiters::PARENTHESES) => self.begin_parenthesis(source),
            b'\\' | b'!' | b'&' | b']' => {
                self.pending = Pending::Again;
                Outcome::Moved
            }
            b'`' | b'*' | b'_' | b'~' => {
                self.pending = Pending::Run {
                    length: 0,
                    tildes: 0,
                };
                Outcome::Moved
            }
            b'<' => {
                self.pending = Pending::Tag {
                    tag: Tag::new(),
                    at: At::on_cursor_line(self.cursor + 1),
                };
                Outcome::Moved
            }
            b'[' => self.begin_bracket(false),
            _ => {
                let links = self.delimiters.bracket().is_none();
                let first = self.line_first();
                if links
                    && CLASSES[usize::from(bytes[self.cursor])] == BARE
                    && self.bare(bytes, self.cursor, first, limit)
                {
                    return self.start_bare(bytes, first);
                }
                let classes = if math.contains(MathDelimiters::DOLLAR) {
                    &WITH_MATH
                } else {
                    &CLASSES
                };
                let mut end = self.cursor + 1;
                for &byte in &bytes[end..limit] {
                    let class = classes[usize::from(byte)];
                    if class != 0
                        && (class == STARTS || (links && self.bare(bytes, end, first, limit)))
                    {
                        break;
                    }
                    end += 1;
                }
                Outcome::Act(Act::Text(end))
            }
        }
    }

    /// Returns whether a URL or an email address without angle brackets may start at `at`.
    fn bare(&self, bytes: &[u8], at: usize, first: usize, limit: usize) -> bool {
        bare::starts(bytes, at, first, limit) && (bytes[at] != b'w' || at >= self.failed)
    }

    /// Starts reading a URL at the cursor, or an email address whose `@` is at the cursor.
    fn start_bare(&mut self, bytes: &[u8], first: usize) -> Outcome {
        if bytes[self.cursor] != b'@' {
            self.pending = Pending::Url(Url::new(self.cursor));
            return Outcome::Moved;
        }
        match Email::new(bytes, self.plain, first, self.cursor, self.joined) {
            Some(email) => {
                self.pending = Pending::Email(email);
                Outcome::Moved
            }
            None => Outcome::Act(Act::Text(self.cursor + 1)),
        }
    }

    /// Reads on in a URL without angle brackets that starts at the cursor.
    fn url(&mut self, source: &Source, url: Url) -> Outcome {
        let text = source.text();
        match url.read(text.as_bytes(), self.cursor, self.limit(), self.settled()) {
            Read::Wait(url) => self.wait(Pending::Url(url)),
            Read::Fail { dead } => {
                if let Some(end) = dead {
                    self.failed = end;
                }
                Outcome::Act(Act::Text(self.cursor + 1))
            }
            Read::Found { end, www } => Outcome::Act(Act::Bare {
                start: self.cursor,
                end,
                link: BareLink::Url { www },
            }),
        }
    }

    /// Reads on in an email address without angle brackets whose `@` is at the cursor.
    fn email(&mut self, source: &Source, mut email: Email) -> Outcome {
        let text = source.text();
        let bytes = text.as_bytes();
        let limit = self.limit();
        let settled = self.settled();
        let mut ends = None;
        loop {
            match email.read(bytes, self.cursor, limit, settled, ends.take()) {
                Mail::Wait(email) => return self.wait(Pending::Email(email)),
                Mail::Fail => return Outcome::Act(Act::Text(self.cursor + 1)),
                Mail::Found { end, closer } => {
                    if email.start == self.joined
                        && (self.joined_run == 0 || closer != Some(self.joined_run))
                    {
                        return Outcome::Act(Act::Text(self.cursor + 1));
                    }
                    return Outcome::Act(Act::Bare {
                        start: email.start,
                        end,
                        link: BareLink::Email {
                            prefixed: email.prefixed,
                        },
                    });
                }
                Mail::Run {
                    email: waiting,
                    at,
                    end,
                    after,
                } => {
                    if after == limit && !settled {
                        return self.wait(Pending::Email(waiting));
                    }
                    let before = text[..at].chars().next_back();
                    let next = text[after..limit].chars().next();
                    let (open, close) = flanking(b'_', before, next);
                    ends = Some(close && self.delimiters.opens_for(b'_', end - at, open));
                    email = waiting;
                }
                Mail::Url {
                    email: mut waiting,
                    at,
                } => {
                    let read = if bytes[at] == b'w' && at < self.failed {
                        Read::Fail { dead: None }
                    } else {
                        let url = waiting.url.take().unwrap_or_else(|| Url::new(at));
                        url.read(bytes, at, limit, settled)
                    };
                    ends = match read {
                        Read::Wait(url) => {
                            waiting.url = Some(url);
                            return self.wait(Pending::Email(waiting));
                        }
                        Read::Fail { dead } => {
                            if let Some(end) = dead {
                                self.failed = end;
                            }
                            Some(false)
                        }
                        Read::Found { .. } => Some(true),
                    };
                    email = waiting;
                }
            }
        }
    }

    /// Reads on in the construct that waits at the cursor.
    fn resume(
        &mut self,
        source: &Source,
        references: &mut References,
        pending: Pending,
        math: MathDelimiters,
    ) -> Outcome {
        let bytes = source.text().as_bytes();
        match pending {
            Pending::None => Outcome::Idle,
            Pending::Formula(formula) => self.formula(source, formula),
            Pending::Again => match bytes[self.cursor] {
                b'\\' if math.contains(MathDelimiters::PARENTHESES) => {
                    self.begin_parenthesis(source)
                }
                b'\\' => self.backslash(bytes),
                b'!' => self.bang(bytes),
                b'&' => self.entity(source),
                _ => self.close(bytes, references),
            },
            Pending::Run { length, tildes } => self.run(source, length, tildes),
            Pending::Code { length, at, count } => self.code(bytes, length, at, count),
            Pending::Tag { tag, at } => self.tag(bytes, tag, at),
            Pending::Bracket(opening) => self.bracket(bytes, opening),
            Pending::Tail { tail, at } => self.tail(bytes, references, tail, at),
            Pending::Url(url) => self.url(source, url),
            Pending::Email(email) => self.email(source, email),
        }
    }

    fn backslash(&mut self, bytes: &[u8]) -> Outcome {
        let next = self.cursor + 1;
        if next < self.limit() {
            return Outcome::Act(if bytes[next].is_ascii_punctuation() {
                Act::Escape
            } else {
                Act::Text(next)
            });
        }
        if let Some(line) = self.lines.front() {
            return Outcome::Act(if next == line.end {
                Act::Hard
            } else {
                Act::Text(next)
            });
        }
        if self.terminators.is_some() || self.received > self.read {
            return Outcome::Act(Act::Text(next));
        }
        self.wait(Pending::Again)
    }

    fn bang(&mut self, bytes: &[u8]) -> Outcome {
        let next = self.cursor + 1;
        if next < self.limit() {
            return if bytes[next] == b'[' {
                self.begin_bracket(true)
            } else {
                Outcome::Act(Act::Text(next))
            };
        }
        if self.settled() {
            return Outcome::Act(Act::Text(next));
        }
        self.wait(Pending::Again)
    }

    fn entity(&mut self, source: &Source) -> Outcome {
        let text = source.text();
        let bytes = text.as_bytes();
        let limit = self.limit();
        let mut state = Reference::Start;
        let mut end = self.cursor + 1;
        while end < limit {
            match state.step(bytes[end]) {
                Step::Continue => end += 1,
                Step::Fail => return Outcome::Act(Act::Text(self.cursor + 1)),
                Step::Done => {
                    let mut buffer = [0; 4];
                    return Outcome::Act(
                        match state.text(&text[self.cursor + 1..end], &mut buffer) {
                            Some(shown) => Act::Reference {
                                end: end + 1,
                                shown: shown.to_owned(),
                            },
                            None => Act::Text(self.cursor + 1),
                        },
                    );
                }
            }
        }
        if self.settled() {
            return Outcome::Act(Act::Text(self.cursor + 1));
        }
        self.wait(Pending::Again)
    }

    /// Reads a run of `*`, `_`, `~` or backticks at the cursor.
    ///
    /// The characters around a run of `*` or `_` that decide whether it can open or close are the
    /// nearest ones that are not `~`, as comrak 1.4.0 reads them with strikethrough turned on
    /// (2026-12-13). So such a run waits until a byte other than `~` follows it.
    fn run(&mut self, source: &Source, length: usize, tildes: usize) -> Outcome {
        let text = source.text();
        let bytes = text.as_bytes();
        let limit = self.limit();
        let byte = bytes[self.cursor];
        let skips = matches!(byte, b'*' | b'_');
        let mut end = self.cursor + length;
        if tildes == 0 {
            while end < limit && bytes[end] == byte {
                end += 1;
            }
        }
        let mut next = end + tildes;
        if skips && end < limit {
            while next < limit && bytes[next] == b'~' {
                next += 1;
            }
        }
        if next == limit && !self.settled() {
            return self.wait(Pending::Run {
                length: end - self.cursor,
                tildes: next - end,
            });
        }
        if byte == b'`' {
            self.pending = Pending::Code {
                length: end - self.cursor,
                at: At::on_cursor_line(end),
                count: 0,
            };
            return Outcome::Moved;
        }
        if byte == b'~' && end - self.cursor > 2 {
            return Outcome::Act(Act::Text(end));
        }
        let first = self.line_first();
        let mut previous = self.cursor;
        while skips && previous > first && bytes[previous - 1] == b'~' {
            previous -= 1;
        }
        let before = (previous > first)
            .then(|| text[..previous].chars().next_back())
            .flatten();
        let after = (next < limit)
            .then(|| text[next..].chars().next())
            .flatten();
        let (open, close) = flanking(byte, before, after);
        Outcome::Act(Act::Run {
            byte,
            end,
            open,
            close,
        })
    }

    /// Looks for the run that closes a code span whose opening run of `length` backticks starts
    /// at the cursor.
    fn code(&mut self, bytes: &[u8], length: usize, mut at: At, mut count: usize) -> Outcome {
        let fail = Outcome::Act(Act::Text(self.cursor + length));
        if let Some(terminators) = &self.terminators
            && terminators
                .ticks
                .get(&length)
                .is_none_or(|&start| start < at.offset - count)
        {
            return fail;
        }
        loop {
            let position = at;
            match self.next_received_byte(bytes, &mut at) {
                Some(b'`') => count += 1,
                Some(_) if count == length => {
                    return Outcome::Act(Act::Code {
                        length,
                        end: position,
                    });
                }
                Some(_) => count = 0,
                None if count == length && (self.ended || self.terminators.is_some()) => {
                    return Outcome::Act(Act::Code { length, end: at });
                }
                None if self.terminators.is_some() => return fail,
                None => return self.wait(Pending::Code { length, at, count }),
            }
        }
    }

    /// Reads on in an autolink or a piece of raw HTML whose `<` is at the cursor.
    fn tag(&mut self, bytes: &[u8], mut tag: Tag, mut at: At) -> Outcome {
        let fail = Outcome::Act(Act::Text(self.cursor + 1));
        loop {
            if let Some(terminators) = &self.terminators
                && !terminators.allows_tag(tag.wait(), at.offset)
            {
                return fail;
            }
            match self.next_received_byte(bytes, &mut at) {
                Some(byte) => {
                    if let Some(found) = tag.step(byte) {
                        return Outcome::Act(Act::Tag { found, end: at });
                    }
                    if tag.failed() {
                        return fail;
                    }
                }
                None if self.terminators.is_some() => return fail,
                None => return self.wait(Pending::Tag { tag, at }),
            }
        }
    }

    /// Reads a `]` at the cursor, which may end a link.
    fn close(&mut self, bytes: &[u8], references: &mut References) -> Outcome {
        let Some(bracket) = self.delimiters.bracket() else {
            return Outcome::Act(Act::Close(Close::Text));
        };
        if !bracket.active {
            return Outcome::Act(Act::Close(Close::Text));
        }
        let next = self.cursor + 1;
        if next < self.limit() {
            let tail = match bytes[next] {
                b'(' => Tail::inline(),
                b'[' => Tail::label(),
                _ => return self.bracket_label(references, At::on_cursor_line(next)),
            };
            self.pending = Pending::Tail {
                tail,
                at: At::on_cursor_line(next + 1),
            };
            return Outcome::Moved;
        }
        if self.settled() {
            return self.bracket_label(references, At::on_cursor_line(next));
        }
        self.wait(Pending::Again)
    }

    /// Reads on in the text after the `]` at the cursor.
    fn tail(
        &mut self,
        bytes: &[u8],
        references: &mut References,
        mut tail: Tail,
        mut at: At,
    ) -> Outcome {
        let fallback = At::on_cursor_line(self.cursor + 1);
        loop {
            if let Some(terminators) = &self.terminators
                && !terminators.allows_tail(tail.wait(), at.offset)
            {
                return self.bracket_label(references, fallback);
            }
            match self.next_received_byte(bytes, &mut at) {
                Some(byte) => match tail.step(byte) {
                    Step::Continue => {}
                    Step::Fail => return self.bracket_label(references, fallback),
                    Step::Done => break,
                },
                None if self.terminators.is_some() => {
                    return self.bracket_label(references, fallback);
                }
                None => return self.wait(Pending::Tail { tail, at }),
            }
        }
        match tail {
            Tail::Inline(inline) => Outcome::Act(Act::Close(Close::Link {
                destination: escape::unescape(&String::from_utf8_lossy(&inline.destination)),
                title: escape::unescape(&String::from_utf8_lossy(&inline.title)),
                end: at,
            })),
            Tail::Label(label) => match normalize(&self.label_text(&label.text)) {
                Some(label) => Outcome::Act(Act::Close(
                    references
                        .expand(&label, at.offset)
                        .map_or(Close::Text, |definition| Close::Link {
                            destination: definition.destination.clone(),
                            title: definition.title.clone(),
                            end: at,
                        }),
                )),
                None => self.bracket_label(references, at),
            },
        }
    }

    /// Looks up the text inside the innermost bracket as a link label, for a link that ends at
    /// `end`.
    ///
    /// Only the latest bracket can be a label, since a label holds no other bracket.
    fn bracket_label(&mut self, references: &mut References, end: At) -> Outcome {
        let definition = self
            .delimiters
            .bracket()
            .filter(|bracket| {
                self.label.bracket == Some(bracket.index) && self.label.characters <= LABEL_LIMIT
            })
            .and_then(|_| normalize(&self.label_text(&self.label.text)))
            .and_then(|label| references.expand(&label, end.offset));
        Outcome::Act(Act::Close(definition.map_or(Close::Text, |definition| {
            Close::Link {
                destination: definition.destination.clone(),
                title: definition.title.clone(),
                end,
            }
        })))
    }

    /// Returns the text of a link label, with `|` for each `\|` in content that a table reads.
    fn label_text(&self, label: &[u8]) -> String {
        let text = String::from_utf8_lossy(label);
        if self.pipes {
            text.replace("\\|", "|")
        } else {
            text.into_owned()
        }
    }

    /// Keeps a construct waiting at the cursor.
    fn wait(&mut self, pending: Pending) -> Outcome {
        self.pending = pending;
        Outcome::Blocked
    }

    /// Shows a decided construct and moves the cursor past it.
    fn act(&mut self, model: &mut Model, source: &Source, act: Act) {
        let start = self.cursor;
        let mut plain = true;
        match act {
            Act::Text(end) => {
                self.show(model, source, end);
                self.delimiters.note(1);
                self.advance(source, At::on_cursor_line(end));
                plain = false;
            }
            Act::Escape => {
                if mailbox_byte(source.text().as_bytes()[start + 1]) {
                    self.joined = start + 2;
                    self.joined_run = 0;
                }
                self.run = Run::new(start + 1);
                self.show(model, source, start + 2);
                self.delimiters.note(1);
                self.advance(source, At::on_cursor_line(start + 2));
            }
            Act::Hard => {
                self.hard = true;
                self.advance(source, At::on_cursor_line(start + 1));
            }
            Act::Break => self.line_ending(model, source),
            Act::Reference { end, shown } => {
                if shown.chars().next_back().is_some_and(mailbox_character) {
                    self.joined = end;
                    self.joined_run = 0;
                }
                let mut replaced = record(RecordKind::Replaced, at(source, start), at(source, end));
                replaced.values[0] = model.intern(&shown);
                model.push(replaced);
                self.run = Run::new(end);
                self.delimiters.note(1);
                self.advance(source, At::on_cursor_line(end));
            }
            Act::Formula { opener, end } => {
                self.show_formula(model, source, opener, end);
                self.run = Run::new(end.offset);
                self.delimiters.note(2);
                self.advance(source, end);
            }
            Act::Code { length, end } => {
                if self.code_span(model, source, length, end) {
                    self.joined = end.offset;
                    self.joined_run = 0;
                }
                self.run = Run::new(end.offset);
                self.delimiters.note(2);
                self.advance(source, end);
            }
            Act::Tag { found, end } => {
                if found == TagKind::Html {
                    self.html(model, source, end);
                } else {
                    self.joined = end.offset;
                    self.joined_run = 0;
                    autolink(model, source, start..end.offset, found, self.pipes);
                }
                self.run = Run::new(end.offset);
                self.delimiters.note(2);
                self.advance(source, end);
            }
            Act::Run {
                byte,
                end,
                open,
                close,
            } => plain = self.delimiter_run(model, source, byte, end, open, close),
            Act::Bracket { image } => {
                let end = start + 1 + usize::from(image);
                self.show(model, source, end);
                self.advance(source, At::on_cursor_line(end));
                let bracket = self.delimiters.push_bracket(start, end, image);
                self.label.bracket = Some(bracket);
                self.label.text.clear();
                self.label.characters = 0;
            }
            Act::Close(Close::Link {
                destination,
                title,
                end,
            }) => self.link(model, source, &destination, &title, end),
            Act::Close(Close::Text) => self.close_text(model, source),
            Act::Bare { start, end, link } => self.bare_link(model, source, start, end, link),
        }
        if plain {
            self.plain = self.cursor;
        }
    }

    /// Shows a run of delimiters that ends at `end` and matches it when it can close, and returns
    /// whether the local part of an email address can no longer reach back past it.
    ///
    /// A run of `_` that can neither open nor close shows as text that a local part may hold, so
    /// it leaves the record of what shows before an address as it was. A second run of `_` that
    /// may still show, right after runs that carry a first one, leaves no single closer that
    /// hides both, so an address after it shows as text.
    fn delimiter_run(
        &mut self,
        model: &mut Model,
        source: &Source,
        byte: u8,
        end: usize,
        open: bool,
        close: bool,
    ) -> bool {
        let start = self.cursor;
        let bytes = source.text().as_bytes();
        let carried = start == self.run_end && self.joined == start;
        let connected = if start == self.run_end {
            carried && self.joined_run == 0
        } else {
            start > self.line_first()
                && (self.joined == start
                    || mailbox_byte(bytes[start - 1])
                    || character_before(bytes, start).is_some_and(joins))
        };
        let joined = self.run.segment.is_some();
        self.show(model, source, end);
        let run = self.delimiters.push_run(start, end, byte, open, close);
        self.advance(source, At::on_cursor_line(end));
        let mut found = false;
        if close {
            let mut matches = std::mem::take(&mut self.matches);
            self.delimiters
                .settle(nesting(self.outside(model)), &mut matches);
            found = !matches.is_empty();
            self.apply(model, source, &mut matches, None, start);
            self.matches = matches;
        }
        if open {
            self.open_early(model, source, byte, start, run, joined);
        }
        let interrupts = open || found;
        if !interrupts && byte == b'_' {
            return false;
        }
        self.run_end = end;
        if connected {
            self.joined = end;
            self.joined_run = 0;
        } else if carried {
            self.joined = end;
            if open && !found && byte == b'_' {
                self.joined_run = 0;
            }
        } else if open && !found && byte == b'_' {
            self.joined = end;
            self.joined_run = end - start;
        }
        interrupts
    }

    /// Shows a URL or an email address without angle brackets from `start` to `end` as a link to
    /// `destination`, after the model takes back the text of the local part that showed before the
    /// cursor. The character references in a URL show as the text they stand for.
    fn bare_link(
        &mut self,
        model: &mut Model,
        source: &Source,
        start: usize,
        end: usize,
        link: BareLink,
    ) {
        if start < self.cursor {
            model.cut(at(source, start));
        }
        let shown = &source.text()[start..end];
        let mut destination = std::mem::take(&mut self.destination);
        destination.clear();
        match link {
            BareLink::Url { www } => {
                if www {
                    destination.push_str("http://");
                }
                if self.pipes {
                    for (index, piece) in shown.split("\\|").enumerate() {
                        if index > 0 {
                            destination.push('|');
                        }
                        escape::decode_into(piece, &mut destination);
                    }
                } else {
                    escape::decode_into(shown, &mut destination);
                }
            }
            BareLink::Email { prefixed } => {
                if !prefixed {
                    destination.push_str("mailto:");
                }
                destination.push_str(shown);
            }
        }
        let mut link = record(RecordKind::Link, at(source, start), at(source, end));
        link.flags = 1;
        link.values[0] = model.intern(&destination);
        self.destination = destination;
        let depth = model.depth();
        model.open(link);
        let mut run = Run::new(start);
        show_decoded(model, source, &mut run, end, self.pipes);
        model.close(depth);
        self.run = Run::new(end);
        self.delimiters.note(2);
        self.advance(source, At::on_cursor_line(end));
    }

    /// Turns the innermost bracket and the `]` at the cursor into a link that ends at `end`, or
    /// shows the `]` as text when the link would nest too deep.
    fn link(
        &mut self,
        model: &mut Model,
        source: &Source,
        destination: &str,
        title: &str,
        end: At,
    ) {
        let bracket = self.delimiters.bracket();
        let mut matches = std::mem::take(&mut self.matches);
        if let Some(bracket) = bracket
            && let Some(height) = self
                .delimiters
                .link(nesting(self.outside(model)), &mut matches)
        {
            let mut wrap = self.link_wrap(source, &bracket, end.offset);
            wrap.record.values[0] = model.intern(destination);
            wrap.record.values[1] = model.intern(title);
            self.label.bracket = None;
            self.apply(
                model,
                source,
                &mut matches,
                Some((wrap, height)),
                usize::MAX,
            );
            self.run = Run::new(end.offset);
            self.advance(source, end);
            self.joined = end.offset;
            self.joined_run = 0;
        } else {
            self.close_text(model, source);
        }
        self.matches = matches;
    }

    /// Shows the `]` at the cursor as text, and drops the innermost bracket, which can no longer
    /// start a link.
    fn close_text(&mut self, model: &mut Model, source: &Source) {
        let start = self.cursor;
        self.show(model, source, start + 1);
        self.advance(source, At::on_cursor_line(start + 1));
        if let Some(bracket) = self.delimiters.bracket() {
            if self.label.bracket == Some(bracket.index) {
                self.label.bracket = None;
            }
            let mut matches = std::mem::take(&mut self.matches);
            self.delimiters
                .drop_bracket(nesting(self.outside(model)), &mut matches);
            self.apply(model, source, &mut matches, None, usize::MAX);
            self.matches = matches;
        }
    }

    /// Shows the line ending after the cursor's line as a soft or a hard break, and moves the
    /// cursor to the next line.
    fn line_ending(&mut self, model: &mut Model, source: &Source) {
        let bytes = source.text().as_bytes();
        let line = self.lines[0];
        let spaces = line.end >= line.content_end + 2 && bytes[line.end - 2..line.end] == *b"  ";
        if std::mem::take(&mut self.hard) || spaces {
            let mut replaced = record(
                RecordKind::Replaced,
                at(source, line.end),
                at(source, line.ending_end),
            );
            replaced.values[0] = model.intern("\n");
            model.push(replaced);
        } else {
            soft_break(model, source, &mut self.run, line);
        }
        self.delimiters.note(1);
        let next = self.lines.get(1).map_or(self.first, |line| line.first);
        self.advance(
            source,
            At {
                line: 1,
                offset: next,
            },
        );
        self.run = Run::new(next);
    }

    /// Puts the containers of new matches, and of a new link of the given height, around the
    /// records they hold. A match of the closing run that starts at `closer` may close a style
    /// that is open already instead.
    ///
    /// Empties `matches` and keeps its buffer for the next step.
    fn apply(
        &mut self,
        model: &mut Model,
        source: &Source,
        matches: &mut Vec<Match>,
        link: Option<(Wrap, u8)>,
        closer: usize,
    ) {
        let mut wraps = std::mem::take(&mut self.wraps);
        wraps.clear();
        let mut height = 0;
        for found in matches.drain(..) {
            height = found.height.max(height);
            if !self.close_early(model, source, &found, closer, &mut wraps) {
                wraps.push(found.wrap(source));
            }
        }
        if let Some((link, levels)) = link {
            height = levels.max(height);
            wraps.push(link);
        }
        self.take_back_settled(model, height);
        model.wrap(&mut wraps);
        self.run = Run {
            end: self.cursor,
            segment: model.last_segment(at(source, self.cursor)),
        };
        self.wraps = wraps;
    }

    /// Shows the text after the cursor as it is, while a construct holds the cursor.
    ///
    /// Delimiters at the end of a URL or an email address stay hidden, as [`bare::shown_end`] says.
    /// So does a short label after a `]` that arrives on the same line, because the text in its
    /// brackets would hide again if the label turned out to name no link.
    fn show_tail(&mut self, model: &mut Model, source: &Source) {
        let mut tail = if let Some(tail) = self.tail {
            tail
        } else {
            let mut run = self.run;
            for index in 0..self.lines.len() {
                let line = self.lines[index];
                model.show(source, &mut run, line.content_end);
                soft_break(model, source, &mut run, line);
                run = Run::new(
                    self.lines
                        .get(index + 1)
                        .map_or(self.first, |line| line.first),
                );
            }
            run
        };
        let end = match &self.pending {
            Pending::Url(_) | Pending::Email(_) => {
                self.cursor + bare::shown_end(&source.text().as_bytes()[self.cursor..self.read])
            }
            Pending::Tail {
                tail: Tail::Label(label),
                ..
            } if !self.closed() && label.characters <= TEXT_LIMIT => self.cursor + 1,
            _ => self.read,
        };
        model.show(source, &mut tail, end);
        self.tail = Some(tail);
    }

    /// Moves the cursor to `to`, which adds the bytes it passes to the text of the latest
    /// bracket.
    fn advance(&mut self, source: &Source, to: At) {
        if self.label.bracket.is_some() {
            let bytes = source.text().as_bytes();
            let mut at = At::on_cursor_line(self.cursor);
            let mut label = std::mem::take(&mut self.label);
            while at < to && label.characters <= LABEL_LIMIT {
                let Some(byte) = self.next_byte(bytes, &mut at) else {
                    break;
                };
                label.characters += usize::from(byte & 0xC0 != 0x80);
                label.text.push(byte);
            }
            if label.characters > LABEL_LIMIT {
                label.text.clear();
            }
            self.label = label;
        }
        for _ in 0..to.line {
            self.lines.pop_front();
        }
        self.cursor = to.offset;
    }

    fn show(&mut self, model: &mut Model, source: &Source, to: usize) {
        model.show(source, &mut self.run, to);
    }

    /// Returns the end of the content of the cursor's line that arrived.
    fn limit(&self) -> usize {
        self.lines
            .front()
            .map_or(self.read, |line| line.content_end)
    }

    fn line_first(&self) -> usize {
        self.lines.front().map_or(self.first, |line| line.first)
    }

    /// Returns whether no more content of the cursor's line arrives.
    fn closed(&self) -> bool {
        !self.lines.is_empty() || self.ended || self.terminators.is_some()
    }

    /// Returns whether the byte after the content of the cursor's line that arrived is known,
    /// because the line ended or a space or a tab follows the content.
    fn settled(&self) -> bool {
        self.closed() || self.received > self.read
    }

    /// Returns the byte of the content at `at` and moves `at` past it, or returns `None` at the
    /// end of the bytes received so far.
    fn next_byte(&self, bytes: &[u8], at: &mut At) -> Option<u8> {
        if let Some(line) = self.lines.get(at.line) {
            let byte = bytes[at.offset];
            at.offset += 1;
            if at.offset >= line.ending_end {
                at.line += 1;
                at.offset = self
                    .lines
                    .get(at.line)
                    .map_or(self.first, |line| line.first);
            }
            Some(byte)
        } else if at.offset < self.read {
            at.offset += 1;
            Some(bytes[at.offset - 1])
        } else {
            None
        }
    }

    /// Returns the byte at `at` and moves `at` past it as [`next_byte`](Self::next_byte) does, and
    /// also reads the spaces and tabs that end the current line so far. They are the next bytes
    /// whether more of the line arrives or it ends, so a construct that shows only once its end
    /// arrives reads them at once.
    fn next_received_byte(&self, bytes: &[u8], at: &mut At) -> Option<u8> {
        if let Some(byte) = self.next_byte(bytes, at) {
            return Some(byte);
        }
        (at.line == self.lines.len() && at.offset < self.received).then(|| {
            at.offset += 1;
            bytes[at.offset - 1]
        })
    }

    /// Finds where each kind of closing text last occurs from the cursor to the end.
    fn terminators(&self, source: &Source) -> Terminators {
        let bytes = source.text().as_bytes();
        let mut terminators = Terminators::default();
        let mut at = At::on_cursor_line(self.cursor);
        let mut ticks: Option<(usize, usize)> = None;
        let mut previous = [0; 2];
        let mut backslashes = 0;
        loop {
            let offset = at.offset;
            let Some(byte) = self.next_byte(bytes, &mut at) else {
                break;
            };
            if byte == b'`' {
                ticks = Some(ticks.map_or((offset, 1), |(start, count)| (start, count + 1)));
            } else if let Some((start, count)) = ticks.take() {
                terminators.ticks.insert(count, start);
            }
            match byte {
                b'"' => terminators.double = Some(offset),
                b'\'' => terminators.single = Some(offset),
                b')' => {
                    terminators.parenthesis = Some(offset);
                    if backslashes % 2 == 1 {
                        terminators.formula = Some(offset);
                    }
                }
                b'>' => {
                    terminators.angle = Some(offset);
                    if previous == *b"--" {
                        terminators.comment = Some(offset);
                    }
                    if previous == *b"]]" {
                        terminators.cdata = Some(offset);
                    }
                    if previous[1] == b'?' {
                        terminators.instruction = Some(offset);
                    }
                }
                _ => {}
            }
            previous = [previous[1], byte];
            backslashes = if byte == b'\\' { backslashes + 1 } else { 0 };
        }
        if let Some((start, count)) = ticks {
            terminators.ticks.insert(count, start);
        }
        terminators
    }

    /// Returns the parts of the lines from `start` in the cursor's line up to `end`.
    fn pieces(&self, start: usize, end: At) -> Vec<Piece> {
        let mut pieces = Vec::new();
        for (index, line) in self.lines.iter().take(end.line).enumerate() {
            pieces.push(Piece {
                start: if index == 0 { start } else { line.first },
                end: line.end,
                ending: Some((line.end, line.ending_end)),
            });
        }
        let first = if end.line == 0 {
            start
        } else {
            self.lines
                .get(end.line)
                .map_or(self.first, |line| line.first)
        };
        pieces.push(Piece {
            start: first,
            end: end.offset,
            ending: None,
        });
        pieces
    }

    /// Shows a code span from the cursor to `end`, whose backtick runs are `length` long.
    ///
    /// Each line ending inside the span shows as a space. When the content both starts and ends
    /// with a space and holds more than spaces, the first and the last space stay uncovered.
    /// Returns whether the last character that the span shows may be part of a mailbox name or
    /// [`joins`] the letters next to it.
    fn code_span(&self, model: &mut Model, source: &Source, length: usize, end: At) -> bool {
        let bytes = source.text().as_bytes();
        let start = self.cursor;
        let mut pieces = self.pieces(
            start + length,
            At {
                line: end.line,
                offset: end.offset - length,
            },
        );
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
        let mailbox = pieces
            .iter()
            .rfind(|piece| piece.start < piece.end || piece.ending.is_some())
            .is_some_and(|piece| {
                piece.ending.is_none()
                    && character_before(&bytes[..piece.end], piece.end)
                        .is_some_and(mailbox_character)
            });
        let depth = model.depth();
        model.open(record(
            RecordKind::CodeSpan,
            at(source, start),
            at(source, end.offset),
        ));
        for piece in pieces {
            let mut run = Run::new(piece.start);
            show_text(model, source, &mut run, piece.end, self.pipes);
            if let Some((end, ending_end)) = piece.ending {
                show_code_break(model, source, end, ending_end);
            }
        }
        model.close(depth);
        mailbox
    }

    /// Shows a piece of raw HTML from the cursor to `end`.
    fn html(&self, model: &mut Model, source: &Source, end: At) {
        let depth = model.depth();
        model.open(record(
            RecordKind::InlineHtml,
            at(source, self.cursor),
            at(source, end.offset),
        ));
        for piece in self.pieces(self.cursor, end) {
            let mut run = Run::new(piece.start);
            let end = piece.ending.map_or(piece.end, |(_, ending_end)| ending_end);
            show_text(model, source, &mut run, end, self.pipes);
        }
        model.close(depth);
    }
}

/// The part of one line that a code span or an HTML tag covers.
#[derive(Clone, Copy, Debug)]
struct Piece {
    start: usize,
    end: usize,
    /// The line ending after the piece, when the construct goes on past it.
    ending: Option<(usize, usize)>,
}

impl Terminators {
    /// Returns whether what a tag waits for occurs at or after `offset`.
    fn allows_tag(&self, wait: tag::MissingDelimiter, offset: usize) -> bool {
        let last = match wait {
            tag::MissingDelimiter::Bracket => self.angle,
            tag::MissingDelimiter::Quote(b'"') => self.double,
            tag::MissingDelimiter::Quote(_) => self.single,
            tag::MissingDelimiter::Comment => self.comment,
            tag::MissingDelimiter::Cdata => self.cdata,
            tag::MissingDelimiter::Instruction => self.instruction,
        };
        last.is_some_and(|last| last >= offset)
    }

    /// Returns whether what the text after a `]` waits for occurs at or after `offset`.
    fn allows_tail(&self, wait: tail::MissingDelimiter, offset: usize) -> bool {
        let last = match wait {
            tail::MissingDelimiter::Parenthesis | tail::MissingDelimiter::Title(b')') => {
                self.parenthesis
            }
            tail::MissingDelimiter::Title(b'"') => self.double,
            tail::MissingDelimiter::Title(_) => self.single,
            tail::MissingDelimiter::Bracket => return true,
        };
        last.is_some_and(|last| last >= offset)
    }
}

/// Shows the line ending of `line` as a soft break, which continues the text before it unless
/// spaces come between them.
fn soft_break(model: &mut Model, source: &Source, run: &mut Run, line: Span) {
    if line.content_end == line.end {
        model.show(source, run, line.ending_end);
    } else {
        model.push(text(source, line.end, line.ending_end));
    }
}

/// Shows text from the end of `run` up to `to`, which leaves out the backslash of each `\|` when
/// `pipes` says that a table reads the text.
fn show_text(model: &mut Model, source: &Source, run: &mut Run, to: usize, pipes: bool) {
    if pipes {
        let bytes = source.text().as_bytes();
        let mut at = run.end;
        while let Some(offset) = bytes[at..to].windows(2).position(|pair| pair == b"\\|") {
            let backslash = at + offset;
            model.show(source, run, backslash);
            *run = Run::new(backslash + 1);
            at = backslash + 2;
        }
    }
    model.show(source, run, to);
}

/// Shows an autolink that covers `range`, in content that a table reads when `pipes` says so.
///
/// The character references in a URI autolink show as the text they stand for, both in its
/// destination and in its text.
fn autolink(
    model: &mut Model,
    source: &Source,
    range: std::ops::Range<usize>,
    found: TagKind,
    pipes: bool,
) {
    let text = source.text();
    let content = range.start + 1..range.end - 1;
    let unescaped;
    let address = if pipes {
        unescaped = text[content.clone()].replace("\\|", "|");
        unescaped.as_str()
    } else {
        &text[content.clone()]
    };
    let mut link = record(
        RecordKind::Link,
        at(source, range.start),
        at(source, range.end),
    );
    link.flags = 1;
    link.values[0] = if found == TagKind::Email {
        model.intern(&format!("mailto:{address}"))
    } else {
        model.intern(&escape::decode(address))
    };
    let depth = model.depth();
    model.open(link);
    let mut run = Run::new(content.start);
    if found == TagKind::Uri {
        show_decoded(model, source, &mut run, content.end, pipes);
    } else {
        show_text(model, source, &mut run, content.end, pipes);
    }
    model.close(depth);
}

/// Shows the text from the end of `run` up to `to` the way `show_text` does, with each character
/// reference that ends by `to` shown as the text it stands for.
fn show_decoded(model: &mut Model, source: &Source, run: &mut Run, to: usize, pipes: bool) {
    let text = source.text();
    let mut index = run.end;
    while let Some(ampersand) = text[index..to].find('&').map(|offset| index + offset) {
        let mut shown = String::new();
        match escape::reference(text, ampersand, &mut shown) {
            Some(end) if end <= to => {
                show_text(model, source, run, ampersand, pipes);
                let mut replaced =
                    record(RecordKind::Replaced, at(source, ampersand), at(source, end));
                replaced.values[0] = model.intern(&shown);
                model.push(replaced);
                *run = Run::new(end);
                index = end;
            }
            _ => index = ampersand + 1,
        }
    }
    show_text(model, source, run, to, pipes);
}

/// Returns whether a run of `byte` can open and whether it can close, given the characters
/// around it, where `None` stands for the start or the end of the line.
fn flanking(byte: u8, before: Option<char>, after: Option<char>) -> (bool, bool) {
    let space = |character: Option<char>| character.is_none_or(characters::is_whitespace);
    let punctuation = |character: Option<char>| character.is_some_and(characters::is_punctuation);
    let left = !space(after) && (!punctuation(after) || space(before) || punctuation(before));
    let right = !space(before) && (!punctuation(before) || space(after) || punctuation(after));
    if byte == b'_' {
        (
            left && (!right || punctuation(before)),
            right && (!left || punctuation(after)),
        )
    } else {
        (left, right)
    }
}

/// Shows the line ending from `start` to `end` inside a code span, which reads as a space.
fn show_code_break(model: &mut Model, source: &Source, start: usize, end: usize) {
    let mut space = record(RecordKind::Replaced, at(source, start), at(source, end));
    space.values[0] = model.intern(" ");
    model.push(space);
}

/// Returns how many levels deep the records from `depth` on may nest.
fn nesting(depth: usize) -> u8 {
    u8::try_from((DEPTH_LIMIT + 1).saturating_sub(depth)).unwrap_or(u8::MAX)
}
