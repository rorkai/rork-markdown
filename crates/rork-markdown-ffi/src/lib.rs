//! The C ABI of the rork-markdown core.
//!
//! A host app creates a parser, appends the UTF-8 bytes of a document as they arrive and applies
//! the patches that the parser returns. Every patch and every export comes back in a buffer that
//! owns its bytes until the host frees it.
//!
//! A host that shows the text also creates the content of the document and updates it with the
//! parser after each append. The content splits the document into parts, one for most blocks and
//! one or more for a list or quote with code blocks or tables inside, and each part into elements
//! that are laid out on their own. An update says which parts and elements changed, and the host
//! takes those elements and reads their records and text.
//!
//! A host lays out each paragraph into a display list, with the fonts that it adds to a font
//! state, and draws the display list's line groups, whose bytes `docs/DisplayList.md` specifies.
//! It reads the accessibility tree and the spoken form of each formula that a screen reader asks
//! for. It measures the cells of a table and takes the widths of the table's columns.
//!
//! A host can also leave the layout of a whole document to the core. It applies each update of the
//! content to a document layout, which keeps the height of every element and an object that the
//! host made for it. It asks the host for fonts, styles and the sizes of images through callbacks.
//! Text near the visible area is laid out at once when a frame needs it, and the rest in layout
//! jobs that the host runs on another thread.
//!
//! Every symbol starts with the prefix rmd. A function that acts on an object is named
//! `rmd_<object>_<verb>`, such as `rmd_parser_append`. A host creates a parser, the content or the
//! layout of a document, a font state, a display list or a formula's accessibility with its
//! `_create` function. It frees it, like the buffers that a parser returns and the elements of a
//! document, with its `_free` function.
//!
//! An export borrows its pointer inputs only while it runs and keeps no pointer to them. The free
//! functions are the exception, because they take ownership of the object that their argument
//! points to. So are `rmd_font_state_add_font`, `rmd_font_state_set_fallback_provider`,
//! `rmd_font_state_set_break_iterator` and `rmd_document_layout_create`, which take ownership of
//! the context of their source, provider, iterator or callbacks, whatever status they return.
//! `rmd_document_style_create` takes ownership of `host_style` in the same way. An object that a
//! call returns with `RMD_OK` belongs to the host, and the call's documentation names the function
//! that frees it. The bytes that `rmd_buffer_bytes` and `rmd_display_list_line_group_bytes` return
//! stay their object's, and so do the nodes, tokens and text that a formula's accessibility lends
//! and the records and text that an element lends. They are valid until the host frees the object.
//! What an update of the content lends is valid for as long as `RmdDocumentContentChange` says.
//! The layout of a document lends none of its own memory. It gives back the objects of the host,
//! which it can release in the next call that changes it.
//!
//! Every export except `rmd_abi_version` returns a status code. Before an export does anything
//! else, it sets each output pointer and length to null or zero, so an output the call did not
//! produce is always empty. A free function takes the address of the caller's pointer instead, and
//! it sets that pointer to null unless it returns `RMD_RECURSIVE_CALL`. The byte array that a
//! caller passes to `rmd_parser_last_error` is written only when the whole message fits.
//!
//! A parser allows one buffer out at a time, so a call that would return a second one returns
//! `RMD_BUSY` until the host frees the first. Each export catches a panic inside itself and returns
//! `RMD_PANIC` with empty outputs, so a panic never unwinds into the caller. A panic in a call that
//! takes a parser poisons that parser, and a panic in a call that changes the content of a document
//! empties that content. A panic in a call that takes the layout of a document poisons that layout,
//! because it can hold half of a change. Every later call on it returns `RMD_POISONED`, except
//! `rmd_document_layout_free`.
//!
//! The layout of a document calls back into the host, and the host can call the core from there. A
//! call on the layout that asks returns `RMD_RECURSIVE_CALL` and changes nothing, so the host puts
//! it off until the other call has returned. Calls on other objects work as they always do.
//!
//! A parser, the content of a document and its layout are not thread-safe, so the host calls each
//! of them from one thread at a time. An element of a document and a formula's accessibility never
//! change once they are created, so several threads may read one at once. Several threads may also
//! call into one font state or display list at once. A panic in such a call leaves the object
//! usable, because a layout that panics drops the scratch memory it used. A free function is the
//! exception, and the host calls it only once every other call with the object has returned.
//!
//! With the `panic-injection` feature, an export panics while the `RMD_INJECT_PANIC` environment
//! variable holds its name, such as `rmd_parser_append`. The panic comes where the export's own
//! work begins, after it has cleared its outputs and checked its arguments. `rmd_parser_create`,
//! `rmd_document_content_create` and `rmd_font_state_create` panic after they allocate their
//! object, and each free function panics after it has taken the caller's pointer and before it
//! drops what it pointed to. A build without the feature holds no injection code.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::mem::{self, MaybeUninit};
use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rork_markdown_core::{MathDelimiters, Parser, TextCounts, TextMetrics};

