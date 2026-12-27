use std::error::Error;
use std::fmt;
use std::ops::Range;

use crate::blocks::Blocks;
use crate::document::Document;
use crate::math::MathDelimiters;
use crate::source::Source;
use crate::writer::{RecordPosition, Writer};

/// Parses a document while it streams in and returns the patches that show it on the platform.
///
/// Each call to [`push`](Self::push) reads a chunk of UTF-8 and returns a patch for what became
/// visible. A line shows once the rest of it can no longer change its kind, so a line that more
/// text could still turn into a heading, a thematic break, a code fence, an HTML block or a list
/// item stays out of the model until then. [`finish`](Self::finish) settles everything that waits.
/// The model after any chunk equals the model that one push of all the text so far gives, and after
/// the finish it equals a parse of the whole document. Offsets in the model count UTF-16 code
/// units.
///
/// The work for a chunk grows with its length, except when the chunk settles text that waited,
/// which then shows at once. Over a whole document, the work grows linearly with its length.
///
/// The parser reads quotes, lists and leaf blocks, and the inline syntax inside paragraphs,
/// headings and table cells. From GitHub Flavored Markdown it also reads tables and task list
/// items, and strikethrough and links for bare URLs and email addresses.
///
/// An inline construct shows once the bytes that decide it arrive, and until then its text shows as
/// it is. Emphasis, strikethrough and code spans can show earlier. A `*`, `**`, `***` or `~~` that
/// starts a word and a single backtick right before the text of a code span hide and open their
/// style at once. A run of `*` or `~` stays text inside an open style of its own kind, and while a
/// `[` before it can still start a link. If the content ends before the style closes, its opening
/// mark shows as text and the style goes away. A run of delimiters or a backslash at the end of the
/// text so far shows nothing until the next byte arrives. A code span closes at the byte after its
/// closing backticks, and emphasis and strikethrough at the byte after their closing delimiters.
/// The text after a `[` hides until the byte after its `]` arrives, for at most 64 characters and
/// no longer than its line. After a `(`, the text shows as a link or an image with an empty
/// destination, and the address hides until it ends. If the brackets hold more than 256 records,
/// 256 delimiters or 4,096 bytes of destinations and titles, the source shows instead. A paragraph
/// that starts with a `[` shows once it can no longer be a reference definition. A label of more
/// than 64 characters shows while it arrives, and goes again at the `:` after its `]`. Emphasis
/// inside brackets waits until the brackets make a link or cannot make one, and a hard break waits
/// for the next line of its paragraph. A URL or an email address without angle brackets waits for
/// the first byte after it that cannot be part of it, or for the end of its line. A space or a tab
/// that ends the text so far decides these, although it does not show yet. A link to a reference
/// definition that comes later in the document shows at the finish, which then reads the whole
/// document again. The destinations and titles that reference links copy from their definitions add
/// up to at most the length of the document up to the link, or 100,000 bytes when that is more, and
/// a reference link past that bound shows as text. A task list marker sets the task flags of a list
/// item record that showed already once the byte after the marker arrives, and a setext underline
/// below its paragraph clears them again. A table shows once the line ending of its delimiter row
/// arrives, and it takes its header row back from the paragraph above it, which loses that line. A
/// paragraph whose only line starts with a pipe waits for its next line before it shows. Later rows
/// and their cells show and grow as their bytes arrive. A row with fewer cells than the table has
/// columns gets empty cells up to the columns, while the empty cells add up to at most the length
/// of the document up to the row, or 10,000 when that is more. A short row past that bound keeps
/// only its own cells. A list shows as tight until a blank line inside it turns it loose, which
/// sets the loose flag of a list record that showed already. Records nest at most 63 levels below
/// the root of their block, so a document that nests deeper shows as plain text from the first line
/// that would go past that depth. A paragraph or heading counts one level below it for the inline
/// records it may hold, and a table counts two more for its rows and cells. A table that would nest
/// deeper stays a paragraph, and emphasis, strikethrough or a link that would nest deeper shows its
/// delimiters as text.
///
/// # Example
///
/// Two dashes can still become a thematic break or a line of text, so they wait for the byte
/// that decides.
///
/// ```
/// use rork_markdown_core::{Parser, RecordKind};
///
/// let mut parser = Parser::new();
/// let _ = parser.push(b"--");
/// assert!(parser.document().blocks.is_empty());
///
/// let patch = parser.push(b"-\n");
/// assert!(patch.is_some());
/// let first = &parser.document().blocks[0].records[0];
/// assert_eq!(first.kind, RecordKind::ThematicBreak);
/// ```
#[derive(Clone, Debug)]
pub struct Parser {
    source: Source,
    blocks: Blocks,
    writer: Writer,
    finished: bool,
    change: Option<DocumentChange>,
}

/// What changed in a parser's document since an earlier call, as [`Parser::take_change`] returns
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DocumentChange {
    /// The revision that the document had at the earlier call, or 0 when a reset came since then.
    pub base_revision: u64,
    /// Where the change begins, as [`Writer::write`] takes it.
    pub from: RecordPosition,
}

impl Parser {
    /// Creates a parser for an empty document at generation 1.
    #[must_use]
    pub fn new() -> Self {
        Self::with_blocks(Blocks::new())
    }

    /// Creates a parser for an empty document at generation 1 that reads the TeX delimiters in
    /// `math` as math, as [`Blocks::with_math`] describes.
    #[must_use]
    pub fn with_math(math: MathDelimiters) -> Self {
        Self::with_blocks(Blocks::with_math(math))
    }

    fn with_blocks(blocks: Blocks) -> Self {
        Self {
            source: Source::new(),
            blocks,
            writer: Writer::new(),
            finished: false,
            change: None,
        }
    }

