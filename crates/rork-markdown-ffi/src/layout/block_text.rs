//! The exports that build the text of a block with the attributes of a style.
//!
//! A host copies its style into an `RmdLayoutStyle` once. `rmd_attributed_text_create` then builds
//! the text of an element, and `rmd_attributed_text_contents` gives it in the form that
//! `rmd_layout_fragment_create` takes. `rmd_text_element_card_insets` finds where a card inside
//! lists and quotes lies beside that text.

use std::ffi::c_void;
use std::mem::{self, MaybeUninit};
use std::ops::Range;
use std::ptr;
use std::sync::{Arc, PoisonError};

use rork_markdown_layout::block_text::{
    Attachment, BlockText, BlockTextOptions, Bounds, Bullet, CodeColor, Formula, FormulaKind,
    Heading, Host, ImageRequest, Link, ListItemStart, MAX_DEPTH, MeasuredLine, Quote, QuotedText,
    TextMarker, TextMarkerKind, ThematicBreak, card_insets,
};
use rork_markdown_layout::fragment::TextRun;
use rork_markdown_layout::style::{
    CodeSpanStyle, FontTraits, LayoutStyle, LineHeight, LinkStyle, ListStyle, Padding, QuoteStyle,
    StyleFont, TextStyle,
};
use rork_markdown_layout::typesetter::{ParagraphStyle, StyleRun, TabAlignment, TabStop};

use super::fragment::pointer;
use super::{
    ParagraphText, RMD_NO_INDEX, RMD_TAB_ALIGNMENT_LEFT, RMD_TAB_ALIGNMENT_NATURAL, RmdCellText,
    RmdFontState, RmdFormulaFonts, RmdLayoutInput, RmdParagraphStyle, RmdStyledParagraphs,
    RmdTabStop, RmdTextAttachment, RmdTextFormula, RmdTextRun, RmdTextShape, outputs, values,
    write,
};
use crate::content::RmdTextElement;
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_LAYOUT_FAILED, RMD_OK, RMD_PANIC, RMD_UNSUPPORTED,
    RmdStatus, clear, guarded, panic_if_selected,
};

/// How a style gives the distance between the baselines of consecutive lines.
pub type RmdLineHeightRule = u32;

/// Lines are as tall as their fonts ask for, and `line_height` counts for nothing.
pub const RMD_LINE_HEIGHT_NATURAL: RmdLineHeightRule = 0_u32;

/// The distance is `line_height` points.
pub const RMD_LINE_HEIGHT_EXACT: RmdLineHeightRule = 1_u32;

/// The distance is the point size of the font times `line_height`.
pub const RMD_LINE_HEIGHT_MULTIPLE: RmdLineHeightRule = 2_u32;

/// The distance is the point size of the font plus `line_height` points.
pub const RMD_LINE_HEIGHT_LEADING: RmdLineHeightRule = 3_u32;

/// The faces of a font that some text takes, as a sum of the `RMD_FONT_TRAIT` constants.
pub type RmdFontTraits = u32;

/// The bold face.
pub const RMD_FONT_TRAIT_BOLD: RmdFontTraits = 1_u32;

/// The italic face.
pub const RMD_FONT_TRAIT_ITALIC: RmdFontTraits = 2_u32;

/// The face whose digits all have one width, as the numbers of ordered lists take it.
pub const RMD_FONT_TRAIT_MONOSPACED_DIGITS: RmdFontTraits = 4_u32;

/// The depth from which a text shows records without their structure, counted from the root of the
/// block as in `RmdRecord`. A card inside quotes and lists counts them too.
pub const RMD_MAXIMUM_TEXT_DEPTH: u16 = 32_u16;

const _: () = assert!(RMD_MAXIMUM_TEXT_DEPTH == MAX_DEPTH);

/// The font, the color and the line height of some text.
///
/// The host names fonts and colors by numbers of its own. Two texts have one color exactly when
/// their numbers are equal.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdTextStyle {
    /// The point size of the font.
    pub point_size: f64,
    /// The height in points of a lowercase x in the font.
    pub x_height: f64,
    /// The value that `line_height_rule` reads.
    pub line_height: f64,
    /// How `line_height` gives the distance between lines. A line is never shorter than its fonts
    /// ask for.
    pub line_height_rule: RmdLineHeightRule,
    /// The host's number of the font, which `RmdStyleFontCallback` receives.
    pub font: u32,
    /// The host's number of the color.
    pub color: u32,
}

/// The style of quotes.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdQuoteStyle {
    /// The text in quotes, in which a heading keeps its own font.
    pub text: RmdTextStyle,
    /// The distance in points that a quote moves its text.
    pub indent: f64,
    /// The space in points between two blocks in a quote.
    pub paragraph_spacing: f64,
}

/// The style of the lists of one kind at one level.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdListStyle {
    /// The least distance in points that a list moves its text from the text around it, or a
    /// negative number for the room of any number with two digits.
    ///
    /// An item moves its text further when its marker and `marker_spacing` need the room. The
    /// numbers of an ordered list always need the room of the widest one with two digits, or with
    /// as many digits as the last one has.
    pub indent: f64,
    /// The space in points between a marker and the text of its item. The core takes at least 1, so
    /// that the tab after the marker ends at the text.
    pub marker_spacing: f64,
    /// The space in points between the items of a loose list and between the blocks of its items.
    pub paragraph_spacing: f64,
    /// The width in points of a disc, or a negative number for the size of the bullet in the font
    /// of the item.
    pub bullet_size: f64,
    /// The width and the height in points of the box of a task.
    pub task_box_size: f64,
    /// The host's number of the color of numbers.
    pub number_color: u32,
}

/// The space in points between the edges of a block and its text.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdPadding {
    /// The space above the text.
    pub top: f64,
    /// The space to the left of the text.
    pub left: f64,
    /// The space below the text.
    pub bottom: f64,
    /// The space to the right of the text.
    pub right: f64,
}

