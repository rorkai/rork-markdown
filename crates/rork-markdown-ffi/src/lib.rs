//! The C ABI of the rork-markdown core.
//!
//! A host app creates a parser, appends the UTF-8 text of a streamed reply as it arrives and
//! applies the patches that the parser returns. Every patch and every export comes back in a
//! buffer that owns its bytes until the host frees it.
//!
//! A host that shows the reply also creates a reply layout and updates it with the parser after
//! each append. The layout splits the reply into parts, one for most blocks and one for each piece
//! of a long list or quote, and each part into units that are laid out on their own. An update
//! says which parts and units changed, and the host takes those units and reads their records and
//! text.
//!
//! A host lays out each paragraph into a display list, with the fonts that it adds to a font
//! state, and draws the display list's line groups, whose bytes `docs/DisplayList.md` specifies.
//! It reads the accessibility tree and the spoken form of each formula that a screen reader asks
//! for. It measures the cells of a table and takes the widths of the table's columns.
//!
//! Every symbol starts with the prefix rmd. A function that acts on an object is named
//! `rmd_<object>_<verb>`, such as `rmd_parser_append`. A host creates a parser, a reply layout, a
//! font state, a display list or a formula's accessibility with its `_create` function. It frees
//! it, like the buffers that a parser returns and the units of a reply layout, with its `_free`
//! function.
//!
//! An export borrows its pointer inputs only while it runs and keeps no pointer to them. The free
//! functions are the exception, because they take ownership of the object that their argument
//! points to. So are `rmd_font_state_add_font`, `rmd_font_state_set_fallback_provider` and
//! `rmd_font_state_set_break_iterator`, which take ownership of the context of their source,
//! provider or iterator, whatever status they return.
//! An object that a call returns with `RMD_OK` belongs to the host, and the call's documentation
//! names the function that frees it. The bytes that `rmd_buffer_bytes` and
//! `rmd_display_list_line_group_bytes` return stay their object's, and so do the nodes, tokens
//! and text that a formula's accessibility lends and the records and text that a unit lends. They
//! are valid until the host frees the object. What an update of a reply layout lends is valid for as
//! long as `RmdReplyChange` says.
//!
//! Every export except `rmd_abi_version` returns a status code. Before an export does anything
//! else, it sets each output pointer and length to null or zero, so an output the call did not
//! produce is always empty. A free function takes the address of the caller's pointer instead,
//! and it sets that pointer to null. The byte array that a caller passes to
//! `rmd_parser_last_error` is written only when the whole message fits.
//!
//! A parser allows one buffer out at a time, so a call that would return a second one returns
//! `RMD_BUSY` until the host frees the first. Each export catches a panic inside itself and
//! returns `RMD_PANIC` with empty outputs, so a panic never unwinds into the caller. A panic in a
//! call that takes a parser poisons that parser, and a panic in a call that changes a reply layout
//! empties that layout.
//!
//! A parser and a reply layout are not thread-safe, so the host calls each of them from one thread
//! at a time. A unit of a reply layout and a formula's accessibility never change once they are
//! created, so several threads may read one at once. Several threads may also call into one font
//! state or display list at once. A panic in such a call leaves the object usable, because a layout
//! that panics drops the scratch memory it used. A free function is the exception, and the host
//! calls it only once every other call with the object has returned.
//!
//! `rmd_parser_export` checks its arguments and returns `RMD_UNSUPPORTED`, because the core cannot
//! export yet.
//!
//! With the `panic-injection` feature, an export panics while the `RMD_INJECT_PANIC` environment
//! variable holds its name, such as `rmd_parser_append`. The panic comes where the export's own
//! work begins, after it has cleared its outputs and checked its arguments. `rmd_parser_create`,
//! `rmd_reply_layout_create` and `rmd_font_state_create` panic after they allocate their object,
//! and each free function panics after it has taken the caller's pointer and before it drops what
//! it pointed to. A build without the feature holds no injection code.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::mem::{self, MaybeUninit};
use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rork_markdown_core::{MathDelimiters, Parser, TextCounts, TextMetrics};

mod accessibility;
#[cfg(feature = "panic-injection")]
mod injection;
mod layout;
mod reply;
mod table;

pub use accessibility::{
    RMD_MATH_EXPRESSION_FENCED, RMD_MATH_EXPRESSION_FRACTION, RMD_MATH_EXPRESSION_IDENTIFIER,
    RMD_MATH_EXPRESSION_NUMBER, RMD_MATH_EXPRESSION_OPERATOR, RMD_MATH_EXPRESSION_ROOT,
    RMD_MATH_EXPRESSION_ROW, RMD_MATH_EXPRESSION_SUB_SUPERSCRIPT, RMD_MATH_EXPRESSION_TABLE,
    RMD_MATH_EXPRESSION_TABLE_CELL, RMD_MATH_EXPRESSION_TABLE_ROW, RMD_MATH_EXPRESSION_TEXT,
    RMD_MATH_EXPRESSION_UNDER_OVER, RMD_SPOKEN_BASELINE, RMD_SPOKEN_CHOOSE, RMD_SPOKEN_COLUMN,
    RMD_SPOKEN_END_BINOMIAL, RMD_SPOKEN_END_FRACTION, RMD_SPOKEN_END_LAYOUT, RMD_SPOKEN_END_MATRIX,
    RMD_SPOKEN_END_ROOT, RMD_SPOKEN_ENDSCRIPTS, RMD_SPOKEN_MODIFYING_ABOVE,
    RMD_SPOKEN_MODIFYING_BELOW, RMD_SPOKEN_NAME, RMD_SPOKEN_NOT, RMD_SPOKEN_NUMBER,
    RMD_SPOKEN_OVER, RMD_SPOKEN_OVERSCRIPT, RMD_SPOKEN_ROOT_INDEX, RMD_SPOKEN_ROW,
    RMD_SPOKEN_START_BINOMIAL, RMD_SPOKEN_START_FRACTION, RMD_SPOKEN_START_LAYOUT,
    RMD_SPOKEN_START_MATRIX, RMD_SPOKEN_START_ROOT, RMD_SPOKEN_SUBSCRIPT, RMD_SPOKEN_SUPERSCRIPT,
    RMD_SPOKEN_SYMBOL, RMD_SPOKEN_TEXT, RMD_SPOKEN_UNDERSCRIPT, RMD_SPOKEN_WITH,
    RmdFormulaAccessibility, RmdMathExpressionKind, RmdMathExpressionNode, RmdSpokenToken,
    RmdSpokenTokenKind, rmd_formula_accessibility_create, rmd_formula_accessibility_expression,
    rmd_formula_accessibility_free, rmd_formula_accessibility_spoken_form,
    rmd_formula_accessibility_text,
};

