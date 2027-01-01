//! The exports that split a document into parts and elements, and that lend what an element holds.

use std::mem::{self, MaybeUninit, offset_of};
use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::sync::Arc;

use rork_markdown_core::{Record, RecordKind};
use rork_markdown_layout::content::{
    self, Container, CutContainer, DocumentContent, DocumentContentChange, PartChange, PartContent,
    TextElement,
};
use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::document::DocumentUpdate;

use crate::layout::{
    RMD_NO_INDEX, RMD_WRITING_DIRECTION_LEFT_TO_RIGHT, RMD_WRITING_DIRECTION_NATURAL,
    RMD_WRITING_DIRECTION_RIGHT_TO_LEFT, RmdWritingDirection, pointer,
};
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdParser, RmdStatus, clear, discard,
    guarded, input, panic_if_selected,
};

/// The kind of a record, with the number that `docs/PatchFormat.md` gives it.
pub type RmdRecordKind = u16;

/// A paragraph.
pub const RMD_RECORD_PARAGRAPH: RmdRecordKind = 1_u16;

/// A heading. Flag bit 0 marks a setext heading, and value 0 is the level from 1 to 6.
pub const RMD_RECORD_HEADING: RmdRecordKind = 2_u16;

/// A block quote.
pub const RMD_RECORD_QUOTE: RmdRecordKind = 3_u16;

/// A list. Flag bit 0 marks an ordered list and bit 1 a loose one. Value 0 is the start number of
/// an ordered list and value 1 the ASCII code of its delimiter.
pub const RMD_RECORD_LIST: RmdRecordKind = 4_u16;

/// A list item. Flag bit 0 marks a task and bit 1 a checked task. Value 0 is the offset in UTF-16
/// code units of the source where the marker of a task starts, such as `[ ]`.
pub const RMD_RECORD_ITEM: RmdRecordKind = 5_u16;

/// A code block. Flag bit 0 marks a fenced block, and its string is the info string.
pub const RMD_RECORD_CODE: RmdRecordKind = 6_u16;

/// A display math block.
pub const RMD_RECORD_MATH: RmdRecordKind = 7_u16;

/// A table. Value 0 is the number of columns.
pub const RMD_RECORD_TABLE: RmdRecordKind = 8_u16;

/// A table row. Flag bit 0 marks the header row.
pub const RMD_RECORD_ROW: RmdRecordKind = 9_u16;

/// A table cell. Value 0 is the alignment, which is 0 for none, 1 for left, 2 for center and 3 for
/// right.
pub const RMD_RECORD_CELL: RmdRecordKind = 10_u16;

/// A thematic break, which has no children.
pub const RMD_RECORD_THEMATIC_BREAK: RmdRecordKind = 11_u16;

/// A raw HTML block, which holds one segment for each line.
pub const RMD_RECORD_HTML: RmdRecordKind = 12_u16;

/// A segment that shows its source range unchanged.
pub const RMD_RECORD_TEXT: RmdRecordKind = 32_u16;

/// A segment that shows its string instead of its source range.
pub const RMD_RECORD_REPLACED: RmdRecordKind = 33_u16;

/// Emphasis.
pub const RMD_RECORD_EMPHASIS: RmdRecordKind = 34_u16;

/// Strong emphasis.
pub const RMD_RECORD_STRONG: RmdRecordKind = 35_u16;

/// Strikethrough.
pub const RMD_RECORD_STRIKETHROUGH: RmdRecordKind = 36_u16;

/// A code span.
pub const RMD_RECORD_CODE_SPAN: RmdRecordKind = 37_u16;

/// A link. Flag bit 0 marks an autolink. Its strings are the destination and the title.
pub const RMD_RECORD_LINK: RmdRecordKind = 38_u16;

/// An image. Its strings are the destination and the title.
pub const RMD_RECORD_IMAGE: RmdRecordKind = 39_u16;

/// Inline math.
pub const RMD_RECORD_INLINE_MATH: RmdRecordKind = 40_u16;

/// An inline HTML tag, which holds the segments of the tag.
pub const RMD_RECORD_INLINE_HTML: RmdRecordKind = 41_u16;

