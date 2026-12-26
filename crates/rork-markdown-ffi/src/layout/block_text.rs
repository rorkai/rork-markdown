//! The exports that build the text of a block in the look of a style.
//!
//! A host copies its style into an `RmdLayoutStyle` once. `rmd_unit_text_create` then builds the
//! text of a unit, and `rmd_unit_text_contents` gives it in the form that `rmd_unit_layout_create`
//! takes.

use std::ffi::c_void;
use std::mem::{self, MaybeUninit};
use std::ptr;
use std::sync::{Arc, PoisonError};

use rork_markdown_layout::block_text::{
    Attachment, BlockText, BlockTextOptions, CodeColor, Formula, FormulaKind, Heading, Host,
    ImageRequest, Link, ThematicBreak,
};
use rork_markdown_layout::style::{
    CodeSpanStyle, FontTraits, LayoutStyle, LineHeight, LinkStyle, Padding, StyleFont, TextStyle,
};
use rork_markdown_layout::typesetter::{TabAlignment, TabStop};
use rork_markdown_layout::unit::TextRun;

use super::unit::pointer;
use super::{
    RMD_NO_INDEX, RMD_TAB_ALIGNMENT_LEFT, RMD_TAB_ALIGNMENT_NATURAL, RmdFontState, RmdFormulaFonts,
    RmdParagraphStyle, RmdStyledParagraphs, RmdTabStop, RmdTextAttachment, RmdTextFormula,
    RmdTextRun, RmdTextShape, RmdUnit, values,
};
use crate::reply::RmdLayoutUnit;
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

/// The font, the color and the line height of some text.
///
/// The host names fonts and colors by numbers of its own. Two texts have one color exactly when
/// their numbers are equal.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdTextStyle {
    /// The point size of the font.
    pub point_size: f64,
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

/// The fonts, colors and distances that the text of a reply takes.
///
/// Create one with `rmd_layout_style_create` and free it with `rmd_layout_style_free`. It never
/// changes, so several threads can use it at once, also with different font states. The host never
/// reads the fields.
#[derive(Debug)]
pub struct RmdLayoutStyle {
    style: LayoutStyle,
}

/// The text of a unit in the look of a style.
///
/// Create one with `rmd_unit_text_create` and free it with `rmd_unit_text_free`. It never changes,
/// so several threads can read it at once. The host never reads the fields.
#[derive(Debug)]
pub struct RmdUnitText {
    text: Box<[u16]>,
    runs: Box<[RmdTextRun]>,
    links: Box<[RmdTextLink]>,
    formulas: Box<[RmdTextFormula]>,
    formula_fonts: Box<[RmdFormulaFonts]>,
    delimiters: Box<[RmdFormulaDelimiters]>,
    /// The texts that `delimiters` point to.
    _delimiter_texts: Box<[[Box<[u16]>; 2]]>,
    attachments: Box<[RmdTextAttachment]>,
    headings: Box<[RmdTextHeading]>,
    styled_paragraphs: Box<[RmdStyledParagraphs]>,
    /// The tab stops that `styled_paragraphs` point to.
    _tab_stops: Box<[Box<[RmdTabStop]>]>,
    shapes: Box<[RmdTextShape]>,
    thematic_breaks: Box<[RmdThematicBreak]>,
    padding: Padding,
    is_plain_text: bool,
}

/// The color of a part of a line of code.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdCodeColor {
    /// The index of the line in the unit.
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
/// `image` is the index of the image's record in the unit. The lines of its paragraph are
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

/// What the text of a unit depends on besides its records and the style.
#[derive(Debug)]
#[repr(C)]
pub struct RmdUnitTextOptions {
    /// The width of the block in points.
    pub width: f64,
    /// The width in points that lines break to fit, or infinity for none.
    pub wrapping_width: f64,
    /// The space in points between the left edge of the reply and the padding of the block.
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
    /// The index of the record of a cell in a unit that is a table row, whose text the call builds in
    /// place of that of the unit, or `RMD_NO_INDEX`. A cell shows the alternative texts of its
    /// images.
    pub cell: u32,
    /// Whether the paragraphs take the default style in place of that of the block and
    /// `is_plain_text` of the unit is true, for text that the core refuses in the style. Images then
    /// show their alternative texts.
    pub is_plain_text: bool,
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

/// A link in the text of a unit whose address is not empty.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdTextLink {
    /// The offset in UTF-16 code units where the text of the link starts.
    pub start: u32,
    /// The offset where the text ends.
    pub end: u32,
    /// The index of the address among the strings of the unit.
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
}

/// A heading in the text of a unit.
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

