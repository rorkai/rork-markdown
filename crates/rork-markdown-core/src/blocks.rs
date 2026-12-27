//! Splits a document into blocks one line at a time while it streams in.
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
//! list item. The model takes back only content at that edge. A later byte can turn text inside a
//! paragraph or heading into an inline construct. A setext underline turns the content of a
//! paragraph after a task list marker back into heading text, and a delimiter row turns the last
//! line of a paragraph into the header row of a table. Three parts of a block wait
//! until later text tells whether they belong to it. These are the line ending after a
//! paragraph's last line, blank lines after indented code, and a paragraph's opening lines while
//! they could still be link reference definitions, a task list marker or the header row of a
//! table. A label of a definition that takes long to arrive shows anyway, and goes again at the
//! `:` after it, because few long texts in brackets are labels.

use std::ops::Range;

use crate::definition::Definitions;
use crate::document::{Document, Record, RecordKind};
use crate::html::{self, Start as HtmlStart};
use crate::inline::{Inlines, Span, TEXT_LIMIT};
use crate::leaf::{self, Begin, CODE_INDENT, Context, Pending, Verdict};
use crate::math::{Closer, MathDelimiters, Opener, PendingCommand, SOURCE_LIMIT};
use crate::memory;
use crate::model::{
    Checkpoint, Cursor, DEPTH_LIMIT, Model, Run, at, count, next_stop, record, text,
};
use crate::reference::{self, Definition, References};
use crate::source::Source;
use crate::writer::RecordPosition;

/// The most digits that the number of an ordered list item may have.
const DIGIT_LIMIT: usize = 9;

/// The levels of records that a table adds below its container, which are the table, a row, a
/// cell, an inline record and a text segment.
const TABLE_LEVELS: usize = 5;

/// The levels of records that the line of a display formula may add below its container, which
/// are those of the paragraph that text after its closing delimiter starts, an inline record and
/// a text segment.
const DISPLAY_LEVELS: usize = 3;

/// The number of empty cells that short table rows may add to a document, unless the document has
/// more bytes up to the row, which then bound the cells instead.
const PADDING_FLOOR: usize = 10_000;

/// A streaming Markdown parser for callers that read the [`Document`] directly.
///
/// Keep one [`Source`] and one `Blocks` for the life of a document. After each [`Source::push`],
/// call [`advance`](Self::advance) to read the new text. After [`Source::finish`], call
/// [`finish`](Self::finish) once to settle the document. A caller that needs only the finished
/// document can skip every call to `advance`.
///
/// Use [`crate::Parser`] when the renderer needs a patch for each update. Reading the document
/// directly saves the work of keeping a second copy and writing patches.
#[derive(Clone, Debug)]
pub struct Blocks {
    model: Model,
    line: Line,
    /// The open quotes, lists and list items, from the outermost.
    stack: Vec<Container>,
    /// The open leaf block of the innermost container.
    open: Open,
    /// Whether the document nests deeper than records may, so that the rest of it shows as plain
    /// text.
    plain: bool,
    /// The link reference definitions that the document holds so far.
    references: References,
    /// The number of empty cells that short table rows added to the document so far.
    padded: usize,
    /// For `$$` and then `\[`, the offset before which a line that starts with the delimiter
    /// reads as text, because a display formula that one of them opened there fell back.
    text_before: [usize; 2],
    /// The start of a line whose display formula is known to close, while the lines from there
    /// are read again.
    closes: Option<usize>,
    /// What the open display formula asks the read loop to do before it reads on.
    redo: Option<Redo>,
}

/// Why the lines from the start of the open display formula's line are read again.
#[derive(Clone, Copy, Debug)]
enum Redo {
    /// The formula falls back, and its delimiter reads as text before this offset.
    FallBack(usize),
    /// The formula closed after it interrupted a paragraph or a table, which has to close before
    /// it.
    Close,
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
    started: Vec<ContainerStart>,
    stage: Stage,
    /// A thematic break or setext underline that the line can still be, which began at a marker
    /// that also starts a list item.
    rule: Option<Rule>,
    /// The delimiter row of a table that the line can still be, below the header row that the
    /// open paragraph's latest line would give.
    delimiter: Option<Delimiter>,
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
enum ContainerStart {
    /// A quote whose `>` sits at this offset.
    Quote(usize),
    /// A list item whose content starts `indent` columns after the content of its parent.
    Item { marker: ItemMarker, indent: usize },
}

/// The delimiter row of a table that a line can still be, read from the line's first byte.
///
/// Each cell holds at least one `-`, with an optional `:` on either side that sets the column's
/// alignment, and pipes separate the cells. A pipe may also start and end the row. A row of
/// only `-` marks is a setext underline instead, which the classifier finds first.
#[derive(Clone, Copy, Debug)]
struct Delimiter {
    /// The cells that a pipe ended.
    cells: usize,
    part: Part,
}

/// The part of a delimiter row that a byte falls in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The line's first byte, where a pipe starts the row.
    Start,
    /// Before the marks of a cell.
    Before,
    /// After the `:` that starts the marks of a cell.
    Colon,
    /// In the run of `-` of a cell.
    Dashes,
    /// After the `:` that ends the marks of a cell.
    Closed,
    /// After the marks of a cell.
    After,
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
    /// A row of the open table, which tracks the line itself.
    Row,
    /// A line of the content of a display formula or a math fence.
    Formula(Run),
    /// The rest of a line after a display formula's closing delimiter, whose bytes before this
    /// offset are spaces and tabs.
    After(usize),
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
        blanks: Vec<PendingBlankLine>,
    },
    Fenced {
        marker: u8,
        length: usize,
        indent: usize,
        /// The formula of a math fence.
        math: Option<Content>,
    },
    Html(u8),
    Table(Table),
    Display(Display),
}

/// A display formula that `$$` or `\[` opened.
#[derive(Clone, Debug)]
struct Display {
    opener: Opener,
    /// The columns of indentation before the opening delimiter, which each line of the content
    /// loses.
    indent: usize,
    closer: Closer,
    content: Content,
    /// What the parser held when the formula opened, which it restores when the formula falls
    /// back. A formula that is known to close holds nothing.
    suspended: Option<Box<Suspended>>,
}

/// The current line of a formula's content, which shows up to what the core holds back.
#[derive(Clone, Copy, Debug)]
struct Content {
    /// The first byte of the formula's opening delimiter.
    start: usize,
    hold: PendingCommand,
    /// The bytes of the line before this offset went through `hold`.
    read: usize,
}

/// The state of the parser at the start of a line whose display formula may still fall back.
#[derive(Clone, Debug)]
struct Suspended {
    line: usize,
    model: Checkpoint,
    stack: Vec<Container>,
    /// The paragraph or table that the formula interrupted, which goes on if the formula falls
    /// back.
    open: Open,
    padded: usize,
}

/// A table whose rows the next line may continue.
#[derive(Clone, Debug)]
struct Table {
    /// The alignment of each column, as the value of a cell record.
    alignments: Vec<u32>,
    /// The row of the current line, while it streams in.
    row: Option<Row>,
    /// The inline content of the open cell, which each cell restarts, so that the cells of the
    /// table share its buffers instead of growing their own.
    scanner: Inlines,
}

