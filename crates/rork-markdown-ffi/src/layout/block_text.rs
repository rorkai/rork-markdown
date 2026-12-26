//! The exports that build the text of a block in the look of a style.
//!
//! A host copies its style into an `RmdLayoutStyle` once. `rmd_unit_text_create` then builds the
//! text of a unit, and `rmd_unit_text_contents` gives it in the form that `rmd_unit_layout_create`
//! takes.

use std::ffi::c_void;
use std::mem::{self, MaybeUninit};
use std::ptr;
use std::sync::{Arc, PoisonError};

use rork_markdown_layout::block_text::{BlockText, BlockTextOptions, CodeColor, ThematicBreak};
use rork_markdown_layout::style::{LayoutStyle, LineHeight, Padding, StyleFont, TextStyle};
use rork_markdown_layout::typesetter::{TabAlignment, TabStop};
use rork_markdown_layout::unit::TextRun;

use super::unit::pointer;
use super::{
    RMD_NO_INDEX, RMD_TAB_ALIGNMENT_LEFT, RMD_TAB_ALIGNMENT_NATURAL, RmdFontState,
    RmdParagraphStyle, RmdStyledParagraphs, RmdTabStop, RmdTextRun, RmdTextShape, RmdUnit, values,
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
    /// The host's number of the color of display formulas, or `RMD_NO_INDEX` for that of the text
    /// around them.
    pub formula_color: u32,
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

/// Finds a font of the style in the font state of the call.
///
/// `font` is the host's number of the font. `out_font` points to a `uint16_t` of the core that it
/// has set to 0. The callback writes there the index that `rmd_font_state_add_font` gave the font
/// in the state and returns true, or returns false when the state refuses the font. It may call
/// `rmd_font_state_add_font` on the same state, and the core holds no lock of the state while it
/// runs. `out_font` is valid only during the call.
pub type RmdStyleFontCallback =
    Option<unsafe extern "C" fn(context: *mut c_void, font: u32, out_font: *mut u16) -> bool>;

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
    /// The colors of parts of a code block, in the order of its text and without an overlap.
    pub code_colors: *const RmdCodeColor,
    /// The number of `code_colors`.
    pub code_color_count: usize,
    /// What `font` works with, such as an object of the host. The caller keeps it valid until the
    /// call returns, and the core never retains or releases it.
    pub context: *mut c_void,
    /// Finds the fonts of the style.
    pub font: RmdStyleFontCallback,
    /// Whether the paragraphs take the default style in place of that of the block and
    /// `is_plain_text` of the unit is true, for text that the core refuses in the style.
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

/// What the text of a unit holds. The pointers stay valid until `rmd_unit_text_free`.
#[derive(Debug)]
#[repr(C)]
pub struct RmdUnitTextContents {
    /// The text as `rmd_unit_layout_create` takes it. Its shapes are those of `thematic_breaks`, in
    /// the same order. The host sets its callbacks, their `context` and `scrolls_formulas`, which
    /// are null and false here.
    pub unit: RmdUnit,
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

/// Builds the text of a code block, of raw HTML, of a thematic break, or of a display formula whose
/// source is too long to typeset.
///
/// On `RMD_OK`, `*out_text` holds the text, which `rmd_unit_text_free` frees. The call otherwise
/// leaves it null. It returns `RMD_UNSUPPORTED` for a unit with another root, whose text the host
/// builds, and `RMD_LAYOUT_FAILED` when `font` finds no font. It returns `RMD_INVALID_ARGUMENT` when
/// an argument or `font` is null, or when `code_colors` is null with a nonzero count. A panic leaves
/// `*out_text` null, and there is nothing to free.
///
/// # Safety
///
/// `state`, `style` and `unit` are null or objects of this library that are not being freed.
/// `options` is null or points to readable options whose `code_colors` point to `code_color_count`
/// readable values, unless that is 0. Its `font` keeps the promises of `RmdStyleFontCallback` with
/// its `context`. The options stay unchanged until the call returns, also while the callback runs.
/// `out_text` is null or points to aligned storage for a pointer, which may be uninitialized and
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
        // SAFETY: The caller guarantees that `code_colors` points to `code_color_count` readable
        // values unless that is 0, and `values` checks the null pointer.
        let colors = unsafe { values(options.code_colors, options.code_color_count) };
        let (Some(colors), Some(callback)) = (colors, options.font) else {
            return RMD_INVALID_ARGUMENT;
        };
        if !BlockText::is_built(unit.unit()) {
            return RMD_UNSUPPORTED;
        }
        let colors: Vec<CodeColor> = colors.iter().map(CodeColor::from).collect();
        let mut find_font = |font| {
            let mut index = 0;
            // SAFETY: The caller guarantees that the callback keeps the promises of
            // `RmdStyleFontCallback` with its context during the call. `index` is valid until the
            // callback returns, and no lock of the state is held.
            let is_found = unsafe { callback(options.context, font, &raw mut index) };
            let fonts = Arc::clone(&state.fonts.lock().unwrap_or_else(PoisonError::into_inner));
            let instance = fonts.get(usize::from(index)).filter(|_| is_found)?;
            Some(StyleFont::new(index, instance))
        };
        let text = BlockText::new(
            unit.unit(),
            &style.style,
            &BlockTextOptions {
                width: options.width,
                wrapping_width: options.wrapping_width,
                inset: options.inset,
                code_colors: &colors,
                is_plain_text: options.is_plain_text,
            },
            &mut find_font,
        );
        panic_if_selected(Function::UnitTextCreate);
        let Some(text) = text else {
            return RMD_LAYOUT_FAILED;
        };
        *out_text = Box::into_raw(Box::new(RmdUnitText::new(text, &style.style, options)));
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

impl RmdLayoutStyleValues {
    fn style(&self) -> Option<LayoutStyle> {
        Some(LayoutStyle {
            body: self.body.style()?,
            code: self.code.style()?,
            thematic_break: self.thematic_break.style()?,
            formula_color: Some(self.formula_color).filter(|color| *color != RMD_NO_INDEX),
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

impl RmdUnitText {
    fn new(text: BlockText, style: &LayoutStyle, options: &RmdUnitTextOptions) -> Self {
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
        Self {
            styled_paragraphs,
            _tab_stops: tab_stops,
            runs: text.runs.iter().map(RmdTextRun::from).collect(),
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
                shapes: pointer(&self.shapes),
                shape_count: self.shapes.len(),
                left_padding: self.padding.left,
                right_padding: self.padding.right,
                is_plain_text: self.is_plain_text,
                ..RmdUnit::empty()
            },
            thematic_breaks: pointer(&self.thematic_breaks),
            thematic_break_count: self.thematic_breaks.len(),
        }
    }
}

impl RmdUnitTextContents {
    const fn empty() -> Self {
        Self {
            unit: RmdUnit::empty(),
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