mod accessibility;
mod code_header;
mod code_highlights;
mod content;
#[cfg(feature = "panic-injection")]
mod injection;
mod layout;
mod link_address;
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
    RMD_AFFINITY_DOWNSTREAM, RMD_AFFINITY_UPSTREAM, RMD_CARD_CODE, RMD_CARD_FORMULA, RMD_CARD_NONE,
    RMD_CARD_TABLE, RMD_CELL_ALIGNMENT_CENTER, RMD_CELL_ALIGNMENT_LEFT, RMD_CELL_ALIGNMENT_RIGHT,
    RMD_CELL_ALIGNMENT_START, RMD_CODE_EVENT_CLOSED, RMD_CODE_EVENT_CODE_CHANGED,
    RMD_CODE_EVENT_COLORS_DROPPED, RMD_CODE_EVENT_VIEW_ADDED, RMD_CODE_EVENT_VIEW_REMOVED,
    RMD_CODE_VIEW_LIVE, RMD_CODE_VIEW_NONE, RMD_CODE_VIEW_WHEN_CLOSED, RMD_EXPORT_HTML,
    RMD_EXPORT_MARKDOWN, RMD_EXPORT_PLAIN_TEXT, RMD_FADE_DURATION, RMD_FADING_BLOCK,
    RMD_FADING_FORMULA, RMD_FADING_IMAGE, RMD_FONT_TRAIT_BOLD, RMD_FONT_TRAIT_ITALIC,
    RMD_FONT_TRAIT_MONOSPACED_DIGITS, RMD_HORIZONTAL_ALIGNMENT_CENTER,
    RMD_HORIZONTAL_ALIGNMENT_LEADING, RMD_HORIZONTAL_ALIGNMENT_TRAILING, RMD_ITEM_POSITION_END,
    RMD_ITEM_POSITION_START, RMD_ITEM_POSITION_TEXT, RMD_KEPT_FRAGMENTS_ALL,
    RMD_KEPT_FRAGMENTS_NONE, RMD_KEPT_FRAGMENTS_SELECTED_OR_LONG, RMD_LINE_HEIGHT_EXACT,
    RMD_LINE_HEIGHT_LEADING, RMD_LINE_HEIGHT_MULTIPLE, RMD_LINE_HEIGHT_NATURAL,
    RMD_LIST_MARKER_CIRCLE, RMD_LIST_MARKER_COMPLETED_TASK, RMD_LIST_MARKER_DISC,
    RMD_LIST_MARKER_SQUARE, RMD_LIST_MARKER_TASK, RMD_NO_INDEX,
    RMD_PATH_ELEMENT_ADD_CURVE_TO_POINT, RMD_PATH_ELEMENT_ADD_LINE_TO_POINT,
    RMD_PATH_ELEMENT_ADD_QUAD_CURVE_TO_POINT, RMD_PATH_ELEMENT_CLOSE_SUBPATH,
    RMD_PATH_ELEMENT_MOVE_TO_POINT, RMD_RECTANGLE_BACKGROUND, RMD_RECTANGLE_RULE,
    RMD_RECTANGLE_STRIKETHROUGH, RMD_RECTANGLE_UNDERLINE, RMD_SCROLL_EVENT_DOCUMENT_REPLACED,
    RMD_SCROLL_EVENT_FLUNG, RMD_SCROLL_EVENT_LET_GO, RMD_SCROLL_EVENT_RESIZED,
    RMD_SCROLL_EVENT_ROW_OPENED, RMD_SCROLL_EVENT_SCROLLED, RMD_SCROLL_EVENT_SELECTION_ENDED,
    RMD_SCROLL_EVENT_SENT_TO_END, RMD_SCROLL_EVENT_TEXT_FINISHED, RMD_SCROLL_EVENT_TEXT_GREW,
    RMD_SCROLL_EVENT_TEXT_SELECTED, RMD_SCROLL_EVENT_TOUCHED, RMD_SCROLL_POSITION_BOTTOM,
    RMD_SCROLL_POSITION_CENTER, RMD_SCROLL_POSITION_TOP, RMD_SIMPLIFICATION_NONE,
    RMD_SIMPLIFICATION_PLAIN_TEXT, RMD_SIMPLIFICATION_SYSTEM_FONTS, RMD_TAB_ALIGNMENT_LEFT,
    RMD_TAB_ALIGNMENT_NATURAL, RMD_WRITING_DIRECTION_LEFT_TO_RIGHT, RMD_WRITING_DIRECTION_NATURAL,
    RMD_WRITING_DIRECTION_RIGHT_TO_LEFT, RmdAffinity, RmdAppearanceCallback, RmdAttachment,
    RmdAttributedText, RmdAttributedTextContents, RmdAttributedTextOptions, RmdBlockStyle,
    RmdBreakIterator, RmdBulletBoundsCallback, RmdCardKind, RmdCardPlace, RmdCaret,
    RmdCascadeFontCallback, RmdCellAlignment, RmdCellText, RmdCodeColor, RmdCodeEvent,
    RmdCodeEventKind, RmdCodePointRange, RmdCodeViewCallback, RmdCodeViewKind, RmdCollectionLayout,
    RmdCollectionLayoutChange, RmdCollectionPosition, RmdCollectionSelection, RmdCollectionUpdate,
    RmdCopiedItems, RmdCopyOutlineCallback, RmdCopyTableCallback, RmdDisplayList,
    RmdDocumentCallbacks, RmdDocumentExtent, RmdDocumentLayout, RmdDocumentLayoutChange,
    RmdDocumentLayoutState, RmdDocumentPosition, RmdDocumentSelection, RmdDocumentStyle,
    RmdDocumentStyleValues, RmdDroppedLayouts, RmdElementRequest, RmdEndDistance, RmdEndFollower,
    RmdEstimatedImageSizeCallback, RmdExportFormat, RmdFadeArea, RmdFades, RmdFadesUpdate,
    RmdFadingKind, RmdFallbackFontCallback, RmdFallbackProvider, RmdFeature, RmdFontMatrix,
    RmdFontMetrics, RmdFontSource, RmdFontState, RmdFontTable, RmdFontTraits, RmdFormula,
    RmdFormulaDelimiters, RmdFormulaFonts, RmdFormulaFontsCallback, RmdFormulas, RmdFragmentId,
    RmdFragmentLine, RmdFragmentMetrics, RmdFragmentParagraph, RmdFragmentRectangle, RmdFrame,
    RmdGlyphBounds, RmdGraphemeEdges, RmdHorizontalAlignment, RmdImageRoom, RmdImageSizeCallback,
    RmdImageSizes, RmdItem, RmdItemPlace, RmdItemPositionKind, RmdItemSize, RmdKeptFragments,
    RmdLaidOutElement, RmdLayoutCallbacks, RmdLayoutFragment, RmdLayoutFragmentContents,
    RmdLayoutJob, RmdLayoutStyle, RmdLayoutStyleValues, RmdLineBreaksCallback, RmdLineHeightRule,
    RmdListItemStart, RmdListMarker, RmdListMarkerKind, RmdListStyle, RmdMakeFragmentCallback,
    RmdMargins, RmdOutline, RmdPadding, RmdParagraphStyle, RmdPathElement, RmdPathElementKind,
    RmdPlaceInView, RmdPlacedBlock, RmdPlacedFragment, RmdQuote, RmdQuoteRule, RmdQuoteStyle,
    RmdQuotedText, RmdRecentLayouts, RmdRect, RmdRectangleKind, RmdReleaseCallback, RmdScrollEvent,
    RmdScrollPosition, RmdSection, RmdSectionPlace, RmdSelectedArea, RmdSelectedItem,
    RmdSelectedTexts, RmdSelectionRect, RmdShouldContinueCallback, RmdSimplification,
    RmdSizedFontCallback, RmdSpan, RmdSplitsLigatureCallback, RmdStyleFontCallback, RmdStyleRun,
    RmdStyledParagraphs, RmdTabAlignment, RmdTabStop, RmdTaskReach, RmdTextAttachment,
    RmdTextExtent, RmdTextFonts, RmdTextFormula, RmdTextHeading, RmdTextLink, RmdTextPosition,
    RmdTextRange, RmdTextRun, RmdTextShape, RmdTextSources, RmdTextSourcesCallback, RmdTextStyle,
    RmdThematicBreak, RmdTouchCard, RmdTouchedLink, RmdTouchedTaskBox, RmdTouchedText,
    RmdVariation, RmdViewHeight, RmdViewport, RmdVisibleArea, RmdVisibleAreaOptions,
    RmdWritingDirection, rmd_attributed_text_contents, rmd_attributed_text_create,
    rmd_attributed_text_free, rmd_collection_layout_advance_animation,
    rmd_collection_layout_closed_items, rmd_collection_layout_create,
    rmd_collection_layout_distance_moved_since, rmd_collection_layout_distance_to_end,
    rmd_collection_layout_end_selection, rmd_collection_layout_far_items,
    rmd_collection_layout_free, rmd_collection_layout_is_animating, rmd_collection_layout_items_in,
    rmd_collection_layout_keep_selection, rmd_collection_layout_next_item,
    rmd_collection_layout_offset, rmd_collection_layout_offset_of_item,
    rmd_collection_layout_place, rmd_collection_layout_place_in_view,
    rmd_collection_layout_position_order, rmd_collection_layout_scroll,
    rmd_collection_layout_sections_in, rmd_collection_layout_select,
    rmd_collection_layout_select_all, rmd_collection_layout_selected_items,
    rmd_collection_layout_selection, rmd_collection_layout_selection_in_item,
    rmd_collection_layout_set_needs_layout, rmd_collection_layout_set_sections,
    rmd_collection_layout_set_sizes, rmd_collection_layout_set_viewport, rmd_copied_items_create,
    rmd_copied_items_export, rmd_copied_items_free, rmd_copied_items_has_text,
    rmd_copied_items_push_document, rmd_copied_items_push_view, rmd_display_list_caret_rect,
    rmd_display_list_create, rmd_display_list_formulas_shown_as_source, rmd_display_list_free,
    rmd_display_list_grapheme_edges, rmd_display_list_line_group_bytes,
    rmd_display_list_line_group_count, rmd_display_list_line_rects,
    rmd_display_list_selection_rects, rmd_document_layout_apply,
    rmd_document_layout_awaits_heights_for_width, rmd_document_layout_block,
    rmd_document_layout_block_fragments, rmd_document_layout_blocks,
    rmd_document_layout_card_place, rmd_document_layout_caret_at, rmd_document_layout_caret_frame,
    rmd_document_layout_character_at, rmd_document_layout_code,
    rmd_document_layout_code_colors_changed, rmd_document_layout_code_views_changed,
    rmd_document_layout_create, rmd_document_layout_did_draw,
    rmd_document_layout_did_show_first_screen, rmd_document_layout_discard_lines,
    rmd_document_layout_element, rmd_document_layout_extent, rmd_document_layout_fragment,
    rmd_document_layout_fragment_above, rmd_document_layout_fragment_below,
    rmd_document_layout_fragments, rmd_document_layout_free,
    rmd_document_layout_has_current_layout, rmd_document_layout_has_link,
    rmd_document_layout_height_at_width, rmd_document_layout_hold_selection,
    rmd_document_layout_images_changed, rmd_document_layout_install,
    rmd_document_layout_is_height_estimated, rmd_document_layout_keep_heights_off_screen,
    rmd_document_layout_kept_selection, rmd_document_layout_layout_from_top,
    rmd_document_layout_layout_visible, rmd_document_layout_link_at,
    rmd_document_layout_measure_views_again, rmd_document_layout_move_caret,
    rmd_document_layout_needs_layout, rmd_document_layout_position_order,
    rmd_document_layout_restore_lines, rmd_document_layout_selected_areas,
    rmd_document_layout_set_highlighted_lines, rmd_document_layout_set_view_heights,
    rmd_document_layout_set_visible_area, rmd_document_layout_set_width_and_style,
    rmd_document_layout_share_blocks, rmd_document_layout_shown_character,
    rmd_document_layout_state, rmd_document_layout_take_dropped, rmd_document_layout_take_events,
    rmd_document_layout_take_job, rmd_document_layout_task_box_at, rmd_document_layout_text_around,
    rmd_document_layout_touched_point, rmd_document_layout_touched_text,
    rmd_document_layout_update_heights_off_screen, rmd_document_layout_view_is_ready,
    rmd_document_layout_wait_for_blocks, rmd_document_layout_wait_for_edit,
    rmd_document_layout_wait_for_growth, rmd_document_layout_whole_characters,
    rmd_document_layout_word_beside_formulas, rmd_document_style_create, rmd_document_style_free,
    rmd_dropped_layouts_free, rmd_dropped_layouts_release_next, rmd_end_follower_create,
    rmd_end_follower_follows_end, rmd_end_follower_follows_other_content, rmd_end_follower_free,
    rmd_end_follower_handle, rmd_end_follower_needs_frame, rmd_end_follower_return_to_end,
    rmd_end_follower_set_glides, rmd_end_follower_stays_at_end, rmd_end_follower_step,
    rmd_end_follower_step_to_item, rmd_fades_areas, rmd_fades_create, rmd_fades_forget,
    rmd_fades_free, rmd_fades_start, rmd_fades_update, rmd_font_state_add_font,
    rmd_font_state_create, rmd_font_state_free, rmd_font_state_set_break_iterator,
    rmd_font_state_set_fallback_provider, rmd_grapheme_cluster_ends, rmd_image_sizes_box,
    rmd_image_sizes_free, rmd_image_sizes_in_document, rmd_image_sizes_with_picture,
    rmd_layout_fragment_contents, rmd_layout_fragment_decorations, rmd_layout_fragment_free,
    rmd_layout_fragment_paragraph, rmd_layout_fragment_right_of_lines, rmd_layout_job_free,
    rmd_layout_job_run, rmd_layout_style_create, rmd_layout_style_free, rmd_recent_layouts_add,
    rmd_recent_layouts_create, rmd_recent_layouts_free, rmd_selected_texts_create,
    rmd_selected_texts_free, rmd_text_element_images_without_text, rmd_touched_text_free,
};