pub use layout::{
    RMD_AFFINITY_DOWNSTREAM, RMD_AFFINITY_UPSTREAM, RMD_FONT_TRAIT_BOLD, RMD_FONT_TRAIT_ITALIC,
    RMD_FONT_TRAIT_MONOSPACED_DIGITS, RMD_LINE_HEIGHT_EXACT, RMD_LINE_HEIGHT_LEADING,
    RMD_LINE_HEIGHT_MULTIPLE, RMD_LINE_HEIGHT_NATURAL, RMD_LIST_MARKER_CIRCLE,
    RMD_LIST_MARKER_COMPLETED_TASK, RMD_LIST_MARKER_DISC, RMD_LIST_MARKER_SQUARE,
    RMD_LIST_MARKER_TASK, RMD_MAXIMUM_TEXT_DEPTH, RMD_MEASURED_WORDS_EVERY,
    RMD_MEASURED_WORDS_FIRST, RMD_MEASURED_WORDS_NONE, RMD_NO_INDEX,
    RMD_PATH_ELEMENT_ADD_CURVE_TO_POINT, RMD_PATH_ELEMENT_ADD_LINE_TO_POINT,
    RMD_PATH_ELEMENT_ADD_QUAD_CURVE_TO_POINT, RMD_PATH_ELEMENT_CLOSE_SUBPATH,
    RMD_PATH_ELEMENT_MOVE_TO_POINT, RMD_RECTANGLE_BACKGROUND, RMD_RECTANGLE_RULE,
    RMD_RECTANGLE_STRIKETHROUGH, RMD_RECTANGLE_UNDERLINE, RMD_TAB_ALIGNMENT_LEFT,
    RMD_TAB_ALIGNMENT_NATURAL, RMD_WRITING_DIRECTION_LEFT_TO_RIGHT, RMD_WRITING_DIRECTION_NATURAL,
    RMD_WRITING_DIRECTION_RIGHT_TO_LEFT, RmdAffinity, RmdAttachment, RmdBreakIterator,
    RmdBulletBoundsCallback, RmdCascadeFontCallback, RmdCodeColor, RmdCodePointRange,
    RmdCopyOutlineCallback, RmdCopyTableCallback, RmdDisplayList, RmdFallbackFontCallback,
    RmdFallbackProvider, RmdFeature, RmdFontMatrix, RmdFontMetrics, RmdFontSource, RmdFontState,
    RmdFontTable, RmdFontTraits, RmdFormula, RmdFormulaDelimiters, RmdFormulaFonts,
    RmdFormulaFontsCallback, RmdFormulas, RmdGlyphBounds, RmdGraphemeEdges, RmdImageSizeCallback,
    RmdLayoutStyle, RmdLayoutStyleValues, RmdLineBreaksCallback, RmdLineHeightRule,
    RmdListItemStart, RmdListMarker, RmdListMarkerKind, RmdListStyle, RmdMeasuredWords, RmdOutline,
    RmdPadding, RmdParagraphStyle, RmdPathElement, RmdPathElementKind, RmdPoint, RmdQuote,
    RmdQuoteStyle, RmdQuotedText, RmdRect, RmdRectangleKind, RmdReleaseCallback, RmdSelectionRect,
    RmdSizedFontCallback, RmdSpan, RmdSplitsLigatureCallback, RmdStyleFontCallback, RmdStyleRun,
    RmdStyledParagraphs, RmdTabAlignment, RmdTabStop, RmdTextAttachment, RmdTextExtent,
    RmdTextFonts, RmdTextFormula, RmdTextHeading, RmdTextLink, RmdTextPosition, RmdTextRange,
    RmdTextRun, RmdTextShape, RmdTextStyle, RmdThematicBreak, RmdUnit, RmdUnitContents,
    RmdUnitLayout, RmdUnitLine, RmdUnitParagraph, RmdUnitRectangle, RmdUnitText,
    RmdUnitTextContents, RmdUnitTextOptions, RmdVariation, RmdWritingDirection,
    rmd_display_list_caret_rect, rmd_display_list_closest_position, rmd_display_list_create,
    rmd_display_list_formulas_shown_as_source, rmd_display_list_free,
    rmd_display_list_grapheme_edges, rmd_display_list_line_group_bytes,
    rmd_display_list_line_group_count, rmd_display_list_line_rects,
    rmd_display_list_selection_rects, rmd_font_state_add_font, rmd_font_state_create,
    rmd_font_state_free, rmd_font_state_set_break_iterator, rmd_font_state_set_fallback_provider,
    rmd_grapheme_cluster_ends, rmd_layout_style_create, rmd_layout_style_free,
    rmd_layout_unit_card_insets, rmd_unit_layout_contents, rmd_unit_layout_create,
    rmd_unit_layout_decorations, rmd_unit_layout_free, rmd_unit_layout_paragraph,
    rmd_unit_text_contents, rmd_unit_text_create, rmd_unit_text_free,
};