const _: () = {
    assert!(RMD_RECORD_PARAGRAPH == RecordKind::Paragraph as u16);
    assert!(RMD_RECORD_HEADING == RecordKind::Heading as u16);
    assert!(RMD_RECORD_QUOTE == RecordKind::Quote as u16);
    assert!(RMD_RECORD_LIST == RecordKind::List as u16);
    assert!(RMD_RECORD_ITEM == RecordKind::Item as u16);
    assert!(RMD_RECORD_CODE == RecordKind::Code as u16);
    assert!(RMD_RECORD_MATH == RecordKind::Math as u16);
    assert!(RMD_RECORD_TABLE == RecordKind::Table as u16);
    assert!(RMD_RECORD_ROW == RecordKind::Row as u16);
    assert!(RMD_RECORD_CELL == RecordKind::Cell as u16);
    assert!(RMD_RECORD_THEMATIC_BREAK == RecordKind::ThematicBreak as u16);
    assert!(RMD_RECORD_HTML == RecordKind::Html as u16);
    assert!(RMD_RECORD_TEXT == RecordKind::Text as u16);
    assert!(RMD_RECORD_REPLACED == RecordKind::Replaced as u16);
    assert!(RMD_RECORD_EMPHASIS == RecordKind::Emphasis as u16);
    assert!(RMD_RECORD_STRONG == RecordKind::Strong as u16);
    assert!(RMD_RECORD_STRIKETHROUGH == RecordKind::Strikethrough as u16);
    assert!(RMD_RECORD_CODE_SPAN == RecordKind::CodeSpan as u16);
    assert!(RMD_RECORD_LINK == RecordKind::Link as u16);
    assert!(RMD_RECORD_IMAGE == RecordKind::Image as u16);
    assert!(RMD_RECORD_INLINE_MATH == RecordKind::InlineMath as u16);
    assert!(RMD_RECORD_INLINE_HTML == RecordKind::InlineHtml as u16);
};

/// The flag of an inline formula whose closing `$` can still arrive and whose text shows meanwhile,
/// after `rmd_document_content_show_waiting_text`.
pub const RMD_RECORD_SHOWS_WAITING_TEXT: u16 = 1_u16 << 15;

/// The number of lines of code, HTML or a long display formula in each element but the last one.
pub const RMD_LINES_PER_ELEMENT: u32 = 32_u32;

/// The number of low bits of a part's id that hold the id of its block.
///
/// The bits above them hold the position of the part among the parts of its block, which is 0 for a
/// block that stays whole.
pub const RMD_PART_BLOCK_BITS: u32 = 40_u32;

/// The bit that marks the id of a part of plain text, whose low bits hold its position.
pub const RMD_PLAIN_TEXT_PART: u64 = 1_u64 << 63;

const _: () = {
    assert!(RMD_RECORD_SHOWS_WAITING_TEXT == content::SHOWS_WAITING_TEXT);
    assert!(RMD_LINES_PER_ELEMENT as usize == content::LINES_PER_ELEMENT);
    assert!(RMD_PART_BLOCK_BITS == content::PART_BLOCK_BITS);
    assert!(RMD_PLAIN_TEXT_PART == content::PLAIN_TEXT_PART);
};

/// One node of an element's tree, as `docs/PatchFormat.md` describes a record.
///
/// The records of an element are in preorder. Offsets count UTF-16 code units from the start of the
/// document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct RmdRecord {
    /// The kind of the record.
    pub kind: RmdRecordKind,
    /// Flags whose meaning depends on the kind.
    pub flags: u16,
    /// The depth below the block's root, at most 63.
    pub depth: u16,
    /// The number of records in the subtree that this record starts.
    pub size: u32,
    /// The offset where the record's source starts.
    pub start: u32,
    /// The offset where the record's source ends.
    pub end: u32,
    /// Values whose meaning depends on the kind. A kind with one string holds its index among the
    /// element's strings at value 0, and a kind with two strings holds the other one at value 1.
    /// Only the first element of a code block has its info string, which is empty in the others.
    pub values: [u32; 4],
}

/// A list, an item or a quote around the first record of an element.
///
/// When a block or a card splits into elements, its root is the container of each element too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct RmdContainer {
    /// The index of the container's record in the block.
    pub record: u32,
    /// The position among the container's children of the child that holds the first record.
    pub position: u32,
    /// The number of digits that an ordered list keeps room for, or 0 for another container.
    pub marker_digits: u32,
}

/// A list, an item or a quote of which an element lacks the children before a card or after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct RmdCutContainer {
    /// The index of the container's record in the element. Its first child in the element comes
    /// right after it.
    pub record: u32,
    /// The position of that child among all of the container's children. An item that is a cut
    /// container started above the card, so the element draws no marker for it.
    pub first_position: u32,
    /// The number of digits that an ordered list keeps room for, or 0 for another container.
    pub marker_digits: u32,
}

