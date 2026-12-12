//! Splits a reply into leaf blocks one line at a time while the reply streams in.
//!
//! A small classifier reads each line's bytes as they arrive. While the bytes so far could still
//! start more than one kind of block, the line is pending and the model leaves it out. Once the
//! rest of the line can no longer change its kind, the line is settled and the model shows it,
//! and later bytes only extend it. A line that only its end can settle, such as a thematic break,
//! a setext underline or a code fence, stays out of the model until its line ending arrives.
//!
//! The model never takes back what it shows, so every change lands at the end of the document.
//! Three parts of a block wait until later text tells whether they belong to it. These are the
//! line ending after a paragraph's last line, blank lines after indented code, and a paragraph's
//! opening lines while they could still be link reference definitions.

use std::ops::Range;

use crate::definition::Definitions;
use crate::document::{Block, Document, Kind, Record};
use crate::html::{self, Start, Tag};
use crate::source::Source;
use crate::writer::Position;

/// The columns of indentation that start indented code, and that a line of it loses.
const CODE_INDENT: usize = 4;

/// The leaf blocks of a reply, with the model that shows them.
#[derive(Clone, Debug)]
pub struct Blocks {
    model: Model,
    line: Line,
    open: Open,
}

/// The document that the parser shows, with what changed in it since the last write.
#[derive(Clone, Debug)]
struct Model {
    document: Document,
    next_id: u64,
    changed: Option<Position>,
}

/// The line that the parser reads, from its start up to the bytes that have arrived.
#[derive(Clone, Debug)]
struct Line {
    start: usize,
    /// The bytes before this offset went through the classifier, or into the line's block once it
    /// settled.
    read: usize,
    /// The column that the line's leading spaces and tabs reach so far.
    column: usize,
    /// The offset and column of the first byte that is not a space or a tab.
    first: usize,
    first_column: usize,
    status: Status,
}

#[derive(Clone, Debug)]
enum Status {
    /// Only spaces and tabs so far.
    Blank,
    /// More of the line decides what it is.
    Pending(Pending),
    /// The line's kind is known, and the model shows it.
    Settled(Role),
}

/// A construct that the bytes of a line so far could still become.
#[derive(Clone, Copy, Debug)]
enum Pending {
    /// A run of `#` that could open an ATX heading.
    Heading(usize),
    /// A run of backticks or tildes that could open a code fence, and whether its info string
    /// started.
    Fence {
        marker: u8,
        count: usize,
        info: bool,
    },
    /// A run that could close the open code fence, and whether spaces or tabs follow it.
    Close { count: usize, tail: bool },
    /// Marks that could form a setext underline or a thematic break.
    Marks {
        marker: u8,
        count: usize,
        setext: bool,
        rule: bool,
        spaced: bool,
    },
    /// A `<` that could start an HTML block. `ruled_out` says that kinds 1 to 6 no longer can,
    /// and `tag` reads the line for kind 7.
    Html { ruled_out: bool, tag: Option<Tag> },
}

/// What a settled line is, with the state that its later bytes need.
#[derive(Clone, Debug)]
enum Role {
    /// A line of the open paragraph, which tracks the line itself.
    Text,
    /// The line of an ATX heading, whose content shows through `run` once it starts.
    Heading {
        closing: Closing,
        read: usize,
        run: Option<Run>,
    },
    /// A line of a code or HTML block.
    Lines(Run),
}

/// The kind that a line settles as before its end.
#[derive(Clone, Copy, Debug)]
enum Verdict {
    Text,
    Heading(usize),
    Code,
    HtmlStart(u8),
    Html,
}

/// The kind that a line settles as at its end.
#[derive(Clone, Copy, Debug)]
enum Ending {
    Settle(Verdict),
    Blank,
    Rule,
    Fence { marker: u8, length: usize },
    Close,
    Setext(u32),
}

/// The block that the next line may continue.
#[derive(Clone, Debug)]
enum Open {
    None,
    Paragraph(Paragraph),
    Heading,
    Indented {
        /// The blank lines after the last code line, each with its line ending.
        blanks: Vec<Range<usize>>,
    },
    Fenced {
        marker: u8,
        length: usize,
        indent: usize,
    },
    Html(u8),
}

/// What the classifier needs to know about the open block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Context {
    None,
    Paragraph,
    Indented,
    Fenced { marker: u8, length: usize },
    Html(u8),
}