pub use reply::{
    RMD_LINES_PER_UNIT, RMD_PART_BLOCK_BITS, RMD_PART_CARD, RMD_PART_MARKER, RMD_PART_NEW,
    RMD_PART_REPLACED, RMD_PART_TEXT, RMD_PART_UNITS_CHANGED, RMD_PLAIN_TEXT_PART, RMD_RECORD_CELL,
    RMD_RECORD_CODE, RMD_RECORD_CODE_SPAN, RMD_RECORD_EMPHASIS, RMD_RECORD_HEADING,
    RMD_RECORD_HTML, RMD_RECORD_IMAGE, RMD_RECORD_INLINE_HTML, RMD_RECORD_INLINE_MATH,
    RMD_RECORD_ITEM, RMD_RECORD_LINK, RMD_RECORD_LIST, RMD_RECORD_MATH, RMD_RECORD_PARAGRAPH,
    RMD_RECORD_QUOTE, RMD_RECORD_REPLACED, RMD_RECORD_ROW, RMD_RECORD_SHOWS_WAITING_TEXT,
    RMD_RECORD_STRIKETHROUGH, RMD_RECORD_STRONG, RMD_RECORD_TABLE, RMD_RECORD_TEXT,
    RMD_RECORD_THEMATIC_BREAK, RmdChangedPart, RmdContainer, RmdCutContainer, RmdLayoutUnit,
    RmdLayoutUnitContents, RmdPartChange, RmdPartContent, RmdRecord, RmdRecordKind, RmdReplyChange,
    RmdReplyLayout, rmd_layout_unit_contents, rmd_layout_unit_free, rmd_layout_unit_is_equal,
    rmd_reply_layout_create, rmd_reply_layout_free, rmd_reply_layout_show_plain_text,
    rmd_reply_layout_show_waiting_text, rmd_reply_layout_unit, rmd_reply_layout_update,
};

pub use table::{RmdCellWidths, RmdTableMetrics, rmd_table_column_widths};

#[cfg(feature = "panic-injection")]
use injection::panic_if_selected;

/// A status code that every export except `rmd_abi_version` returns.
pub type RmdStatus = u32;

/// The call succeeded and its outputs are set.
pub const RMD_OK: RmdStatus = 0_u32;

/// Nothing visible changed. No buffer comes back, and the revision stays the same.
pub const RMD_NO_CHANGE: RmdStatus = 1_u32;

/// A buffer from this parser is still out. The parser is unchanged, and the call's outputs are
/// empty.
pub const RMD_BUSY: RmdStatus = 2_u32;

/// An argument is invalid, such as a null pointer where a call needs a value. Each export lists
/// its other invalid cases. The parser is unchanged, and the call's output pointers and lengths
/// are empty.
pub const RMD_INVALID_ARGUMENT: RmdStatus = 3_u32;

/// The parser already served a snapshot at its current revision.
pub const RMD_SNAPSHOT_SERVED: RmdStatus = 4_u32;

/// An earlier panic poisoned the parser.
///
/// Every later call on the parser returns this, except `rmd_parser_last_error` and `rmd_parser_free`.
pub const RMD_POISONED: RmdStatus = 5_u32;

/// The call caught a panic, and its outputs are empty.
pub const RMD_PANIC: RmdStatus = 6_u32;

/// This build does not implement the export or the option. The parser is unchanged, and the call's
/// output pointers and lengths are empty.
pub const RMD_UNSUPPORTED: RmdStatus = 7_u32;

/// The layout could not shape the text or place its glyphs, and the call's outputs are empty.
pub const RMD_LAYOUT_FAILED: RmdStatus = 8_u32;

/// The version of this C ABI, which `rmd_abi_version` returns.
///
/// The version changes whenever an export's signature or meaning changes. It is never 0, because
/// `rmd_abi_version` returns 0 only when it fails.
pub const RMD_ABI_VERSION: u32 = 30_u32;

/// The option of `rmd_parser_create` that reads a single `$` on each side of an inline formula as
/// math, as in `$x^2$`.
pub const RMD_PARSER_MATH_DOLLAR: u32 = 1_u32 << 0;

/// The option of `rmd_parser_create` that reads `$$` at the start of a line as the opening
/// delimiter of a display formula that `$$` closes.
pub const RMD_PARSER_MATH_DOUBLE_DOLLAR: u32 = 1_u32 << 1;

/// The option of `rmd_parser_create` that reads `\(` and `\)` around an inline formula as math.
pub const RMD_PARSER_MATH_PARENTHESES: u32 = 1_u32 << 2;

/// The option of `rmd_parser_create` that reads `\[` at the start of a line as the opening
/// delimiter of a display formula that `\]` closes.
pub const RMD_PARSER_MATH_BRACKETS: u32 = 1_u32 << 3;

/// The option of `rmd_parser_create` that reads a fenced code block whose info string is `math`
/// as a display formula.
pub const RMD_PARSER_MATH_FENCE: u32 = 1_u32 << 4;

/// Every math option of `rmd_parser_create`, as one number that Swift can import.
pub const RMD_PARSER_MATH_ALL: u32 = 0x1F_u32;

const _: () = assert!(
    RMD_PARSER_MATH_ALL
        == RMD_PARSER_MATH_DOLLAR
            | RMD_PARSER_MATH_DOUBLE_DOLLAR
            | RMD_PARSER_MATH_PARENTHESES
            | RMD_PARSER_MATH_BRACKETS
            | RMD_PARSER_MATH_FENCE
);

/// A format that `rmd_parser_export` writes.
pub type RmdExportFormat = u32;

/// The export format for the plain text that a reader sees.
pub const RMD_EXPORT_PLAIN_TEXT: RmdExportFormat = 0_u32;

/// The export format for HTML that escapes all text and attributes and leaves out raw HTML.
pub const RMD_EXPORT_HTML: RmdExportFormat = 1_u32;

/// A streaming parser for one reply.
///
/// Create one with `rmd_parser_create` and destroy it with `rmd_parser_free`. The host never reads
/// its fields.
#[derive(Debug)]
pub struct RmdParser {
    state: State,
    poisoned: Cell<bool>,
    last_error: RefCell<Vec<u8>>,
}

/// Bytes that a parser returns, such as a patch or an export.
///
/// The buffer owns its bytes. Read them with `rmd_buffer_bytes` and free the buffer with
/// `rmd_buffer_free`. The buffer stays valid after its parser is freed.
#[derive(Debug)]
pub struct RmdBuffer {
    bytes: Box<[u8]>,
    _lease: Lease,
}

/// The core parser of a reply, with what keeps it busy while a buffer is out.
#[derive(Debug)]
struct State {
    parser: Parser,
    buffer_out: Arc<AtomicBool>,
}

/// Keeps a parser busy until the buffer that holds it is dropped.
#[derive(Debug)]
struct Lease(Arc<AtomicBool>);

/// What a parser's work produced, before the export writes its outputs.
enum Outcome {
    Buffer(Box<RmdBuffer>),
    Status(RmdStatus),
    Failure(RmdStatus, String),
}