const _: () = {
    assert!(size_of::<RmdRecord>() == size_of::<Record>());
    assert!(align_of::<RmdRecord>() == align_of::<Record>());
    assert!(offset_of!(RmdRecord, kind) == offset_of!(Record, kind));
    assert!(offset_of!(RmdRecord, flags) == offset_of!(Record, flags));
    assert!(offset_of!(RmdRecord, depth) == offset_of!(Record, depth));
    assert!(offset_of!(RmdRecord, size) == offset_of!(Record, size));
    assert!(offset_of!(RmdRecord, start) == offset_of!(Record, start));
    assert!(offset_of!(RmdRecord, end) == offset_of!(Record, end));
    assert!(offset_of!(RmdRecord, values) == offset_of!(Record, values));
    assert!(size_of::<RmdContainer>() == size_of::<Container>());
    assert!(offset_of!(RmdContainer, record) == offset_of!(Container, record));
    assert!(offset_of!(RmdContainer, position) == offset_of!(Container, position));
    assert!(offset_of!(RmdContainer, marker_digits) == offset_of!(Container, marker_digits));
    assert!(size_of::<RmdCutContainer>() == size_of::<CutContainer>());
    assert!(offset_of!(RmdCutContainer, record) == offset_of!(CutContainer, record));
    assert!(
        offset_of!(RmdCutContainer, first_position) == offset_of!(CutContainer, first_position)
    );
    assert!(offset_of!(RmdCutContainer, marker_digits) == offset_of!(CutContainer, marker_digits));
};

/// What a part of a block holds.
pub type RmdPartContent = u32;

/// A whole block, or the text of a list or a quote without any code block or table on a card.
pub const RMD_PART_TEXT: RmdPartContent = 0_u32;

/// The markers of the list items whose first content is the card in the next part. They belong
/// beside the card instead of above it.
pub const RMD_PART_MARKER: RmdPartContent = 1_u32;

/// A code block or a table inside a list or a quote, on a card of its own.
pub const RMD_PART_CARD: RmdPartContent = 2_u32;

/// How a part of a document changed.
pub type RmdPartChange = u32;

/// The document had no part with this id before.
pub const RMD_PART_NEW: RmdPartChange = 0_u32;

/// The part has another content than before, such as a card in place of text.
pub const RMD_PART_REPLACED: RmdPartChange = 1_u32;

/// Elements changed, the first of them at `first_element`.
pub const RMD_PART_ELEMENTS_CHANGED: RmdPartChange = 2_u32;

/// A part of the document that a change touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct RmdChangedPart {
    /// The id of the part.
    pub id: u64,
    /// The index of the part among all parts of the document after the change.
    pub index: usize,
    /// The number of elements that the part has after the change, which is at least 1.
    pub element_count: usize,
    /// How the part changed.
    pub change: RmdPartChange,
    /// The index of the first element that changed, or 0 unless `change` is
    /// `RMD_PART_ELEMENTS_CHANGED`. If the part only lost elements at its end, it is the index of
    /// the last one that stayed.
    pub first_element: u32,
    /// The index in the block of the first record that changed, or 0 unless `change` is
    /// `RMD_PART_ELEMENTS_CHANGED`. If the part only lost records at its end, it is the index of
    /// the last one that stayed or of the first one that is gone, which lies past the end.
    pub first_record: u32,
    /// The number of elements at the end of the part that are the same as before and have the same
    /// indexes, or 0 unless `change` is `RMD_PART_ELEMENTS_CHANGED`. The host keeps their layouts,
    /// except for the rows of a table, whose columns depend on every row.
    pub same_element_count: u32,
}

/// What changed in the parts of a document.
///
/// The pointers stay valid until the content is freed or a call follows the parser or shows text
/// again, even one that changes nothing. Reading elements keeps them valid. Each pointer is null
/// when its count is 0.
#[derive(Debug)]
#[repr(C)]
pub struct RmdDocumentContentChange {
    /// The parts that changed, from top to bottom. The other parts keep their order.
    pub parts: *const RmdChangedPart,
    /// The number of `parts`.
    pub part_count: usize,
    /// The ids of the parts that are gone. After a reset of the parser every part is new, and the
    /// list leaves out the earlier ones.
    pub removed: *const u64,
    /// The number of `removed`.
    pub removed_count: usize,
    /// The offset in UTF-16 code units where text starts that no part shows, because it can still
    /// turn out to be a formula, or `RMD_NO_INDEX` when no text waits.
    pub waiting_start: u32,
}

/// The parts of a document that stack from top to bottom, each split into elements.
///
/// Create one with `rmd_document_content_create` and free it with `rmd_document_content_free`. A
/// list or a quote splits at the code blocks and tables inside it and can give several parts, and
/// every other block is one part. Text that the parser does not read comes after the blocks, as
/// parts of whole lines. The host never reads the fields.
#[derive(Debug, Default)]
pub struct RmdDocumentContent {
    content: DocumentContent,
    /// The latest change of the content.
    change: DocumentContentChange,
    /// The parts of `change` in the form that the host reads.
    parts: Vec<RmdChangedPart>,
}

