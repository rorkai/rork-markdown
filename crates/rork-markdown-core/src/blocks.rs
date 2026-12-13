//! Splits a reply into blocks one line at a time while the reply streams in.
//!
//! A line first passes the markers of the quotes and list items that it continues, then the
//! markers of the containers that it starts, and then the start of its leaf block. A small
//! classifier reads these bytes as they arrive. While the bytes so far could still give the line
//! more than one structure, the line is pending and the model leaves it out. Once the rest of the
//! line can no longer change its structure, the line is settled and the model shows it, and later
//! bytes only extend it. A line that only its end can settle, such as a thematic break, a setext
//! underline or a code fence, stays out of the model until its line ending arrives.
//!
//! Every change lands at the right edge of the document, apart from the flag of a list that a
//! later item, or a later block inside one of its items, turns loose, and the task flags of a
//! list item. The model takes back only text at that edge, inside a paragraph or heading, which a
//! later byte turns into an inline construct, and the content of a paragraph after a task list
//! marker, which a setext underline turns back into heading text. Three parts of a block wait
//! until later text tells whether they belong to it. These are the line ending after a
//! paragraph's last line, blank lines after indented code, and a paragraph's opening lines while
//! they could still be link reference definitions or a task list marker.

use std::ops::Range;

use crate::definition::Definitions;
use crate::document::{Document, Kind};
use crate::html::{self, Start as HtmlStart};
use crate::inline::{Inlines, Span};
use crate::leaf::{self, Begin, CODE_INDENT, Context, Pending, Verdict};
use crate::memory;
use crate::model::{Cursor, DEPTH_LIMIT, Model, Run, at, count, next_stop, record, text};
use crate::reference::{self, Definition, References};
use crate::source::Source;
use crate::writer::Position;

/// The most digits that the number of an ordered list item may have.
const DIGIT_LIMIT: usize = 9;

/// The blocks of a reply, with the model that shows them.
#[derive(Clone, Debug)]
pub struct Blocks {
    model: Model,
    line: Line,
    /// The open quotes, lists and list items, from the outermost.
    stack: Vec<Container>,
    /// The open leaf block of the innermost container.
    open: Open,
    /// Whether the reply nests deeper than records may, so that the rest of it shows as plain
    /// text.
    plain: bool,
    /// The link reference definitions that the reply holds so far.
    references: References,
}

/// An open quote, list or list item.
///
/// Each container holds one open record of the model's last block, at the depth of its index in
/// the stack.
///
/// A list turns loose when one of its items, or a block inside one of them, ends with a blank
/// line and another item or block follows it. A block ends with a blank line when one counts
/// against it, or when it is a list or an item whose last block ends with one.
///
/// A blank line counts against the deepest block that it continues and against that block's last
/// block. It never counts against a quote, a thematic break or a fenced code block that holds it,
/// and a thematic break stays the deepest block until another block follows it. Any other line
/// clears what counted against the blocks that it continues.
#[derive(Clone, Copy, Debug)]
struct Container {
    frame: Frame,
    /// Whether a blank line counts against the container itself.
    blank: bool,
    /// Whether the container's last block ends with a blank line, while that block is a leaf or a
    /// container that has closed.
    last_blank: bool,
}

/// What a line adds to the innermost container that it reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Child {
    /// Nothing, because the line continues the container's open leaf block.
    None,
    /// A block that shows from the start.
    Block,
    /// A paragraph, which counts as a block only once it shows, because it may hold only
    /// definitions.
    Paragraph,
}

#[derive(Clone, Copy, Debug)]
enum Frame {
    Quote,
    List(Marker),
    /// A list item whose content starts `indent` columns after the content of its parent, and
    /// whether it holds anything yet.
    Item {
        indent: usize,
        content: bool,
    },
}

/// The kind of marker that a list's items share, which tells the items of one list from those
/// of the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Bullet(u8),
    /// An ordered item with the delimiter after its number.
    Ordered(u8),
}

/// The line that the parser reads, from its start up to the bytes that have arrived.
#[derive(Clone, Debug)]
struct Line {
    start: usize,
    /// The bytes before this offset went through the classifier, or into the line's block once it
    /// settled.
    read: usize,
    /// The column of the byte at `read`.
    column: usize,
    /// The number of open containers that the line continues so far.
    matched: usize,
    /// The column where the content of the innermost container that the line reached starts.
    base: usize,
    /// Where that content starts.
    content: Cursor,
    /// The containers that the line starts, in order.
    started: Vec<Started>,
    stage: Stage,
    /// A thematic break or setext underline that the line can still be, which began at a marker
    /// that also starts a list item.
    rule: Option<Rule>,
    /// The first byte of the leaf block that is not a space or a tab, and its column after
    /// `base`.
    first: usize,
    first_column: usize,
    status: Status,
}

/// What a stage of the classifier did with a byte.
#[derive(Clone, Copy, Debug)]
enum Next {
    Done,
    /// The next stage reads the same byte, from this column on.
    Again(usize),
}

/// The part of a line that the classifier reads.
#[derive(Clone, Copy, Debug)]
enum Stage {
    /// The markers of the open container at `matched`.
    Continue,
    /// After a `>`, where one space or one column of a tab still belongs to the marker.
    QuoteSpace { started: bool },
    /// Where a new container may start.
    Open,
    /// A list marker, which needs a space, a tab or the end of the line after it.
    Marker(ItemMarker),
    /// The digits of an ordered list marker, which start at `offset` and `column`.
    Digits {
        offset: usize,
        column: usize,
        count: usize,
        number: u32,
    },
    /// The spaces and tabs after a list marker.
    Padding(ItemMarker),
    /// The leaf block of the line.
    Leaf,
}

/// A list marker that a line holds.
#[derive(Clone, Copy, Debug)]
struct ItemMarker {
    marker: Marker,
    /// The marker's first byte.
    offset: usize,
    /// The byte and the column after the marker.
    end: usize,
    column: usize,
    /// The number of an ordered item.
    number: u32,
}

/// A container that a line starts.
#[derive(Clone, Copy, Debug)]
enum Started {
    /// A quote whose `>` sits at this offset.
    Quote(usize),
    /// A list item whose content starts `indent` columns after the content of its parent.
    Item { marker: ItemMarker, indent: usize },
}

/// The marks of a thematic break or a setext underline, read from the marker that started them.
#[derive(Clone, Copy, Debug)]
struct Rule {
    marker: u8,
    count: usize,
    spaced: bool,
    setext: bool,
    /// The number of containers that the line starts before the marks.
    started: usize,
    /// The first mark.
    first: usize,
}

#[derive(Clone, Copy, Debug)]
enum Status {
    /// Only spaces and tabs so far.
    Blank,
    /// More of the line decides what it is.
    Pending(Pending),
    /// The leaf's kind is known, but the line can still be a thematic break or a setext underline.
    Known(Verdict),
    /// The line's kind is known, and the model shows it.
    Settled(Role),
}