#[derive(Clone, Debug)]
struct Paragraph {
    definitions: Definitions,
    /// The lines before `last` that the model does not show yet, because they could still be
    /// definitions.
    hidden: Vec<Span>,
    /// The number of the paragraph's lines that came before `hidden`.
    dropped: usize,
    /// The paragraph's latest line.
    last: Span,
    /// The bytes of `last` before this offset went to `definitions` and into `last`.
    read: usize,
    /// What the model shows of `last`, once it shows the paragraph.
    run: Run,
    shown: bool,
}

/// One line of a paragraph.
#[derive(Clone, Copy, Debug)]
struct Span {
    /// The first byte that is not a space or a tab.
    first: usize,
    /// The end of the line's last byte that is not a space or a tab.
    content_end: usize,
    /// The end of the line before its line ending.
    end: usize,
    /// The end of the line's line ending, which equals `end` while it has none.
    ending_end: usize,
}

/// The part of a line that the model shows so far, in segments that follow one another.
#[derive(Clone, Copy, Debug)]
struct Run {
    /// The end of the bytes that the segments show.
    end: usize,
    /// The index of the last segment while it is a text segment that more bytes can extend.
    segment: Option<usize>,
}

/// Tracks the content of an ATX heading, which leaves out a closing run of `#`.
#[derive(Clone, Copy, Debug, Default)]
struct Closing {
    first: Option<usize>,
    end: usize,
    /// Whether spaces or tabs came after the last other byte.
    gap: bool,
    /// The run of `#` that ends the content so far, if any. It holds whether spaces or tabs come
    /// before the run and where the content before it ends.
    run: Option<(bool, Option<usize>)>,
}

impl Blocks {
    /// Starts with an empty reply.
    pub fn new() -> Self {
        Self {
            model: Model {
                document: Document::default(),
                next_id: 1,
                changed: None,
            },
            line: Line::new(0),
            open: Open::None,
        }
    }

    /// Returns the document that shows the reply so far.
    pub fn document(&self) -> &Document {
        &self.model.document
    }

    /// Returns the first record that changed since the last call, if any changed.
    pub fn take_changed(&mut self) -> Option<Position> {
        self.model.changed.take()
    }

    /// Reads the text that the source gained since the last call.
    pub fn advance(&mut self, source: &Source) {
        let bytes = source.text().as_bytes();
        loop {
            let from = self.line.read;
            let Some(offset) = bytes[from..]
                .iter()
                .position(|&byte| byte == b'\n' || byte == b'\r')
            else {
                self.read(source, bytes.len());
                return;
            };
            let start = from + offset;
            let length = if bytes[start..].starts_with(b"\r\n") {
                2
            } else {
                1
            };
            self.read(source, start);
            self.end_line(source, start..start + length);
            self.line = Line::new(start + length);
        }
    }

    /// Ends the reply, so that its last line ends and every open block closes.
    pub fn finish(&mut self, source: &Source) {
        self.advance(source);
        let end = source.text().len();
        if self.line.start < end {
            self.end_line(source, end..end);
            self.line = Line::new(end);
        }
        self.close(source);
    }

    /// Reads the current line up to `to`, which lies before its line ending.
    fn read(&mut self, source: &Source, to: usize) {
        let bytes = source.text().as_bytes();
        while self.line.read < to && !matches!(self.line.status, Status::Settled(_)) {
            let at = self.line.read;
            self.line.read += 1;
            if let Some(verdict) = self.classify(bytes, at) {
                self.settle(source, verdict);
            }
        }
        self.line.read = self.line.read.max(to);
        self.extend(source, to);
    }

    /// Feeds one byte to the classifier and returns the line's kind once the byte settles it.
    fn classify(&mut self, bytes: &[u8], at: usize) -> Option<Verdict> {
        let context = self.open.context();
        let line = &mut self.line;
        let byte = bytes[at];
        let space = byte == b' ' || byte == b'\t';
        match &mut line.status {
            Status::Blank => {
                if matches!(context, Context::Html(kind) if kind <= 5) {
                    return Some(Verdict::Html);
                }
                if space {
                    line.column = if byte == b'\t' {
                        next_stop(line.column)
                    } else {
                        line.column + 1
                    };
                    let indented = line.column >= CODE_INDENT;
                    return (indented && matches!(context, Context::Fenced { .. }))
                        .then_some(Verdict::Code);
                }
                line.first = at;
                line.first_column = line.column;
                begin(line, context, byte)
            }
            Status::Pending(pending) => step(pending, context, bytes, line.first, at),
            Status::Settled(_) => None,
        }
    }