/// A change of the text with the elements that it gave the parts of the document.
///
/// `rmd_document_update_create` makes one, and `rmd_document_update_free` frees it. It never
/// changes, so several documents can apply it, on any thread. The host never reads the fields.
#[derive(Debug)]
pub struct RmdDocumentUpdate {
    update: DocumentUpdate,
}

impl RmdDocumentUpdate {
    pub(crate) const fn update(&self) -> &DocumentUpdate {
        &self.update
    }
}

/// One part of a block that lays out on its own, with its own copy of the records, the strings and
/// the text that it reads.
///
/// `rmd_document_content_element`, `rmd_document_layout_element` and `rmd_text_element_copy` give
/// one, and `rmd_text_element_free` frees it. It never changes, and it stays valid after its content
/// or its document changes or is freed. The core lends a callback one until the callback returns,
/// which the callback does not free. Several threads can read one at once. The host never reads the
/// fields.
///
/// A callback only lends an element. `rmd_text_element_copy` gives a host its own one to keep.
#[derive(Debug)]
pub struct RmdTextElement {
    element: Arc<TextElement>,
}

impl From<&Arc<TextElement>> for RmdTextElement {
    fn from(element: &Arc<TextElement>) -> Self {
        Self {
            element: Arc::clone(element),
        }
    }
}

impl RmdTextElement {
    pub(crate) fn element(&self) -> &TextElement {
        &self.element
    }
}

/// What an element holds, which `rmd_text_element_contents` gives.
///
/// The pointers stay valid until the host frees the element, and each is null when its count is 0.
#[derive(Debug)]
#[repr(C)]
pub struct RmdTextElementContents {
    /// The id of the block that holds the element.
    pub block: u64,
    /// The records around the element's own ones, outermost first, and then those. They cover only
    /// the element, so the element stays the same when the block grows after it.
    pub records: *const RmdRecord,
    /// The number of `records`.
    pub record_count: usize,
    /// The part of the source that the element covers.
    pub text: *const u16,
    /// The number of UTF-16 code units in `text`.
    pub text_length: usize,
    /// The strings that the records reference, one after the other in UTF-8.
    pub strings: *const u8,
    /// The number of bytes in `strings`.
    pub strings_length: usize,
    /// The offset in `strings` where each string ends and the next one starts.
    pub string_ends: *const u32,
    /// The number of `string_ends`.
    pub string_count: usize,
    /// The records that hold the element's own ones and that other elements can share, outermost
    /// first. Those around a card come first, and `records` lacks them. `records` starts with the
    /// others.
    pub containers: *const RmdContainer,
    /// The number of `containers`.
    pub container_count: usize,
    /// The records of the lists, items and quotes around a card, which cover only the element.
    pub card_containers: *const RmdRecord,
    /// The number of `card_containers`.
    pub card_container_count: usize,
    /// The lists, items and quotes that the element holds in part, because a card splits them.
    pub cuts: *const RmdCutContainer,
    /// The number of `cuts`.
    pub cut_count: usize,
    /// The indexes in `records` of the quotes that go on below the element. Their rules reach the
    /// bottom of the element, where the rules beside the card start.
    pub open_quotes: *const u32,
    /// The number of `open_quotes`.
    pub open_quote_count: usize,
    /// The offset of `text` in the document.
    pub text_start: u32,
    /// The index in the block of the element's first record that no other element has.
    pub first_record: u32,
    /// The position of the element's first child among the children of the root, or `RMD_NO_INDEX`
    /// when the element does not start with the root of a block or of a card that splits into its
    /// children. That child comes right after the root in `records`.
    pub first_child: u32,
    /// The position after the element's last child, or `RMD_NO_INDEX` as for `first_child`.
    pub end_child: u32,
    /// The number of digits that the block's root keeps room for when it is an ordered list, or 0.
    pub marker_digits: u32,
    /// The width of the text in half ems.
    pub half_ems: u32,
    /// The number of paragraphs, headings, table rows and lines of code.
    pub paragraph_count: u32,
    /// The number of line breaks in the text, hard or soft, with a CRLF as one.
    pub line_break_count: u32,
    /// What the element's part of the block holds.
    pub content: RmdPartContent,
    /// The direction of the text around a card, which decides the side that the card leaves free
    /// and that its markers lie on. It is `RMD_WRITING_DIRECTION_NATURAL` when no text gives one
    /// and in an element of text.
    pub direction: RmdWritingDirection,
    /// Whether the element holds an image outside the cells of a table.
    pub has_images: bool,
}