/// An export of the C ABI, named in failure messages and by the panic-injection feature.
#[derive(Clone, Copy)]
enum Function {
    AbiVersion,
    Create,
    Append,
    Finish,
    Reset,
    Snapshot,
    Export,
    BufferBytes,
    BufferFree,
    LastError,
    Free,
    FontStateCreate,
    FontStateAddFont,
    FontStateSetFallbackProvider,
    FontStateSetBreakIterator,
    FontStateFree,
    GraphemeClusterEnds,
    DisplayListCreate,
    DisplayListLineGroupCount,
    DisplayListLineGroupBytes,
    DisplayListClosestPosition,
    DisplayListCaretRect,
    DisplayListSelectionRects,
    DisplayListLineRects,
    DisplayListGraphemeEdges,
    DisplayListFormulasShownAsSource,
    DisplayListFree,
    LayoutStyleCreate,
    LayoutStyleFree,
    UnitTextCreate,
    UnitTextContents,
    UnitTextFree,
    UnitLayoutCreate,
    UnitLayoutContents,
    UnitLayoutParagraph,
    UnitLayoutDecorations,
    UnitLayoutFree,
    ReplyLayoutCreate,
    ReplyLayoutUpdate,
    ReplyLayoutShowPlainText,
    ReplyLayoutShowWaitingText,
    ReplyLayoutUnit,
    ReplyLayoutFree,
    LayoutUnitContents,
    LayoutUnitCardInsets,
    LayoutUnitIsEqual,
    LayoutUnitFree,
    FormulaAccessibilityCreate,
    FormulaAccessibilityExpression,
    FormulaAccessibilitySpokenForm,
    FormulaAccessibilityText,
    FormulaAccessibilityFree,
    TextCounts,
    EstimatedHeight,
    TableColumnWidths,
}

/// Returns the version of this C ABI.
///
/// A host compares the result with the `RMD_ABI_VERSION` of the header it was built with, once
/// before it creates a parser. A result of 0 means the call failed, and the host treats the core
/// as incompatible.
#[unsafe(no_mangle)]
pub extern "C" fn rmd_abi_version() -> u32 {
    guarded(0, || {
        panic_if_selected(Function::AbiVersion);
        RMD_ABI_VERSION
    })
}

/// Creates a parser at generation 1.
///
/// On `RMD_OK`, `*out_parser` holds a parser that the caller owns and destroys with
/// `rmd_parser_free`. `flags` holds the `RMD_PARSER_MATH_` options of the TeX delimiters that the
/// parser reads as math, and 0 keeps math off. The parser keeps them for its whole life,
/// `rmd_parser_reset` included. A flag that this build does not know returns `RMD_UNSUPPORTED`. A
/// null `out_parser` returns `RMD_INVALID_ARGUMENT`. A panic leaves `*out_parser` null, and there
/// is nothing to free.
///
/// # Safety
///
/// `out_parser` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_parser_create(
    flags: u32,
    out_parser: Option<&mut MaybeUninit<*mut RmdParser>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_parser) = clear(out_parser, ptr::null_mut()) else {
            return RMD_INVALID_ARGUMENT;
        };
        let Some(math) = math_delimiters(flags) else {
            return RMD_UNSUPPORTED;
        };
        let parser = Box::new(RmdParser::new(math));
        panic_if_selected(Function::Create);
        *out_parser = Box::into_raw(parser);
        RMD_OK
    })
}

/// Appends UTF-8 bytes to the reply and returns a patch for what changed.
///
/// On `RMD_OK`, `*out_buffer` holds a buffer that the caller owns and frees with
/// `rmd_buffer_free`. An append that changes nothing visible, including an empty one,
/// returns `RMD_NO_CHANGE` and no buffer. `bytes` may be null when `len` is 0. An append after
/// `rmd_parser_finish` returns `RMD_INVALID_ARGUMENT`. The call borrows `parser` and reads `bytes` only while it runs, and it keeps no pointer to
/// either.
///
/// The bytes may end inside a UTF-8 sequence or between a CR and an LF. The parser keeps those
/// trailing bytes, at most three, until the next append or the finish, so the host passes each
/// transport chunk as it arrives. Malformed UTF-8 does not fail the call. Each maximal invalid
/// subpart reads as U+FFFD, and the patch flags that it replaced input.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_parser_create` that no other thread is using. `bytes` points
/// to `len` readable bytes unless `len` is 0. `out_buffer` is null or points to aligned storage
/// for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_parser_append(
    parser: Option<&mut RmdParser>,
    bytes: *const u8,
    len: usize,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        let (Some(parser), Some(out_buffer)) = (parser, out_buffer) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `bytes` points to `len` readable bytes unless `len`
        // is 0, and `input` checks the null pointer.
        let Some(bytes) = (unsafe { input(bytes, len) }) else {
            return RMD_INVALID_ARGUMENT;
        };
        parser.run(Function::Append, out_buffer, |state| state.append(bytes))
    })
}

/// Ends the reply and returns a patch that resolves every marker the parser still withholds.
///
/// After this call, the visible model equals a fresh parse of the whole reply. If an input limit
/// tripped earlier, the text it covers keeps the plain-text form that earlier patches gave it, and
/// the rest of the reply follows a fresh parse. A finish that changes nothing visible returns
/// `RMD_NO_CHANGE`, and so does a second finish.
///
/// On `RMD_OK`, `*out_buffer` holds a buffer that the caller owns and frees with
/// `rmd_buffer_free`. The call borrows `parser` only while it runs.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_parser_create` that no other thread is using. `out_buffer` is
/// null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_parser_finish(
    parser: Option<&mut RmdParser>,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        let (Some(parser), Some(out_buffer)) = (parser, out_buffer) else {
            return RMD_INVALID_ARGUMENT;
        };
        parser.run(Function::Finish, out_buffer, State::finish)
    })
}