/// The values of a style, which `rmd_layout_style_create` copies.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdLayoutStyleValues {
    /// The text outside of blocks with a style of their own.
    pub body: RmdTextStyle,
    /// The text of code blocks, and of display formulas that show their source.
    pub code: RmdTextStyle,
    /// The line that holds a thematic break of its own.
    pub thematic_break: RmdTextStyle,
    /// The headings of levels 1 to 6.
    pub headings: [RmdTextStyle; 6],
    /// The text in the rows of tables below the header row.
    pub table: RmdTextStyle,
    /// The text in the header rows of tables.
    pub table_header: RmdTextStyle,
    /// The style of quotes.
    pub quote: RmdQuoteStyle,
    /// The styles of lists without numbers at levels 1 to 10, the last of which deeper ones have.
    pub bulleted_lists: [RmdListStyle; 10],
    /// The styles of ordered lists at levels 1 to 10, the last of which deeper ones have.
    pub ordered_lists: [RmdListStyle; 10],
    /// The space around headings of levels 1 to 6.
    pub heading_padding: [RmdPadding; 6],
    /// The space around code blocks.
    pub code_padding: RmdPadding,
    /// The space around display formulas.
    pub formula_padding: RmdPadding,
    /// The space around thematic breaks.
    pub thematic_break_padding: RmdPadding,
    /// The distance in points between the tab stops of code blocks.
    pub code_tab_interval: f64,
    /// The distance in points between the tab stops of other text.
    pub tab_interval: f64,
    /// The height in points of the rule that a thematic break draws.
    pub thematic_break_height: f64,
    /// The host's number of a color that draws nothing, for the characters that stand for bullets.
    /// The host draws each bullet as a shape.
    pub hidden_color: u32,
    /// The host's number of the font of code spans, or `RMD_NO_INDEX` for that of the text around
    /// them.
    pub code_span_font: u32,
    /// The host's number of the color of code spans, or `RMD_NO_INDEX` for that of the text around
    /// them.
    pub code_span_color: u32,
    /// The host's number of the color behind code spans, or `RMD_NO_INDEX` for none.
    pub code_span_background: u32,
    /// The host's number of the color of links, or `RMD_NO_INDEX` for that of the text around them.
    pub link_color: u32,
    /// The host's number of the color of inline formulas, or `RMD_NO_INDEX` for that of the text
    /// around them.
    pub inline_formula_color: u32,
    /// The host's number of the font of the text that display formulas are as large as, or
    /// `RMD_NO_INDEX` for that of the text around them.
    pub formula_font: u32,
    /// The host's number of the color of display formulas, or `RMD_NO_INDEX` for that of the text
    /// around them.
    pub formula_color: u32,
    /// Whether links are underlined.
    pub is_link_underlined: bool,
    /// Whether the text in header rows takes the bold face of its font.
    pub is_table_header_bold: bool,
}

/// The fonts, colors and distances that the text of a document takes.
///
/// Create one with `rmd_layout_style_create` and free it with `rmd_layout_style_free`. It never
/// changes, so several threads can use it at once, also with different font states. The host never
/// reads the fields.
#[derive(Debug)]
pub struct RmdLayoutStyle {
    style: LayoutStyle,
}

/// The text of an element with the attributes of a style.
///
/// Create one with `rmd_attributed_text_create` and free it with `rmd_attributed_text_free`. It
/// never changes, so several threads can read it at once. The host never reads the fields.
#[derive(Debug)]
pub struct RmdAttributedText {
    text: Box<[u16]>,
    runs: Box<[RmdTextRun]>,
    links: Box<[RmdTextLink]>,
    formulas: Box<[RmdTextFormula]>,
    formula_fonts: Box<[RmdFormulaFonts]>,
    delimiters: Box<[RmdFormulaDelimiters]>,
    /// The texts that `delimiters` point to.
    _delimiter_texts: Box<[DelimiterTexts]>,
    attachments: Box<[RmdTextAttachment]>,
    headings: Box<[RmdTextHeading]>,
    markers: Box<[RmdListMarker]>,
    quotes: Box<[RmdQuote]>,
    quoted_text: Box<[RmdQuotedText]>,
    list_item_starts: Box<[RmdListItemStart]>,
    record_ranges: Box<[RmdTextRange]>,
    leading_spacing: f64,
    styled_paragraphs: Box<[RmdStyledParagraphs]>,
    /// The tab stops that `styled_paragraphs` point to.
    _tab_stops: Box<[Box<[RmdTabStop]>]>,
    shapes: Box<[RmdTextShape]>,
    thematic_breaks: Box<[RmdThematicBreak]>,
    padding: Padding,
    cells: Box<[RmdCellText]>,
    is_plain_text: bool,
}

/// A part of a text, in UTF-16 code units from the start of the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdTextRange {
    /// The offset where the part starts.
    pub start: u32,
    /// The offset where the part ends, which is `start` for an empty one.
    pub end: u32,
}

/// The color of a part of a line of code.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdCodeColor {
    /// The index of the line in the element.
    pub line: u32,
    /// The offset in UTF-16 code units from the start of the line where the part starts.
    pub start: u32,
    /// The offset where the part ends, which can lie past the end of the line.
    pub end: u32,
    /// The host's number of the color.
    pub color: u32,
}

/// Finds a face of a font of the style in the font state of the call.
///
/// `font` is the host's number of the font, and `traits` name the face. `out_font` points to a
/// `uint16_t` of the core that it has set to 0. The callback writes there the index that
/// `rmd_font_state_add_font` gave the face in the state and returns true, or returns false when the
/// state refuses the face. It may call `rmd_font_state_add_font` on the same state, and the core
/// holds no lock of the state while it runs. `out_font` is valid only during the call.
pub type RmdStyleFontCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        font: u32,
        traits: RmdFontTraits,
        out_font: *mut u16,
    ) -> bool,
>;

/// Finds the fonts that formulas take beside text in a font of the style.
///
/// `font` is the host's number of the font of the text. `out_fonts` points to fonts of the core
/// that are all 0. The callback writes there indices in the font state of the call and returns
/// true, or returns false to show the source of the formulas. It may add fonts as
/// `RmdStyleFontCallback` may. `out_fonts` is valid only during the call.
pub type RmdFormulaFontsCallback = Option<
    unsafe extern "C" fn(context: *mut c_void, font: u32, out_fonts: *mut RmdFormulaFonts) -> bool,
>;

/// Gives the size of the box that takes the place of an image.
///
/// `image` is the index of the image's record in the element. The lines of its paragraph are
/// `maximum_width` points wide, and a line of letters around it is `line_height` points high.
/// `out_width` and `out_height` point to numbers of the core that are 0. The callback writes there
/// the size in points and returns true, or returns false to show the alternative text of the image.
/// The core asks at most once for each image, in the order of the text. It does not ask for one
/// whose address has not arrived, for one in the alternative text of another image, or for one that
/// is nested so deep that the core shows only the text there. It holds no lock while the callback
/// runs. The outputs are valid only during the call.
pub type RmdImageSizeCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        image: u32,
        maximum_width: f64,
        line_height: f64,
        out_width: *mut f64,
        out_height: *mut f64,
    ) -> bool,