/// Creates the content of an empty document.
///
/// On `RMD_OK`, `*out_content` holds the content, which the caller owns and frees with
/// `rmd_document_content_free`. A null `out_content` returns `RMD_INVALID_ARGUMENT`. A panic leaves
/// `*out_content` null, and there is nothing to free.
///
/// # Safety
///
/// `out_content` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_content_create(
    out_content: Option<&mut MaybeUninit<*mut RmdDocumentContent>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_content) = clear(out_content, ptr::null_mut()) else {
            return RMD_INVALID_ARGUMENT;
        };
        let content = Box::new(RmdDocumentContent::default());
        panic_if_selected(Function::DocumentContentCreate);
        *out_content = Box::into_raw(content);
        RMD_OK
    })
}

/// Follows the blocks that a parser found and returns what changed in the parts of the document.
///
/// The host calls it after the calls that change the parser. One call can follow several of them.
/// The work grows with the end of the document that changed, as long as the content follows the
/// same parser. Content can move on to a new parser of the same generation that no other content
/// has followed yet. It then reads the whole document and finds what differs.
///
/// On `RMD_OK`, `*out_change` holds what changed, for as long as `RmdDocumentContentChange` says. A
/// null argument returns `RMD_INVALID_ARGUMENT`, and a parser that an earlier panic poisoned
/// returns `RMD_POISONED`. The call reads the parser only while it runs. A panic poisons the parser
/// and leaves the content empty, without telling which parts are gone.
///
/// # Safety
///
/// `content` is null or content from `rmd_document_content_create`, and `parser` is null or a
/// parser from `rmd_parser_create`. No other thread is using either. `out_change` is null or points
/// to aligned storage for the change, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_content_update(
    content: Option<&mut RmdDocumentContent>,
    parser: Option<&mut RmdParser>,
    out_change: Option<&mut MaybeUninit<RmdDocumentContentChange>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, RmdDocumentContentChange::empty());
        let (Some(content), Some(parser), Some(out_change)) = (content, parser, out_change) else {
            return RMD_INVALID_ARGUMENT;
        };
        let change = parser.call(Function::DocumentContentUpdate, |state| {
            content.content.update(&mut state.parser)
        });
        match change {
            Ok(change) => {
                *out_change = content.keep(change);
                RMD_OK
            }
            Err(status) => {
                if status == RMD_PANIC {
                    *content = RmdDocumentContent::default();
                }
                status
            }
        }
    })
}

/// Follows a new parser that read the text so far with more at its end, and returns what changed in
/// the parts of the document.
///
/// The host makes sure that the text starts with the one before. Every block above the last one then
/// stays with its id, and `*out_stays` is `true`. It is `false` if one of them is gone or new, because
/// its id can depend on how the text streamed, and if the parser has another generation.
/// `*out_change` then names nothing, and the host needs new content for the text.
///
/// The call returns the same statuses as `rmd_document_content_update`, and a panic has the same
/// effect as there.
///
/// # Safety
///
/// As for `rmd_document_content_update`. `out_stays` is null or points to storage for a `bool`,
/// which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_content_follow_growth(
    content: Option<&mut RmdDocumentContent>,
    parser: Option<&mut RmdParser>,
    out_change: Option<&mut MaybeUninit<RmdDocumentContentChange>>,
    out_stays: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, RmdDocumentContentChange::empty());
        let out_stays = clear(out_stays, false);
        let (Some(content), Some(parser), Some(out_change), Some(out_stays)) =
            (content, parser, out_change, out_stays)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let change = parser.call(Function::DocumentContentFollowGrowth, |state| {
            content.content.follow_growth(&mut state.parser)
        });
        match change {
            Ok(change) => {
                if let Some(change) = change {
                    *out_change = content.keep(change);
                    *out_stays = true;
                }
                RMD_OK
            }
            Err(status) => {
                if status == RMD_PANIC {
                    *content = RmdDocumentContent::default();
                }
                status
            }
        }
    })
}

/// Shows a whole document as plain text in place of its blocks, after its parser failed.
///
/// `bytes` holds the UTF-8 text of the document so far. When the document grows, the host passes
/// all of it again, and the call splits only the last part again. If the text does not start with
/// the text of the last call, it needs a new `RmdDocumentContent`.
///
/// On `RMD_OK`, `*out_change` holds what changed, for as long as `RmdDocumentContentChange` says.
/// `bytes` may be null when `len` is 0. Another null argument returns `RMD_INVALID_ARGUMENT`. The
/// call keeps no pointer to `bytes`. A panic leaves the content empty.
///
/// # Safety
///
/// `content` is null or content from `rmd_document_content_create` that no other thread is using.
/// `bytes` points to `len` readable bytes unless `len` is 0. `out_change` is null or points to
/// aligned storage for the change, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_content_show_plain_text(
    content: Option<&mut RmdDocumentContent>,
    bytes: *const u8,
    len: usize,
    out_change: Option<&mut MaybeUninit<RmdDocumentContentChange>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, RmdDocumentContentChange::empty());
        let (Some(content), Some(out_change)) = (content, out_change) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `bytes` points to `len` readable bytes unless `len`
        // is 0, and `input` checks the null pointer.
        let Some(bytes) = (unsafe { input(bytes, len) }) else {
            return RMD_INVALID_ARGUMENT;
        };
        content.change(
            Function::DocumentContentShowPlainText,
            out_change,
            |content| content.show_plain_text(&String::from_utf8_lossy(bytes)),
        )
    })
}