pub use code_header::{
    RmdCodeHeader, RmdCodeHeaderPlace, RmdExtent, rmd_code_header_measure, rmd_code_header_place,
    rmd_code_language_name,
};
pub use code_highlights::{RmdCodeHighlight, rmd_code_line_colors};
pub use content::{
    RMD_LINES_PER_ELEMENT, RMD_PART_BLOCK_BITS, RMD_PART_CARD, RMD_PART_ELEMENTS_CHANGED,
    RMD_PART_MARKER, RMD_PART_NEW, RMD_PART_REPLACED, RMD_PART_TEXT, RMD_PLAIN_TEXT_PART,
    RMD_RECORD_CELL, RMD_RECORD_CODE, RMD_RECORD_CODE_SPAN, RMD_RECORD_EMPHASIS,
    RMD_RECORD_HEADING, RMD_RECORD_HTML, RMD_RECORD_IMAGE, RMD_RECORD_INLINE_HTML,
    RMD_RECORD_INLINE_MATH, RMD_RECORD_ITEM, RMD_RECORD_LINK, RMD_RECORD_LIST, RMD_RECORD_MATH,
    RMD_RECORD_PARAGRAPH, RMD_RECORD_QUOTE, RMD_RECORD_REPLACED, RMD_RECORD_ROW,
    RMD_RECORD_SHOWS_WAITING_TEXT, RMD_RECORD_STRIKETHROUGH, RMD_RECORD_STRONG, RMD_RECORD_TABLE,
    RMD_RECORD_TEXT, RMD_RECORD_THEMATIC_BREAK, RmdChangedPart, RmdContainer, RmdCutContainer,
    RmdDocumentContent, RmdDocumentContentChange, RmdDocumentUpdate, RmdPartChange, RmdPartContent,
    RmdRecord, RmdRecordKind, RmdTextElement, RmdTextElementContents, rmd_document_content_create,
    rmd_document_content_element, rmd_document_content_follow_growth, rmd_document_content_free,
    rmd_document_content_show_plain_text, rmd_document_content_show_waiting_text,
    rmd_document_content_update, rmd_document_update_create, rmd_document_update_free,
    rmd_text_element_contents, rmd_text_element_copy, rmd_text_element_free,
    rmd_text_element_is_equal,
};