/// What a settled line is, with the state that its later bytes need.
#[derive(Clone, Copy, Debug)]
enum Role {
    /// A line of the open paragraph, which tracks the line itself.
    Text,
    /// The line of an ATX heading, whose content the open heading shows once it starts.
    Heading { closing: Closing, read: usize },
    /// A line of a code or HTML block.
    Lines(Run),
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

/// The leaf block that the next line may continue.
#[derive(Clone, Debug)]
enum Open {
    None,
    Paragraph(Paragraph),
    /// An ATX heading, with its inline content once that starts.
    Heading(Option<Inlines>),
    Indented {
        /// The blank lines after the last code line.
        blanks: Vec<Held>,
    },
    Fenced {
        marker: u8,
        length: usize,
        indent: usize,
    },
    Html(u8),
}

/// A blank line after indented code, which shows once a code line follows it.
#[derive(Clone, Copy, Debug)]
struct Held {
    /// Where the line's indentation starts after the markers of its containers.
    from: Cursor,
    /// The column up to which the code strips the indentation.
    target: usize,
    /// The end of the line's line ending.
    end: usize,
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
    /// The inline content that the model shows, once it shows the paragraph.
    inlines: Option<Inlines>,
    task: Task,
}

/// Whether a paragraph starts with the marker of a task list item, such as `[ ]` or `[x]`.
///
/// The marker counts only in the first block of a list item, and only when a space, a tab or the
/// end of the line follows it. The paragraph's own content starts after that space or tab. When
/// nothing else follows the marker on its line, the content starts right after the marker, at
/// the line break, and only once a later line joins the paragraph. Without one, the item shows
/// no paragraph at all, though its blocks still count the marker as one for looseness. A
/// backslash that ends the marker's line also counts once a later line joins the paragraph,
/// because it then makes a hard line break, which starts the content.
#[derive(Clone, Debug)]
enum Task {
    No,
    /// The paragraph is the first block of the list item whose record is open at depth `item`,
    /// and its first line that is not a definition decides.
    Maybe {
        item: usize,
    },
    /// The marker starts at `start`, and the item at depth `item` shows its task flags.
    ///
    /// Once the paragraph shows, `lines` holds its lines from the marker's line on, apart from
    /// the latest one, because a setext underline turns the marker back into heading text.
    Marker {
        item: usize,
        start: usize,
        lines: Vec<Span>,
    },
}

/// How much of a paragraph has arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arrived {
    /// More of the latest line may arrive.
    Part,
    /// The latest line has ended, and a later line may still join the paragraph.
    Line,
    /// The paragraph has ended.
    All,
}