/// What the text of a unit holds. The pointers stay valid until `rmd_unit_text_free`.
#[derive(Debug)]
#[repr(C)]
pub struct RmdUnitTextContents {
    /// The text as `rmd_unit_layout_create` takes it. Its shapes are those of `thematic_breaks`, in
    /// the same order. The host sets its callbacks, their `context` and `scrolls_formulas`, which
    /// are null and false here.
    pub unit: RmdUnit,
    /// The links in the order of the text, which the runs name by their indices.
    pub links: *const RmdTextLink,
    /// The number of `links`.
    pub link_count: usize,
    /// The source around each formula of `unit`, in the same order.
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

/// Builds the text of a unit or of a table cell in the look of a style.
///
/// On `RMD_OK`, `*out_text` holds the text, which `rmd_unit_text_free` frees. The call otherwise
/// leaves it null. It returns `RMD_UNSUPPORTED` for a list, a quote and a whole table, whose text
/// the host builds, and `RMD_LAYOUT_FAILED` when `font` does not find a font that the text needs. The
/// source of a formula takes the font of the text around it when `font` does not find that of code.
/// The call returns `RMD_INVALID_ARGUMENT` when an argument or `font` is null, when an array is null
/// with a nonzero count, and when `cell` is neither `RMD_NO_INDEX` nor a cell of a unit that is a
/// table row. A panic leaves `*out_text` null, and there is nothing to free.
///
/// # Safety
///
/// `state`, `style` and `unit` are null or objects of this library that are not being freed.
/// `options` is null or points to readable options whose arrays are null or point to as many
/// readable values as their counts tell. Its callbacks keep the promises of their types with its
/// `context`. The options and the arrays stay unchanged until the call returns, also while callbacks
/// run. `out_text` is null or points to aligned storage for a pointer, which may be uninitialized and
/// which nothing else reads or writes until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_unit_text_create(
    state: Option<&RmdFontState>,
    style: Option<&RmdLayoutStyle>,
    unit: Option<&RmdLayoutUnit>,
    options: Option<&RmdUnitTextOptions>,
    out_text: Option<&mut MaybeUninit<*mut RmdUnitText>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_text = clear(out_text, ptr::null_mut());
        let (Some(state), Some(style), Some(unit), Some(options), Some(out_text)) =
            (state, style, unit, options, out_text)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `code_colors` is null or points to `code_color_count`
        // readable values, and `values` checks the null pointer.
        let colors = unsafe { values(options.code_colors, options.code_color_count) };
        let count = options.source_formula_count;
        // SAFETY: The caller guarantees the same for `source_formulas`.
        let source_formulas = unsafe { values(options.source_formulas, count) };
        let (Some(colors), Some(source_formulas), Some(font)) =
            (colors, source_formulas, options.font)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let unit = unit.unit();
        let cell = (options.cell != RMD_NO_INDEX).then_some(options.cell as usize);
        if !BlockText::is_built(unit, cell) {
            return if cell.is_some() {
                RMD_INVALID_ARGUMENT
            } else {
                RMD_UNSUPPORTED
            };
        }
        let colors: Vec<CodeColor> = colors.iter().map(CodeColor::from).collect();
        let mut callbacks = Callbacks {
            state,
            options,
            font,
            formula_fonts: Vec::new(),
        };
        let text = BlockText::new(
            unit,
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
            },
            &mut callbacks,
        );
        panic_if_selected(Function::UnitTextCreate);
        let Some(text) = text else {
            return RMD_LAYOUT_FAILED;
        };
        let text = RmdUnitText::new(text, callbacks.formula_fonts, &style.style, options);
        *out_text = Box::into_raw(Box::new(text));
        RMD_OK
    })
}

/// Returns what the text of a unit holds.
///
/// On `RMD_OK`, `*out_contents` holds pointers into the text, which stay valid until the host frees
/// it. A null argument returns `RMD_INVALID_ARGUMENT`. Several threads may call it for one text at
/// once. A panic leaves `*out_contents` without text.
///
/// # Safety
///
/// `text` is null or a text from `rmd_unit_text_create` that has not been freed. `out_contents` is
/// null or points to aligned storage for the contents, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_unit_text_contents(
    text: Option<&RmdUnitText>,
    out_contents: Option<&mut MaybeUninit<RmdUnitTextContents>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_contents = clear(out_contents, RmdUnitTextContents::empty());
        let (Some(text), Some(out_contents)) = (text, out_contents) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::UnitTextContents);
        *out_contents = text.contents();
        RMD_OK
    })
}