    /// Decides what a line is when its line ending arrives before its kind settled.
    fn resolve(&self, bytes: &[u8], end: usize) -> Ending {
        let context = self.open.context();
        match &self.line.status {
            Status::Blank => match context {
                Context::Fenced { .. } => Ending::Settle(Verdict::Code),
                Context::Html(kind) if kind <= 5 => Ending::Settle(Verdict::Html),
                _ => Ending::Blank,
            },
            Status::Pending(pending) => match *pending {
                Pending::Heading(count) => Ending::Settle(Verdict::Heading(count)),
                Pending::Fence { marker, count, .. } if count >= 3 => Ending::Fence {
                    marker,
                    length: count,
                },
                Pending::Close { count, .. } => match context {
                    Context::Fenced { length, .. } if count >= length => Ending::Close,
                    _ => Ending::Settle(Verdict::Code),
                },
                Pending::Marks {
                    marker,
                    setext: true,
                    ..
                } => Ending::Setext(if marker == b'=' { 1 } else { 2 }),
                Pending::Marks {
                    count, rule: true, ..
                } if count >= 3 => Ending::Rule,
                Pending::Html { ruled_out, tag } => {
                    let start =
                        (!ruled_out).then(|| html::start(&bytes[self.line.first..end], true));
                    match start {
                        Some(Start::Kind(kind)) => Ending::Settle(Verdict::HtmlStart(kind)),
                        _ if tag.is_some_and(|tag| tag.starts_block()) => {
                            Ending::Settle(Verdict::HtmlStart(7))
                        }
                        _ => Ending::Settle(Verdict::Text),
                    }
                }
                Pending::Fence { .. } | Pending::Marks { .. } => Ending::Settle(Verdict::Text),
            },
            Status::Settled(_) => Ending::Settle(Verdict::Text),
        }
    }

    /// Applies what a line settles as before its end, and lets the model show it.
    fn settle(&mut self, source: &Source, verdict: Verdict) {
        let line_start = self.line.start;
        let first = self.line.first;
        let role = match verdict {
            Verdict::Text => {
                if let Open::Paragraph(paragraph) = &mut self.open {
                    paragraph.continue_with(&mut self.model, source, first);
                } else {
                    self.close(source);
                    self.open = Open::Paragraph(Paragraph::new(first));
                }
                Role::Text
            }
            Verdict::Heading(level) => {
                self.close(source);
                let mut root = record(Kind::Heading, 0, at(source, first), at(source, first));
                root.values[0] = count(level);
                self.model.open_block(root);
                self.open = Open::Heading;
                Role::Heading {
                    closing: Closing::default(),
                    read: first + level,
                    run: None,
                }
            }
            Verdict::Code => Role::Lines(Run::new(self.code_line(source))),
            Verdict::HtmlStart(kind) => {
                self.close(source);
                let start = at(source, line_start);
                self.model.open_block(record(Kind::Html, 0, start, start));
                self.open = Open::Html(kind);
                Role::Lines(Run::new(line_start))
            }
            Verdict::Html => Role::Lines(Run::new(line_start)),
        };
        self.line.status = Status::Settled(role);
    }

    /// Starts or continues a code block with the current line and returns where its content
    /// starts.
    fn code_line(&mut self, source: &Source) -> usize {
        let indent = match &mut self.open {
            Open::Fenced { indent, .. } => *indent,
            Open::Indented { blanks } => {
                for blank in std::mem::take(blanks) {
                    let content = self.model.strip(source, blank.start, CODE_INDENT);
                    if content < blank.end {
                        self.model.push(text(source, content, blank.end));
                    }
                }
                CODE_INDENT
            }
            _ => {
                self.close(source);
                let start = at(source, self.line.start);
                self.model.open_block(record(Kind::Code, 0, start, start));
                self.open = Open::Indented { blanks: Vec::new() };
                CODE_INDENT
            }
        };
        self.model.strip(source, self.line.start, indent)
    }