>;

/// Gives where a font of the style draws U+2022, which sets the place and the size of bullets.
///
/// `font` is the host's number of the font. `out_bounds` points to bounds of the core that are 0.
/// The callback writes there the bounds of the ink, which are those in another font when the font
/// lacks the character. The font state keeps them for the font, and the core holds no lock while the
/// callback runs. `out_bounds` is valid only during the call.
pub type RmdBulletBoundsCallback =
    Option<unsafe extern "C" fn(context: *mut c_void, font: u32, out_bounds: *mut RmdGlyphBounds)>;

/// A rectangle in points from the origin of a character on the baseline, with y growing up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdGlyphBounds {
    /// The distance from the origin to the left edge.
    pub x: f64,
    /// The distance from the baseline up to the bottom edge.
    pub y: f64,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// What the text of an element depends on besides its records and the style.
#[derive(Debug)]
#[repr(C)]
pub struct RmdAttributedTextOptions {
    /// The width of the block in points.
    pub width: f64,
    /// The width in points that lines break to fit, or infinity for none.
    pub wrapping_width: f64,
    /// The space in points between the left edge of the document and the padding of the block.
    pub inset: f64,
    /// The colors of parts of a code block, in the order of its text and without an overlap. The
    /// caller owns them and leaves them unchanged until the call returns.
    pub code_colors: *const RmdCodeColor,
    /// The number of `code_colors`.
    pub code_color_count: usize,
    /// The formulas that show their source without the core reading them, by their identities in
    /// ascending order. The caller owns them and leaves them unchanged until the call returns.
    pub source_formulas: *const u32,
    /// The number of `source_formulas`.
    pub source_formula_count: usize,
    /// What the callbacks work with, such as an object of the host. The caller keeps it valid until
    /// the call returns, and the core never retains or releases it.
    pub context: *mut c_void,
    /// Finds the fonts of the style.
    pub font: RmdStyleFontCallback,
    /// Finds the fonts of formulas, or is null to show the source of every formula.
    pub formula_fonts: RmdFormulaFontsCallback,
    /// Gives the sizes of images, or is null to show the alternative text of every image.
    pub image_size: RmdImageSizeCallback,
    /// Gives the bounds of bullets.
    pub bullet_bounds: RmdBulletBoundsCallback,
    /// The index of the record of a cell in an element that is a table row, whose text the call
    /// builds in place of that of the element, or `RMD_NO_INDEX`. A cell shows the alternative
    /// texts of its images.
    pub cell: u32,
    /// Whether the paragraphs take the default style in place of that of the block and
    /// `is_plain_text` of the input is true, for text that the core refuses in the style. Images
    /// then show their alternative texts.
    pub is_plain_text: bool,
    /// Whether the text tells what each record of the element shows, in `record_ranges`.
    pub locates_records: bool,
}

/// What the marker of a list item shows, one of the `RMD_LIST_MARKER` values.
pub type RmdListMarkerKind = u32;

/// The box of a task that is not done.
pub const RMD_LIST_MARKER_TASK: RmdListMarkerKind = 0_u32;

/// The checked box of a task that is done.
pub const RMD_LIST_MARKER_COMPLETED_TASK: RmdListMarkerKind = 1_u32;

/// A filled circle, as at the first level.
pub const RMD_LIST_MARKER_DISC: RmdListMarkerKind = 2_u32;

/// The outline of a circle, as at the second level.
pub const RMD_LIST_MARKER_CIRCLE: RmdListMarkerKind = 3_u32;

/// A filled square, as at the third level.
pub const RMD_LIST_MARKER_SQUARE: RmdListMarkerKind = 4_u32;

/// The marker of a list item that the host draws as a shape.
///
/// The text holds a bullet as a character that draws nothing, and the tab before the text of a task
/// in the place of its box.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdListMarker {
    /// Where the shape of a bullet lies from the origin of its character, or 0 for a box.
    pub bounds: RmdGlyphBounds,
    /// The offset in UTF-16 code units where the character or the tab starts.
    pub start: u32,
    /// The offset where it ends.
    pub end: u32,
    /// What the marker shows.
    pub kind: RmdListMarkerKind,
    /// The level of the item's list, which is 1 for a list in no other list.
    pub level: u32,
    /// The offset in UTF-16 code units of the source where the marker of a task starts, such as
    /// `[ ]`, or 0 for a bullet.
    pub source_start: u32,
    /// The host's number of the font of the text beside the marker.
    pub font: u32,
    /// Whether the item's list numbers its items.
    pub is_ordered: bool,
}

/// A quote whose rule the host draws beside the text.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdQuote {
    /// The distance in points from the edge of the block where text starts to the rule.
    pub inset: f64,
    /// The offset in UTF-16 code units where the text of the quote starts.
    pub start: u32,
    /// The offset where the text ends.
    pub end: u32,
    /// Whether the quote goes on below the text, so that its rule reaches the bottom of the
    /// element.
    pub is_open: bool,
}

/// The part of a quote that a text holds.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdQuotedText {
    /// The offset in UTF-16 code units where the part starts.
    pub start: u32,
    /// The offset where the part ends.
    pub end: u32,
    /// Whether the quote starts here and not above a card that splits it.
    pub is_start: bool,
}

/// The place where the text of another list item starts, or where text goes on after a list.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdListItemStart {
    /// The offset in UTF-16 code units of the first paragraph, which starts with the item's marker.
    pub offset: u32,
    /// The number of lists around the item, or 0 for text that goes on after a list.
    pub level: u32,
}

/// The place of the rule of a thematic break beside its character.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdThematicBreak {
    /// The space in points between the edge of the block where text starts and the rule.
    pub inset: f64,
    /// The space in points between the rule and the other edge.
    pub trailing_inset: f64,
    /// The offset in UTF-16 code units of the character that the rule lies on.
    pub offset: u32,
}

/// A link in the text of an element whose address is not empty.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdTextLink {
    /// The offset in UTF-16 code units where the text of the link starts.
    pub start: u32,
    /// The offset where the text ends.
    pub end: u32,
    /// The index of the address among the strings of the element.
    pub destination: u32,
}