/// Replaces the reply with a full text under a newer generation.
///
/// The result is a full replacement for `generation` at revision 1. The parser frees the old
/// generation before it reads the new text, and the new reply stays open for more appends, even
/// after `rmd_parser_finish`. A generation that is not newer than the parser's returns
/// `RMD_INVALID_ARGUMENT`.
///
/// On `RMD_OK`, `*out_buffer` holds a buffer that the caller owns and frees with
/// `rmd_buffer_free`. The call borrows `parser` and reads `bytes` only while it runs, and it keeps no pointer to
/// either.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_parser_create` that no other thread is using. `bytes` points
/// to `len` readable bytes unless `len` is 0. `out_buffer` is null or points to aligned storage
/// for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_parser_reset(
    parser: Option<&mut RmdParser>,
    generation: u64,
    bytes: *const u8,
    len: usize,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        let (Some(parser), Some(out_buffer)) = (parser, out_buffer) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `bytes` points to `len` readable bytes unless `len`
        // is 0, and `input` checks the null pointer.
        let Some(bytes) = (unsafe { input(bytes, len) }) else {
            return RMD_INVALID_ARGUMENT;
        };
        parser.run(Function::Reset, out_buffer, |state| {
            state.reset(generation, bytes)
        })
    })
}

/// Returns a full replacement of the live generation at the parser's current revision.
///
/// A host asks for one when it finds a gap in the revisions it applied or rejects a patch. The
/// parser serves at most one snapshot per revision, so a second request without new input returns
/// `RMD_SNAPSHOT_SERVED`.
///
/// On `RMD_OK`, `*out_buffer` holds a buffer that the caller owns and frees with
/// `rmd_buffer_free`. The call borrows `parser` only while it runs.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_parser_create` that no other thread is using. `out_buffer` is
/// null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_parser_snapshot(
    parser: Option<&mut RmdParser>,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        let (Some(parser), Some(out_buffer)) = (parser, out_buffer) else {
            return RMD_INVALID_ARGUMENT;
        };
        parser.run(Function::Snapshot, out_buffer, State::snapshot)
    })
}

/// Exports a range of the reply as plain text or HTML.
///
/// `start` and `end` are UTF-16 offsets into the reply's source text. The range is half-open, so
/// it covers `start` up to but not including `end`, and an empty range exports nothing. If `start`
/// is greater than `end` or `end` is past the end of the source, the call returns `RMD_INVALID_ARGUMENT`.
/// An endpoint inside a grapheme cluster moves outward to the edge of that cluster, so an export
/// never splits one.
///
/// A host maps a selection to these offsets through the source map of each block it touches.
/// `format` is `RMD_EXPORT_PLAIN_TEXT` or `RMD_EXPORT_HTML`, and any other value returns
/// `RMD_INVALID_ARGUMENT`. The buffer holds UTF-8.
///
/// On `RMD_OK`, `*out_buffer` holds a buffer that the caller owns and frees with
/// `rmd_buffer_free`. The call borrows `parser` only while it runs.
///
/// The core cannot export yet, so a call with valid arguments returns `RMD_UNSUPPORTED`.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_parser_create` that no other thread is using. `out_buffer` is
/// null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_parser_export(
    parser: Option<&mut RmdParser>,
    start: u32,
    end: u32,
    format: RmdExportFormat,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        let (Some(parser), Some(out_buffer)) = (parser, out_buffer) else {
            return RMD_INVALID_ARGUMENT;
        };
        parser.run(Function::Export, out_buffer, |state| {
            state.export(start, end, format)
        })
    })
}

/// Returns a pointer to a buffer's bytes and their count.
///
/// `*out_bytes` points into the buffer, which still owns the bytes, so the caller never frees that
/// pointer. The bytes stay valid and unchanged until the buffer is freed. The call borrows
/// `buffer` only while it runs. A panic leaves both outputs empty and the buffer out.
///
/// # Safety
///
/// `buffer` is null or a buffer from this library that has not been freed. `out_bytes` and
/// `out_len` are null or point to aligned storage for their types, which may be uninitialized.
/// The two outputs do not overlap, and nothing else reads or writes them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_buffer_bytes(
    buffer: Option<&RmdBuffer>,
    out_bytes: Option<&mut MaybeUninit<*const u8>>,
    out_len: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_bytes = clear(out_bytes, ptr::null());
        let out_len = clear(out_len, 0);
        let (Some(buffer), Some(out_bytes), Some(out_len)) = (buffer, out_bytes, out_len) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::BufferBytes);
        *out_bytes = buffer.bytes.as_ptr();
        *out_len = buffer.bytes.len();
        RMD_OK
    })
}

/// Frees a buffer and sets the caller's pointer to null.
///
/// The call takes ownership of the buffer that `*buffer` holds, and the pointer is invalid once the
/// call begins, whatever status it returns. The parser that returned the buffer can lend a new one
/// after this call.
///
/// If `buffer` itself is null, the call returns `RMD_INVALID_ARGUMENT`. If it points to a null pointer, the
/// call does nothing and returns `RMD_OK`, so freeing again through the same cleared pointer is
/// safe. If freeing the buffer panics, the call returns `RMD_PANIC` and the rest of the buffer
/// leaks.
///
/// # Safety
///
/// `buffer` is null or points to a pointer that is null or holds a buffer from this library. No
/// other thread is using that buffer, nothing else frees it, and no pointer from
/// `rmd_buffer_bytes` is read once the call begins.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_buffer_free(buffer: Option<&mut *mut RmdBuffer>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = buffer else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library,
            // that nothing else frees it and that nothing still reads its bytes. The caller's
            // pointer is already null.
            let buffer = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::BufferFree);
            drop(buffer);
        }
        RMD_OK
    })
}

/// Writes the message of the parser's last failure into a byte array that the caller owns.
///
/// The call borrows `parser` and `out_message` only while it runs.
/// The message is UTF-8 and has no terminating zero. The call writes it only if all of it fits in
/// `capacity` bytes, so the array never holds a partial message. Either way, `out_len` receives
/// the message's length in bytes. A caller can therefore call once with a `capacity` of 0 and then
/// again with an array of that length. This call works on a poisoned parser, and a parser without
/// a failure reports a length of 0. A panic writes nothing, reports a length of 0 and poisons the
/// parser, and the stored message stays for the next call.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_parser_create` that no other thread is using. `out_message`
/// points to `capacity` writable bytes unless `capacity` is 0. `out_len` is null or points to
/// aligned storage for a `size_t`, which may be uninitialized. The two outputs do not overlap,
/// and nothing else reads or writes them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_parser_last_error(
    parser: Option<&RmdParser>,
    out_message: *mut u8,
    capacity: usize,
    out_len: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_len = clear(out_len, 0);
        let (Some(parser), Some(out_len)) = (parser, out_len) else {
            return RMD_INVALID_ARGUMENT;
        };
        if out_message.is_null() && capacity > 0 {
            return RMD_INVALID_ARGUMENT;
        }
        let read = panic::catch_unwind(AssertUnwindSafe(|| {
            panic_if_selected(Function::LastError);
            let message = parser.last_error.borrow();
            if !message.is_empty() && message.len() <= capacity {
                // SAFETY: The caller guarantees that `out_message` points to `capacity` writable
                // bytes that do not overlap the parser, and the message is no longer than that.
                unsafe { ptr::copy_nonoverlapping(message.as_ptr(), out_message, message.len()) };
            }
            message.len()
        }));
        match read {
            Ok(len) => {
                *out_len = len;
                RMD_OK
            }
            Err(payload) => {
                parser.poisoned.set(true);
                discard(payload);
                RMD_PANIC
            }
        }
    })
}