    /// Lets the model show the bytes of a settled line up to `to`.
    fn extend(&mut self, source: &Source, to: usize) {
        let Self { model, line, open } = self;
        let Status::Settled(role) = &mut line.status else {
            return;
        };
        let bytes = source.text().as_bytes();
        match role {
            Role::Text => {
                if let Open::Paragraph(paragraph) = open {
                    paragraph.extend(model, source, to);
                }
            }
            Role::Heading { closing, read, run } => {
                if *read < to {
                    closing.feed(&bytes[*read..to], *read);
                    *read = to;
                }
                if let Some(content) = closing.content() {
                    let run = run.get_or_insert(Run::new(content.start));
                    model.show(source, run, content.end);
                }
                model.set_end(0, at(source, to));
            }
            Role::Lines(run) => show_line(model, source, run, to),
        }
    }

    /// Ends the current line at its line ending, which is empty at the end of the reply.
    fn end_line(&mut self, source: &Source, ending: Range<usize>) {
        if !matches!(self.line.status, Status::Settled(_)) {
            match self.resolve(source.text().as_bytes(), ending.start) {
                Ending::Settle(verdict) => self.settle(source, verdict),
                Ending::Blank => return self.blank(source, ending),
                Ending::Rule => {
                    self.close(source);
                    let first = at(source, self.line.first);
                    let end = at(source, ending.start);
                    self.model
                        .open_block(record(Kind::ThematicBreak, 0, first, end));
                    return;
                }
                Ending::Fence { marker, length } => {
                    return self.open_fence(source, marker, length, ending.start);
                }
                Ending::Close => {
                    self.model.set_end(0, at(source, ending.start));
                    self.open = Open::None;
                    return;
                }
                Ending::Setext(level) => {
                    if !self.setext(source, level, ending.start) {
                        self.settle(source, Verdict::Text);
                    }
                }
            }
            if matches!(self.line.status, Status::Blank | Status::Pending(_)) {
                return;
            }
            self.extend(source, ending.start);
        }
        let Self { model, line, open } = self;
        match &mut line.status {
            Status::Settled(Role::Text) => {
                if let Open::Paragraph(paragraph) = open {
                    paragraph.last.ending_end = ending.end;
                }
            }
            Status::Settled(Role::Lines(run)) => {
                show_line(model, source, run, ending.end);
                let bytes = source.text().as_bytes();
                if let Open::Html(kind) = *open
                    && html::ends(kind, &bytes[line.start..ending.start])
                {
                    *open = Open::None;
                }
            }
            _ => {
                if matches!(open, Open::Heading) {
                    *open = Open::None;
                }
            }
        }
    }

    /// Ends a line that holds only spaces and tabs.
    fn blank(&mut self, source: &Source, ending: Range<usize>) {
        match &mut self.open {
            Open::Paragraph(_) | Open::Html(_) => self.close(source),
            Open::Indented { blanks } => blanks.push(self.line.start..ending.end),
            _ => {}
        }
    }

    /// Opens a fenced code block whose opening fence ends at `end`.
    fn open_fence(&mut self, source: &Source, marker: u8, length: usize, end: usize) {
        self.close(source);
        let info = source.text()[self.line.first + length..end].trim_matches([' ', '\t']);
        let mut root = record(Kind::Code, 0, at(source, self.line.first), at(source, end));
        root.flags = 1;
        root.values[0] = self.model.document.strings.intern(&unescape(info));
        self.model.open_block(root);
        self.open = Open::Fenced {
            marker,
            length,
            indent: self.line.first_column,
        };
    }

    /// Turns the open paragraph into a setext heading whose underline ends at `end`.
    ///
    /// Returns false when the paragraph holds only definitions, so that the underline is text.
    fn setext(&mut self, source: &Source, level: u32, end: usize) -> bool {
        let Open::Paragraph(paragraph) = &mut self.open else {
            return false;
        };
        if !paragraph.shown {
            paragraph.definitions.finish();
            paragraph.reveal(&mut self.model, source);
        }
        let shown = paragraph.shown;
        self.open = Open::None;
        if shown {
            self.model.change_root(|root| {
                root.kind = Kind::Heading;
                root.flags = 1;
                root.values[0] = level;
            });
            self.model.set_end(0, at(source, end));
        }
        shown
    }

    /// Closes the open block, which settles the definitions of a paragraph.
    fn close(&mut self, source: &Source) {
        if let Open::Paragraph(mut paragraph) = std::mem::replace(&mut self.open, Open::None)
            && !paragraph.shown
        {
            paragraph.definitions.finish();
            paragraph.reveal(&mut self.model, source);
        }
    }
}

impl Default for Blocks {
    fn default() -> Self {
        Self::new()
    }
}