/// The source around the text of a formula in UTF-16.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdFormulaDelimiters {
    /// The source before the text, such as `$`.
    pub opening: *const u16,
    /// The number of code units of `opening`.
    pub opening_length: usize,
    /// The source after the text. After an open formula, it is what the parser holds back, such as
    /// the start of a command or of the closing delimiter.
    pub closing: *const u16,
    /// The number of code units of `closing`.
    pub closing_length: usize,
    /// Whether the range of the formula starts with U+2066 and ends with U+2069, which keep its
    /// direction apart from that of the text around it. An open formula can lack the second.
    pub is_isolated: bool,
}

/// A heading in the text of an element.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdTextHeading {
    /// The offset in UTF-16 code units where the heading starts.
    pub start: u32,
    /// The offset where the heading ends.
    pub end: u32,
    /// The level of the heading, from 1 to 6.
    pub level: u32,
}

/// What the text of an element holds. The pointers stay valid until `rmd_attributed_text_free`.
#[derive(Debug)]
#[repr(C)]
pub struct RmdAttributedTextContents {
    /// The text as `rmd_layout_fragment_create` takes it, or `rmd_table_row_create` and
    /// `rmd_layout_fragment_create_row` when it has `cells`. Its shapes are those of `list_markers`
    /// and `thematic_breaks` in the order of the text, where a marker comes before a thematic break
    /// on the same character. The host sets its callbacks, their `context` and `scrolls_formulas`,
    /// which are null and false here.
    pub input: RmdLayoutInput,
    /// The space in points that belongs above the first paragraph.
    ///
    /// The element starts at the top of that paragraph. One that starts inside a loose list leaves
    /// this space to the host, which stacks the elements.
    pub leading_spacing: f64,
    /// The links in the order of the text, which the runs name by their indices.
    pub links: *const RmdTextLink,
    /// The number of `links`.
    pub link_count: usize,
    /// The source around each formula of `input`, in the same order.
    pub delimiters: *const RmdFormulaDelimiters,
    /// The number of `delimiters`.
    pub delimiter_count: usize,
    /// The headings in the order of the text.
    pub headings: *const RmdTextHeading,
    /// The number of `headings`.
    pub heading_count: usize,
    /// The thematic breaks in the order of the text.
    pub thematic_breaks: *const RmdThematicBreak,
    /// The number of `thematic_breaks`.
    pub thematic_break_count: usize,
    /// The bullets and the boxes of tasks in the order of the text.
    pub list_markers: *const RmdListMarker,
    /// The number of `list_markers`.
    pub list_marker_count: usize,
    /// The quotes whose rules the host draws, where a quote comes after those inside it.
    pub quotes: *const RmdQuote,
    /// The number of `quotes`.
    pub quote_count: usize,
    /// The text of each quote, also of those beside a card, whose rules the element does not draw.
    pub quoted_text: *const RmdQuotedText,
    /// The number of `quoted_text`.
    pub quoted_text_count: usize,
    /// The places where the text of another list item starts, in the order of the text.
    pub list_item_starts: *const RmdListItemStart,
    /// The number of `list_item_starts`.
    pub list_item_start_count: usize,
    /// What each record of the element shows, or nothing unless the options ask for it. The text of
    /// a cell tells only what the record of the cell and those below it show.
    ///
    /// The range of a list starts with its first marker, and that of a block inside an item starts
    /// after the item's marker. It is empty for a record that shows nothing, and it can start or end
    /// inside a grapheme cluster.
    pub record_ranges: *const RmdTextRange,
    /// The number of `record_ranges`.
    pub record_range_count: usize,
}

/// Copies the values of a style.
///
/// On `RMD_OK`, `*out_style` holds the style, which `rmd_layout_style_free` frees. The call
/// otherwise leaves it null and returns `RMD_INVALID_ARGUMENT`, when an argument is null or
/// a line height rule is unknown. A panic leaves `*out_style` null, and there is nothing to free.
///
/// # Safety
///
/// `values` is null or points to readable values. `out_style` is null or points to aligned storage
/// for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_style_create(
    values: Option<&RmdLayoutStyleValues>,
    out_style: Option<&mut MaybeUninit<*mut RmdLayoutStyle>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_style = clear(out_style, ptr::null_mut());
        let (Some(values), Some(out_style)) = (values, out_style) else {
            return RMD_INVALID_ARGUMENT;
        };
        let Some(style) = values.style() else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::LayoutStyleCreate);
        *out_style = Box::into_raw(Box::new(RmdLayoutStyle { style }));
        RMD_OK
    })
}

/// Frees a style and sets the caller's pointer to null.
///
/// A null `style` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. If freeing it panics, the call returns `RMD_PANIC` and the pointer is null
/// anyway. The call may run on any thread.
///
/// # Safety
///
/// `style` is null or points to a null pointer or to a style from `rmd_layout_style_create` that
/// the caller owns and that no other call uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_style_free(
    style: Option<&mut *mut RmdLayoutStyle>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = style else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees or uses it. The caller's pointer is already null.
            let style = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::LayoutStyleFree);
            drop(style);
        }
        RMD_OK
    })
}