/// Destroys a parser and sets the caller's pointer to null.
///
/// The call takes ownership of the parser that `*parser` holds, and the pointer is invalid once the
/// call begins, whatever status it returns.
/// If `parser` itself is null, the call returns `RMD_INVALID_ARGUMENT`. If it points to a null pointer, the
/// call does nothing and returns `RMD_OK`, so freeing again through the same cleared pointer is
/// safe. Otherwise the call consumes the parser in every outcome, including a poisoned parser and
/// a panic while the parser is dropped, in which case the rest of it leaks.
/// Buffers that the parser returned stay valid until they are freed.
///
/// # Safety
///
/// `parser` is null or points to a pointer that is null or holds a parser from `rmd_parser_create` that
/// no other thread is using and nothing else frees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_parser_free(parser: Option<&mut *mut RmdParser>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = parser else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees it, and the caller's pointer is already null.
            let parser = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::Free);
            drop(parser);
        }
        RMD_OK
    })
}

/// The counts of a text that estimate its height before its blocks are known.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RmdTextCounts {
    /// The width of the text in half ems, two for each character whose `East_Asian_Width` is Wide
    /// or Fullwidth and one for every other character, line breaks included.
    ///
    /// Value 2 of each `text` and `replaced` segment in a patch counts the same way.
    pub half_ems: usize,
    /// The number of lines that hold more than spaces, ended by a line feed, a carriage return or
    /// both.
    pub lines: usize,
    /// The number of runs of lines between lines that hold only spaces or nothing.
    pub paragraphs: usize,
}

/// Counts the width, the lines and the paragraphs of UTF-8 text.
///
/// A host estimates the height of a reply from these counts before it parses the reply. Each
/// character counts as it counts in the widths that a patch's segments carry. The count reads the
/// Markdown source, so it also counts the syntax that segments leave out. Bytes that are not UTF-8 count one half em for each byte
/// that does not continue a character. `bytes` may be null when `len` is 0. A null `out_counts`
/// returns `RMD_INVALID_ARGUMENT`. The call reads `bytes` only while it runs, and a panic leaves
/// `*out_counts` at zeros.
///
/// # Safety
///
/// `bytes` points to `len` readable bytes unless `len` is 0. `out_counts` is null or points to
/// aligned storage for the counts, which may be uninitialized and which nothing else reads or
/// writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_text_counts(
    bytes: *const u8,
    len: usize,
    out_counts: Option<&mut MaybeUninit<RmdTextCounts>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_counts) = clear(out_counts, RmdTextCounts::default()) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `bytes` points to `len` readable bytes unless `len`
        // is 0, and `input` checks the null pointer.
        let Some(bytes) = (unsafe { input(bytes, len) }) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TextCounts);
        let counts = TextCounts::from_bytes(bytes);
        *out_counts = RmdTextCounts {
            half_ems: counts.half_ems,
            lines: counts.lines,
            paragraphs: counts.paragraphs,
        };
        RMD_OK
    })
}

/// The measures of a style that estimate the height of its text, in points.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RmdTextMetrics {
    /// The point size of the text, which is one em.
    pub point_size: f64,
    /// The distance between the tops of two lines.
    pub line_height: f64,
    /// The space that each paragraph adds to its lines.
    pub paragraph_spacing: f64,
    /// The space that each paragraph after the first one adds. It is the space between two blocks
    /// for the counts of a source, where every paragraph stands for a block, and 0 for those of a
    /// parsed block.
    pub block_spacing: f64,
}

/// Estimates the height in points of text that is not laid out yet, when it wraps at a width.
///
/// `counts` holds the counts of a source, as `rmd_text_counts` gives them, or those of a parsed
/// block or a part of it. Each paragraph, heading and table row of a block counts as a paragraph,
/// and `lines` is their number plus that of the line breaks. A code block has its number of lines,
/// no paragraphs and an infinite `width`, which estimates it as if no line wraps. Every block has
/// at least one line, also without text.
///
/// Every line of the text can wrap onto more lines, and the estimate takes the last of these as
/// half full. Even at a `width` of 0, a line is half an em wide. `image_height` is the height that
/// the images in the text take beyond their lines. The result is rounded up to a whole point.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `out_height` is null. It may run on any thread. A
/// panic leaves `*out_height` at 0.
///
/// # Safety
///
/// `out_height` is null or points to aligned storage for a `double` that the caller owns. The
/// storage may be uninitialized, nothing else reads or writes it during the call, and the library
/// keeps no pointer to it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_estimated_height(
    metrics: RmdTextMetrics,
    counts: RmdTextCounts,
    width: f64,
    image_height: f64,
    out_height: Option<&mut MaybeUninit<f64>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_height) = clear(out_height, 0.0) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::EstimatedHeight);
        let counts = TextCounts {
            half_ems: counts.half_ems,
            lines: counts.lines,
            paragraphs: counts.paragraphs,
        };
        let metrics = TextMetrics {
            point_size: metrics.point_size,
            line_height: metrics.line_height,
            paragraph_spacing: metrics.paragraph_spacing,
            block_spacing: metrics.block_spacing,
        };
        *out_height = counts.estimated_height(&metrics, width, image_height);
        RMD_OK
    })
}