pub use link_address::rmd_shown_address;
pub use table::{
    RmdColumn, RmdTableContents, RmdTableMeasures, rmd_table_adjusted_offset,
    rmd_table_measures_contents,
};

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

/// An earlier panic poisoned the parser or the document layout.
///
/// Every later call on it returns this, except the free call and `rmd_parser_last_error`. Half of a
/// change can be in the object, so a host shows the text with a new one.
pub const RMD_POISONED: RmdStatus = 5_u32;

/// The call caught a panic, and its outputs are empty.
pub const RMD_PANIC: RmdStatus = 6_u32;

/// This build does not implement the export or the option. The parser is unchanged, and the call's
/// output pointers and lengths are empty.
pub const RMD_UNSUPPORTED: RmdStatus = 7_u32;

/// The layout could not shape the text or place its glyphs, and the call's outputs are empty.
pub const RMD_LAYOUT_FAILED: RmdStatus = 8_u32;

/// The call came from a callback of another call that uses the same object. It changed nothing, and
/// its outputs are empty.
///
/// A host repeats the call after the other one has returned.
pub const RMD_RECURSIVE_CALL: RmdStatus = 9_u32;

/// The version of this C ABI, which `rmd_abi_version` returns.
///
/// The version changes whenever an export's signature or meaning changes. It is never 0, because
/// `rmd_abi_version` returns 0 only when it fails.
pub const RMD_ABI_VERSION: u32 = 64_u32;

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

/// A streaming parser for one document.
///
/// Create one with `rmd_parser_create` and destroy it with `rmd_parser_free`. The host never reads
/// its fields.
#[derive(Debug)]
pub struct RmdParser {
    state: State,
    poisoned: Cell<bool>,
    last_error: RefCell<Vec<u8>>,
}

/// Bytes that the core returns, such as a patch or the Markdown of a selection.
///
/// The buffer owns its bytes. Read them with `rmd_buffer_bytes` and free the buffer with
/// `rmd_buffer_free`. The buffer stays valid after what it came from is freed.
#[derive(Debug)]
pub struct RmdBuffer {
    bytes: Box<[u8]>,
    /// What keeps the parser that returned the buffer busy, or `None` for a buffer of no parser.
    _lease: Option<Lease>,
}