/// A row of a table, read up to the bytes of its line that have arrived.
///
/// Pipes that no backslash escapes split the line into cells. A pipe may start and end the row
/// without starting or ending a cell. The row shows once its first cell starts, so a line that
/// holds only a pipe is no row. Cells past the table's columns show nothing, and empty cells at
/// the end of the last cell fill a row that has fewer.
#[derive(Clone, Debug)]
struct Row {
    /// The row's first byte.
    first: usize,
    header: bool,
    /// The bytes before this offset went through the row.
    read: usize,
    /// Whether the byte at `read` follows an odd number of backslashes.
    escaped: bool,
    /// The cells that started, past the table's columns too.
    cells: usize,
    /// Where the next cell starts, before any of its bytes that is not a space or a tab arrived.
    next: usize,
    /// The open cell.
    cell: Option<Cell>,
    /// The end of the last cell that ended.
    end: usize,
}

/// The columns of a table and the inline content of its open cell, which a row borrows while it
/// reads a line.
struct Cells<'a> {
    /// The alignment of each column, as the value of a cell record.
    alignments: &'a [u32],
    /// The inline content of the open cell.
    scanner: &'a mut Inlines,
}

/// The open cell of a row.
#[derive(Clone, Debug)]
struct Cell {
    /// The end of the cell's inline content that arrived, before the spaces and tabs after it, or
    /// `None` when the table's scanner does not read the cell. A cell that holds only spaces and
    /// tabs has no inline content, and neither has a cell past the table's columns.
    content_end: Option<usize>,
}

/// A blank line after indented code, which shows once a code line follows it.
#[derive(Clone, Copy, Debug)]
struct PendingBlankLine {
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
    /// What brings the model back to before it showed the paragraph, while the model shows a long
    /// label of what could still be a definition.
    early: Option<ParagraphCheckpoint>,
    /// The first byte of each line before `last` that the model shows, because a table that
    /// takes `last` as its header row reads them again without it.
    starts: Vec<usize>,
    /// What `definitions` held when `last` started, while the paragraph could be a definition.
    before: Definitions,
    /// Whether a delimiter row can still turn the paragraph's latest line into the header row of
    /// a table, so that a first line that starts with `|` waits for the next line.
    ///
    /// The container must have room for a table. Once a delimiter row fails to match the cells
    /// of the line above it, no later line of the paragraph starts a table, as comrak 1.4.0 does
    /// (2026-12-13).
    table: bool,
    /// Whether a table took the paragraph's latest line, so that `\|` stands for `|` in the
    /// lines before it, as in the table's cells and as comrak 1.4.0 reads them (2026-12-13).
    split: bool,
    task: Task,
}

/// How the model was before it showed a paragraph that could still be a definition.
#[derive(Clone, Debug)]
struct ParagraphCheckpoint {
    model: Checkpoint,
    /// The number of open records, from the outermost, that grow to hold the paragraph's text
    /// while it hides.
    reach: usize,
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
    Marker {
        item: usize,
        start: usize,
    },
}