/// Shows the text that waits, because it can still turn out to be a formula, until the parser knows
/// what it is.
///
/// The text starts at the `waiting_start` of the last change. A call while no text waits changes
/// nothing.
///
/// On `RMD_OK`, `*out_change` holds what changed, for as long as `RmdDocumentContentChange` says. A
/// null argument returns `RMD_INVALID_ARGUMENT`. A panic leaves the content empty.
///
/// # Safety
///
/// `content` is null or content from `rmd_document_content_create` that no other thread is using.
/// `out_change` is null or points to aligned storage for the change, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_content_show_waiting_text(
    content: Option<&mut RmdDocumentContent>,
    out_change: Option<&mut MaybeUninit<RmdDocumentContentChange>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, RmdDocumentContentChange::empty());
        let (Some(content), Some(out_change)) = (content, out_change) else {
            return RMD_INVALID_ARGUMENT;
        };
        content.change(
            Function::DocumentContentShowWaitingText,
            out_change,
            DocumentContent::show_waiting_text,
        )
    })
}

/// Returns an element of a part.
///
/// On `RMD_OK`, `*out_element` holds an element that the caller owns and frees with
/// `rmd_text_element_free`. An index that is not less than the number of parts or elements returns
/// `RMD_INVALID_ARGUMENT`, and so does a null argument. A panic leaves `*out_element` null.
///
/// # Safety
///
/// `content` is null or content from `rmd_document_content_create` that no other thread is
/// changing. `out_element` is null or points to aligned storage for a pointer, which may be
/// uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_content_element(
    content: Option<&RmdDocumentContent>,
    part: usize,
    element: usize,
    out_element: Option<&mut MaybeUninit<*mut RmdTextElement>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_element = clear(out_element, ptr::null_mut());
        let (Some(content), Some(out_element)) = (content, out_element) else {
            return RMD_INVALID_ARGUMENT;
        };
        let part = content.content.part(part);
        let Some(element) = part.and_then(|(_, elements)| elements.elements().get(element)) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::DocumentContentElement);
        let element = Arc::clone(element);
        *out_element = Box::into_raw(Box::new(RmdTextElement { element }));
        RMD_OK
    })
}

/// Gives the host an element of its own for one that a callback lent.
///
/// Both have the same records and text, which take no more memory. On `RMD_OK`, `*out_element`
/// holds an element that the caller owns and frees with `rmd_text_element_free`. A null argument
/// returns `RMD_INVALID_ARGUMENT`. Several threads may call it for one element at once. A panic
/// leaves `*out_element` null.
///
/// # Safety
///
/// `element` is null or an element of this library that nothing frees during the call.
/// `out_element` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_text_element_copy(
    element: Option<&RmdTextElement>,
    out_element: Option<&mut MaybeUninit<*mut RmdTextElement>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_element = clear(out_element, ptr::null_mut());
        let (Some(element), Some(out_element)) = (element, out_element) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TextElementCopy);
        *out_element = Box::into_raw(Box::new(RmdTextElement::from(&element.element)));
        RMD_OK
    })
}

/// Creates an update from the latest change of the content of a document.
///
/// A host calls it on the thread that changed the content, right after that change. It then hands
/// the update to `rmd_document_layout_apply`, which no longer needs the content.
///
/// On `RMD_OK`, `*out_update` holds an update that the caller owns and frees with
/// `rmd_document_update_free`. It has no parts when the content has not changed yet. A null
/// argument returns `RMD_INVALID_ARGUMENT`. A panic leaves `*out_update` null and the content as it
/// was.
///
/// # Safety
///
/// `content` is null or content from `rmd_document_content_create` that no other thread is
/// changing. `out_update` is null or points to aligned storage for a pointer, which may be
/// uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_update_create(
    content: Option<&RmdDocumentContent>,
    out_update: Option<&mut MaybeUninit<*mut RmdDocumentUpdate>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_update = clear(out_update, ptr::null_mut());
        let (Some(content), Some(out_update)) = (content, out_update) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::DocumentUpdateCreate);
        let update = DocumentUpdate::new(&content.content, &content.change);
        *out_update = Box::into_raw(Box::new(RmdDocumentUpdate { update }));
        RMD_OK
    })
}