/// Returns the TeX delimiters that the options of `rmd_parser_create` turn on, or `None` when
/// `flags` holds a bit that no option uses.
fn math_delimiters(flags: u32) -> Option<MathDelimiters> {
    if flags & !RMD_PARSER_MATH_ALL != 0 {
        return None;
    }
    let options = [
        (RMD_PARSER_MATH_DOLLAR, MathDelimiters::DOLLAR),
        (RMD_PARSER_MATH_DOUBLE_DOLLAR, MathDelimiters::DOUBLE_DOLLAR),
        (RMD_PARSER_MATH_PARENTHESES, MathDelimiters::PARENTHESES),
        (RMD_PARSER_MATH_BRACKETS, MathDelimiters::BRACKETS),
        (RMD_PARSER_MATH_FENCE, MathDelimiters::FENCE),
    ];
    Some(
        options
            .into_iter()
            .filter(|&(flag, _)| flags & flag != 0)
            .fold(MathDelimiters::default(), |math, (_, delimiter)| {
                math | delimiter
            }),
    )
}

impl RmdParser {
    fn new(math: MathDelimiters) -> Self {
        Self {
            state: State {
                parser: Parser::with_math(math),
                buffer_out: Arc::new(AtomicBool::new(false)),
            },
            poisoned: Cell::new(false),
            last_error: RefCell::new(Vec::new()),
        }
    }

    /// Runs an export's work on the parser and writes the buffer it returns.
    fn run(
        &mut self,
        function: Function,
        out_buffer: &mut *mut RmdBuffer,
        work: impl FnOnce(&mut State) -> Outcome,
    ) -> RmdStatus {
        match self.call(function, work) {
            Ok(Outcome::Buffer(buffer)) => {
                *out_buffer = Box::into_raw(buffer);
                RMD_OK
            }
            Ok(Outcome::Status(status)) | Err(status) => status,
            Ok(Outcome::Failure(status, message)) => {
                self.last_error.replace(message.into_bytes());
                status
            }
        }
    }

    /// Runs an export's work on the parser.
    ///
    /// A poisoned parser gives `RMD_POISONED` without running the work. If the work panics, the
    /// parser is poisoned and keeps the panic's message as its last error.
    fn call<T>(
        &mut self,
        function: Function,
        work: impl FnOnce(&mut State) -> T,
    ) -> Result<T, RmdStatus> {
        if self.poisoned.get() {
            return Err(RMD_POISONED);
        }
        panic::catch_unwind(AssertUnwindSafe(|| {
            panic_if_selected(function);
            work(&mut self.state)
        }))
        .map_err(|payload| {
            self.poisoned.set(true);
            let message = panic_message(function, payload.as_ref());
            discard(payload);
            self.last_error.replace(message.into_bytes());
            RMD_PANIC
        })
    }
}

impl State {
    fn append(&mut self, bytes: &[u8]) -> Outcome {
        if let Some(busy) = self.busy(Function::Append) {
            return busy;
        }
        if self.parser.is_finished() {
            return Outcome::Failure(
                RMD_INVALID_ARGUMENT,
                "rmd_parser_append was called after rmd_parser_finish. Start a new reply with rmd_parser_reset."
                    .to_owned(),
            );
        }
        let patch = self.parser.push(bytes);
        self.lend_or_no_change(patch)
    }

    fn finish(&mut self) -> Outcome {
        if let Some(busy) = self.busy(Function::Finish) {
            return busy;
        }
        let patch = self.parser.finish();
        self.lend_or_no_change(patch)
    }

    fn reset(&mut self, generation: u64, bytes: &[u8]) -> Outcome {
        if let Some(busy) = self.busy(Function::Reset) {
            return busy;
        }
        match self.parser.reset(generation, bytes) {
            Ok(patch) => self.lend(patch),
            Err(error) => Outcome::Failure(
                RMD_INVALID_ARGUMENT,
                format!("rmd_parser_reset failed because {error}. Pass a newer generation."),
            ),
        }
    }

    fn snapshot(&mut self) -> Outcome {
        if let Some(busy) = self.busy(Function::Snapshot) {
            return busy;
        }
        match self.parser.snapshot() {
            Some(patch) => self.lend(patch),
            None => Outcome::Failure(
                RMD_SNAPSHOT_SERVED,
                format!(
                    "rmd_parser_snapshot already served revision {}. Show the reply as plain text.",
                    self.parser.revision()
                ),
            ),
        }
    }

    fn export(&self, start: u32, end: u32, format: RmdExportFormat) -> Outcome {
        if let Some(busy) = self.busy(Function::Export) {
            return busy;
        }
        if format != RMD_EXPORT_PLAIN_TEXT && format != RMD_EXPORT_HTML {
            return Outcome::Failure(
                RMD_INVALID_ARGUMENT,
                format!(
                    "rmd_parser_export got format {format}. Pass RMD_EXPORT_PLAIN_TEXT or \
                     RMD_EXPORT_HTML."
                ),
            );
        }
        let length = self.parser.len_utf16();
        if start > end || usize::try_from(end).map_or(true, |end| end > length) {
            return Outcome::Failure(
                RMD_INVALID_ARGUMENT,
                format!(
                    "rmd_parser_export got the UTF-16 range {start} to {end}, and the reply holds \
                     {length} UTF-16 units. Pass a range inside the reply."
                ),
            );
        }
        Outcome::Failure(
            RMD_UNSUPPORTED,
            "rmd_parser_export is not available yet, because the core cannot export.".to_owned(),
        )
    }

    /// Returns the `RMD_BUSY` outcome while a buffer from this parser is out.
    fn busy(&self, function: Function) -> Option<Outcome> {
        self.buffer_out.load(Ordering::Acquire).then(|| {
            Outcome::Failure(
                RMD_BUSY,
                format!(
                    "{} was called while a buffer from this parser is still out. Free the \
                     buffer with rmd_buffer_free first.",
                    function.name()
                ),
            )
        })
    }

    /// Returns a buffer for a patch, or `RMD_NO_CHANGE` when the parser wrote none.
    fn lend_or_no_change(&self, patch: Option<Vec<u8>>) -> Outcome {
        patch.map_or(Outcome::Status(RMD_NO_CHANGE), |patch| self.lend(patch))
    }