    /// Reads the next chunk of the document and returns a patch, or `None` when nothing visible
    /// changed.
    ///
    /// A chunk may end inside a UTF-8 sequence or between a CR and an LF, and the parser keeps
    /// those bytes until the next chunk. Each maximal invalid subpart of malformed UTF-8 reads as
    /// U+FFFD, and the next patch flags that it replaced input. After [`finish`](Self::finish), the
    /// parser ignores further chunks and returns `None`.
    #[must_use]
    pub fn push(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        if self.finished {
            return None;
        }
        let replaced = self.source.push(bytes);
        self.blocks.advance(&self.source);
        self.write(replaced)
    }

    /// Ends the document and returns a patch for what that settles, or `None` when nothing visible
    /// changed.
    ///
    /// A second call returns `None`.
    #[must_use]
    pub fn finish(&mut self) -> Option<Vec<u8>> {
        if self.finished {
            return None;
        }
        self.finished = true;
        let replaced = self.source.finish();
        self.blocks.finish(&self.source);
        self.write(replaced)
    }

    /// Replaces the document with the text in `bytes` under a newer generation and returns a full
    /// replacement of the new model at revision 1.
    ///
    /// The parser drops the old text, its model and the writer's copy of the model before it reads
    /// `bytes`. The new document stays open, so later chunks continue it. Malformed UTF-8 reads as
    /// U+FFFD, and the full replacement flags that it replaced input.
    ///
    /// # Errors
    ///
    /// Returns [`ResetError`] and leaves the parser unchanged when `generation` is not newer than
    /// [`generation`](Self::generation).
    pub fn reset(&mut self, generation: u64, bytes: &[u8]) -> Result<Vec<u8>, ResetError> {
        let current = self.generation();
        if generation <= current {
            return Err(ResetError {
                requested: generation,
                current,
            });
        }
        self.source = Source::new();
        self.writer.reset(generation);
        self.blocks.restart();
        self.finished = false;
        let replaced = self.source.push(bytes);
        self.blocks.advance(&self.source);
        self.note(replaced);
        self.blocks.take_changed();
        self.change = Some(DocumentChange {
            base_revision: 0,
            from: RecordPosition::START,
        });
        self.blocks
            .measure_segments(RecordPosition::START, &self.source);
        Ok(self.writer.replace(self.blocks.document()))
    }

    /// Returns the generation that the parser's patches carry, which starts at 1.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.writer.generation()
    }

    /// Returns the revision of the last patch, or 0 before the first patch of a generation.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.writer.revision()
    }

    /// Returns whether [`finish`](Self::finish) ended the document, which only a
    /// [`reset`](Self::reset) undoes.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Returns the length of the text that the parser read, in UTF-16 code units.
    #[must_use]
    pub fn len_utf16(&self) -> usize {
        self.source.len_utf16()
    }

    /// Returns the model that the last patch left on the platform.
    #[must_use]
    pub fn document(&self) -> &Document {
        self.blocks.document()
    }

    /// Returns what changed in the document since the last call, or `None` when no patch came since
    /// then.
    ///
    /// A reader that follows the document looks only at the records from there on. Every record
    /// before that place says what it said, except for the places that [`Writer::write`] names. A
    /// parser serves one such reader, because the next call starts from this one.
    #[must_use]
    pub fn take_change(&mut self) -> Option<DocumentChange> {
        self.change.take()
    }

    /// Returns the source text that the parser read.
    #[must_use]
    pub fn source(&self) -> &Source {
        &self.source
    }

    /// Returns the text that the parser read, without bytes that wait for the next chunk.
    #[must_use]
    pub fn text(&self) -> &str {
        self.source.text()
    }

    /// Returns a full replacement of the model that the last patch left on the platform, at the
    /// current revision, or `None` if the parser already returned one at this revision.
    ///
    /// The platform asks for one when it misses or rejects a patch. The patch carries the input
    /// replacements noted since the last patch.
    #[must_use]
    pub fn snapshot(&mut self) -> Option<Vec<u8>> {
        self.writer.snapshot(&self.blocks.document().strings)
    }

    /// Returns the bytes that the parser's buffers reserve on the heap.
    ///
    /// The count covers the text, the model with its strings, the writer's copy of the model and
    /// the state of the open blocks. It leaves out the patches the parser returned, the allocator's
    /// own overhead and the space a hash table keeps for its control bytes. The call visits every
    /// block, so its cost grows with the number of blocks in the document.
    #[must_use]
    pub fn heap_size(&self) -> usize {
        self.source.memory() + self.blocks.memory() + self.writer.memory()
    }

    fn write(&mut self, replaced: Vec<Range<usize>>) -> Option<Vec<u8>> {
        self.note(replaced);
        let changed = self.blocks.take_changed()?;
        self.blocks.measure_segments(changed, &self.source);
        let base_revision = self.revision();
        let patch = self.writer.write(self.blocks.document(), changed)?;
        let change = self.change.get_or_insert(DocumentChange {
            base_revision,
            from: changed,
        });
        change.from = change.from.min(changed);
        Some(patch)
    }

    /// Tells the writer where U+FFFD replaced malformed input, so the next patch reports it.
    fn note(&mut self, replaced: Vec<Range<usize>>) {
        for range in replaced {
            let start = u32::try_from(range.start).unwrap_or(u32::MAX);
            let end = u32::try_from(range.end).unwrap_or(u32::MAX);
            self.writer.note_replaced_input(start..end);
        }
    }
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

/// The error that [`Parser::reset`] returns for a generation that is not newer than the parser's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResetError {
    requested: u64,
    current: u64,
}

impl fmt::Display for ResetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "generation {} is not newer than the parser's generation {}",
            self.requested, self.current
        )
    }
}

impl Error for ResetError {}