/// Frees the text of a unit and sets the caller's pointer to null.
///
/// What the text lent is no longer valid. A null `text` returns `RMD_INVALID_ARGUMENT`, and a
/// pointer to a null pointer does nothing and returns `RMD_OK`. If freeing it panics, the call
/// returns `RMD_PANIC` and the pointer is null anyway. The call may run on any thread.
///
/// # Safety
///
/// `text` is null or points to a null pointer or to a text from `rmd_unit_text_create` that the
/// caller owns and that nothing still reads.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_unit_text_free(text: Option<&mut *mut RmdUnitText>) -> RmdStatus {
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
            panic_if_selected(Function::UnitTextFree);
            drop(text);
        }
        RMD_OK
    })
}

/// The callbacks of a call that builds a text.
struct Callbacks<'a> {
    state: &'a RmdFontState,
    options: &'a RmdUnitTextOptions,
    font: unsafe extern "C" fn(*mut c_void, u32, RmdFontTraits, *mut u16) -> bool,
    /// The fonts of formulas that the host has given.
    formula_fonts: Vec<RmdFormulaFonts>,
}

impl Host for Callbacks<'_> {
    fn font(&mut self, font: u32, traits: FontTraits) -> Option<StyleFont> {
        let bold = if traits.is_bold {
            RMD_FONT_TRAIT_BOLD
        } else {
            0
        };
        let italic = if traits.is_italic {
            RMD_FONT_TRAIT_ITALIC
        } else {
            0
        };
        let context = self.options.context;
        let mut index = 0;
        // SAFETY: The caller of `rmd_unit_text_create` guarantees that the callback keeps the
        // promises of `RmdStyleFontCallback` with its context during the call. `index` is valid
        // until the callback returns, and no lock of the state is held.
        let is_found = unsafe { (self.font)(context, font, bold | italic, &raw mut index) };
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
            is_display: formula.kind == FormulaKind::Display,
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

impl RmdFormulaDelimiters {
    fn new([opening, closing]: &[Box<[u16]>; 2]) -> Self {
        Self {
            opening: pointer(opening),
            opening_length: opening.len(),
            closing: pointer(closing),
            closing_length: closing.len(),
        }
    }
}

impl RmdUnitText {
    fn new(
        text: BlockText,
        formula_fonts: Vec<RmdFormulaFonts>,
        style: &LayoutStyle,
        options: &RmdUnitTextOptions,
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
            .map(|formula| [formula.opening, formula.closing].map(Vec::into_boxed_slice))
            .collect();
        Self {
            styled_paragraphs,
            _tab_stops: tab_stops,
            runs: text.runs.iter().map(RmdTextRun::from).collect(),
            links: text.links.iter().map(RmdTextLink::from).collect(),
            formulas,
            formula_fonts: formula_fonts.into_boxed_slice(),
            delimiters: delimiter_texts
                .iter()
                .map(RmdFormulaDelimiters::new)
                .collect(),
            _delimiter_texts: delimiter_texts,
            attachments: text
                .attachments
                .iter()
                .map(RmdTextAttachment::from)
                .collect(),
            headings: text.headings.iter().map(RmdTextHeading::from).collect(),
            shapes: text
                .thematic_breaks
                .iter()
                .map(|thematic_break| RmdTextShape {
                    ascent: thematic_break.ascent,
                    height: style.thematic_break_height,
                    start: thematic_break.offset,
                    end: thematic_break.offset + 1,
                    is_aligned: true,
                })
                .collect(),
            thematic_breaks: text
                .thematic_breaks
                .iter()
                .map(RmdThematicBreak::from)
                .collect(),
            padding: text.padding,
            is_plain_text: options.is_plain_text,
            text: text.text.into_boxed_slice(),
        }
    }

    fn contents(&self) -> RmdUnitTextContents {
        RmdUnitTextContents {
            unit: RmdUnit {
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
                is_plain_text: self.is_plain_text,
                ..RmdUnit::empty()
            },
            links: pointer(&self.links),
            link_count: self.links.len(),
            delimiters: pointer(&self.delimiters),
            delimiter_count: self.delimiters.len(),
            headings: pointer(&self.headings),
            heading_count: self.headings.len(),
            thematic_breaks: pointer(&self.thematic_breaks),
            thematic_break_count: self.thematic_breaks.len(),
        }
    }
}

impl RmdUnitTextContents {
    const fn empty() -> Self {
        Self {
            unit: RmdUnit::empty(),
            links: ptr::null(),
            link_count: 0,
            delimiters: ptr::null(),
            delimiter_count: 0,
            headings: ptr::null(),
            heading_count: 0,
            thematic_breaks: ptr::null(),
            thematic_break_count: 0,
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