/// How much of a paragraph has arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParagraphProgress {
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
    /// Starts with an empty document.
    #[must_use]
    pub fn new() -> Self {
        Self::with_math(MathDelimiters::default())
    }

    /// Starts an empty document that reads the TeX delimiters in `math` as math.
    ///
    /// `$` and `\(` open an inline formula. `$$`, `\[` and a fenced code block whose info string
    /// is `math` open a display formula, which is a block of its own in any container.
    ///
    /// A blank line, the end of the container or the end of the document can come before the
    /// closing delimiter of a display formula that `$$` or `\[` opened. The formula then falls
    /// back. Its opening delimiter becomes text, or the escape of a bracket for `\[`, and its lines
    /// are read again as Markdown, so an unclosed `$$*x*` shows x in emphasis. `docs/Math.md`
    /// describes each rule, and `docs/PatchFormat.md` the records.
    #[must_use]
    pub fn with_math(math: MathDelimiters) -> Self {
        let mut model = Model::new();
        model.math = math;
        Self {
            model,
            line: Line::new(0, Stage::Open),
            stack: Vec::new(),
            open: Open::None,
            plain: false,
            references: References::default(),
            padded: 0,
            text_before: [0; 2],
            closes: None,
            redo: None,
        }
    }

    pub(crate) fn restart(&mut self) {
        *self = Self::with_math(self.model.math);
    }

    /// Returns the model of the document so far.
    #[must_use]
    pub fn document(&self) -> &Document {
        self.model.document()
    }

    /// Sets values 2 and 3 of each segment from `from` on to the width and the line endings of the
    /// text that it shows.
    pub(crate) fn measure_segments(&mut self, from: RecordPosition, source: &Source) {
        self.model.measure_segments(from, source);
    }

    /// Returns the bytes that the model and the state of the open blocks reserve on the heap.
    pub(crate) fn memory(&self) -> usize {
        self.model.memory()
            + self.references.memory()
            + memory::reserved(&self.line.started)
            + memory::reserved(&self.stack)
            + self.open.memory()
    }

    /// Returns and clears the position from which to check for changes since the last call.
    ///
    /// Every block before this position is unchanged. Within its block the position follows the
    /// rules of [`crate::Writer::write`], so the ancestors of an edited record can change too.
    /// Returns `None` if the model has no changes to report. When [`Document::plain_text_from`]
    /// is set, the plain text can still grow as the source grows.
    ///
    /// A renderer can keep the blocks before the change. Here the underline turns the second
    /// paragraph into a heading. The first paragraph stays in the cache.
    ///
    /// ```
    /// use rork_markdown_core::{Blocks, RecordKind, Source};
    ///
    /// fn update(blocks: &mut Blocks, cache: &mut Vec<RecordKind>) {
    ///     if let Some(from) = blocks.take_changed() {
    ///         cache.truncate(from.block);
    ///         for block in &blocks.document().blocks[from.block..] {
    ///             cache.push(block.records[0].kind);
    ///         }
    ///     }
    /// }
    ///
    /// let mut source = Source::new();
    /// let mut blocks = Blocks::new();
    /// let mut cache = Vec::new();
    /// source.push(b"First.\n\nSecond\n");
    /// blocks.advance(&source);
    /// update(&mut blocks, &mut cache);
    /// assert_eq!(cache, [RecordKind::Paragraph, RecordKind::Paragraph]);
    ///
    /// source.push(b"---");
    /// source.finish();
    /// blocks.finish(&source);
    /// update(&mut blocks, &mut cache);
    /// assert_eq!(cache, [RecordKind::Paragraph, RecordKind::Heading]);
    /// ```
    pub fn take_changed(&mut self) -> Option<RecordPosition> {
        self.model.take_changed()
    }

    /// Reads the text that the source gained since the last call.
    ///
    /// # Panics
    ///
    /// May panic if the source lost text or changed any text already read.
    pub fn advance(&mut self, source: &Source) {
        self.read_lines(source);
    }

    fn read_lines(&mut self, source: &Source) {
        let bytes = source.text().as_bytes();
        while !self.plain {
            let from = self.line.read;
            let Some(offset) = line_ending(&bytes[from..]) else {
                self.read(source, bytes.len());
                if self.redo() {
                    continue;
                }
                return;
            };
            let start = from + offset;
            let length = if bytes[start..].starts_with(b"\r\n") {
                2
            } else {
                1
            };
            self.read(source, start);
            if self.redo() {
                continue;
            }
            self.end_line(source, start..start + length);
            if self.redo() {
                continue;
            }
            self.begin_line(start + length);
        }
    }

    /// Goes back to the start of the open display formula's line when the formula asks for it,
    /// and returns whether the lines from there are read again.
    ///
    /// A formula that falls back turns its delimiter into text up to where it ended, so every
    /// line is read at most once more for each kind of delimiter. A formula that closed after it
    /// interrupted a paragraph is read once more, so that the paragraph closes before it.
    fn redo(&mut self) -> bool {
        let Some(redo) = self.redo.take() else {
            return false;
        };
        let Open::Display(display) = std::mem::replace(&mut self.open, Open::None) else {
            return false;
        };
        let Some(suspended) = display.suspended else {
            return false;
        };
        let Suspended {
            line,
            model,
            stack,
            open,
            padded,
        } = *suspended;
        self.model.rewind(&model);
        self.stack = stack;
        self.open = open;
        self.padded = padded;
        match redo {
            Redo::FallBack(before) => {
                self.text_before[display_kind(display.opener)] =
                    before.max(display.content.start + 1);
            }
            Redo::Close => self.closes = Some(line),
        }
        self.begin_line(line);
        true
    }

    /// Returns the delimiters that are math on the current line, which leaves out a display
    /// delimiter that has to read as text there.
    fn line_math(&self) -> MathDelimiters {
        let mut math = self.model.math;
        for (opener, delimiter) in [
            (Opener::DoubleDollar, MathDelimiters::DOUBLE_DOLLAR),
            (Opener::Bracket, MathDelimiters::BRACKETS),
        ] {
            if self.line.first < self.text_before[display_kind(opener)] {
                math = math.difference(delimiter);
            }
        }
        math
    }

    /// Ends the document, so that its last line ends and every open block closes.
    ///
    /// When a link looked up a label that only a later definition holds, the document is read again
    /// from its start with every definition known, and the model notes that every block may have
    /// changed.
    ///
    /// # Panics
    ///
    /// May panic if the source lost text or changed any text already read.
    pub fn finish(&mut self, source: &Source) {
        self.close_all(source);
        if self.references.defines_missed() {
            let mut references = std::mem::take(&mut self.references);
            references.restart();
            let strings = self.model.take_strings();
            self.restart();
            self.references = references;
            self.model.reuse_strings(strings);
            self.close_all(source);
        }
    }

    /// Reads the rest of the document and closes every open block.
    fn close_all(&mut self, source: &Source) {
        let end = source.text().len();
        loop {
            self.read_lines(source);
            if !self.plain && self.line.start < end {
                self.end_line(source, end..end);
                if self.redo() {
                    continue;
                }
                self.begin_line(end);
            }
            if matches!(&self.open, Open::Display(display) if display.suspended.is_some()) {
                self.redo = Some(Redo::FallBack(end));
                if self.redo() {
                    continue;
                }
            }
            break;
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
        } else if matches!(
            self.open,
            Open::Fenced { .. } | Open::Html(_) | Open::Display(_)
        ) {
            Stage::Leaf
        } else {
            Stage::Open
        }
    }

    /// Reads the current line up to `to`, which lies before its line ending.
    fn read(&mut self, source: &Source, to: usize) {
        let bytes = source.text().as_bytes();
        while self.line.read < to
            && !matches!(self.line.status, Status::Settled(_))
            && !self.plain
            && self.redo.is_none()
        {
            let at = self.line.read;
            self.line.read += 1;
            self.feed(source, bytes, at);
        }
        if self.plain || self.redo.is_some() {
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
            if self.line.delimiter.is_none()
                && let Status::Known(verdict) = self.line.status
            {
                self.apply(source, verdict);
                return;
            }
        }
        if let Some(delimiter) = &mut self.line.delimiter
            && !delimiter.step(byte)
        {
            self.line.delimiter = None;
            if self.line.rule.is_none()
                && let Status::Known(verdict) = self.line.status
            {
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
        if self.redo.is_some() {
            return;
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
                if end_column - self.line.base >= CODE_INDENT && !self.ends_display() {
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
            _ if self.ends_display() => Next::Done,
            _ => {
                self.line.stage = Stage::Open;
                Next::Again(column)
            }
        }
    }

    /// Ends a display formula that may still fall back once the line leaves one of the containers
    /// that hold it, and returns whether it did, so that the line is read again once the formula
    /// has fallen back.
    fn ends_display(&mut self) -> bool {
        let ends = matches!(&self.open, Open::Display(display) if display.suspended.is_some());
        if ends {
            self.redo = Some(Redo::FallBack(self.line.start));
        }
        ends
    }

    /// Reads a byte that is not a space or a tab where a new container may start.
    fn open_container(&mut self, at: usize, byte: u8, column: usize) -> Next {
        if column - self.line.base >= CODE_INDENT {
            self.line.stage = Stage::Leaf;
            return Next::Again(column);
        }
        match byte {
            b'>' => {
                self.line.started.push(ContainerStart::Quote(at));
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
                self.start_delimiter(&bytes[at..=at]);
                match leaf::begin(context, byte, self.line.first_column, self.line_math()) {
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
        self.start_delimiter(&bytes[offset..to]);
        let context = self.context();
        match leaf::begin(
            context,
            bytes[offset],
            self.line.first_column,
            self.line_math(),
        ) {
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
        self.line.started.push(ContainerStart::Item {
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

    /// Starts reading the leaf block of the line as a delimiter row, from its first byte up to the
    /// end of `bytes`, when the line continues the open paragraph and could add a table to it.
    fn start_delimiter(&mut self, bytes: &[u8]) {
        if !self.line.started.is_empty()
            || self.line.matched < self.stack.len()
            || self.line.first_column >= CODE_INDENT
            || !matches!(&self.open, Open::Paragraph(paragraph) if paragraph.table)
        {
            return;
        }
        let mut delimiter = Delimiter {
            cells: 0,
            part: Part::Start,
        };
        if bytes.iter().all(|&byte| delimiter.step(byte)) {
            self.line.delimiter = Some(delimiter);
        }
    }

    /// Returns whether a table fits below the innermost container without nesting deeper than
    /// records may.
    fn fits_table(&self) -> bool {
        self.stack.len() + TABLE_LEVELS <= DEPTH_LIMIT + 1
    }

    /// Applies a leaf kind that the classifier found, unless a thematic break can still take the
    /// line.
    fn settle(&mut self, source: &Source, verdict: Verdict) {
        if self.line.rule.is_some()
            || (matches!(verdict, Verdict::Text) && self.line.delimiter.is_some())
        {
            self.line.status = Status::Known(verdict);
        } else {
            self.apply(source, verdict);
        }
    }

    /// Applies what a line settles as before its end, and lets the model show it.
    fn apply(&mut self, source: &Source, verdict: Verdict) {
        if let Verdict::Display(opener) = verdict {
            return self.open_display(source, opener);
        }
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
                (Verdict::Text, Open::Paragraph(_) | Open::Table(_))
                    | (Verdict::Code, Open::Indented { .. } | Open::Fenced { .. })
                    | (Verdict::Html, Open::Html(_))
                    | (Verdict::Formula, Open::Display(_))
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
                    Role::Text
                } else if let Open::Table(table) = &mut self.open {
                    table.row = Some(Row::new(first, false));
                    Role::Row
                } else {
                    self.close_leaf(source);
                    self.open_paragraph(first);
                    Role::Text
                }
            }
            Verdict::Heading(level) => {
                self.close_leaf(source);
                let mut root = record(RecordKind::Heading, at(source, first), at(source, first));
                root.values[0] = count(level);
                self.model.open(root);
                self.open = Open::Heading(None);
                Role::Heading {
                    closing: Closing::default(),
                    read: first + level,
                }
            }
            Verdict::Code => {
                let start = self.code_line(source);
                if let Open::Fenced {
                    math: Some(content),
                    ..
                } = &mut self.open
                {
                    content.line(start);
                    Role::Formula(Run::new(start))
                } else {
                    Role::Lines(Run::new(start))
                }
            }
            Verdict::Formula => Role::Formula(Run::new(self.formula_line(source))),
            Verdict::HtmlStart(kind) => {
                self.close_leaf(source);
                let start = at(source, content.offset);
                self.model.open(record(RecordKind::Html, start, start));
                self.open = Open::Html(kind);
                Role::Lines(Run::new(self.model.strip(source, content, content.column)))
            }
            Verdict::Html => {
                Role::Lines(Run::new(self.model.strip(source, content, content.column)))
            }
            Verdict::Display(_) => return,
        };
        self.line.status = Status::Settled(role);
    }

    /// Opens a display formula whose opening delimiter starts the line.
    ///
    /// Unless the formula is known to close, the parser keeps what it needs to read the line
    /// again as text. An open paragraph or table that the line would continue as text waits
    /// instead of closing, because a formula that falls back lets that block go on, and any other
    /// leaf block closes, because the line ends it either way.
    fn open_display(&mut self, source: &Source, opener: Opener) {
        let known = self
            .closes
            .take_if(|line| *line == self.line.start)
            .is_some();
        let kept = self.line.started.len();
        if self.depth_after(kept).1 + DISPLAY_LEVELS > DEPTH_LIMIT + 1 {
            self.plain_text(source);
            return;
        }
        let resumes = self.line.started.is_empty()
            && match self.open {
                Open::Paragraph(_) => true,
                Open::Table(_) => self.line.matched == self.stack.len(),
                _ => false,
            };
        if !known && !resumes {
            self.close_leaf(source);
        }
        let suspended = (!known).then(|| {
            Box::new(Suspended {
                line: self.line.start,
                model: self.model.checkpoint(),
                stack: self.stack.clone(),
                open: std::mem::replace(&mut self.open, Open::None),
                padded: self.padded,
            })
        });
        if suspended.is_some() {
            self.model.close(self.stack.len());
        }
        if !self.enter(source, kept, DISPLAY_LEVELS, Child::Block, false) {
            return;
        }
        self.close_leaf(source);
        let first = self.line.first;
        let mut root = record(RecordKind::Math, at(source, first), at(source, first + 2));
        root.flags = 1;
        root.values[0] = opener as u32;
        self.model.open(root);
        let start = first + 2;
        self.open = Open::Display(Display {
            opener,
            indent: self.line.first_column,
            closer: Closer::new(opener),
            content: Content {
                start: first,
                hold: PendingCommand::new(),
                read: start,
            },
            suspended,
        });
        self.line.status = Status::Settled(Role::Formula(Run::new(start)));
    }

    /// Starts a line of the open display formula's content and returns where it starts.
    fn formula_line(&mut self, source: &Source) -> usize {
        let cursor = self.line.content;
        let Open::Display(display) = &mut self.open else {
            return cursor.offset;
        };
        let start = self
            .model
            .strip(source, cursor, cursor.column + display.indent);
        display.closer.line();
        display.content.line(start);
        start
    }

    /// Closes the open display formula at its closing delimiter, which starts at `closer`, and
    /// reads the rest of its line up to `to`.
    fn close_display(&mut self, source: &Source, closer: usize, to: usize) {
        let Open::Display(display) = &self.open else {
            return;
        };
        if let Some(suspended) = &display.suspended
            && !matches!(suspended.open, Open::None)
        {
            self.redo = Some(Redo::Close);
            return;
        }
        let depth = self.stack.len();
        self.model.change(depth, |root| root.flags &= !1);
        self.model.raise(at(source, closer + 2));
        self.model.close(depth);
        self.open = Open::None;
        self.line.status = Status::Settled(Role::After(closer + 2));
        self.after_display(source, to);
    }

    /// Reads the rest of a line after a display formula's closing delimiter up to `to`, and
    /// starts a paragraph at its first byte that is not a space or a tab.
    fn after_display(&mut self, source: &Source, to: usize) {
        let Status::Settled(Role::After(read)) = self.line.status else {
            return;
        };
        let bytes = source.text().as_bytes();
        let Some(offset) = bytes[read.min(to)..to]
            .iter()
            .position(|&byte| byte != b' ' && byte != b'\t')
        else {
            self.line.status = Status::Settled(Role::After(read.max(to)));
            return;
        };
        self.open_paragraph(read + offset);
        self.line.status = Status::Settled(Role::Text);
        self.extend(source, to);
    }

    /// Opens a paragraph whose first line starts at `first`.
    fn open_paragraph(&mut self, first: usize) {
        let task = self.task_item();
        let table = self.fits_table();
        self.open = Open::Paragraph(Paragraph::new(first, task, table));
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

    /// Returns how many of the open containers the line keeps, and the depth below the
    /// containers that it keeps and the first `kept` of those it starts.
    fn depth_after(&self, kept: usize) -> (usize, usize) {
        let matched = self.line.matched;
        let reuse = kept > 0
            && matches!(
                (self.line.started.first(), self.stack.get(matched)),
                (
                    Some(ContainerStart::Item { marker, .. }),
                    Some(Container { frame: Frame::List(list), .. })
                ) if marker.marker == *list
            );
        let keep = matched + usize::from(reuse);
        let added: usize = self.line.started[..kept]
            .iter()
            .enumerate()
            .map(|(index, started)| match started {
                ContainerStart::Item { .. } if !(index == 0 && reuse) => 2,
                _ => 1,
            })
            .sum();
        (keep, keep + added)
    }

    /// Closes the containers that the line does not continue and opens the first `kept` of the
    /// containers that it starts.
    ///
    /// `below` counts the levels of records that the line adds under those containers, and `child`
    /// says what it adds to the innermost one. `blank` says that nothing follows the markers of the
    /// containers that it starts. Returns false when the records would nest deeper than the model
    /// allows, once the rest of the document shows as plain text.
    fn enter(
        &mut self,
        source: &Source,
        kept: usize,
        below: usize,
        child: Child,
        blank: bool,
    ) -> bool {
        let (keep, depth) = self.depth_after(kept);
        if depth + below > DEPTH_LIMIT + 1 {
            self.plain_text(source);
            return false;
        }
        let reuse = keep > self.line.matched;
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
                ContainerStart::Quote(offset) => {
                    self.model.open(record(
                        RecordKind::Quote,
                        at(source, offset),
                        at(source, offset + 1),
                    ));
                    self.stack.push(Container::new(Frame::Quote));
                }
                ContainerStart::Item { marker, indent } => {
                    let start = at(source, marker.offset);
                    let end = at(source, marker.end);
                    if !(index == 0 && reuse) {
                        let mut list = record(RecordKind::List, start, end);
                        if let Marker::Ordered(delimiter) = marker.marker {
                            list.flags = 1;
                            list.values = [marker.number, u32::from(delimiter), 0, 0];
                        }
                        self.model.open(list);
                        self.stack.push(Container::new(Frame::List(marker.marker)));
                    }
                    self.model.open(record(RecordKind::Item, start, end));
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

    /// Closes every block and shows the rest of the document from the current line on as plain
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
                self.model.open(record(RecordKind::Code, start, start));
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
        let depth = self.stack.len();
        let mut revealed = false;
        let mut closer = None;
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
                        .feed(model, source, references, content.end, to);
                }
                model.raise(at(source, to));
            }
            Role::Lines(run) => show_line(model, source, run, to),
            Role::Row => {
                if let Open::Table(table) = open
                    && let Some(row) = &mut table.row
                {
                    let mut cells = Cells {
                        alignments: &table.alignments,
                        scanner: &mut table.scanner,
                    };
                    row.feed(model, source, references, &mut cells, depth, to);
                }
            }
            Role::Formula(run) => closer = show_formula(model, source, open, run, to),
            Role::After(_) => {}
        }
        if revealed {
            self.add_child();
        }
        if let Some(closer) = closer {
            self.close_display(source, closer, to);
        } else if let Status::Settled(Role::After(_)) = self.line.status {
            self.after_display(source, to);
        }
    }

    /// Ends the current line at its line ending, which is empty at the end of the document.
    fn end_line(&mut self, source: &Source, ending: Range<usize>) {
        if self.plain {
            return;
        }
        if !matches!(self.line.status, Status::Settled(_)) && !self.settle_line(source, &ending) {
            return;
        }
        if !self.close_at_line_end(source, ending.start) {
            return;
        }
        let mut revealed = false;
        let mut empty = None;
        let depth = self.stack.len();
        let Self {
            model,
            line,
            open,
            stack,
            references,
            padded,
            ..
        } = self;
        match &mut line.status {
            Status::Settled(Role::Row) => {
                if let Open::Table(table) = open
                    && let Some(mut row) = table.row.take()
                    && !row.end(
                        model,
                        source,
                        references,
                        &mut Cells {
                            alignments: &table.alignments,
                            scanner: &mut table.scanner,
                        },
                        depth,
                        padded,
                    )
                {
                    empty = Some(row.first);
                }
            }
            Status::Settled(Role::Text) => {
                if let Open::Paragraph(paragraph) = open {
                    paragraph.last.ending_end = ending.end;
                    if !paragraph.shown() && paragraph.definitions.is_done() {
                        let counted = paragraph.counts();
                        paragraph.reveal(model, source, references, ParagraphProgress::Line);
                        revealed = !counted && paragraph.counts();
                    }
                    if let Some(inlines) = &mut paragraph.inlines {
                        inlines.end_line(model, source, references);
                    }
                }
            }
            Status::Settled(Role::Formula(run)) => {
                if !matches!(open, Open::Display(display) if display.holds_only_opener(ending.start))
                {
                    show_line(model, source, run, ending.end);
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
        if let Some(first) = empty {
            self.close_leaf(source);
            self.open_paragraph(first);
            self.line.status = Status::Settled(Role::Text);
            self.extend(source, ending.start);
            self.end_line(source, ending);
        }
    }

    /// Closes the open display formula when its closing delimiter ends the line at `line_end`,
    /// and returns false when the lines from the start of the formula's line are read again.
    fn close_at_line_end(&mut self, source: &Source, line_end: usize) -> bool {
        if let Open::Display(display) = &mut self.open
            && let Status::Settled(Role::Formula(run)) = &mut self.line.status
            && let Some(closer) = display.closer.end()
        {
            show_line(&mut self.model, source, run, closer);
            self.close_display(source, closer, line_end);
        }
        self.redo.is_none()
    }

    /// Settles the current line, which did not settle before its line ending, and returns false
    /// when the line stays unsettled or the open display formula falls back.
    fn settle_line(&mut self, source: &Source, ending: &Range<usize>) -> bool {
        if matches!(&self.open, Open::Display(display) if display.suspended.is_some()) {
            self.redo = Some(Redo::FallBack(self.line.start));
            return false;
        }
        if !self.resolve_line(source, ending.clone())
            || !matches!(self.line.status, Status::Settled(_))
        {
            return false;
        }
        self.extend(source, ending.start);
        self.redo.is_none()
    }

    /// Turns the open paragraph into a paragraph of the lines before its latest one and a table,
    /// which takes that line as its header row, under a delimiter row of `columns` cells that
    /// ends at `end`.
    ///
    /// Returns false when the header row has another number of cells, which keeps any later line
    /// of the paragraph from starting a table, or when the table would nest deeper than records
    /// may.
    fn table(&mut self, source: &Source, columns: usize, end: usize) -> bool {
        let bytes = source.text().as_bytes();
        let Open::Paragraph(paragraph) = &mut self.open else {
            return false;
        };
        let header = paragraph.last;
        if !paragraph.table || count_cells(bytes, header.first, header.end) != columns {
            paragraph.table = false;
            return false;
        }
        let Open::Paragraph(mut paragraph) = std::mem::replace(&mut self.open, Open::None) else {
            return false;
        };
        let depth = self.stack.len();
        let counted = paragraph.counts();
        paragraph.end_before_last(&mut self.model, source, &mut self.references, depth);
        if !counted && paragraph.counts() {
            self.add_child();
        }
        if let Some(inlines) = &mut paragraph.inlines {
            inlines.finish(&mut self.model, source, &mut self.references);
            self.model.close(depth);
        }
        self.add_child();
        let start = at(source, header.first);
        let mut root = record(RecordKind::Table, start, start);
        root.values[0] = count(columns);
        self.model.open(root);
        let alignments = alignments(bytes, self.line.first, end);
        let mut scanner = Inlines::table(header.first);
        let mut row = Row::new(header.first, true);
        let mut cells = Cells {
            alignments: &alignments,
            scanner: &mut scanner,
        };
        row.feed(
            &mut self.model,
            source,
            &mut self.references,
            &mut cells,
            depth,
            header.end,
        );
        row.end(
            &mut self.model,
            source,
            &mut self.references,
            &mut cells,
            depth,
            &mut self.padded,
        );
        self.references.settle();
        self.model.raise(at(source, end));
        self.open = Open::Table(Table {
            alignments,
            row: None,
            scanner,
        });
        true
    }

    /// Decides what a line is when its line ending arrives before its structure settled.
    ///
    /// Returns false when the line is done, so that nothing of it is left to show.
    fn resolve_line(&mut self, source: &Source, ending: Range<usize>) -> bool {
        let delimiter = self.line.delimiter.take();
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
                if let Some(columns) = delimiter.and_then(Delimiter::columns)
                    && self.table(source, columns, ending.start)
                {
                    return false;
                }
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
                self.close_leaf(source);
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
        if let [ContainerStart::Item { marker, .. }] = self.line.started[..]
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
                Pending::Dollars(2) => Ending::Settle(Verdict::Display(Opener::DoubleDollar)),
                Pending::Fence { .. }
                | Pending::Marks { .. }
                | Pending::Dollars(_)
                | Pending::Backslash => Ending::Settle(Verdict::Text),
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
            blanks.push(PendingBlankLine {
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
                Open::Html(_) | Open::Table(_) => {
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
            RecordKind::ThematicBreak,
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
        let info = unescape(source.text()[first + length..end].trim_matches([' ', '\t']));
        let math = self.model.math.contains(MathDelimiters::FENCE) && info == "math";
        let mut root = record(
            if math {
                RecordKind::Math
            } else {
                RecordKind::Code
            },
            at(source, first),
            at(source, end),
        );
        root.flags = 1;
        root.values[0] = if math {
            Opener::Fence as u32
        } else {
            self.model.intern(&info)
        };
        self.model.open(root);
        self.open = Open::Fenced {
            marker,
            length,
            indent: self.line.first_column,
            math: math.then_some(Content {
                start: first,
                hold: PendingCommand::new(),
                read: end,
            }),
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
        paragraph.settle(&mut self.model, source, &mut self.references);
        let shown = paragraph.shown();
        if let Some(inlines) = &mut paragraph.inlines {
            inlines.finish(&mut self.model, source, &mut self.references);
        }
        self.references.settle();
        self.open = Open::None;
        if !counted && shown {
            self.add_child();
        }
        if shown {
            let depth = self.stack.len();
            self.model.change(depth, |root| {
                root.kind = RecordKind::Heading;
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
        let mut revealed = false;
        match &mut self.open {
            Open::Paragraph(paragraph) => {
                let counted = paragraph.counts();
                paragraph.settle(&mut self.model, source, &mut self.references);
                revealed = !counted && paragraph.counts();
                if let Some(inlines) = &mut paragraph.inlines {
                    inlines.finish(&mut self.model, source, &mut self.references);
                }
                self.references.settle();
                shown = paragraph.counts();
            }
            Open::Heading(Some(inlines)) => {
                inlines.finish(&mut self.model, source, &mut self.references);
            }
            Open::Table(Table {
                alignments,
                row: Some(row),
                scanner,
            }) => {
                let depth = self.stack.len();
                row.end(
                    &mut self.model,
                    source,
                    &mut self.references,
                    &mut Cells {
                        alignments,
                        scanner,
                    },
                    depth,
                    &mut self.padded,
                );
            }
            Open::Display(_) | Open::Fenced { math: Some(_), .. } => {
                self.model.change(self.stack.len(), |root| root.flags &= !1);
            }
            _ => {}
        }
        self.open = Open::None;
        if revealed {
            self.add_child();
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
            delimiter: None,
            first: start,
            first_column: 0,
            status: Status::Blank,
        }
    }
}

impl Delimiter {
    /// Reads one more byte of the line and returns whether the line can still be a delimiter row.
    fn step(&mut self, byte: u8) -> bool {
        let space = byte == b' ' || byte == b'\t';
        self.part = match (self.part, byte) {
            (Part::Start, b'|') => Part::Before,
            (Part::Before, _) if space => Part::Before,
            (Part::Start | Part::Before, b':') => Part::Colon,
            (Part::Start | Part::Before | Part::Colon | Part::Dashes, b'-') => Part::Dashes,
            (Part::Dashes, b':') => Part::Closed,
            (Part::Dashes | Part::Closed | Part::After, _) if space => Part::After,
            (Part::Dashes | Part::Closed | Part::After, b'|') => {
                self.cells += 1;
                Part::Before
            }
            _ => return false,
        };
        true
    }

    /// Returns the number of columns once the line has ended, or `None` when the line is not a
    /// delimiter row.
    fn columns(self) -> Option<usize> {
        match self.part {
            Part::Dashes | Part::Closed | Part::After => Some(self.cells + 1),
            Part::Before if self.cells > 0 => Some(self.cells),
            _ => None,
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
    /// Returns the bytes that the block's state reserves on the heap.
    fn memory(&self) -> usize {
        match self {
            Self::Paragraph(paragraph) => {
                memory::reserved(&paragraph.hidden)
                    + paragraph.inlines.as_ref().map_or(0, Inlines::memory)
                    + memory::reserved(&paragraph.starts)
                    + paragraph
                        .early
                        .as_ref()
                        .map_or(0, |early| early.model.memory())
            }
            Self::Heading(inlines) => inlines.as_ref().map_or(0, Inlines::memory),
            Self::Indented { blanks } => memory::reserved(blanks),
            Self::Table(table) => memory::reserved(&table.alignments) + table.scanner.memory(),
            Self::Display(Display {
                suspended: Some(suspended),
                ..
            }) => {
                size_of::<Suspended>()
                    + suspended.model.memory()
                    + memory::reserved(&suspended.stack)
                    + suspended.open.memory()
            }
            _ => 0,
        }
    }

    fn context(&self) -> Context {
        match self {
            Self::None | Self::Heading(_) | Self::Table(_) => Context::None,
            Self::Paragraph(_) => Context::Paragraph,
            Self::Indented { .. } => Context::Indented,
            Self::Fenced { marker, length, .. } => Context::Fenced {
                marker: *marker,
                length: *length,
            },
            Self::Html(kind) => Context::Html(*kind),
            Self::Display(_) => Context::Display,
        }
    }
}

impl Display {
    /// Returns whether the line that ends at `line_end` holds only the opening delimiter.
    const fn holds_only_opener(&self, line_end: usize) -> bool {
        self.content.start + 2 == line_end
    }
}

impl Content {
    /// Starts a line of the content at `start`.
    fn line(&mut self, start: usize) {
        self.hold = PendingCommand::new();
        self.read = start;
    }

    /// Reads the line's bytes up to `to` and returns where the part that shows ends, before
    /// what the core holds back and before `partial`, the start of a closing delimiter that the
    /// next byte may complete.
    fn read(&mut self, source: &Source, to: usize, partial: Option<usize>) -> usize {
        let bytes = source.text().as_bytes();
        while self.read < to {
            self.hold.step(bytes[self.read], self.read);
            self.read += 1;
        }
        let held = (source.utf16_offset(to) - source.utf16_offset(self.start) <= SOURCE_LIMIT)
            .then(|| self.hold.start())
            .flatten();
        [held, partial].into_iter().flatten().fold(to, usize::min)
    }
}

/// Returns the index of a display delimiter in [`Blocks::text_before`].
const fn display_kind(opener: Opener) -> usize {
    match opener {
        Opener::Bracket => 1,
        _ => 0,
    }
}

/// Shows the line of a formula's content up to `to`, and returns where the closing delimiter of
/// a display formula starts once it arrives.
fn show_formula(
    model: &mut Model,
    source: &Source,
    open: &mut Open,
    run: &mut Run,
    to: usize,
) -> Option<usize> {
    let bytes = source.text().as_bytes();
    let end = match open {
        Open::Display(display) => {
            let mut read = display.content.read;
            while read < to {
                if let Some(closer) = display.closer.step(bytes[read], read) {
                    display.content.read(source, closer, None);
                    show_line(model, source, run, closer);
                    return Some(closer);
                }
                read += 1;
            }
            let partial = display.closer.partial(to);
            display.content.read(source, to, partial)
        }
        Open::Fenced {
            math: Some(content),
            ..
        } => content.read(source, to, None),
        _ => to,
    };
    show_line(model, source, run, end);
    model.raise(at(source, to));
    None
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
    /// first block of the list item at depth `item`, in a container with room for a table when
    /// `table` says so.
    fn new(first: usize, item: Option<usize>, table: bool) -> Self {
        Self {
            definitions: Definitions::new(),
            hidden: Vec::new(),
            dropped: 0,
            last: span(first),
            read: first,
            inlines: None,
            starts: Vec::new(),
            before: Definitions::new(),
            table,
            split: false,
            early: None,
            task: item.map_or(Task::No, |item| Task::Maybe { item }),
        }
    }

    /// Returns whether the model shows the paragraph, which it does once the paragraph holds a
    /// line that is not a link reference definition, or a label that takes long to arrive.
    fn shown(&self) -> bool {
        self.inlines.is_some()
    }

    /// Returns whether the paragraph counts as a block of its container, which it does once it
    /// holds a line that is not a definition or once it starts with a task list marker.
    fn counts(&self) -> bool {
        self.shown() && self.early.is_none() || matches!(self.task, Task::Marker { .. })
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
        self.definitions.line_break();
        if let Some(inlines) = &mut self.inlines {
            inlines.line_break(model, source, references, previous, first);
            self.starts.push(previous.first);
        } else {
            self.hidden.push(previous);
            let defined = self.definitions.defined().saturating_sub(self.dropped);
            let defined = defined.min(self.hidden.len());
            define(source, references, &self.hidden[..defined]);
            self.hidden.drain(..defined);
            self.dropped += defined;
        }
        self.before = self.definitions;
        self.last = span(first);
        self.read = first;
    }

    /// Reads the latest line up to `to` and lets the model show it.
    ///
    /// While the paragraph is hidden, the outermost `reach` open records still grow to hold its
    /// text.
    ///
    /// A long label shows until the `:` after it arrives. The model then goes back to before it
    /// showed the paragraph, so that nothing in it depends on how the text arrived. The label
    /// holds no brackets, so none of the text that showed looked up a definition.
    fn extend(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        to: usize,
        mut reach: usize,
    ) {
        let bytes = source.text().as_bytes();
        let new = &bytes[self.read..to];
        if let Some(last) = new.iter().rposition(|&byte| byte != b' ' && byte != b'\t') {
            self.last.content_end = self.read + last + 1;
        }
        self.last.end = to;
        self.last.ending_end = to;
        if !self.shown() || self.early.is_some() {
            self.definitions.feed(new);
            if self.definitions.is_done() {
                self.early = None;
                if !self.shown() {
                    self.reveal(model, source, references, ParagraphProgress::Part);
                }
            } else if self.definitions.ends_in_label_past(TEXT_LIMIT) {
                if !self.shown() {
                    self.early = Some(ParagraphCheckpoint {
                        model: model.checkpoint(),
                        reach,
                    });
                    self.reveal(model, source, references, ParagraphProgress::Part);
                }
            } else if let Some(early) = self.early.take() {
                self.hide(source);
                model.rewind(&early.model);
                reach = early.reach;
            }
        }
        self.read = to;
        if let Some(inlines) = &mut self.inlines {
            inlines.feed(model, source, references, self.last.content_end, to);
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
        arrived: ParagraphProgress,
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
                    let start = at(source, line.first);
                    model.change(item, |record| {
                        record.flags |= 1 | u16::from(checked) << 1;
                        record.values[0] = start;
                    });
                    self.task = Task::Marker {
                        item,
                        start: line.first,
                    };
                }
                Decision::Task(_) | Decision::Text if self.definitions.is_done() => {
                    self.task = Task::No;
                }
                Decision::Task(_) | Decision::Text => {}
            }
        }
        if self.table && !later && arrived != ParagraphProgress::All && bytes[line.first] == b'|' {
            return;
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
        references.track();
        model.open(record(
            RecordKind::Paragraph,
            at(source, start),
            at(source, self.last.end),
        ));
        let inlines = self.inlines.insert(if self.split {
            Inlines::table(start)
        } else {
            Inlines::new(start)
        });
        let starts = self
            .hidden
            .iter()
            .skip(1)
            .map(|line| line.first)
            .chain([self.last.first]);
        for (&line, next) in self.hidden.iter().zip(starts) {
            inlines.feed(model, source, references, line.content_end, line.end);
            inlines.line_break(model, source, references, line, next);
        }
        inlines.feed(
            model,
            source,
            references,
            self.last.content_end,
            self.last.end,
        );
        self.starts
            .extend(self.hidden.drain(..).map(|line| line.first));
    }

    /// Settles which of the paragraph's lines are definitions, and shows the other lines.
    fn settle(&mut self, model: &mut Model, source: &Source, references: &mut References) {
        self.definitions.finish();
        self.early = None;
        if !self.shown() {
            self.reveal(model, source, references, ParagraphProgress::All);
        }
    }

    /// Drops the paragraph's record, which the model shows, and hides its lines again.
    ///
    /// The links in its lines may take over the copies of definitions that they made, once the
    /// model reads the lines again, until the caller settles `references`.
    fn retract(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        depth: usize,
    ) {
        if self.shown() {
            self.hide(source);
            model.drop_open(depth);
            references.take_back();
        }
    }

    /// Hides the paragraph's lines again, whose record the caller takes out of the model.
    fn hide(&mut self, source: &Source) {
        let bytes = source.text().as_bytes();
        self.inlines = None;
        self.hidden = self
            .starts
            .drain(..)
            .map(|first| line_span(bytes, first))
            .collect();
    }

    /// Ends the paragraph before its latest line, which a table takes as its header row, for a
    /// paragraph whose record would sit at `depth`.
    ///
    /// The lines before it show again as a paragraph of their own, if any of them is not a
    /// definition. When the latest line is the paragraph's first, a task list marker on it turns
    /// into text of the header row. The caller settles `references` once the table has read that
    /// row.
    fn end_before_last(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        depth: usize,
    ) {
        if !self.shown() || self.early.take().is_some() {
            self.definitions = self.before;
        }
        self.retract(model, source, references, depth);
        if let Some(previous) = self.hidden.pop() {
            self.last = previous;
            self.split = true;
            self.definitions.finish();
            self.reveal(model, source, references, ParagraphProgress::All);
        } else {
            if let Task::Marker { item, .. } = self.task {
                model.change(item, clear_task);
            }
            self.task = Task::No;
        }
    }

    /// Turns a task list marker back into text, as a setext underline needs, and makes its item
    /// one without a task.
    ///
    /// When the paragraph shows already, its record goes and opens again at the marker, so that
    /// the model reads its lines once more from there. The caller settles `references` once the
    /// paragraph's inline content finishes.
    fn cancel_task(&mut self, model: &mut Model, source: &Source, references: &mut References) {
        let Task::Marker { item, start } = std::mem::replace(&mut self.task, Task::No) else {
            return;
        };
        model.change(item, clear_task);
        if self.shown() {
            self.retract(model, source, references, item + 1);
            self.show(model, source, references, start);
        }
    }
}

/// The length of a task list marker, such as `[x]`.
const MARKER: usize = 3;

/// Takes the task flags and the place of the marker out of an item's record.
fn clear_task(item: &mut Record) {
    item.flags &= !3;
    item.values[0] = 0;
}

/// Reads what the first line of a paragraph after its definitions says about a task list marker,
/// where `later` says that a later line joins the paragraph.
fn decide(bytes: &[u8], line: Span, later: bool, arrived: ParagraphProgress) -> Decision {
    let text = &bytes[line.first..line.end];
    let ended = later || arrived != ParagraphProgress::Part;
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
        Some(b'\\') if arrived == ParagraphProgress::All => Decision::Text,
        Some(b'\\') => Decision::Wait,
        Some(_) => Decision::Task(checked),
        None if text.len() == MARKER && ended => Decision::Task(checked),
        None if ended => Decision::Text,
        None => Decision::Wait,
    }
}

impl Row {
    /// Starts a row at the first byte of its line.
    fn new(first: usize, header: bool) -> Self {
        Self {
            first,
            header,
            read: first,
            escaped: false,
            cells: 0,
            next: first,
            cell: None,
            end: first,
        }
    }

    /// Reads the row's line up to `to` and lets the model show it, in a table at `depth` whose
    /// column alignments and shared inline scanner `cells` lends.
    fn feed(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        cells: &mut Cells<'_>,
        depth: usize,
        to: usize,
    ) {
        let bytes = source.text().as_bytes();
        while self.read < to {
            let mut pipe = None;
            let mut at = self.read;
            while at < to {
                let byte = bytes[at];
                if byte == b'|' && !self.escaped {
                    pipe = Some(at);
                    break;
                }
                self.escaped = byte == b'\\' && !self.escaped;
                at += 1;
            }
            let end = pipe.unwrap_or(to);
            self.content(model, source, references, cells, end);
            let Some(pipe) = pipe else {
                break;
            };
            if self.cells > 0 || self.cell.is_some() || pipe != self.first {
                if self.cell.is_none() {
                    self.start_cell(model, source, cells, None);
                }
                self.end_cell(model, source, references, cells.scanner, depth, pipe);
            }
            self.next = pipe + 1;
            self.read = pipe + 1;
        }
    }

    /// Reads the bytes of the current cell from `read` up to `end`, before which no pipe splits
    /// the row.
    fn content(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        cells: &mut Cells<'_>,
        end: usize,
    ) {
        let bytes = source.text().as_bytes();
        let text = &bytes[self.read..end];
        let last = text.iter().rposition(|&byte| byte != b' ' && byte != b'\t');
        if self.cell.is_none()
            && let Some(first) = text.iter().position(|&byte| byte != b' ' && byte != b'\t')
        {
            self.start_cell(model, source, cells, Some(self.read + first));
        }
        if let Some(Cell {
            content_end: Some(content_end),
        }) = &mut self.cell
        {
            if let Some(last) = last {
                *content_end = self.read + last + 1;
            }
            cells
                .scanner
                .feed(model, source, references, *content_end, end);
        }
        self.read = end;
        if self.cells > 0 {
            model.raise(at(source, end));
        }
    }

    /// Opens the next cell, whose inline content starts at `content` when it has any, along with
    /// the row's record when the cell is the row's first.
    fn start_cell(
        &mut self,
        model: &mut Model,
        source: &Source,
        cells: &mut Cells<'_>,
        content: Option<usize>,
    ) {
        if self.cells == 0 {
            let mut row = record(
                RecordKind::Row,
                at(source, self.first),
                at(source, self.first),
            );
            row.flags = u16::from(self.header);
            model.open(row);
        }
        let column = self.cells;
        self.cells += 1;
        let Some(&alignment) = cells.alignments.get(column) else {
            self.cell = Some(Cell { content_end: None });
            return;
        };
        let start = at(source, self.next);
        let mut cell = record(RecordKind::Cell, start, start);
        cell.values[0] = alignment;
        model.open(cell);
        if let Some(content) = content {
            cells.scanner.restart(content);
        }
        self.cell = Some(Cell {
            content_end: content,
        });
    }

    /// Ends the open cell at `end`.
    fn end_cell(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        scanner: &mut Inlines,
        depth: usize,
        end: usize,
    ) {
        let Some(cell) = self.cell.take() else {
            return;
        };
        if cell.content_end.is_some() {
            scanner.finish(model, source, references);
        }
        model.raise(at(source, end));
        model.close(depth + 2);
        self.end = end;
    }

    /// Ends the row at the end of its line, which fills it with empty cells up to the table's
    /// columns.
    ///
    /// `padded` counts the empty cells that rows added to the document so far. They stay within the
    /// bytes of the document up to the row, or within [`PADDING_FLOOR`] when that is more, so that
    /// many short rows under many columns cannot make the records grow faster than the document. A
    /// short row that would go past that bound keeps only its own cells. Returns false when the row
    /// holds no cell, so that the line is no row at all.
    fn end(
        &mut self,
        model: &mut Model,
        source: &Source,
        references: &mut References,
        cells: &mut Cells<'_>,
        depth: usize,
        padded: &mut usize,
    ) -> bool {
        let alignments = cells.alignments;
        if self.cell.is_some() {
            self.end_cell(model, source, references, cells.scanner, depth, self.read);
        }
        if self.cells == 0 {
            return false;
        }
        model.raise(at(source, self.read));
        let missing = alignments.len().saturating_sub(self.cells);
        if *padded + missing <= self.read.max(PADDING_FLOOR) {
            *padded += missing;
            let end = at(source, self.end);
            for &alignment in alignments.iter().skip(self.cells) {
                let mut cell = record(RecordKind::Cell, end, end);
                cell.values[0] = alignment;
                model.push(cell);
            }
        }
        model.close(depth + 1);
        true
    }
}

/// Returns the number of cells in the header row of a table, which a line from `first` up to
/// `end` gives.
fn count_cells(bytes: &[u8], first: usize, end: usize) -> usize {
    cells(bytes, first, end).len()
}

/// Returns the alignment of each cell of the delimiter row of a table, which a line from `first`
/// up to `end` gives, as the value of a cell record.
fn alignments(bytes: &[u8], first: usize, end: usize) -> Vec<u32> {
    cells(bytes, first, end)
        .into_iter()
        .map(|cell| {
            let marks = bytes[cell].trim_ascii();
            match (marks.first() == Some(&b':'), marks.last() == Some(&b':')) {
                (true, true) => 2,
                (true, false) => 1,
                (false, true) => 3,
                (false, false) => 0,
            }
        })
        .collect()
}

/// Returns the cells of a row of a table, which a line from `first` up to `end` gives.
///
/// Pipes that no backslash escapes split the line. A pipe at its start or at its end, before
/// spaces and tabs, starts or ends the row without a cell of its own.
fn cells(bytes: &[u8], first: usize, end: usize) -> Vec<Range<usize>> {
    let mut cells = Vec::new();
    let mut start = first;
    let mut escaped = false;
    for (at, &byte) in bytes.iter().enumerate().take(end).skip(first) {
        if byte == b'|' && !escaped {
            if at != first {
                cells.push(start..at);
            }
            start = at + 1;
        }
        escaped = byte == b'\\' && !escaped;
    }
    if !blank(&bytes[start..end]) {
        cells.push(start..end);
    }
    cells
}

/// Returns whether bytes hold only spaces and tabs.
fn blank(bytes: &[u8]) -> bool {
    bytes.iter().all(|&byte| byte == b' ' || byte == b'\t')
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

fn line_ending(bytes: &[u8]) -> Option<usize> {
    let (words, tail) = bytes.as_chunks::<8>();
    for (index, word) in words.iter().enumerate() {
        let bits = u64::from_le_bytes(*word);
        let matches = |byte| {
            let diff = bits ^ u64::from_le_bytes([byte; 8]);
            diff.wrapping_sub(0x0101_0101_0101_0101) & !diff & 0x8080_8080_8080_8080
        };
        let endings = matches(b'\n') | matches(b'\r');
        if endings != 0 {
            return Some(index * 8 + endings.trailing_zeros() as usize / 8);
        }
    }
    tail.iter()
        .position(|&byte| byte == b'\n' || byte == b'\r')
        .map(|index| words.len() * 8 + index)
}

/// Returns the line of a paragraph that starts at `first` and ends with a line ending.
fn line_span(bytes: &[u8], first: usize) -> Span {
    let end = line_ending(&bytes[first..]).map_or(bytes.len(), |offset| first + offset);
    let ending_end = if bytes[end..].starts_with(b"\r\n") {
        end + 2
    } else {
        (end + 1).min(bytes.len())
    };
    let content_end = bytes[first..end]
        .iter()
        .rposition(|&byte| byte != b' ' && byte != b'\t')
        .map_or(first, |offset| first + offset + 1);
    Span {
        first,
        content_end,
        end,
        ending_end,
    }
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

#[cfg(test)]
mod tests {
    use super::Blocks;
    use crate::source::Source;

    #[test]
    fn reference_links_after_a_paragraph_ends_keep_no_copies() {
        for (head, line) in [
            ("", "# [r] and [r]\n"),
            ("| A | B |\n|---|---|\n", "| [r] | [r] |\n"),
        ] {
            let reserved = |lines: usize| {
                let links = " [r]".repeat(lines);
                let text = format!("[r]: /a\n\nSee{links}.\n\n{head}{}", line.repeat(lines));
                let mut source = Source::new();
                source.push(text.as_bytes());
                let mut blocks = Blocks::new();
                blocks.advance(&source);
                blocks.references.memory()
            };
            assert_eq!(reserved(10), reserved(1_000), "{line:?}");
        }
    }
}