    /// Returns a buffer that holds `bytes` and keeps the parser busy until it is freed.
    fn lend(&self, bytes: Vec<u8>) -> Outcome {
        self.buffer_out.store(true, Ordering::Release);
        Outcome::Buffer(Box::new(RmdBuffer {
            bytes: bytes.into_boxed_slice(),
            _lease: Lease(Arc::clone(&self.buffer_out)),
        }))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Function {
    const fn name(self) -> &'static str {
        match self {
            Self::AbiVersion => "rmd_abi_version",
            Self::Create => "rmd_parser_create",
            Self::Append => "rmd_parser_append",
            Self::Finish => "rmd_parser_finish",
            Self::Reset => "rmd_parser_reset",
            Self::Snapshot => "rmd_parser_snapshot",
            Self::Export => "rmd_parser_export",
            Self::BufferBytes => "rmd_buffer_bytes",
            Self::BufferFree => "rmd_buffer_free",
            Self::LastError => "rmd_parser_last_error",
            Self::Free => "rmd_parser_free",
            Self::FontStateCreate => "rmd_font_state_create",
            Self::FontStateAddFont => "rmd_font_state_add_font",
            Self::FontStateSetFallbackProvider => "rmd_font_state_set_fallback_provider",
            Self::FontStateSetBreakIterator => "rmd_font_state_set_break_iterator",
            Self::FontStateFree => "rmd_font_state_free",
            Self::GraphemeClusterEnds => "rmd_grapheme_cluster_ends",
            Self::DisplayListCreate => "rmd_display_list_create",
            Self::DisplayListLineGroupCount => "rmd_display_list_line_group_count",
            Self::DisplayListLineGroupBytes => "rmd_display_list_line_group_bytes",
            Self::DisplayListClosestPosition => "rmd_display_list_closest_position",
            Self::DisplayListCaretRect => "rmd_display_list_caret_rect",
            Self::DisplayListSelectionRects => "rmd_display_list_selection_rects",
            Self::DisplayListLineRects => "rmd_display_list_line_rects",
            Self::DisplayListGraphemeEdges => "rmd_display_list_grapheme_edges",
            Self::DisplayListFormulasShownAsSource => "rmd_display_list_formulas_shown_as_source",
            Self::DisplayListFree => "rmd_display_list_free",
            Self::LayoutStyleCreate => "rmd_layout_style_create",
            Self::LayoutStyleFree => "rmd_layout_style_free",
            Self::UnitTextCreate => "rmd_unit_text_create",
            Self::UnitTextContents => "rmd_unit_text_contents",
            Self::UnitTextFree => "rmd_unit_text_free",
            Self::UnitLayoutCreate => "rmd_unit_layout_create",
            Self::UnitLayoutContents => "rmd_unit_layout_contents",
            Self::UnitLayoutParagraph => "rmd_unit_layout_paragraph",
            Self::UnitLayoutDecorations => "rmd_unit_layout_decorations",
            Self::UnitLayoutFree => "rmd_unit_layout_free",
            Self::ReplyLayoutCreate => "rmd_reply_layout_create",
            Self::ReplyLayoutUpdate => "rmd_reply_layout_update",
            Self::ReplyLayoutShowPlainText => "rmd_reply_layout_show_plain_text",
            Self::ReplyLayoutShowWaitingText => "rmd_reply_layout_show_waiting_text",
            Self::ReplyLayoutUnit => "rmd_reply_layout_unit",
            Self::ReplyLayoutFree => "rmd_reply_layout_free",
            Self::LayoutUnitContents => "rmd_layout_unit_contents",
            Self::LayoutUnitCardInsets => "rmd_layout_unit_card_insets",
            Self::LayoutUnitIsEqual => "rmd_layout_unit_is_equal",
            Self::LayoutUnitFree => "rmd_layout_unit_free",
            Self::FormulaAccessibilityCreate => "rmd_formula_accessibility_create",
            Self::FormulaAccessibilityExpression => "rmd_formula_accessibility_expression",
            Self::FormulaAccessibilitySpokenForm => "rmd_formula_accessibility_spoken_form",
            Self::FormulaAccessibilityText => "rmd_formula_accessibility_text",
            Self::FormulaAccessibilityFree => "rmd_formula_accessibility_free",
            Self::TextCounts => "rmd_text_counts",
            Self::EstimatedHeight => "rmd_estimated_height",
            Self::TableColumnWidths => "rmd_table_column_widths",
        }
    }
}

/// Does nothing, in a build without the panic-injection feature.
#[cfg(not(feature = "panic-injection"))]
const fn panic_if_selected(_function: Function) {}

/// Returns the bytes an export got, or `None` for a null pointer with a nonzero length.
///
/// # Safety
///
/// `bytes` points to `len` readable bytes that stay unchanged during the call, unless `len` is 0.
unsafe fn input<'a>(bytes: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if bytes.is_null() {
        return None;
    }
    // SAFETY: The caller guarantees that `bytes` points to `len` readable bytes, and it is not
    // null.
    Some(unsafe { std::slice::from_raw_parts(bytes, len) })
}

/// Writes the empty value into an output and hands the output back for the call to fill in.
///
/// An output may point to uninitialized storage, so it arrives as `MaybeUninit` and is written
/// before anything reads it. A null output stays `None`.
fn clear<T>(output: Option<&mut MaybeUninit<T>>, empty: T) -> Option<&mut T> {
    output.map(|output| output.write(empty))
}

/// Runs `body`, or returns `on_panic` if it panics.
///
/// Each export poisons, discards or leaks whatever a panic interrupts, so no later call reads
/// state that a panic left half-updated. That is why the body counts as unwind safe.
fn guarded<T>(on_panic: T, body: impl FnOnce() -> T) -> T {
    match panic::catch_unwind(AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(payload) => {
            discard(payload);
            on_panic
        }
    }
}

/// Returns the message that `rmd_parser_last_error` gives for a panic in `function`.
fn panic_message(function: Function, payload: &(dyn Any + Send)) -> String {
    let detail = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str));
    match detail {
        Some(detail) => format!("{} panicked: {detail}", function.name()),
        None => format!("{} panicked.", function.name()),
    }
}

/// Drops a caught panic payload, and leaks it if dropping it panics too.
fn discard(payload: Box<dyn Any + Send>) {
    if let Err(nested) = panic::catch_unwind(AssertUnwindSafe(move || drop(payload))) {
        mem::forget(nested);
    }
}

#[cfg(test)]
mod tests;