impl Line {
    fn new(start: usize) -> Self {
        Self {
            start,
            read: start,
            column: 0,
            first: start,
            first_column: 0,
            status: Status::Blank,
        }
    }
}

impl Open {
    fn context(&self) -> Context {
        match self {
            Self::None | Self::Heading => Context::None,
            Self::Paragraph(_) => Context::Paragraph,
            Self::Indented { .. } => Context::Indented,
            Self::Fenced { marker, length, .. } => Context::Fenced {
                marker: *marker,
                length: *length,
            },
            Self::Html(kind) => Context::Html(*kind),
        }
    }
}

/// Classifies the first byte of a line that is not a space or a tab.
fn begin(line: &mut Line, context: Context, byte: u8) -> Option<Verdict> {
    let paragraph = context == Context::Paragraph;
    match context {
        Context::Fenced { marker, .. } if line.column < CODE_INDENT && byte == marker => {
            line.status = Status::Pending(Pending::Close {
                count: 1,
                tail: false,
            });
            None
        }
        Context::Fenced { .. } => Some(Verdict::Code),
        Context::Html(_) => Some(Verdict::Html),
        _ if line.column >= CODE_INDENT => Some(if paragraph {
            Verdict::Text
        } else {
            Verdict::Code
        }),
        _ => {
            let marks = |setext, rule| Pending::Marks {
                marker: byte,
                count: 1,
                setext,
                rule,
                spaced: false,
            };
            line.status = Status::Pending(match byte {
                b'#' => Pending::Heading(1),
                b'`' | b'~' => Pending::Fence {
                    marker: byte,
                    count: 1,
                    info: false,
                },
                b'<' => Pending::Html {
                    ruled_out: false,
                    tag: (!paragraph).then(Tag::new),
                },
                b'=' if paragraph => marks(true, false),
                b'-' => marks(paragraph, true),
                b'*' | b'_' => marks(false, true),
                _ => return Some(Verdict::Text),
            });
            None
        }
    }
}

/// Feeds one more byte to a pending construct and returns the line's kind once it settles.
fn step(
    pending: &mut Pending,
    context: Context,
    bytes: &[u8],
    first: usize,
    at: usize,
) -> Option<Verdict> {
    let byte = bytes[at];
    let space = byte == b' ' || byte == b'\t';
    match pending {
        Pending::Heading(count) if byte == b'#' => {
            *count += 1;
            (*count > 6).then_some(Verdict::Text)
        }
        Pending::Heading(count) => Some(if space {
            Verdict::Heading(*count)
        } else {
            Verdict::Text
        }),
        Pending::Fence {
            marker,
            count,
            info,
        } => {
            if !*info && byte == *marker {
                *count += 1;
                None
            } else if *count < 3 {
                Some(Verdict::Text)
            } else {
                *info = true;
                (*marker == b'`' && byte == b'`').then_some(Verdict::Text)
            }
        }
        Pending::Close { count, tail } => {
            let Context::Fenced { marker, length } = context else {
                return Some(Verdict::Code);
            };
            if byte == marker && !*tail {
                *count += 1;
                None
            } else if space && *count >= length {
                *tail = true;
                None
            } else {
                Some(Verdict::Code)
            }
        }
        Pending::Marks {
            marker,
            count,
            setext,
            rule,
            spaced,
        } => {
            if byte == *marker {
                *count += 1;
                *setext &= !*spaced;
            } else if space {
                *spaced = true;
            } else {
                *setext = false;
                *rule = false;
            }
            (!*setext && !*rule).then_some(Verdict::Text)
        }
        Pending::Html { ruled_out, tag } => {
            if let Some(reader) = tag
                && !reader.step(byte)
            {
                *tag = None;
            }
            if !*ruled_out {
                match html::start(&bytes[first..=at], false) {
                    Start::Kind(kind) => return Some(Verdict::HtmlStart(kind)),
                    Start::No => *ruled_out = true,
                    Start::More => {}
                }
            }
            (*ruled_out && tag.is_none()).then_some(Verdict::Text)
        }
    }
}

/// Shows a code or HTML line up to `to`.
fn show_line(model: &mut Model, source: &Source, run: &mut Run, to: usize) {
    if run.end < to {
        model.show(source, run, to);
        model.set_end(0, at(source, to));
    }
}