/// Builds the text of an element or of a table cell with the attributes of a style.
///
/// The text of a table row has a tab between two cells, and its `cells` tell where each of them
/// lies. It does not depend on the widths in `options`. The text of a single cell has one of
/// `cells`.
///
/// On `RMD_OK`, `*out_text` holds the text, which `rmd_attributed_text_free` frees. The call
/// otherwise leaves it null. It returns `RMD_UNSUPPORTED` for a table without a row, and
/// `RMD_LAYOUT_FAILED` when `font` does not find a font that the text needs or the core cannot lay
/// out the marker of a list item. The source of a formula takes the font of the text around it when
/// `font` does not find that of code. The call returns `RMD_INVALID_ARGUMENT` when an argument,
/// `font` or `bullet_bounds` is null, when an array is null with a nonzero count, and when `cell`
/// is neither `RMD_NO_INDEX` nor a cell of an element that is a table row. A panic leaves
/// `*out_text` null, and there is nothing to free.
///
/// The text of a list starts after the widest marker that can stand before it. The state keeps the
/// widths of markers and the bounds of bullets for each of its fonts, behind a lock that the core
/// does not hold while it lays out a marker or runs a callback. To find the width of a marker, the
/// call may use the state's fallback provider and the sources of its fonts.
///
/// # Safety
///
/// `state`, `style` and `element` are null or objects of this library that are not being freed.
/// `options` is null or points to readable options whose arrays are null or point to as many
/// readable values as their counts tell. Its callbacks keep the promises of their types with its
/// `context`. The options and the arrays stay unchanged until the call returns, also while
/// callbacks run. `out_text` is null or points to aligned storage for a pointer, which may be
/// uninitialized and which nothing else reads or writes until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_attributed_text_create(
    state: Option<&RmdFontState>,
    style: Option<&RmdLayoutStyle>,
    element: Option<&RmdTextElement>,
    options: Option<&RmdAttributedTextOptions>,
    out_text: Option<&mut MaybeUninit<*mut RmdAttributedText>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_text = clear(out_text, ptr::null_mut());
        let (Some(state), Some(style), Some(element), Some(options), Some(out_text)) =
            (state, style, element, options, out_text)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `code_colors` is null or points to `code_color_count`
        // readable values, and `values` checks the null pointer.
        let colors = unsafe { values(options.code_colors, options.code_color_count) };
        let count = options.source_formula_count;
        // SAFETY: The caller guarantees the same for `source_formulas`.
        let source_formulas = unsafe { values(options.source_formulas, count) };
        let callbacks = Callbacks::new(state, options);
        let (Some(colors), Some(source_formulas), Some(mut callbacks)) =
            (colors, source_formulas, callbacks)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let element = element.element();
        let cell = (options.cell != RMD_NO_INDEX).then_some(options.cell as usize);
        if !BlockText::is_built(element, cell) {
            return if cell.is_some() {
                RMD_INVALID_ARGUMENT
            } else {
                RMD_UNSUPPORTED
            };
        }
        let colors: Vec<CodeColor> = colors.iter().map(CodeColor::from).collect();
        let text = BlockText::new(
            element,
            &style.style,
            &BlockTextOptions {
                cell,
                width: options.width,
                wrapping_width: options.wrapping_width,
                inset: options.inset,
                code_colors: &colors,
                source_formulas,
                shows_images: options.image_size.is_some(),
                is_plain_text: options.is_plain_text,
                locates_records: options.locates_records,
                marker_widths: &state.marker_widths(),
            },
            &mut callbacks,
        );
        panic_if_selected(Function::AttributedTextCreate);
        let Some(text) = text else {
            return RMD_LAYOUT_FAILED;
        };
        let text = RmdAttributedText::new(text, callbacks.formula_fonts, &style.style, options);
        *out_text = Box::into_raw(Box::new(text));
        RMD_OK
    })
}

/// Returns what the text of an element holds.
///
/// On `RMD_OK`, `*out_contents` holds pointers into the text, which stay valid until the host frees
/// it. A null argument returns `RMD_INVALID_ARGUMENT`. Several threads may call it for one text at
/// once. A panic leaves `*out_contents` without text.
///
/// # Safety
///
/// `text` is null or a text from `rmd_attributed_text_create` that has not been freed.
/// `out_contents` is null or points to aligned storage for the contents, which may be
/// uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_attributed_text_contents(
    text: Option<&RmdAttributedText>,
    out_contents: Option<&mut MaybeUninit<RmdAttributedTextContents>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_contents = clear(out_contents, RmdAttributedTextContents::empty());
        let (Some(text), Some(out_contents)) = (text, out_contents) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::AttributedTextContents);
        *out_contents = text.contents();
        RMD_OK
    })
}

/// Frees the text of an element and sets the caller's pointer to null.
///
/// What the text lent is no longer valid. A null `text` returns `RMD_INVALID_ARGUMENT`, and a
/// pointer to a null pointer does nothing and returns `RMD_OK`. If freeing it panics, the call
/// returns `RMD_PANIC` and the pointer is null anyway. The call may run on any thread.
///
/// # Safety
///
/// `text` is null or points to a null pointer or to a text from `rmd_attributed_text_create` that
/// the caller owns and that nothing still reads.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_attributed_text_free(
    text: Option<&mut *mut RmdAttributedText>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = text else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library,
            // that nothing else frees it and that nothing still reads what it lent. The caller's
            // pointer is already null.
            let text = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::AttributedTextFree);
            drop(text);
        }
        RMD_OK
    })
}