/// What the first line of a paragraph says about a task list marker so far.
enum Decision {
    Wait,
    Text,
    /// A marker, and whether it shows a checked task.
    Task(bool),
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
            model: Model::new(),
            line: Line::new(0, Stage::Open),
            stack: Vec::new(),
            open: Open::None,
            plain: false,
            references: References::default(),
        }
    }

    /// Returns the document that shows the reply so far.
    pub fn document(&self) -> &Document {
        self.model.document()
    }

    /// Returns the bytes that the model and the state of the open blocks reserve on the heap.
    pub fn memory(&self) -> usize {
        let open = match &self.open {
            Open::Paragraph(paragraph) => {
                memory::reserved(&paragraph.hidden)
                    + paragraph.inlines.as_ref().map_or(0, Inlines::memory)
                    + match &paragraph.task {
                        Task::Marker { lines, .. } => memory::reserved(lines),
                        _ => 0,
                    }
            }
            Open::Heading(inlines) => inlines.as_ref().map_or(0, Inlines::memory),
            Open::Indented { blanks } => memory::reserved(blanks),
            _ => 0,
        };
        self.model.memory()
            + self.references.memory()
            + memory::reserved(&self.line.started)
            + memory::reserved(&self.stack)
            + open
    }

    /// Returns the first record that changed since the last call, if any changed.
    pub fn take_changed(&mut self) -> Option<Position> {
        self.model.take_changed()
    }

    /// Reads the text that the source gained since the last call.
    pub fn advance(&mut self, source: &Source) {
        let bytes = source.text().as_bytes();
        while !self.plain {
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
            self.begin_line(start + length);
        }
    }

    /// Ends the reply, so that its last line ends and every open block closes.
    ///
    /// When a link looked up a label that only a later definition holds, the reply is read again
    /// from its start with every definition known, and the model notes that every block may have
    /// changed.
    pub fn finish(&mut self, source: &Source) {
        self.close_all(source);
        if self.references.defines_missed() {
            let mut references = std::mem::take(&mut self.references);
            references.restart();
            let strings = self.model.take_strings();
            *self = Self::new();
            self.references = references;
            self.model.reuse_strings(strings);
            self.close_all(source);
        }
    }

    /// Reads the rest of the reply and closes every open block.
    fn close_all(&mut self, source: &Source) {
        self.advance(source);
        let end = source.text().len();
        if !self.plain && self.line.start < end {
            self.end_line(source, end..end);
            self.begin_line(end);
        }
        if !self.plain {
            self.close_leaf(source);
            self.stack.clear();
            self.model.close(0);
        }
    }

    fn begin_line(&mut self, start: usize) {
        self.line = Line::new(start, Stage::Open);
        self.line.stage = self.after_match();
    }

    /// Returns the part of the line that comes after the containers it continued so far.
    fn after_match(&self) -> Stage {
        if self.line.matched < self.stack.len() {
            Stage::Continue
        } else if matches!(self.open, Open::Fenced { .. } | Open::Html(_)) {
            Stage::Leaf
        } else {
            Stage::Open
        }
    }

    /// Reads the current line up to `to`, which lies before its line ending.
    fn read(&mut self, source: &Source, to: usize) {
        let bytes = source.text().as_bytes();
        while self.line.read < to && !matches!(self.line.status, Status::Settled(_)) && !self.plain
        {
            let at = self.line.read;
            self.line.read += 1;
            self.feed(source, bytes, at);
        }
        if self.plain {
            return;
        }
        self.line.read = self.line.read.max(to);
        self.extend(source, to);
    }

    /// Feeds one byte of a line whose structure is not known yet to the classifier.
    fn feed(&mut self, source: &Source, bytes: &[u8], at: usize) {
        let byte = bytes[at];
        if let Some(rule) = &mut self.line.rule
            && !rule.step(byte)
        {
            self.line.rule = None;
            if let Status::Known(verdict) = self.line.status {
                self.apply(source, verdict);
                return;
            }
        }
        let space = byte == b' ' || byte == b'\t';
        let end_column = match byte {
            b'\t' => next_stop(self.line.column),
            b' ' => self.line.column + 1,
            _ => self.line.column,
        };
        let mut column = self.line.column;
        while let Next::Again(next) = self.stage(source, bytes, at, column, end_column) {
            column = next;
        }
        self.line.column = if space {
            end_column
        } else {
            self.line.column + 1
        };
    }

    /// Feeds the byte at `at` to the current stage, from `column` on, where a tab may have given
    /// its first columns to an earlier stage already.
    fn stage(
        &mut self,
        source: &Source,
        bytes: &[u8],
        at: usize,
        column: usize,
        end_column: usize,
    ) -> Next {
        let byte = bytes[at];
        let space = byte == b' ' || byte == b'\t';
        match self.line.stage {
            Stage::Continue => self.continue_container(at, byte, column, end_column),
            Stage::QuoteSpace { started } => {
                self.line.stage = if started {
                    Stage::Open
                } else {
                    self.after_match()
                };
                if !space {
                    self.line.base = column;
                    self.line.content = Cursor {
                        offset: at,
                        column,
                        split: false,
                    };
                    return Next::Again(column);
                }
                let taken = column + 1;
                self.line.base = taken;
                self.line.content = Cursor {
                    offset: if end_column > taken { at } else { at + 1 },
                    column: taken,
                    split: end_column > taken,
                };
                if end_column == taken {
                    Next::Done
                } else {
                    Next::Again(taken)
                }
            }
            Stage::Open | Stage::Padding(_) if space => Next::Done,
            Stage::Open => self.open_container(at, byte, column),
            Stage::Marker(marker) => {
                if space {
                    self.line.stage = Stage::Padding(marker);
                    return Next::Again(column);
                }
                let start = marker.column - (marker.end - marker.offset);
                self.leaf_from(source, bytes, marker.offset, start, at + 1);
                Next::Done
            }
            Stage::Digits {
                offset,
                column: start,
                count,
                number,
            } => {
                if byte.is_ascii_digit() && count < DIGIT_LIMIT {
                    self.line.stage = Stage::Digits {
                        offset,
                        column: start,
                        count: count + 1,
                        number: number * 10 + u32::from(byte - b'0'),
                    };
                } else if matches!(byte, b'.' | b')') && (number == 1 || !self.interrupts()) {
                    self.line.stage = Stage::Marker(ItemMarker {
                        marker: Marker::Ordered(byte),
                        offset,
                        end: at + 1,
                        column: start + count + 1,
                        number,
                    });
                } else {
                    self.leaf_from(source, bytes, offset, start, at + 1);
                }
                Next::Done
            }
            Stage::Padding(marker) => {
                if column - marker.column <= CODE_INDENT {
                    let cursor = Cursor {
                        offset: at,
                        column,
                        split: false,
                    };
                    self.start_item(marker, column, cursor);
                } else {
                    self.start_item(marker, marker.column + 1, after_marker(bytes, marker));
                }
                self.line.stage = Stage::Open;
                Next::Again(column)
            }
            Stage::Leaf => {
                self.classify(source, bytes, at, column, end_column);
                Next::Done
            }
        }
    }

    /// Reads a byte where the line may continue the open container at `matched`, whose list is
    /// transparent.
    fn continue_container(
        &mut self,
        at: usize,
        byte: u8,
        column: usize,
        end_column: usize,
    ) -> Next {
        let index = self.line.matched;
        let item = match self.stack.get(index).map(|container| container.frame) {
            Some(Frame::List(_)) => index + 1,
            Some(_) => index,
            None => {
                self.line.stage = Stage::Open;
                return Next::Again(column);
            }
        };
        let space = byte == b' ' || byte == b'\t';
        match self.stack.get(item).map(|container| container.frame) {
            Some(Frame::Quote) if space => {
                if end_column - self.line.base >= CODE_INDENT {
                    self.line.stage = Stage::Open;
                }
                Next::Done
            }
            Some(Frame::Quote) if byte == b'>' => {
                self.line.matched = item + 1;
                self.line.stage = Stage::QuoteSpace { started: false };
                Next::Done
            }
            Some(Frame::Item { indent, .. }) if space => {
                let target = self.line.base + indent;
                if end_column < target {
                    return Next::Done;
                }
                let split = end_column > target;
                self.line.matched = item + 1;
                self.line.base = target;
                self.line.content = Cursor {
                    offset: if split { at } else { at + 1 },
                    column: target,
                    split,
                };
                self.line.stage = self.after_match();
                if split {
                    Next::Again(target)
                } else {
                    Next::Done
                }
            }
            _ => {
                self.line.stage = Stage::Open;
                Next::Again(column)
            }
        }
    }

    /// Reads a byte that is not a space or a tab where a new container may start.
    fn open_container(&mut self, at: usize, byte: u8, column: usize) -> Next {
        if column - self.line.base >= CODE_INDENT {
            self.line.stage = Stage::Leaf;
            return Next::Again(column);
        }
        match byte {
            b'>' => {
                self.line.started.push(Started::Quote(at));
                self.line.stage = Stage::QuoteSpace { started: true };
            }
            b'-' | b'+' | b'*' => {
                if byte != b'+' && self.line.rule.is_none() {
                    self.line.rule = Some(Rule {
                        marker: byte,
                        count: 1,
                        spaced: false,
                        setext: byte == b'-' && self.interrupts(),
                        started: self.line.started.len(),
                        first: at,
                    });
                }
                self.line.stage = Stage::Marker(ItemMarker {
                    marker: Marker::Bullet(byte),
                    offset: at,
                    end: at + 1,
                    column: column + 1,
                    number: 0,
                });
            }
            b'0'..=b'9' => {
                self.line.stage = Stage::Digits {
                    offset: at,
                    column,
                    count: 1,
                    number: u32::from(byte - b'0'),
                };
            }
            _ => {
                self.line.stage = Stage::Leaf;
                return Next::Again(column);
            }
        }
        Next::Done
    }

    /// Feeds one byte of the leaf block to the classifier, which sits at `column`.
    fn classify(
        &mut self,
        source: &Source,
        bytes: &[u8],
        at: usize,
        column: usize,
        end_column: usize,
    ) {
        let context = self.context();
        let byte = bytes[at];
        match self.line.status {
            Status::Blank => {
                if matches!(context, Context::Html(kind) if kind <= 5) {
                    return self.settle(source, Verdict::Html);
                }
                if byte == b' ' || byte == b'\t' {
                    if matches!(context, Context::Fenced { .. })
                        && end_column - self.line.base >= CODE_INDENT
                    {
                        self.settle(source, Verdict::Code);
                    }
                    return;
                }
                self.line.first = at;
                self.line.first_column = column - self.line.base;
                match leaf::begin(context, byte, self.line.first_column) {
                    Begin::Known(verdict) => self.settle(source, verdict),
                    Begin::Pending(pending) => self.line.status = Status::Pending(pending),
                }
            }
            Status::Pending(mut pending) => {
                let verdict = leaf::step(&mut pending, context, bytes, self.line.first, at);
                self.line.status = Status::Pending(pending);
                if let Some(verdict) = verdict {
                    self.settle(source, verdict);
                }
            }
            Status::Known(_) | Status::Settled(_) => {}
        }
    }

    /// Starts the leaf block at a list marker that turned out not to start an item, and reads its
    /// bytes up to `to`.
    fn leaf_from(
        &mut self,
        source: &Source,
        bytes: &[u8],
        offset: usize,
        column: usize,
        to: usize,
    ) {
        if self.line.rule.is_some_and(|rule| rule.first == offset) {
            self.line.rule = None;
        }
        self.line.stage = Stage::Leaf;
        self.line.first = offset;
        self.line.first_column = column - self.line.base;
        let context = self.context();
        match leaf::begin(context, bytes[offset], self.line.first_column) {
            Begin::Known(verdict) => return self.settle(source, verdict),
            Begin::Pending(pending) => self.line.status = Status::Pending(pending),
        }
        for at in offset + 1..to {
            let Status::Pending(mut pending) = self.line.status else {
                return;
            };
            let verdict = leaf::step(&mut pending, context, bytes, offset, at);
            self.line.status = Status::Pending(pending);
            if let Some(verdict) = verdict {
                return self.settle(source, verdict);
            }
        }
    }

    /// Notes a list item that the line starts, whose content starts at column `content`.
    fn start_item(&mut self, marker: ItemMarker, content: usize, cursor: Cursor) {
        self.line.started.push(Started::Item {
            marker,
            indent: content - self.line.base,
        });
        self.line.base = content;
        self.line.content = cursor;
    }

    /// Returns whether a container that the line starts here would interrupt a paragraph.
    fn interrupts(&self) -> bool {
        self.line.started.is_empty() && self.reaches_paragraph()
    }

    /// Returns whether the line reaches every container, and the innermost one holds an open
    /// paragraph.
    fn reaches_paragraph(&self) -> bool {
        self.line.matched == self.stack.len() && matches!(self.open, Open::Paragraph(_))
    }

    /// Returns what the classifier needs to know about the block that the line may continue.
    fn context(&self) -> Context {
        if !self.line.started.is_empty() {
            Context::None
        } else if self.line.matched == self.stack.len() {
            self.open.context()
        } else if matches!(self.open, Open::Paragraph(_)) {
            Context::Lazy
        } else {
            Context::None
        }
    }

    /// Applies a leaf kind that the classifier found, unless a thematic break can still take the
    /// line.
    fn settle(&mut self, source: &Source, verdict: Verdict) {
        if self.line.rule.is_some() {
            self.line.status = Status::Known(verdict);
        } else {
            self.apply(source, verdict);
        }
    }

    /// Applies what a line settles as before its end, and lets the model show it.
    fn apply(&mut self, source: &Source, verdict: Verdict) {
        let first = self.line.first;
        if matches!(verdict, Verdict::Text)
            && self.line.started.is_empty()
            && self.line.matched < self.stack.len()
            && let Open::Paragraph(paragraph) = &mut self.open
        {
            paragraph.continue_with(&mut self.model, source, &mut self.references, first);
            self.line.status = Status::Settled(Role::Text);
            return;
        }
        let continues = self.line.started.is_empty()
            && self.line.matched == self.stack.len()
            && matches!(
                (verdict, &self.open),
                (Verdict::Text, Open::Paragraph(_))
                    | (Verdict::Code, Open::Indented { .. } | Open::Fenced { .. })
                    | (Verdict::Html, Open::Html(_))
            );
        let below = match verdict {
            _ if continues => 0,
            Verdict::Text | Verdict::Heading(_) => 3,
            _ => 2,
        };
        let child = match verdict {
            _ if continues => Child::None,
            Verdict::Text => Child::Paragraph,
            _ => Child::Block,
        };
        if !self.enter(source, self.line.started.len(), below, child, false) {
            return;
        }
        let content = self.line.content;
        let role = match verdict {
            Verdict::Text => {
                if let Open::Paragraph(paragraph) = &mut self.open {
                    paragraph.continue_with(&mut self.model, source, &mut self.references, first);
                } else {
                    self.close_leaf(source);
                    let task = self.task_item();
                    self.open = Open::Paragraph(Paragraph::new(first, task));
                }
                Role::Text
            }
            Verdict::Heading(level) => {
                self.close_leaf(source);
                let mut root = record(Kind::Heading, at(source, first), at(source, first));
                root.values[0] = count(level);
                self.model.open(root);
                self.open = Open::Heading(None);
                Role::Heading {
                    closing: Closing::default(),
                    read: first + level,
                }
            }
            Verdict::Code => Role::Lines(Run::new(self.code_line(source))),
            Verdict::HtmlStart(kind) => {
                self.close_leaf(source);
                let start = at(source, content.offset);
                self.model.open(record(Kind::Html, start, start));
                self.open = Open::Html(kind);
                Role::Lines(Run::new(self.model.strip(source, content, content.column)))
            }
            Verdict::Html => {
                Role::Lines(Run::new(self.model.strip(source, content, content.column)))
            }
        };
        self.line.status = Status::Settled(role);
    }

    /// Returns the depth of the list item that a new paragraph would be the first block of, when
    /// the paragraph may start with a task list marker.
    fn task_item(&self) -> Option<usize> {
        let item = self.stack.len().checked_sub(1)?;
        let first = matches!(self.stack[item].frame, Frame::Item { .. })
            && !self.model.has_children(item)
            && self.model.flags(item) & 1 == 0;
        first.then_some(item)
    }

    /// Closes the containers that the line does not continue and opens the first `kept` of the
    /// containers that it starts.
    ///
    /// `below` counts the levels of records that the line adds under those containers, and
    /// `child` says what it adds to the innermost one. `blank` says that nothing follows the
    /// markers of the containers that it starts. Returns false when the records would nest deeper
    /// than the model allows, once the rest of the reply shows as plain text.
    fn enter(
        &mut self,
        source: &Source,
        kept: usize,
        below: usize,
        child: Child,
        blank: bool,
    ) -> bool {
        let matched = self.line.matched;
        let reuse = kept > 0
            && matches!(
                (self.line.started.first(), self.stack.get(matched)),
                (
                    Some(Started::Item { marker, .. }),
                    Some(Container { frame: Frame::List(list), .. })
                ) if marker.marker == *list
            );
        let keep = matched + usize::from(reuse);
        let added: usize = self.line.started[..kept]
            .iter()
            .enumerate()
            .map(|(index, started)| match started {
                Started::Item { .. } if !(index == 0 && reuse) => 2,
                _ => 1,
            })
            .sum();
        if keep + added + below > DEPTH_LIMIT + 1 {
            self.plain_text(source);
            return false;
        }
        if keep < self.stack.len() || kept > 0 {
            self.close_leaf(source);
            self.close_containers(keep);
        }
        if kept > 0 || child == Child::Block {
            self.add_child();
        } else if child == Child::None
            && matches!(self.open, Open::Indented { .. } | Open::Html(_))
            && let Some(innermost) = self.stack.last_mut()
        {
            innermost.last_blank = false;
        }
        for container in &mut self.stack {
            container.blank = false;
        }
        for index in 0..kept {
            match self.line.started[index] {
                Started::Quote(offset) => {
                    self.model.open(record(
                        Kind::Quote,
                        at(source, offset),
                        at(source, offset + 1),
                    ));
                    self.stack.push(Container::new(Frame::Quote));
                }
                Started::Item { marker, indent } => {
                    let start = at(source, marker.offset);
                    let end = at(source, marker.end);
                    if !(index == 0 && reuse) {
                        let mut list = record(Kind::List, start, end);
                        if let Marker::Ordered(delimiter) = marker.marker {
                            list.flags = 1;
                            list.values = [marker.number, u32::from(delimiter), 0, 0];
                        }
                        self.model.open(list);
                        self.stack.push(Container::new(Frame::List(marker.marker)));
                    }
                    self.model.open(record(Kind::Item, start, end));
                    self.stack.push(Container::new(Frame::Item {
                        indent,
                        content: false,
                    }));
                }
            }
        }
        let innermost = self.stack.len();
        for (index, container) in self.stack.iter_mut().enumerate() {
            if let Frame::Item { content, .. } = &mut container.frame {
                *content = !(blank && kept > 0 && index + 1 == innermost);
            }
        }
        true
    }

    /// Notes that the innermost container gains a block, which turns its list loose when the
    /// container's last block ended with a blank line.
    fn add_child(&mut self) {
        let Some(innermost) = self.stack.last_mut() else {
            return;
        };
        let loose = std::mem::take(&mut innermost.last_blank);
        let depth = self.stack.len();
        match self.stack[depth - 1].frame {
            Frame::List(_) if loose => self.loosen(depth - 1),
            Frame::Item { .. } if loose => self.loosen(depth - 2),
            _ => {}
        }
    }

    /// Closes the containers from `keep` on, whose leaf blocks closed already.
    fn close_containers(&mut self, keep: usize) {
        if keep == 0 {
            self.stack.clear();
        } else if keep < self.stack.len() {
            self.stack[keep - 1].last_blank = self.ends_blank(keep);
            self.stack.truncate(keep);
        }
        self.model.close(keep);
    }

    /// Returns whether the open container at `index` ends with a blank line.
    fn ends_blank(&self, index: usize) -> bool {
        let mut blank = false;
        for (offset, container) in self.stack[index..].iter().enumerate().rev() {
            let last = if index + offset + 1 < self.stack.len() {
                blank
            } else {
                container.last_blank
            };
            blank = container.blank || (!matches!(container.frame, Frame::Quote) && last);
        }
        blank
    }

    /// Marks the list at `index` in the stack as loose.
    fn loosen(&mut self, index: usize) {
        self.model.change(index, |list| list.flags |= 2);
    }

    /// Closes every block and shows the rest of the reply from the current line on as plain
    /// text.
    fn plain_text(&mut self, source: &Source) {
        self.close_leaf(source);
        self.stack.clear();
        self.model.plain_text(at(source, self.line.start));
        self.plain = true;
    }

    /// Starts or continues a code block with the current line and returns where its content
    /// starts.
    fn code_line(&mut self, source: &Source) -> usize {
        let cursor = self.line.content;
        let target = match &mut self.open {
            Open::Fenced { indent, .. } => cursor.column + *indent,
            Open::Indented { blanks } => {
                for blank in std::mem::take(blanks) {
                    let content = self.model.strip(source, blank.from, blank.target);
                    if content < blank.end {
                        self.model.push(text(source, content, blank.end));
                    }
                }
                cursor.column + CODE_INDENT
            }
            _ => {
                self.close_leaf(source);
                let start = at(source, cursor.offset);
                self.model.open(record(Kind::Code, start, start));
                self.open = Open::Indented { blanks: Vec::new() };
                cursor.column + CODE_INDENT
            }
        };
        self.model.strip(source, cursor, target)
    }

    /// Returns how many of the open containers grow to hold a paragraph line that could still be
    /// a definition.
    ///
    /// A quote ends with the last line it holds, but a list item that holds a block already ends
    /// with its last block, which the line may never become. So only the containers outside the
    /// innermost quote grow when such an item holds the paragraph.
    fn hidden_reach(&self) -> usize {
        let depth = self.stack.len();
        match self.stack.last() {
            Some(Container {
                frame: Frame::Item { .. },
                ..
            }) if self.model.has_children(depth - 1) => self
                .stack
                .iter()
                .rposition(|container| matches!(container.frame, Frame::Quote))
                .map_or(0, |quote| quote + 1),
            _ => depth,
        }
    }

    /// Lets the model show the bytes of a settled line up to `to`.
    fn extend(&mut self, source: &Source, to: usize) {
        let reach = self.hidden_reach();
        let mut revealed = false;
        let Self {
            model,
            line,
            open,
            references,
            ..
        } = self;
        let Status::Settled(role) = &mut line.status else {
            return;
        };
        let bytes = source.text().as_bytes();
        match role {
            Role::Text => {
                if let Open::Paragraph(paragraph) = open {
                    let counted = paragraph.counts();
                    paragraph.extend(model, source, references, to, reach);
                    revealed = !counted && paragraph.counts();
                }
            }
            Role::Heading { closing, read } => {
                if *read < to {
                    closing.feed(&bytes[*read..to], *read);
                    *read = to;
                }
                if let Some(content) = closing.content()
                    && let Open::Heading(inlines) = open
                {
                    inlines
                        .get_or_insert_with(|| Inlines::new(content.start))
                        .feed(model, source, references, content.end);
                }
                model.raise(at(source, to));
            }
            Role::Lines(run) => show_line(model, source, run, to),
        }
        if revealed {
            self.add_child();
        }
    }

    /// Ends the current line at its line ending, which is empty at the end of the reply.
    fn end_line(&mut self, source: &Source, ending: Range<usize>) {
        if self.plain {
            return;
        }
        if !matches!(self.line.status, Status::Settled(_)) {
            if !self.resolve_line(source, ending.clone())
                || !matches!(self.line.status, Status::Settled(_))
            {
                return;
            }
            self.extend(source, ending.start);
        }
        let mut revealed = false;
        let Self {
            model,
            line,
            open,
            stack,
            references,
            ..
        } = self;
        match &mut line.status {
            Status::Settled(Role::Text) => {
                if let Open::Paragraph(paragraph) = open {
                    paragraph.last.ending_end = ending.end;
                    if !paragraph.shown() && paragraph.definitions.is_done() {
                        let counted = paragraph.counts();
                        paragraph.reveal(model, source, references, Arrived::Line);
                        revealed = !counted && paragraph.counts();
                    }
                    if let Some(inlines) = &mut paragraph.inlines {
                        inlines.end_line(model, source, references);
                    }
                }
            }
            Status::Settled(Role::Lines(run)) => {
                show_line(model, source, run, ending.end);
                let bytes = source.text().as_bytes();
                if let Open::Html(kind) = *open {
                    let content = &bytes[line.content.offset..ending.start];
                    if html::ends(kind, content) {
                        *open = Open::None;
                        model.close(stack.len());
                    } else if let Some(innermost) = stack.last_mut()
                        && content.iter().all(|&byte| byte == b' ' || byte == b'\t')
                    {
                        innermost.last_blank = true;
                    }
                }
            }
            _ => {
                if let Open::Heading(inlines) = open {
                    if let Some(inlines) = inlines {
                        inlines.finish(model, source, references);
                    }
                    *open = Open::None;
                    model.close(stack.len());
                }
            }
        }
        if revealed {
            self.add_child();
        }
    }

    /// Decides what a line is when its line ending arrives before its structure settled.
    ///
    /// Returns false when the line is done, so that nothing of it is left to show.
    fn resolve_line(&mut self, source: &Source, ending: Range<usize>) -> bool {
        if let Some(rule) = self.line.rule.take() {
            if rule.setext {
                if self.setext(source, 2, ending.start) {
                    return false;
                }
                self.line.first = rule.first;
                self.apply(source, Verdict::Text);
                return true;
            }
            if rule.count >= 3 {
                self.rule(source, rule.started, rule.first, ending.start);
                return false;
            }
        }
        self.finish_stage(source, ending.start);
        match self.line.status {
            _ if self.plain => return false,
            Status::Settled(_) => return true,
            Status::Known(verdict) => {
                self.apply(source, verdict);
                return true;
            }
            Status::Blank | Status::Pending(_) => {}
        }
        if matches!(self.line.status, Status::Blank) && !self.line.started.is_empty() {
            return self.container_line(source, ending.start);
        }
        match self.resolve(source.text().as_bytes(), ending.start) {
            Ending::Settle(verdict) => self.settle(source, verdict),
            Ending::Blank => {
                self.blank(source, ending);
                return false;
            }
            Ending::Rule => {
                let started = self.line.started.len();
                self.rule(source, started, self.line.first, ending.start);
                return false;
            }
            Ending::Fence { marker, length } => {
                self.open_fence(source, marker, length, ending.start);
                return false;
            }
            Ending::Close => {
                self.model.raise(at(source, ending.start));
                self.open = Open::None;
                self.model.close(self.stack.len());
                return false;
            }
            Ending::Setext(level) => {
                if !self.setext(source, level, ending.start) {
                    self.apply(source, Verdict::Text);
                }
            }
        }
        true
    }

    /// Completes the markers of the line when its end arrives in the middle of them.
    fn finish_stage(&mut self, source: &Source, end: usize) {
        let here = Cursor {
            offset: end,
            column: self.line.column,
            split: false,
        };
        match self.line.stage {
            Stage::Continue | Stage::QuoteSpace { started: false } => {
                if let Stage::QuoteSpace { .. } = self.line.stage {
                    self.line.base = here.column;
                    self.line.content = here;
                }
                while let Some(Frame::List(_)) = self
                    .stack
                    .get(self.line.matched)
                    .map(|container| container.frame)
                {
                    let Some(Frame::Item {
                        indent,
                        content: true,
                    }) = self
                        .stack
                        .get(self.line.matched + 1)
                        .map(|container| container.frame)
                    else {
                        break;
                    };
                    self.line.matched += 2;
                    self.line.base += indent;
                    self.line.content = here;
                }
                self.line.stage = Stage::Leaf;
            }
            Stage::QuoteSpace { started: true } => {
                self.line.base = here.column;
                self.line.content = here;
                self.line.stage = Stage::Open;
            }
            Stage::Marker(marker) | Stage::Padding(marker) => {
                self.start_item(marker, marker.column + 1, here);
                self.line.stage = Stage::Open;
            }
            Stage::Digits { offset, column, .. } => {
                self.leaf_from(source, source.text().as_bytes(), offset, column, end);
            }
            Stage::Open | Stage::Leaf => {}
        }
    }

    /// Ends a line that starts containers and holds nothing after their markers.
    ///
    /// Returns false when the line is done.
    fn container_line(&mut self, source: &Source, end: usize) -> bool {
        if let [Started::Item { marker, .. }] = self.line.started[..]
            && self.reaches_paragraph()
        {
            self.line.first = marker.offset;
            self.line.started.clear();
            self.apply(source, Verdict::Text);
            return true;
        }
        let kept = self.line.started.len();
        if self.enter(source, kept, 0, Child::Block, true) {
            self.model.raise(at(source, end));
        }
        false
    }

    /// Decides what the leaf part of a line is when its line ending arrives.
    fn resolve(&self, bytes: &[u8], end: usize) -> Ending {
        let context = self.context();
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
                        Some(HtmlStart::Kind(kind)) => Ending::Settle(Verdict::HtmlStart(kind)),
                        _ if tag.is_some_and(|tag| tag.starts_block()) => {
                            Ending::Settle(Verdict::HtmlStart(7))
                        }
                        _ => Ending::Settle(Verdict::Text),
                    }
                }
                Pending::Fence { .. } | Pending::Marks { .. } => Ending::Settle(Verdict::Text),
            },
            Status::Known(verdict) => Ending::Settle(*verdict),
            Status::Settled(_) => Ending::Settle(Verdict::Text),
        }
    }

    /// Ends a line that holds only spaces and tabs after the markers of the containers it
    /// continues.
    fn blank(&mut self, source: &Source, ending: Range<usize>) {
        let matched = self.line.matched;
        let depth = self.stack.len();
        let deepest = if matched < depth {
            let list = matches!(self.stack[matched].frame, Frame::List(_));
            let keep = matched + usize::from(list);
            match self.stack.get_mut(keep) {
                Some(child) => child.blank = true,
                None => self.stack[matched].last_blank = true,
            }
            self.close_leaf(source);
            self.close_containers(keep);
            keep.checked_sub(1)
        } else if let Open::Indented { blanks } = &mut self.open {
            blanks.push(Held {
                from: self.line.content,
                target: self.line.base + CODE_INDENT,
                end: ending.end,
            });
            if let Some(innermost) = self.stack.last_mut() {
                innermost.last_blank = true;
            }
            None
        } else if matches!(self.open, Open::None) && self.model.last_is_rule(depth) {
            None
        } else {
            let shown = match self.open {
                Open::Paragraph(_) => self.close_leaf(source),
                Open::Html(_) => {
                    self.close_leaf(source);
                    true
                }
                _ => self
                    .stack
                    .last()
                    .is_some_and(|_| self.model.has_children(depth - 1)),
            };
            if shown && let Some(innermost) = self.stack.last_mut() {
                innermost.last_blank = true;
            }
            depth.checked_sub(1)
        };
        let outer = deepest.unwrap_or(self.stack.len());
        for container in &mut self.stack[..outer] {
            container.blank = false;
        }
        if let Some(deepest) = deepest
            && !matches!(self.stack[deepest].frame, Frame::Quote)
        {
            self.stack[deepest].blank = true;
        }
        let quote = self.stack[..matched.min(self.stack.len())]
            .iter()
            .rposition(|container| matches!(container.frame, Frame::Quote));
        if let Some(quote) = quote {
            self.model.raise_to(quote + 1, at(source, ending.start));
        }
    }

    /// Shows a thematic break that starts at `first`, inside the first `kept` containers that the
    /// line starts.
    fn rule(&mut self, source: &Source, kept: usize, first: usize, end: usize) {
        if !self.enter(source, kept, 1, Child::Block, false) {
            return;
        }
        self.close_leaf(source);
        self.model.open(record(
            Kind::ThematicBreak,
            at(source, first),
            at(source, end),
        ));
        self.model.close(self.stack.len());
    }

    /// Opens a fenced code block whose opening fence ends at `end`.
    fn open_fence(&mut self, source: &Source, marker: u8, length: usize, end: usize) {
        let kept = self.line.started.len();
        if !self.enter(source, kept, 2, Child::Block, false) {
            return;
        }
        self.close_leaf(source);
        let first = self.line.first;
        let info = source.text()[first + length..end].trim_matches([' ', '\t']);
        let mut root = record(Kind::Code, at(source, first), at(source, end));
        root.flags = 1;
        root.values[0] = self.model.intern(&unescape(info));
        self.model.open(root);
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
        let counted = paragraph.counts();
        paragraph.cancel_task(&mut self.model, source, &mut self.references);
        if !paragraph.shown() {
            paragraph.definitions.finish();
            paragraph.reveal(&mut self.model, source, &mut self.references, Arrived::All);
        }
        let shown = paragraph.shown();
        if let Some(inlines) = &mut paragraph.inlines {
            inlines.finish(&mut self.model, source, &mut self.references);
        }
        self.open = Open::None;
        if !counted && shown {
            self.add_child();
        }
        if shown {
            let depth = self.stack.len();
            self.model.change(depth, |root| {
                root.kind = Kind::Heading;
                root.flags = 1;
                root.values[0] = level;
            });
            self.model.raise(at(source, end));
            self.model.close(depth);
        }
        shown
    }

    /// Closes the open leaf block, which settles the definitions of a paragraph.
    ///
    /// Returns false when the block was a paragraph that held only definitions, so that it never
    /// counted as a block.
    fn close_leaf(&mut self, source: &Source) -> bool {
        let mut shown = true;
        match std::mem::replace(&mut self.open, Open::None) {
            Open::Paragraph(mut paragraph) => {
                let counted = paragraph.counts();
                if !paragraph.shown() {
                    paragraph.definitions.finish();
                    paragraph.reveal(&mut self.model, source, &mut self.references, Arrived::All);
                }
                if !counted && paragraph.counts() {
                    self.add_child();
                }
                if let Some(inlines) = &mut paragraph.inlines {
                    inlines.finish(&mut self.model, source, &mut self.references);
                }
                shown = paragraph.counts();
            }
            Open::Heading(Some(mut inlines)) => {
                inlines.finish(&mut self.model, source, &mut self.references);
            }
            _ => {}
        }
        self.model.close(self.stack.len());
        shown
    }
}