impl Paragraph {
    fn new(first: usize) -> Self {
        Self {
            definitions: Definitions::new(),
            hidden: Vec::new(),
            dropped: 0,
            last: Span::new(first),
            read: first,
            run: Run::new(first),
            shown: false,
        }
    }

    /// Starts the paragraph's next line at `first`.
    fn continue_with(&mut self, model: &mut Model, source: &Source, first: usize) {
        let previous = self.last;
        if self.shown {
            show_ending(model, source, &mut self.run, previous);
        } else {
            self.definitions.line_break();
            self.hidden.push(previous);
            let defined = self.definitions.defined().saturating_sub(self.dropped);
            let defined = defined.min(self.hidden.len());
            self.hidden.drain(..defined);
            self.dropped += defined;
        }
        self.last = Span::new(first);
        self.read = first;
        self.run = Run::new(first);
    }

    /// Reads the latest line up to `to` and lets the model show it.
    fn extend(&mut self, model: &mut Model, source: &Source, to: usize) {
        let bytes = source.text().as_bytes();
        let new = &bytes[self.read..to];
        if let Some(last) = new.iter().rposition(|&byte| byte != b' ' && byte != b'\t') {
            self.last.content_end = self.read + last + 1;
        }
        self.last.end = to;
        self.last.ending_end = to;
        if !self.shown {
            self.definitions.feed(new);
            self.read = to;
            if !self.definitions.is_done() {
                return;
            }
            self.reveal(model, source);
        }
        self.read = to;
        if !self.shown {
            return;
        }
        model.show(source, &mut self.run, self.last.content_end);
        model.set_end(0, at(source, to));
    }

    /// Shows the lines after the definitions, once the definitions are known.
    fn reveal(&mut self, model: &mut Model, source: &Source) {
        let skip = self.definitions.defined().saturating_sub(self.dropped);
        if skip > self.hidden.len() {
            return;
        }
        let lines = &self.hidden[skip..];
        let first = lines.first().map_or(self.last.first, |line| line.first);
        model.open_block(record(
            Kind::Paragraph,
            0,
            at(source, first),
            at(source, self.last.end),
        ));
        for &line in lines {
            let mut run = Run::new(line.first);
            model.show(source, &mut run, line.content_end);
            show_ending(model, source, &mut run, line);
        }
        model.show(source, &mut self.run, self.last.content_end);
        self.hidden = Vec::new();
        self.shown = true;
    }
}

/// Shows the line ending of a paragraph line whose content `run` shows.
///
/// The ending joins the line's last text segment, unless spaces or tabs that no segment covers
/// come between them.
fn show_ending(model: &mut Model, source: &Source, run: &mut Run, line: Span) {
    if line.content_end == line.end {
        model.show(source, run, line.ending_end);
    } else {
        model.push(text(source, line.end, line.ending_end));
    }
}

impl Run {
    fn new(start: usize) -> Self {
        Self {
            end: start,
            segment: None,
        }
    }
}

impl Span {
    fn new(first: usize) -> Self {
        Self {
            first,
            content_end: first,
            end: first,
            ending_end: first,
        }
    }
}

impl Closing {
    /// Reads more of the heading's line, which starts at `offset`.
    fn feed(&mut self, bytes: &[u8], offset: usize) {
        for (index, &byte) in bytes.iter().enumerate() {
            let at = offset + index;
            if byte == b' ' || byte == b'\t' {
                self.gap = true;
                continue;
            }
            if byte == b'#' {
                if self.run.is_none() || self.gap {
                    let spaced = self.gap || self.first.is_none();
                    self.run = Some((spaced, self.first.map(|_| self.end)));
                }
            } else {
                self.run = None;
            }
            self.first.get_or_insert(at);
            self.end = at + 1;
            self.gap = false;
        }
    }

    /// Returns the heading's content so far, or `None` while it is empty.
    fn content(&self) -> Option<Range<usize>> {
        let first = self.first?;
        let end = match self.run {
            Some((true, before)) => before?,
            _ => self.end,
        };
        Some(first..end)
    }
}

impl Model {
    /// Notes that a record of the last block changed, so that the next write starts there.
    fn touch(&mut self, record: usize) {
        let block = self.document.blocks.len().saturating_sub(1);
        let position = Position { block, record };
        self.changed = Some(match self.changed {
            Some(changed) if (changed.block, changed.record) <= (block, record) => changed,
            _ => position,
        });
    }