/// The core parser of a document, with what keeps it busy while a buffer is out.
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
    DisplayListCaretRect,
    DisplayListSelectionRects,
    DisplayListLineRects,
    DisplayListGraphemeEdges,
    DisplayListFormulasShownAsSource,
    DisplayListFree,
    LayoutStyleCreate,
    LayoutStyleFree,
    AttributedTextCreate,
    AttributedTextContents,
    AttributedTextFree,
    LayoutFragmentContents,
    LayoutFragmentParagraph,
    LayoutFragmentRightOfLines,
    LayoutFragmentDecorations,
    LayoutFragmentFree,
    DocumentContentCreate,
    DocumentContentUpdate,
    DocumentContentFollowGrowth,
    DocumentContentShowPlainText,
    DocumentContentShowWaitingText,
    DocumentContentElement,
    DocumentContentFree,
    TextElementContents,
    TextElementIsEqual,
    ShownAddress,
    TextElementFree,
    FormulaAccessibilityCreate,
    FormulaAccessibilityExpression,
    FormulaAccessibilitySpokenForm,
    FormulaAccessibilityText,
    FormulaAccessibilityFree,
    TextCounts,
    CodeLanguageName,
    CodeHeaderMeasure,
    CodeHeaderPlace,
    CodeLineColors,
    LayoutJobRun,
    LayoutJobFree,
    TableMeasuresContents,
    TableAdjustedOffset,
    TextElementCopy,
    TextElementImagesWithoutText,
    DocumentUpdateCreate,
    DocumentUpdateFree,
    DocumentStyleCreate,
    DocumentStyleFree,
    DocumentLayoutCreate,
    DocumentLayoutFree,
    DocumentLayoutApply,
    DocumentLayoutWaitForBlocks,
    DocumentLayoutWaitForEdit,
    DocumentLayoutWaitForGrowth,
    DocumentLayoutSetWidthAndStyle,
    DocumentLayoutHeightAtWidth,
    DocumentLayoutKeepHeightsOffScreen,
    DocumentLayoutUpdateHeightsOffScreen,
    DocumentLayoutImagesChanged,
    DocumentLayoutSetVisibleArea,
    DocumentLayoutLayoutVisible,
    DocumentLayoutLayoutFromTop,
    DocumentLayoutDiscardLines,
    DocumentLayoutRestoreLines,
    DocumentLayoutDidDraw,
    DocumentLayoutState,
    DocumentLayoutExtent,
    DocumentLayoutIsHeightEstimated,
    DocumentLayoutAwaitsHeightsForWidth,
    DocumentLayoutTakeJob,
    DocumentLayoutInstall,
    DocumentLayoutDidShowFirstScreen,
    DocumentLayoutTakeDropped,
    DroppedLayoutsReleaseNext,
    DroppedLayoutsFree,
    RecentLayoutsCreate,
    RecentLayoutsAdd,
    DocumentLayoutShareBlocks,
    RecentLayoutsFree,
    DocumentLayoutNeedsLayout,
    DocumentLayoutHasCurrentLayout,
    DocumentLayoutBlocks,
    DocumentLayoutBlock,
    DocumentLayoutFragments,
    DocumentLayoutBlockFragments,
    DocumentLayoutFragment,
    DocumentLayoutFragmentBelow,
    DocumentLayoutFragmentAbove,
    DocumentLayoutElement,
    DocumentLayoutCode,
    DocumentLayoutCardPlace,
    DocumentLayoutLinkAt,
    DocumentLayoutTaskBoxAt,
    DocumentLayoutHasLink,
    DocumentLayoutCodeViewsChanged,
    DocumentLayoutViewIsReady,
    DocumentLayoutSetViewHeights,
    DocumentLayoutMeasureViewsAgain,
    DocumentLayoutSetHighlightedLines,
    DocumentLayoutCodeColorsChanged,
    DocumentLayoutTakeEvents,
    CollectionLayoutCreate,
    CollectionLayoutFree,
    CollectionLayoutSetSections,
    CollectionLayoutIsAnimating,
    CollectionLayoutAdvanceAnimation,
    CollectionLayoutClosedItems,
    CollectionLayoutSetSizes,
    CollectionLayoutSetViewport,
    CollectionLayoutScroll,
    CollectionLayoutSetNeedsLayout,
    CollectionLayoutPlaceInView,
    CollectionLayoutDistanceMovedSince,
    CollectionLayoutDistanceToEnd,
    EndFollowerCreate,
    EndFollowerFree,
    EndFollowerSetGlides,
    EndFollowerHandle,
    EndFollowerReturnToEnd,
    EndFollowerStep,
    EndFollowerStepToItem,
    EndFollowerFollowsEnd,
    EndFollowerFollowsOtherContent,
    EndFollowerStaysAtEnd,
    EndFollowerNeedsFrame,
    ImageSizesBox,
    ImageSizesWithPicture,
    ImageSizesInDocument,
    ImageSizesFree,
    CollectionLayoutOffset,
    CollectionLayoutOffsetOfItem,
    CollectionLayoutPlace,
    CollectionLayoutNextItem,
    CollectionLayoutItemsIn,
    CollectionLayoutSectionsIn,
    CollectionLayoutFarItems,
    CollectionLayoutSelect,
    CollectionLayoutSelectAll,
    CollectionLayoutEndSelection,
    CollectionLayoutSelection,
    CollectionLayoutSelectionInItem,
    CollectionLayoutSelectedItems,
    CollectionLayoutKeepSelection,
    CollectionLayoutPositionOrder,
    CopiedItemsCreate,
    CopiedItemsFree,
    CopiedItemsPushDocument,
    CopiedItemsPushView,
    CopiedItemsHasText,
    CopiedItemsExport,
    DocumentLayoutCaretAt,
    DocumentLayoutCharacterAt,
    DocumentLayoutShownCharacter,
    DocumentLayoutWordBesideFormulas,
    DocumentLayoutTextAround,
    DocumentLayoutCaretFrame,
    DocumentLayoutMoveCaret,
    DocumentLayoutSelectedAreas,
    DocumentLayoutWholeCharacters,
    DocumentLayoutHoldSelection,
    DocumentLayoutKeptSelection,
    DocumentLayoutPositionOrder,
    DocumentLayoutTouchedText,
    DocumentLayoutTouchedPoint,
    TouchedTextFree,
    SelectedTextsCreate,
    SelectedTextsFree,
    FadesCreate,
    FadesFree,
    FadesUpdate,
    FadesForget,
    FadesStart,
    FadesAreas,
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