/// Finds where a card inside lists and quotes lies, and the rules of the quotes around it.
///
/// Each value is the distance in points from the edge of the document where the lines of the text
/// start to the text in one of the element's `card_containers`, in their order. The card starts at
/// the last of them. The rule of a quote lies at the one before its own, or at 0 when it comes
/// first.
///
/// `options` are those of the text around the card, of which the call reads `width`, `context`,
/// `font` and `bullet_bounds`. The call writes up to `capacity` values to `out_insets` and sets
/// `*out_count` to the number of containers, which can exceed `capacity`. `out_insets` may be null
/// when `capacity` is 0.
///
/// As `rmd_attributed_text_create`, the call may use the state's fallback provider and the sources
/// of its fonts to find the width of a marker. It returns `RMD_LAYOUT_FAILED` when `font` finds no
/// font or the core cannot lay out the marker of a list item. It returns `RMD_INVALID_ARGUMENT`
/// when `element`, `state`, `style`, `options`, `out_count`, `font` or `bullet_bounds` is null, and
/// when `out_insets` is null with a nonzero capacity. A panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `element`, `state` and `style` are null or objects of this library that are not being freed.
/// `options` is null or points to readable options whose callbacks keep the promises of their types
/// with its `context`. The options stay unchanged until the call returns, also while callbacks run.
/// `out_insets` points to `capacity` writable values unless `capacity` is 0, and they may be
/// uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap, and nothing else reads or writes them during the
/// call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_text_element_card_insets(
    element: Option<&RmdTextElement>,
    state: Option<&RmdFontState>,
    style: Option<&RmdLayoutStyle>,
    options: Option<&RmdAttributedTextOptions>,
    out_insets: *mut f64,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_insets` points to `capacity` writable values that
        // nothing else uses during the call, unless `capacity` is 0, and `outputs` checks the null
        // pointer.
        let out_insets = unsafe { outputs(out_insets, capacity) };
        let (
            Some(element),
            Some(state),
            Some(style),
            Some(options),
            Some(out_insets),
            Some(out_count),
        ) = (element, state, style, options, out_insets, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let Some(mut callbacks) = Callbacks::new(state, options) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TextElementCardInsets);
        let widths = state.marker_widths();
        let element = element.element();
        let insets = card_insets(
            element,
            &style.style,
            options.width,
            &widths,
            &mut callbacks,
        );
        let Some(insets) = insets else {
            return RMD_LAYOUT_FAILED;
        };
        *out_count = write(insets.into_iter(), out_insets);
        RMD_OK
    })
}

/// The callbacks of a call that builds a text.
struct Callbacks<'a> {
    state: &'a RmdFontState,
    options: &'a RmdAttributedTextOptions,
    font: unsafe extern "C" fn(*mut c_void, u32, RmdFontTraits, *mut u16) -> bool,
    bullet_bounds: unsafe extern "C" fn(*mut c_void, u32, *mut RmdGlyphBounds),
    /// The fonts of formulas that the host has given.
    formula_fonts: Vec<RmdFormulaFonts>,
}

impl<'a> Callbacks<'a> {
    /// Returns the callbacks of some options, or `None` without one that every text needs.
    fn new(state: &'a RmdFontState, options: &'a RmdAttributedTextOptions) -> Option<Self> {
        Some(Self {
            state,
            options,
            font: options.font?,
            bullet_bounds: options.bullet_bounds?,
            formula_fonts: Vec::new(),
        })
    }
}

impl Host for Callbacks<'_> {
    fn font(&mut self, font: u32, traits: FontTraits) -> Option<StyleFont> {
        let traits = [
            (traits.is_bold, RMD_FONT_TRAIT_BOLD),
            (traits.is_italic, RMD_FONT_TRAIT_ITALIC),
            (
                traits.has_monospaced_digits,
                RMD_FONT_TRAIT_MONOSPACED_DIGITS,
            ),
        ];
        let traits = traits.iter().filter(|(is_set, _)| *is_set);
        let traits = traits.map(|(_, value)| value).sum();
        let context = self.options.context;
        let mut index = 0;
        // SAFETY: The caller of `rmd_attributed_text_create` guarantees that the callback keeps the
        // promises of `RmdStyleFontCallback` with its context during the call. `index` is valid
        // until the callback returns, and no lock of the state is held.
        let is_found = unsafe { (self.font)(context, font, traits, &raw mut index) };
        let fonts = &self.state.fonts;
        let fonts = Arc::clone(&fonts.lock().unwrap_or_else(PoisonError::into_inner));
        let instance = fonts.get(usize::from(index)).filter(|_| is_found)?;
        Some(StyleFont::new(index, instance))
    }

    fn formula_fonts(&mut self, font: u32) -> Option<u32> {
        let callback = self.options.formula_fonts?;
        let mut fonts = RmdFormulaFonts::default();
        // SAFETY: As in `font`, for `RmdFormulaFontsCallback` and `fonts`.
        let is_found = unsafe { callback(self.options.context, font, &raw mut fonts) };
        let index = u32::try_from(self.formula_fonts.len()).ok()?;
        is_found.then(|| {
            self.formula_fonts.push(fonts);
            index
        })
    }

    fn image_size(&mut self, image: &ImageRequest) -> Option<(f64, f64)> {
        let callback = self.options.image_size?;
        let record = u32::try_from(image.record).ok()?;
        let (mut width, mut height) = (0.0, 0.0);
        // SAFETY: As in `font`, for `RmdImageSizeCallback`, `width` and `height`.
        let has_size = unsafe {
            callback(
                self.options.context,
                record,
                image.maximum_width,
                image.line_height,
                &raw mut width,
                &raw mut height,
            )
        };
        has_size.then_some((width, height))
    }

    fn measure(&mut self, text: &str, font: u16) -> Option<MeasuredLine> {
        let runs = [StyleRun {
            range: 0..u32::try_from(text.len()).ok()?,
            font,
            style: 0,
        }];
        let paragraph = ParagraphText {
            text,
            runs: &runs,
            formulas: None,
            attachments: &[],
        };
        let style = ParagraphStyle {
            width: f64::INFINITY,
            ..ParagraphStyle::default()
        };
        let provider = self.state.provider();
        let mut fonts = self.state.layout_fonts(provider.as_deref());
        let line_groups = self.state.line_groups(&mut fonts, &paragraph, &style);
        let length = text.encode_utf16().count();
        Some(MeasuredLine::new(&line_groups.ok()?, length))
    }

    fn bullet_bounds(&mut self, font: u32) -> Bounds {
        let mut bounds = RmdGlyphBounds::default();
        // SAFETY: As in `font`, for `RmdBulletBoundsCallback` and `bounds`.
        unsafe { (self.bullet_bounds)(self.options.context, font, &raw mut bounds) };
        Bounds {
            x: bounds.x,
            y: bounds.y,
            width: bounds.width,
            height: bounds.height,
        }
    }
}

/// Returns the number that a host gives for a font or a color, or `None` for `RMD_NO_INDEX`.
fn number(value: u32) -> Option<u32> {
    (value != RMD_NO_INDEX).then_some(value)
}

impl RmdLayoutStyleValues {
    fn style(&self) -> Option<LayoutStyle> {
        let mut headings = [self.body.style()?; 6];
        for (heading, values) in headings.iter_mut().zip(self.headings) {
            *heading = values.style()?;
        }
        Some(LayoutStyle {
            quote: QuoteStyle {
                text: self.quote.text.style()?,
                indent: self.quote.indent,
                paragraph_spacing: self.quote.paragraph_spacing,
            },
            bulleted_lists: self.bulleted_lists.map(ListStyle::from),
            ordered_lists: self.ordered_lists.map(ListStyle::from),
            hidden_color: self.hidden_color,
            body: self.body.style()?,
            headings,
            code: self.code.style()?,
            thematic_break: self.thematic_break.style()?,
            table: self.table.style()?,
            table_header: self.table_header.style()?,
            is_table_header_bold: self.is_table_header_bold,
            code_span: CodeSpanStyle {
                font: number(self.code_span_font),
                color: number(self.code_span_color),
                background: number(self.code_span_background),
            },
            link: LinkStyle {
                color: number(self.link_color),
                is_underlined: self.is_link_underlined,
            },
            inline_formula_color: number(self.inline_formula_color),
            formula_font: number(self.formula_font),
            formula_color: number(self.formula_color),
            heading_padding: self.heading_padding.map(Padding::from),
            code_padding: self.code_padding.into(),
            formula_padding: self.formula_padding.into(),
            thematic_break_padding: self.thematic_break_padding.into(),
            code_tab_interval: self.code_tab_interval,
            tab_interval: self.tab_interval,
            thematic_break_height: self.thematic_break_height,
        })
    }
}

impl RmdTextStyle {
    fn style(self) -> Option<TextStyle> {
        Some(TextStyle {
            font: self.font,
            point_size: self.point_size,
            x_height: self.x_height,
            color: self.color,
            line_height: match self.line_height_rule {
                RMD_LINE_HEIGHT_NATURAL => LineHeight::Natural,
                RMD_LINE_HEIGHT_EXACT => LineHeight::Exact(self.line_height),
                RMD_LINE_HEIGHT_MULTIPLE => LineHeight::Multiple(self.line_height),
                RMD_LINE_HEIGHT_LEADING => LineHeight::Leading(self.line_height),
                _ => return None,
            },
        })
    }
}

impl From<RmdListStyle> for ListStyle {
    fn from(list: RmdListStyle) -> Self {
        let not_negative = |value: f64| (value >= 0.0).then_some(value);
        Self {
            indent: not_negative(list.indent),
            marker_spacing: list.marker_spacing.max(1.0),
            paragraph_spacing: list.paragraph_spacing,
            number_color: list.number_color,
            bullet_size: not_negative(list.bullet_size),
            task_box_size: list.task_box_size,
        }
    }
}

impl From<RmdPadding> for Padding {
    fn from(padding: RmdPadding) -> Self {
        Self {
            top: padding.top,
            left: padding.left,
            bottom: padding.bottom,
            right: padding.right,
        }
    }
}

impl From<&RmdCodeColor> for CodeColor {
    fn from(color: &RmdCodeColor) -> Self {
        Self {
            line: color.line,
            range: color.start..color.end,
            color: color.color,
        }
    }
}

impl From<&TabStop> for RmdTabStop {
    fn from(stop: &TabStop) -> Self {
        Self {
            location: stop.location,
            alignment: match stop.alignment {
                TabAlignment::Left => RMD_TAB_ALIGNMENT_LEFT,
                _ => RMD_TAB_ALIGNMENT_NATURAL,
            },
        }
    }
}

impl From<&TextRun> for RmdTextRun {
    fn from(run: &TextRun) -> Self {
        Self {
            end: run.end,
            color: run.color,
            background: run.background.unwrap_or(RMD_NO_INDEX),
            link: run.link.unwrap_or(RMD_NO_INDEX),
            font: run.font,
            is_struck: run.is_struck,
            is_underlined: run.is_underlined,
        }
    }
}

impl From<&Link> for RmdTextLink {
    fn from(link: &Link) -> Self {
        Self {
            start: link.range.start,
            end: link.range.end,
            destination: link.destination,
        }
    }
}

impl From<&Formula> for RmdTextFormula {
    fn from(formula: &Formula) -> Self {
        Self {
            start: formula.range.start,
            end: formula.range.end,
            identity: formula.identity,
            fonts: formula.fonts.unwrap_or(RMD_NO_INDEX),
            source_font: formula.source_font,
            is_closed: formula.is_closed,
            is_display: formula.kind != FormulaKind::Inline,
            shows_source: formula.shows_source,
        }
    }
}

impl From<&Attachment> for RmdTextAttachment {
    fn from(attachment: &Attachment) -> Self {
        Self {
            offset: attachment.offset,
            identity: attachment.identity,
            width: attachment.width,
            height: attachment.height,
            depth: attachment.depth,
        }
    }
}

impl From<&Heading> for RmdTextHeading {
    fn from(heading: &Heading) -> Self {
        Self {
            start: heading.range.start,
            end: heading.range.end,
            level: heading.level,
        }
    }
}

impl From<&TextMarker> for RmdListMarker {
    fn from(marker: &TextMarker) -> Self {
        let (kind, bounds, source_start) = match marker.kind {
            TextMarkerKind::TaskBox {
                is_checked,
                source_start,
            } => {
                let kind = if is_checked {
                    RMD_LIST_MARKER_COMPLETED_TASK
                } else {
                    RMD_LIST_MARKER_TASK
                };
                (kind, Bounds::default(), source_start)
            }
            TextMarkerKind::Bullet { bullet, bounds } => {
                let kind = match bullet {
                    Bullet::Disc => RMD_LIST_MARKER_DISC,
                    Bullet::Circle => RMD_LIST_MARKER_CIRCLE,
                    Bullet::Square => RMD_LIST_MARKER_SQUARE,
                };
                (kind, bounds, 0)
            }
        };
        Self {
            bounds: RmdGlyphBounds {
                x: bounds.x,
                y: bounds.y,
                width: bounds.width,
                height: bounds.height,
            },
            start: marker.range.start,
            end: marker.range.end,
            kind,
            level: marker.level,
            source_start,
            font: marker.font,
            is_ordered: marker.is_ordered,
        }
    }
}

impl From<&TextMarker> for RmdTextShape {
    fn from(marker: &TextMarker) -> Self {
        Self {
            ascent: marker.ascent,
            height: marker.height,
            start: marker.range.start,
            end: marker.range.end,
            is_aligned: matches!(marker.kind, TextMarkerKind::TaskBox { .. }),
        }
    }
}

impl From<&Quote> for RmdQuote {
    fn from(quote: &Quote) -> Self {
        Self {
            inset: quote.inset,
            start: quote.range.start,
            end: quote.range.end,
            is_open: quote.is_open,
        }
    }
}

impl From<&QuotedText> for RmdQuotedText {
    fn from(quoted: &QuotedText) -> Self {
        Self {
            start: quoted.range.start,
            end: quoted.range.end,
            is_start: quoted.is_start,
        }
    }
}

impl From<&ListItemStart> for RmdListItemStart {
    fn from(item: &ListItemStart) -> Self {
        Self {
            offset: item.offset,
            level: item.level.unwrap_or(0),
        }
    }
}

impl From<&Range<u32>> for RmdTextRange {
    fn from(range: &Range<u32>) -> Self {
        Self {
            start: range.start,
            end: range.end,
        }
    }
}

/// The source around a formula and whether the formula is isolated.
#[derive(Debug)]
struct DelimiterTexts {
    opening: Box<[u16]>,
    closing: Box<[u16]>,
    is_isolated: bool,
}

impl From<Formula> for DelimiterTexts {
    fn from(formula: Formula) -> Self {
        Self {
            opening: formula.opening.into_boxed_slice(),
            closing: formula.closing.into_boxed_slice(),
            is_isolated: formula.kind != FormulaKind::Display,
        }
    }
}

impl From<&DelimiterTexts> for RmdFormulaDelimiters {
    fn from(texts: &DelimiterTexts) -> Self {
        Self {
            opening: pointer(&texts.opening),
            opening_length: texts.opening.len(),
            closing: pointer(&texts.closing),
            closing_length: texts.closing.len(),
            is_isolated: texts.is_isolated,
        }
    }
}

impl RmdAttributedText {
    fn new(
        text: BlockText,
        formula_fonts: Vec<RmdFormulaFonts>,
        style: &LayoutStyle,
        options: &RmdAttributedTextOptions,
    ) -> Self {
        let tab_stops: Box<[Box<[RmdTabStop]>]> = text
            .paragraphs()
            .map(|paragraphs| {
                paragraphs
                    .style
                    .tab_stops
                    .iter()
                    .map(RmdTabStop::from)
                    .collect()
            })
            .collect();
        let styled_paragraphs = text
            .paragraphs()
            .zip(&tab_stops)
            .map(|(paragraphs, tab_stops)| RmdStyledParagraphs {
                style: RmdParagraphStyle::new(&paragraphs.style, tab_stops),
                end: paragraphs.end,
            })
            .collect();
        let formulas = text.formulas.iter().map(RmdTextFormula::from).collect();
        let delimiter_texts: Box<[_]> = text
            .formulas
            .into_iter()
            .map(DelimiterTexts::from)
            .collect();
        let rules = text.thematic_breaks.iter().map(|rule| RmdTextShape {
            ascent: rule.ascent,
            height: style.thematic_break_height,
            start: rule.offset,
            end: rule.offset + 1,
            is_aligned: true,
        });
        let markers = text.markers.iter().map(RmdTextShape::from);
        let mut shapes: Box<[_]> = markers.chain(rules).collect();
        shapes.sort_by_key(|shape| shape.start);
        Self {
            styled_paragraphs,
            _tab_stops: tab_stops,
            runs: text.runs.iter().map(RmdTextRun::from).collect(),
            links: text.links.iter().map(RmdTextLink::from).collect(),
            formulas,
            formula_fonts: formula_fonts.into_boxed_slice(),
            delimiters: delimiter_texts
                .iter()
                .map(RmdFormulaDelimiters::from)
                .collect(),
            _delimiter_texts: delimiter_texts,
            attachments: text
                .attachments
                .iter()
                .map(RmdTextAttachment::from)
                .collect(),
            headings: text.headings.iter().map(RmdTextHeading::from).collect(),
            markers: text.markers.iter().map(RmdListMarker::from).collect(),
            quotes: text.quotes.iter().map(RmdQuote::from).collect(),
            quoted_text: text.quoted_text.iter().map(RmdQuotedText::from).collect(),
            list_item_starts: text
                .list_item_starts
                .iter()
                .map(RmdListItemStart::from)
                .collect(),
            record_ranges: text.record_ranges.iter().map(RmdTextRange::from).collect(),
            leading_spacing: text.leading_spacing,
            shapes,
            thematic_breaks: text
                .thematic_breaks
                .iter()
                .map(RmdThematicBreak::from)
                .collect(),
            padding: text.padding,
            cells: text.cells.iter().map(RmdCellText::from).collect(),
            is_plain_text: options.is_plain_text,
            text: text.text.into_boxed_slice(),
        }
    }

    fn contents(&self) -> RmdAttributedTextContents {
        RmdAttributedTextContents {
            input: RmdLayoutInput {
                text: pointer(&self.text),
                text_length: self.text.len(),
                runs: pointer(&self.runs),
                run_count: self.runs.len(),
                styled_paragraphs: pointer(&self.styled_paragraphs),
                styled_paragraph_count: self.styled_paragraphs.len(),
                formulas: pointer(&self.formulas),
                formula_count: self.formulas.len(),
                formula_fonts: pointer(&self.formula_fonts),
                formula_font_count: self.formula_fonts.len(),
                attachments: pointer(&self.attachments),
                attachment_count: self.attachments.len(),
                shapes: pointer(&self.shapes),
                shape_count: self.shapes.len(),
                left_padding: self.padding.left,
                right_padding: self.padding.right,
                cells: pointer(&self.cells),
                cell_count: self.cells.len(),
                is_plain_text: self.is_plain_text,
                ..RmdLayoutInput::empty()
            },
            links: pointer(&self.links),
            link_count: self.links.len(),
            delimiters: pointer(&self.delimiters),
            delimiter_count: self.delimiters.len(),
            headings: pointer(&self.headings),
            heading_count: self.headings.len(),
            thematic_breaks: pointer(&self.thematic_breaks),
            thematic_break_count: self.thematic_breaks.len(),
            list_markers: pointer(&self.markers),
            list_marker_count: self.markers.len(),
            quotes: pointer(&self.quotes),
            quote_count: self.quotes.len(),
            quoted_text: pointer(&self.quoted_text),
            quoted_text_count: self.quoted_text.len(),
            list_item_starts: pointer(&self.list_item_starts),
            list_item_start_count: self.list_item_starts.len(),
            record_ranges: pointer(&self.record_ranges),
            record_range_count: self.record_ranges.len(),
            leading_spacing: self.leading_spacing,
        }
    }
}

impl RmdAttributedTextContents {
    const fn empty() -> Self {
        Self {
            input: RmdLayoutInput::empty(),
            links: ptr::null(),
            link_count: 0,
            delimiters: ptr::null(),
            delimiter_count: 0,
            headings: ptr::null(),
            heading_count: 0,
            thematic_breaks: ptr::null(),
            thematic_break_count: 0,
            list_markers: ptr::null(),
            list_marker_count: 0,
            quotes: ptr::null(),
            quote_count: 0,
            quoted_text: ptr::null(),
            quoted_text_count: 0,
            list_item_starts: ptr::null(),
            list_item_start_count: 0,
            record_ranges: ptr::null(),
            record_range_count: 0,
            leading_spacing: 0.0,
        }
    }
}

impl From<&ThematicBreak> for RmdThematicBreak {
    fn from(thematic_break: &ThematicBreak) -> Self {
        Self {
            inset: thematic_break.inset,
            trailing_inset: thematic_break.trailing_inset,
            offset: thematic_break.offset,
        }
    }
}