    /// Appends a block with only its root.
    fn open_block(&mut self, root: Record) {
        self.document.blocks.push(Block {
            id: self.next_id,
            records: vec![root],
        });
        self.next_id += 1;
        self.touch(0);
    }

    /// Appends a child of the last block's root and returns its index.
    fn push(&mut self, record: Record) -> usize {
        let Some(block) = self.document.blocks.last_mut() else {
            return 0;
        };
        block.records.push(record);
        let index = block.records.len() - 1;
        block.records[0].size = count(block.records.len());
        block.records[0].end = block.records[0].end.max(record.end);
        self.touch(index);
        index
    }

    /// Moves the end of a record in the last block.
    fn set_end(&mut self, index: usize, end: u32) {
        let Some(block) = self.document.blocks.last_mut() else {
            return;
        };
        let length = block.records.len();
        let Some(record) = block.records.get_mut(index) else {
            return;
        };
        if record.end != end {
            record.end = end;
            self.touch(if index == 0 { length } else { index });
        }
    }

    /// Changes the root of the last block in a way that keeps its start.
    fn change_root(&mut self, change: impl FnOnce(&mut Record)) {
        let Some(block) = self.document.blocks.last_mut() else {
            return;
        };
        let length = block.records.len();
        change(&mut block.records[0]);
        self.touch(length);
    }

    /// Shows the bytes from the end of `run` up to `to` in segments that continue it.
    ///
    /// A NUL reads as U+FFFD, as the Markdown spec asks, so each NUL shows as a replaced segment
    /// with U+FFFD, and the bytes around it show in text segments.
    fn show(&mut self, source: &Source, run: &mut Run, to: usize) {
        let bytes = source.text().as_bytes();
        while run.end < to {
            let nul = bytes[run.end..to]
                .iter()
                .position(|&byte| byte == 0)
                .map_or(to, |index| run.end + index);
            if run.end < nul {
                match run.segment {
                    Some(index) => self.set_end(index, at(source, nul)),
                    None => run.segment = Some(self.push(text(source, run.end, nul))),
                }
                run.end = nul;
            }
            if nul < to {
                let mut replaced = record(Kind::Replaced, 1, at(source, nul), at(source, nul + 1));
                replaced.values[0] = self.document.strings.intern("\u{FFFD}");
                self.push(replaced);
                run.end = nul + 1;
                run.segment = None;
            }
        }
    }

    /// Strips `columns` columns of indentation from the line at `start` and returns where its
    /// content starts.
    ///
    /// A tab that the stripping takes only in part becomes a replaced segment that shows the
    /// columns it keeps as spaces.
    fn strip(&mut self, source: &Source, start: usize, columns: usize) -> usize {
        let bytes = source.text().as_bytes();
        let mut column = 0;
        let mut offset = start;
        while column < columns {
            match bytes.get(offset) {
                Some(b' ') => column += 1,
                Some(b'\t') => {
                    let next = next_stop(column);
                    if next > columns {
                        let spaces = self.document.strings.intern(&" ".repeat(next - columns));
                        let mut replaced = record(
                            Kind::Replaced,
                            1,
                            at(source, offset),
                            at(source, offset + 1),
                        );
                        replaced.values[0] = spaces;
                        self.push(replaced);
                        return offset + 1;
                    }
                    column = next;
                }
                _ => break,
            }
            offset += 1;
        }
        offset
    }
}

/// Returns the column after a tab at `column`.
fn next_stop(column: usize) -> usize {
    (column / 4 + 1) * 4
}

/// Returns the UTF-16 offset of a byte offset.
fn at(source: &Source, byte: usize) -> u32 {
    count(source.utf16(byte))
}

/// Converts a count to the width that records use, saturating at the largest one.
fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn record(kind: Kind, depth: u16, start: u32, end: u32) -> Record {
    Record {
        kind,
        flags: 0,
        depth,
        size: 1,
        start,
        end,
        values: [0; 4],
    }
}

fn text(source: &Source, start: usize, end: usize) -> Record {
    record(Kind::Text, 1, at(source, start), at(source, end))
}

/// Drops the backslash of each backslash escape and reads each NUL as U+FFFD, as an info string
/// needs.
///
/// The character that an escape shows never starts another escape, so `\\*` shows `\*`.
fn unescape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\\'
            && let Some(next) = characters.next_if(char::is_ascii_punctuation)
        {
            result.push(next);
        } else if character == '\0' {
            result.push('\u{FFFD}');
        } else {
            result.push(character);
        }
    }
    result
}