/// Appends UTF-8 bytes to the document and returns a patch for what changed.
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

/// Ends the document and returns a patch that resolves every marker the parser still withholds.
///
/// After this call, the visible model equals a fresh parse of the whole document. If an input limit
/// tripped earlier, the text it covers keeps the plain-text form that earlier patches gave it, and
/// the rest of the document follows a fresh parse. A finish that changes nothing visible returns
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

/// Replaces the whole text of the document under a newer generation.
///
/// The result is a full replacement for `generation` at revision 1. The parser frees the old
/// generation before it reads the new text, and the new document stays open for more appends, even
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

/// The counts of a document's text that estimate its height before its blocks are known.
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
/// A host estimates the height of a document from these counts before it parses the document. Each
/// character counts as it counts in the widths that a patch's segments carry. The count reads the
/// Markdown source, so it also counts the syntax that segments leave out. Bytes that are not UTF-8
/// count one half em for each byte that does not continue a character. `bytes` may be null when
/// `len` is 0. A null `out_counts` returns `RMD_INVALID_ARGUMENT`. The call reads `bytes` only
/// while it runs, and a panic leaves `*out_counts` at zeros.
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

impl From<RmdTextCounts> for TextCounts {
    fn from(counts: RmdTextCounts) -> Self {
        Self {
            half_ems: counts.half_ems,
            lines: counts.lines,
            paragraphs: counts.paragraphs,
        }
    }
}

impl From<RmdTextMetrics> for TextMetrics {
    fn from(metrics: RmdTextMetrics) -> Self {
        Self {
            point_size: metrics.point_size,
            line_height: metrics.line_height,
            paragraph_spacing: metrics.paragraph_spacing,
            block_spacing: metrics.block_spacing,
        }
    }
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
                "rmd_parser_append was called after rmd_parser_finish. Start a new document with rmd_parser_reset."
                    .to_owned(),
            );
        }
        let patch = self.parser.push(bytes);
        self.borrow_or_no_change(patch)
    }

    fn finish(&mut self) -> Outcome {
        if let Some(busy) = self.busy(Function::Finish) {
            return busy;
        }
        let patch = self.parser.finish();
        self.borrow_or_no_change(patch)
    }

    fn reset(&mut self, generation: u64, bytes: &[u8]) -> Outcome {
        if let Some(busy) = self.busy(Function::Reset) {
            return busy;
        }
        match self.parser.reset(generation, bytes) {
            Ok(patch) => self.borrow(patch),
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
            Some(patch) => self.borrow(patch),
            None => Outcome::Failure(
                RMD_SNAPSHOT_SERVED,
                format!(
                    "rmd_parser_snapshot already served revision {}. Show the document as plain text.",
                    self.parser.revision()
                ),
            ),
        }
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
    fn borrow_or_no_change(&self, patch: Option<Vec<u8>>) -> Outcome {
        patch.map_or(Outcome::Status(RMD_NO_CHANGE), |patch| self.borrow(patch))
    }

    /// Returns a buffer that holds `bytes` and keeps the parser busy until it is freed.
    fn borrow(&self, bytes: Vec<u8>) -> Outcome {
        self.buffer_out.store(true, Ordering::Release);
        Outcome::Buffer(Box::new(RmdBuffer {
            bytes: bytes.into_boxed_slice(),
            _lease: Some(Lease(Arc::clone(&self.buffer_out))),
        }))
    }
}