impl Container {
    fn new(frame: Frame) -> Self {
        Self {
            frame,
            blank: false,
            last_blank: false,
        }
    }
}

impl Default for Blocks {
    fn default() -> Self {
        Self::new()
    }
}

impl Line {
    fn new(start: usize, stage: Stage) -> Self {
        Self {
            start,
            read: start,
            column: 0,
            matched: 0,
            base: 0,
            content: Cursor {
                offset: start,
                column: 0,
                split: false,
            },
            started: Vec::new(),
            stage,
            rule: None,
            first: start,
            first_column: 0,
            status: Status::Blank,
        }
    }
}

impl Rule {
    /// Reads one more byte of the line and returns whether the line can still be a thematic break
    /// or a setext underline.
    fn step(&mut self, byte: u8) -> bool {
        if byte == self.marker {
            self.count += 1;
            self.setext &= !self.spaced;
        } else if byte == b' ' || byte == b'\t' {
            self.spaced = true;
        } else {
            return false;
        }
        true
    }
}

impl Open {
    fn context(&self) -> Context {
        match self {
            Self::None | Self::Heading(_) => Context::None,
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

/// Returns where the content of a list item starts when it takes only one column after its
/// marker.
fn after_marker(bytes: &[u8], marker: ItemMarker) -> Cursor {
    let column = marker.column + 1;
    if bytes.get(marker.end) == Some(&b'\t') && next_stop(marker.column) > column {
        Cursor {
            offset: marker.end,
            column,
            split: true,
        }
    } else {
        Cursor {
            offset: marker.end + 1,
            column,
            split: false,
        }
    }
}

/// Shows a code or HTML line up to `to`.
fn show_line(model: &mut Model, source: &Source, run: &mut Run, to: usize) {
    if run.end < to {
        model.show(source, run, to);
        model.raise(at(source, to));
    }
}

impl Paragraph {
    /// Starts a paragraph at `first`, which may start with a task list marker when it is the
    /// first block of the list item at depth `item`.
    fn new(first: usize, item: Option<usize>) -> Self {
        Self {
            definitions: Definitions::new(),
            hidden: Vec::new(),
            dropped: 0,
            last: span(first),
            read: first,
            inlines: None,
            task: item.map_or(Task::No, |item| Task::Maybe { item }),
        }
    }

    /// Returns whether the model shows the paragraph, which it does once the paragraph holds a
    /// line that is not a link reference definition.
    fn shown(&self) -> bool {
        self.inlines.is_some()
    }

    /// Returns whether the paragraph counts as a block of its container, which it does once it
    /// shows or once it starts with a task list marker.
    fn counts(&self) -> bool {
        self.shown() || matches!(self.task, Task::Marker { .. })
    }

    /// Starts the paragraph's next line at `first`.
    fn continue_with(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        first: usize,
    ) {
        let previous = self.last;
        if let Some(inlines) = &mut self.inlines {
            inlines.line_break(model, source, references, previous, first);
            if let Task::Marker { lines, .. } = &mut self.task {
                lines.push(previous);
            }
        } else {
            self.definitions.line_break();
            self.hidden.push(previous);
            let defined = self.definitions.defined().saturating_sub(self.dropped);
            let defined = defined.min(self.hidden.len());
            define(source, references, &self.hidden[..defined]);
            self.hidden.drain(..defined);
            self.dropped += defined;
        }
        self.last = span(first);
        self.read = first;
    }

    /// Reads the latest line up to `to` and lets the model show it.
    ///
    /// While the paragraph is hidden, the outermost `reach` open records still grow to hold its
    /// text.
    fn extend(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        to: usize,
        reach: usize,
    ) {
        let bytes = source.text().as_bytes();
        let new = &bytes[self.read..to];
        if let Some(last) = new.iter().rposition(|&byte| byte != b' ' && byte != b'\t') {
            self.last.content_end = self.read + last + 1;
        }
        self.last.end = to;
        self.last.ending_end = to;
        if !self.shown() {
            self.definitions.feed(new);
            if self.definitions.is_done() {
                self.reveal(model, source, references, Arrived::Part);
            }
        }
        self.read = to;
        if let Some(inlines) = &mut self.inlines {
            inlines.feed(model, source, references, self.last.content_end);
            model.raise(at(source, to));
        } else {
            model.raise_to(reach, at(source, to));
        }
    }

    /// Shows the lines after the definitions, once the definitions are known, and adds the
    /// definitions to `references`.
    ///
    /// The paragraph stays hidden while its first line after the definitions could still be a
    /// task list marker, and while a marker has no content after it.
    fn reveal(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        arrived: Arrived,
    ) {
        let skip = self.definitions.defined().saturating_sub(self.dropped);
        if skip > self.hidden.len() {
            let mut lines = std::mem::take(&mut self.hidden);
            lines.push(self.last);
            define(source, references, &lines);
            return;
        }
        define(source, references, &self.hidden[..skip]);
        self.hidden.drain(..skip);
        self.dropped += skip;
        let line = self.hidden.first().copied().unwrap_or(self.last);
        let later = !self.hidden.is_empty();
        let bytes = source.text().as_bytes();
        if let Task::Maybe { item } = self.task {
            match decide(bytes, line, later, arrived) {
                Decision::Wait => return,
                Decision::Task(checked) if !(checked && references.holds("x")) => {
                    let flags = 1 | u16::from(checked) << 1;
                    model.change(item, |record| record.flags |= flags);
                    self.task = Task::Marker {
                        item,
                        start: line.first,
                        lines: Vec::new(),
                    };
                }
                Decision::Task(_) | Decision::Text => self.task = Task::No,
            }
        }
        let start = match self.task {
            Task::Marker { start, .. } => {
                let end = start + MARKER;
                if line.content_end > end && bytes[end] != b'\\' {
                    end + 1
                } else if later {
                    end
                } else {
                    return;
                }
            }
            _ => line.first,
        };
        self.show(model, source, references, start);
    }

    /// Opens the paragraph's record at `start` and shows its lines, which are the hidden lines
    /// followed by the latest one.
    fn show(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        start: usize,
    ) {
        model.open(record(
            Kind::Paragraph,
            at(source, start),
            at(source, self.last.end),
        ));
        let mut inlines = Inlines::new(start);
        let starts = self
            .hidden
            .iter()
            .skip(1)
            .map(|line| line.first)
            .chain([self.last.first]);
        for (&line, next) in self.hidden.iter().zip(starts) {
            inlines.feed(model, source, references, line.content_end);
            inlines.line_break(model, source, references, line, next);
        }
        inlines.feed(model, source, references, self.last.content_end);
        let lines = std::mem::take(&mut self.hidden);
        if let Task::Marker { lines: kept, .. } = &mut self.task {
            *kept = lines;
        }
        self.inlines = Some(inlines);
    }

    /// Turns a task list marker back into text, as a setext underline needs, and clears the
    /// task flags of its item.
    ///
    /// When the paragraph shows already, its record goes and opens again at the marker, so that
    /// the model reads its lines once more from there.
    fn cancel_task(&mut self, model: &mut Model, source: &Source, references: &mut References) {
        let Task::Marker { item, start, lines } = std::mem::replace(&mut self.task, Task::No)
        else {
            self.task = Task::No;
            return;
        };
        model.change(item, |record| record.flags &= !3);
        if self.inlines.take().is_some() {
            model.close(item + 1);
            model.cut(at(source, start + MARKER));
            self.hidden = lines;
            self.show(model, source, references, start);
        }
    }
}

/// The length of a task list marker, such as `[x]`.
const MARKER: usize = 3;

/// Reads what the first line of a paragraph after its definitions says about a task list marker,
/// where `later` says that a later line joins the paragraph.
fn decide(bytes: &[u8], line: Span, later: bool, arrived: Arrived) -> Decision {
    let text = &bytes[line.first..line.end];
    let ended = later || arrived != Arrived::Part;
    for (index, &byte) in text.iter().take(MARKER + 1).enumerate() {
        let fits = match index {
            0 => byte == b'[',
            1 => matches!(byte, b' ' | b'x' | b'X'),
            2 => byte == b']',
            _ => matches!(byte, b' ' | b'\t' | b'\\'),
        };
        if !fits {
            return Decision::Text;
        }
    }
    let checked = text.get(1) != Some(&b' ');
    match text.get(MARKER) {
        Some(b'\\') if text.len() > MARKER + 1 => Decision::Text,
        Some(b'\\') if later => Decision::Task(checked),
        Some(b'\\') if arrived == Arrived::All => Decision::Text,
        Some(b'\\') => Decision::Wait,
        Some(_) => Decision::Task(checked),
        None if text.len() == MARKER && ended => Decision::Task(checked),
        None if ended => Decision::Text,
        None => Decision::Wait,
    }
}

/// Adds the link reference definitions that whole lines of a paragraph hold to `references`.
fn define(source: &Source, references: &mut References, lines: &[Span]) {
    if lines.is_empty() {
        return;
    }
    let text = source.text();
    let mut joined = String::new();
    for line in lines {
        joined.push_str(&text[line.first..line.ending_end]);
    }
    reference::parse(&joined, |label, definition: Definition| {
        references.define(label, definition);
    });
}

/// Returns a line of a paragraph that starts at `first` and holds nothing yet.
fn span(first: usize) -> Span {
    Span {
        first,
        content_end: first,
        end: first,
        ending_end: first,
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