/// Frees an update and sets the caller's pointer to null.
///
/// A null `update` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. If freeing it panics, the call returns `RMD_PANIC` and the pointer is null
/// anyway. The call may run on any thread.
///
/// # Safety
///
/// `update` is null or points to a null pointer or to an update from `rmd_document_update_create`
/// that nothing else frees or uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_update_free(
    update: Option<&mut *mut RmdDocumentUpdate>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = update else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees or uses it. The caller's pointer is already null.
            let update = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::DocumentUpdateFree);
            drop(update);
        }
        RMD_OK
    })
}

/// Frees the content of a document and sets the caller's pointer to null.
///
/// The elements that the caller took from it stay valid. A null `content` returns
/// `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and returns `RMD_OK`. If
/// freeing it panics, the call returns `RMD_PANIC` and the pointer is null anyway.
///
/// # Safety
///
/// `content` is null or points to a null pointer or to content from `rmd_document_content_create`
/// that nothing else frees or uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_content_free(
    content: Option<&mut *mut RmdDocumentContent>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = content else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees or uses it. The caller's pointer is already null.
            let content = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::DocumentContentFree);
            drop(content);
        }
        RMD_OK
    })
}

/// Returns what an element holds.
///
/// On `RMD_OK`, `*out_contents` holds pointers into the element, which stay valid until the host
/// frees the element. A null argument returns `RMD_INVALID_ARGUMENT`. Several threads may call it
/// for one element at once. A panic leaves `*out_contents` without records.
///
/// # Safety
///
/// `element` is null or an element that has not been freed, or that a callback has until it returns.
/// `out_contents` is null or points to aligned storage for the contents, which may be
/// uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_text_element_contents(
    element: Option<&RmdTextElement>,
    out_contents: Option<&mut MaybeUninit<RmdTextElementContents>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_contents = clear(out_contents, RmdTextElementContents::empty());
        let (Some(element), Some(out_contents)) = (element, out_contents) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TextElementContents);
        *out_contents = RmdTextElementContents::new(&element.element);
        RMD_OK
    })
}

/// Returns whether two elements hold the same records, strings and text at the same offsets, so
/// that they lay out the same.
///
/// On `RMD_OK`, `*out_is_equal` holds the answer. A null argument returns `RMD_INVALID_ARGUMENT`.
/// Several threads may call it for one element at once. A panic leaves `*out_is_equal` false.
///
/// # Safety
///
/// `first` and `second` are null or elements that have not been freed, or that a callback has until
/// it returns. `out_is_equal` is null or points to storage for a `bool`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_text_element_is_equal(
    first: Option<&RmdTextElement>,
    second: Option<&RmdTextElement>,
    out_is_equal: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_is_equal = clear(out_is_equal, false);
        let (Some(first), Some(second), Some(out_is_equal)) = (first, second, out_is_equal) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TextElementIsEqual);
        *out_is_equal = first.element == second.element;
        RMD_OK
    })
}

/// Frees an element and sets the caller's pointer to null.
///
/// What the element lent is no longer valid. A null `element` returns `RMD_INVALID_ARGUMENT`, and a
/// pointer to a null pointer does nothing and returns `RMD_OK`. If freeing it panics, the call
/// returns `RMD_PANIC` and the pointer is null anyway. The call may run on any thread.
///
/// # Safety
///
/// `element` is null or points to a null pointer or to an element that the caller owns and that
/// nothing still reads.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_text_element_free(
    element: Option<&mut *mut RmdTextElement>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = element else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library, that
            // nothing else frees it and that nothing still reads what it lent. The caller's pointer
            // is already null.
            let element = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::TextElementFree);
            drop(element);
        }
        RMD_OK
    })
}

impl RmdDocumentContent {
    /// Changes the document and lends what changed, or empties the content if the work panics.
    fn change(
        &mut self,
        function: Function,
        out_change: &mut RmdDocumentContentChange,
        work: impl FnOnce(&mut DocumentContent) -> DocumentContentChange,
    ) -> RmdStatus {
        let change = panic::catch_unwind(AssertUnwindSafe(|| {
            panic_if_selected(function);
            work(&mut self.content)
        }));
        match change {
            Ok(change) => {
                *out_change = self.keep(change);
                RMD_OK
            }
            Err(payload) => {
                discard(payload);
                *self = Self::default();
                RMD_PANIC
            }
        }
    }