impl RmdBuffer {
    /// Returns a buffer that keeps no parser busy.
    fn new(text: String) -> Self {
        Self {
            bytes: text.into_bytes().into_boxed_slice(),
            _lease: None,
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Function {
    #[expect(
        clippy::too_many_lines,
        reason = "The match has one line for each export."
    )]
    const fn name(self) -> &'static str {
        match self {
            Self::AbiVersion => "rmd_abi_version",
            Self::Create => "rmd_parser_create",
            Self::Append => "rmd_parser_append",
            Self::Finish => "rmd_parser_finish",
            Self::Reset => "rmd_parser_reset",
            Self::Snapshot => "rmd_parser_snapshot",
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
            Self::DisplayListCaretRect => "rmd_display_list_caret_rect",
            Self::DisplayListSelectionRects => "rmd_display_list_selection_rects",
            Self::DisplayListLineRects => "rmd_display_list_line_rects",
            Self::DisplayListGraphemeEdges => "rmd_display_list_grapheme_edges",
            Self::DisplayListFormulasShownAsSource => "rmd_display_list_formulas_shown_as_source",
            Self::DisplayListFree => "rmd_display_list_free",
            Self::LayoutStyleCreate => "rmd_layout_style_create",
            Self::LayoutStyleFree => "rmd_layout_style_free",
            Self::AttributedTextCreate => "rmd_attributed_text_create",
            Self::AttributedTextContents => "rmd_attributed_text_contents",
            Self::AttributedTextFree => "rmd_attributed_text_free",
            Self::LayoutFragmentContents => "rmd_layout_fragment_contents",
            Self::LayoutFragmentParagraph => "rmd_layout_fragment_paragraph",
            Self::LayoutFragmentRightOfLines => "rmd_layout_fragment_right_of_lines",
            Self::LayoutFragmentDecorations => "rmd_layout_fragment_decorations",
            Self::LayoutFragmentFree => "rmd_layout_fragment_free",
            Self::DocumentContentCreate => "rmd_document_content_create",
            Self::DocumentContentUpdate => "rmd_document_content_update",
            Self::DocumentContentFollowGrowth => "rmd_document_content_follow_growth",
            Self::DocumentContentShowPlainText => "rmd_document_content_show_plain_text",
            Self::DocumentContentShowWaitingText => "rmd_document_content_show_waiting_text",
            Self::DocumentContentElement => "rmd_document_content_element",
            Self::DocumentContentFree => "rmd_document_content_free",
            Self::TextElementContents => "rmd_text_element_contents",
            Self::TextElementIsEqual => "rmd_text_element_is_equal",
            Self::ShownAddress => "rmd_shown_address",
            Self::TextElementFree => "rmd_text_element_free",
            Self::FormulaAccessibilityCreate => "rmd_formula_accessibility_create",
            Self::FormulaAccessibilityExpression => "rmd_formula_accessibility_expression",
            Self::FormulaAccessibilitySpokenForm => "rmd_formula_accessibility_spoken_form",
            Self::FormulaAccessibilityText => "rmd_formula_accessibility_text",
            Self::FormulaAccessibilityFree => "rmd_formula_accessibility_free",
            Self::TextCounts => "rmd_text_counts",
            Self::CodeLanguageName => "rmd_code_language_name",
            Self::CodeHeaderMeasure => "rmd_code_header_measure",
            Self::CodeHeaderPlace => "rmd_code_header_place",
            Self::CodeLineColors => "rmd_code_line_colors",
            Self::LayoutJobRun => "rmd_layout_job_run",
            Self::LayoutJobFree => "rmd_layout_job_free",
            Self::TableMeasuresContents => "rmd_table_measures_contents",
            Self::TableAdjustedOffset => "rmd_table_adjusted_offset",
            Self::TextElementCopy => "rmd_text_element_copy",
            Self::TextElementImagesWithoutText => "rmd_text_element_images_without_text",
            Self::DocumentUpdateCreate => "rmd_document_update_create",
            Self::DocumentUpdateFree => "rmd_document_update_free",
            Self::DocumentStyleCreate => "rmd_document_style_create",
            Self::DocumentStyleFree => "rmd_document_style_free",
            Self::DocumentLayoutCreate => "rmd_document_layout_create",
            Self::DocumentLayoutFree => "rmd_document_layout_free",
            Self::DocumentLayoutApply => "rmd_document_layout_apply",
            Self::DocumentLayoutWaitForBlocks => "rmd_document_layout_wait_for_blocks",
            Self::DocumentLayoutWaitForEdit => "rmd_document_layout_wait_for_edit",
            Self::DocumentLayoutWaitForGrowth => "rmd_document_layout_wait_for_growth",
            Self::DocumentLayoutSetWidthAndStyle => "rmd_document_layout_set_width_and_style",
            Self::DocumentLayoutHeightAtWidth => "rmd_document_layout_height_at_width",
            Self::DocumentLayoutKeepHeightsOffScreen => {
                "rmd_document_layout_keep_heights_off_screen"
            }
            Self::DocumentLayoutUpdateHeightsOffScreen => {
                "rmd_document_layout_update_heights_off_screen"
            }
            Self::DocumentLayoutImagesChanged => "rmd_document_layout_images_changed",
            Self::DocumentLayoutSetVisibleArea => "rmd_document_layout_set_visible_area",
            Self::DocumentLayoutLayoutVisible => "rmd_document_layout_layout_visible",
            Self::DocumentLayoutLayoutFromTop => "rmd_document_layout_layout_from_top",
            Self::DocumentLayoutDiscardLines => "rmd_document_layout_discard_lines",
            Self::DocumentLayoutRestoreLines => "rmd_document_layout_restore_lines",
            Self::DocumentLayoutDidDraw => "rmd_document_layout_did_draw",
            Self::DocumentLayoutState => "rmd_document_layout_state",
            Self::DocumentLayoutExtent => "rmd_document_layout_extent",
            Self::DocumentLayoutIsHeightEstimated => "rmd_document_layout_is_height_estimated",
            Self::DocumentLayoutAwaitsHeightsForWidth => {
                "rmd_document_layout_awaits_heights_for_width"
            }
            Self::DocumentLayoutTakeJob => "rmd_document_layout_take_job",
            Self::DocumentLayoutInstall => "rmd_document_layout_install",
            Self::DocumentLayoutDidShowFirstScreen => "rmd_document_layout_did_show_first_screen",
            Self::DocumentLayoutTakeDropped => "rmd_document_layout_take_dropped",
            Self::DroppedLayoutsReleaseNext => "rmd_dropped_layouts_release_next",
            Self::DroppedLayoutsFree => "rmd_dropped_layouts_free",
            Self::RecentLayoutsCreate => "rmd_recent_layouts_create",
            Self::RecentLayoutsAdd => "rmd_recent_layouts_add",
            Self::DocumentLayoutShareBlocks => "rmd_document_layout_share_blocks",
            Self::RecentLayoutsFree => "rmd_recent_layouts_free",
            Self::DocumentLayoutNeedsLayout => "rmd_document_layout_needs_layout",
            Self::DocumentLayoutHasCurrentLayout => "rmd_document_layout_has_current_layout",
            Self::DocumentLayoutBlocks => "rmd_document_layout_blocks",
            Self::DocumentLayoutBlock => "rmd_document_layout_block",
            Self::DocumentLayoutFragments => "rmd_document_layout_fragments",
            Self::DocumentLayoutBlockFragments => "rmd_document_layout_block_fragments",
            Self::DocumentLayoutFragment => "rmd_document_layout_fragment",
            Self::DocumentLayoutFragmentBelow => "rmd_document_layout_fragment_below",
            Self::DocumentLayoutFragmentAbove => "rmd_document_layout_fragment_above",
            Self::DocumentLayoutElement => "rmd_document_layout_element",
            Self::DocumentLayoutCode => "rmd_document_layout_code",
            Self::DocumentLayoutCardPlace => "rmd_document_layout_card_place",
            Self::DocumentLayoutLinkAt => "rmd_document_layout_link_at",
            Self::DocumentLayoutTaskBoxAt => "rmd_document_layout_task_box_at",
            Self::DocumentLayoutHasLink => "rmd_document_layout_has_link",
            Self::DocumentLayoutCodeViewsChanged => "rmd_document_layout_code_views_changed",
            Self::DocumentLayoutViewIsReady => "rmd_document_layout_view_is_ready",
            Self::DocumentLayoutSetViewHeights => "rmd_document_layout_set_view_heights",
            Self::DocumentLayoutMeasureViewsAgain => "rmd_document_layout_measure_views_again",
            Self::DocumentLayoutSetHighlightedLines => "rmd_document_layout_set_highlighted_lines",
            Self::DocumentLayoutCodeColorsChanged => "rmd_document_layout_code_colors_changed",
            Self::DocumentLayoutTakeEvents => "rmd_document_layout_take_events",
            Self::CollectionLayoutCreate => "rmd_collection_layout_create",
            Self::CollectionLayoutFree => "rmd_collection_layout_free",
            Self::CollectionLayoutSetSections => "rmd_collection_layout_set_sections",
            Self::CollectionLayoutIsAnimating => "rmd_collection_layout_is_animating",
            Self::CollectionLayoutAdvanceAnimation => "rmd_collection_layout_advance_animation",
            Self::CollectionLayoutClosedItems => "rmd_collection_layout_closed_items",
            Self::CollectionLayoutSetSizes => "rmd_collection_layout_set_sizes",
            Self::CollectionLayoutSetViewport => "rmd_collection_layout_set_viewport",
            Self::CollectionLayoutScroll => "rmd_collection_layout_scroll",
            Self::CollectionLayoutSetNeedsLayout => "rmd_collection_layout_set_needs_layout",
            Self::CollectionLayoutPlaceInView => "rmd_collection_layout_place_in_view",
            Self::CollectionLayoutDistanceMovedSince => {
                "rmd_collection_layout_distance_moved_since"
            }
            Self::CollectionLayoutDistanceToEnd => "rmd_collection_layout_distance_to_end",
            Self::EndFollowerCreate => "rmd_end_follower_create",
            Self::EndFollowerFree => "rmd_end_follower_free",
            Self::EndFollowerSetGlides => "rmd_end_follower_set_glides",
            Self::EndFollowerHandle => "rmd_end_follower_handle",
            Self::EndFollowerReturnToEnd => "rmd_end_follower_return_to_end",
            Self::EndFollowerStep => "rmd_end_follower_step",
            Self::EndFollowerStepToItem => "rmd_end_follower_step_to_item",
            Self::EndFollowerFollowsEnd => "rmd_end_follower_follows_end",
            Self::EndFollowerFollowsOtherContent => "rmd_end_follower_follows_other_content",
            Self::EndFollowerStaysAtEnd => "rmd_end_follower_stays_at_end",
            Self::EndFollowerNeedsFrame => "rmd_end_follower_needs_frame",
            Self::ImageSizesBox => "rmd_image_sizes_box",
            Self::ImageSizesWithPicture => "rmd_image_sizes_with_picture",
            Self::ImageSizesInDocument => "rmd_image_sizes_in_document",
            Self::ImageSizesFree => "rmd_image_sizes_free",
            Self::CollectionLayoutOffset => "rmd_collection_layout_offset",
            Self::CollectionLayoutOffsetOfItem => "rmd_collection_layout_offset_of_item",
            Self::CollectionLayoutPlace => "rmd_collection_layout_place",
            Self::CollectionLayoutNextItem => "rmd_collection_layout_next_item",
            Self::CollectionLayoutItemsIn => "rmd_collection_layout_items_in",
            Self::CollectionLayoutSectionsIn => "rmd_collection_layout_sections_in",
            Self::CollectionLayoutFarItems => "rmd_collection_layout_far_items",
            Self::CollectionLayoutSelect => "rmd_collection_layout_select",
            Self::CollectionLayoutSelectAll => "rmd_collection_layout_select_all",
            Self::CollectionLayoutEndSelection => "rmd_collection_layout_end_selection",
            Self::CollectionLayoutSelection => "rmd_collection_layout_selection",
            Self::CollectionLayoutSelectionInItem => "rmd_collection_layout_selection_in_item",
            Self::CollectionLayoutSelectedItems => "rmd_collection_layout_selected_items",
            Self::CollectionLayoutKeepSelection => "rmd_collection_layout_keep_selection",
            Self::CollectionLayoutPositionOrder => "rmd_collection_layout_position_order",
            Self::CopiedItemsCreate => "rmd_copied_items_create",
            Self::CopiedItemsFree => "rmd_copied_items_free",
            Self::CopiedItemsPushDocument => "rmd_copied_items_push_document",
            Self::CopiedItemsPushView => "rmd_copied_items_push_view",
            Self::CopiedItemsHasText => "rmd_copied_items_has_text",
            Self::CopiedItemsExport => "rmd_copied_items_export",
            Self::DocumentLayoutCaretAt => "rmd_document_layout_caret_at",
            Self::DocumentLayoutCharacterAt => "rmd_document_layout_character_at",
            Self::DocumentLayoutShownCharacter => "rmd_document_layout_shown_character",
            Self::DocumentLayoutWordBesideFormulas => "rmd_document_layout_word_beside_formulas",
            Self::DocumentLayoutTextAround => "rmd_document_layout_text_around",
            Self::DocumentLayoutCaretFrame => "rmd_document_layout_caret_frame",
            Self::DocumentLayoutMoveCaret => "rmd_document_layout_move_caret",
            Self::DocumentLayoutSelectedAreas => "rmd_document_layout_selected_areas",
            Self::DocumentLayoutWholeCharacters => "rmd_document_layout_whole_characters",
            Self::DocumentLayoutHoldSelection => "rmd_document_layout_hold_selection",
            Self::DocumentLayoutKeptSelection => "rmd_document_layout_kept_selection",
            Self::DocumentLayoutPositionOrder => "rmd_document_layout_position_order",
            Self::DocumentLayoutTouchedText => "rmd_document_layout_touched_text",
            Self::DocumentLayoutTouchedPoint => "rmd_document_layout_touched_point",
            Self::TouchedTextFree => "rmd_touched_text_free",
            Self::SelectedTextsCreate => "rmd_selected_texts_create",
            Self::SelectedTextsFree => "rmd_selected_texts_free",
            Self::FadesCreate => "rmd_fades_create",
            Self::FadesFree => "rmd_fades_free",
            Self::FadesUpdate => "rmd_fades_update",
            Self::FadesForget => "rmd_fades_forget",
            Self::FadesStart => "rmd_fades_start",
            Self::FadesAreas => "rmd_fades_areas",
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