    /// Keeps a change until the next one, and returns pointers to it.
    fn keep(&mut self, change: DocumentContentChange) -> RmdDocumentContentChange {
        self.parts.clear();
        for part in &change.parts {
            let elements = self.content.part(part.index);
            let (kind, first_element, first_record) = match part.change {
                PartChange::New => (RMD_PART_NEW, 0, 0),
                PartChange::Replaced => (RMD_PART_REPLACED, 0, 0),
                PartChange::Elements { from, record } => {
                    (RMD_PART_ELEMENTS_CHANGED, narrow(from), narrow(record))
                }
            };
            self.parts.push(RmdChangedPart {
                id: part.id,
                index: part.index,
                element_count: elements.map_or(0, |(_, elements)| elements.elements().len()),
                change: kind,
                first_element,
                first_record,
                same_element_count: narrow(part.same_element_count),
            });
        }
        self.change = change;
        RmdDocumentContentChange {
            parts: pointer(&self.parts),
            part_count: self.parts.len(),
            removed: pointer(&self.change.removed),
            removed_count: self.change.removed.len(),
            waiting_start: self.content.hidden_wait().unwrap_or(RMD_NO_INDEX),
        }
    }
}

impl RmdDocumentContentChange {
    const fn empty() -> Self {
        Self {
            parts: ptr::null(),
            part_count: 0,
            removed: ptr::null(),
            removed_count: 0,
            waiting_start: RMD_NO_INDEX,
        }
    }
}

impl RmdTextElementContents {
    const fn empty() -> Self {
        Self {
            block: 0,
            records: ptr::null(),
            record_count: 0,
            text: ptr::null(),
            text_length: 0,
            strings: ptr::null(),
            strings_length: 0,
            string_ends: ptr::null(),
            string_count: 0,
            containers: ptr::null(),
            container_count: 0,
            card_containers: ptr::null(),
            card_container_count: 0,
            cuts: ptr::null(),
            cut_count: 0,
            open_quotes: ptr::null(),
            open_quote_count: 0,
            text_start: 0,
            first_record: 0,
            first_child: RMD_NO_INDEX,
            end_child: RMD_NO_INDEX,
            marker_digits: 0,
            half_ems: 0,
            paragraph_count: 0,
            line_break_count: 0,
            content: RMD_PART_TEXT,
            direction: RMD_WRITING_DIRECTION_NATURAL,
            has_images: false,
        }
    }

    fn new(element: &TextElement) -> Self {
        let (strings, string_ends) = element.strings();
        Self {
            block: element.block,
            records: pointer(&element.records).cast(),
            record_count: element.records.len(),
            text: pointer(&element.text),
            text_length: element.text.len(),
            strings: pointer(strings.as_bytes()),
            strings_length: strings.len(),
            string_ends: pointer(string_ends),
            string_count: string_ends.len(),
            containers: pointer(&element.containers).cast(),
            container_count: element.containers.len(),
            card_containers: pointer(&element.card_containers).cast(),
            card_container_count: element.card_containers.len(),
            cuts: pointer(&element.cuts).cast(),
            cut_count: element.cuts.len(),
            open_quotes: pointer(&element.open_quotes),
            open_quote_count: element.open_quotes.len(),
            text_start: element.text_start,
            first_record: element.first_record,
            first_child: element
                .children
                .as_ref()
                .map_or(RMD_NO_INDEX, |range| range.start),
            end_child: element
                .children
                .as_ref()
                .map_or(RMD_NO_INDEX, |range| range.end),
            marker_digits: element.marker_digits,
            half_ems: element.counts.half_ems,
            paragraph_count: element.counts.paragraphs,
            line_break_count: element.counts.line_breaks,
            content: part_content(element.content),
            direction: match element.direction {
                Some(WritingDirection::LeftToRight) => RMD_WRITING_DIRECTION_LEFT_TO_RIGHT,
                Some(WritingDirection::RightToLeft) => RMD_WRITING_DIRECTION_RIGHT_TO_LEFT,
                None => RMD_WRITING_DIRECTION_NATURAL,
            },
            has_images: element.has_images && !is_table_row(element),
        }
    }
}

/// Returns whether an element is a row of a table.
fn is_table_row(element: &TextElement) -> bool {
    let root = element.records.first();
    root.is_some_and(|root| root.kind == RecordKind::Table)
}

/// Returns what a part of a block holds as the C ABI holds it.
pub(crate) const fn part_content(content: PartContent) -> RmdPartContent {
    match content {
        PartContent::Text => RMD_PART_TEXT,
        PartContent::Marker => RMD_PART_MARKER,
        PartContent::Card => RMD_PART_CARD,
    }
}

/// Converts an index to the width that the C ABI gives it. A document has fewer than 2^32 code
/// units, so the value never saturates.
fn narrow(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}
