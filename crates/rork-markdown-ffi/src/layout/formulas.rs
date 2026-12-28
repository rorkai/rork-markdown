//! The formulas that the core typesets in a paragraph.

use std::ffi::c_void;

use rork_markdown_layout::font_state::{Formulas, ParagraphFormula};
use rork_markdown_layout::math::TextFonts;

/// One formula of a paragraph, which the core reads from the paragraph's text and typesets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdFormula {
    /// The byte offset in the paragraph's UTF-8 text where the formula starts. That is the offset
    /// of its U+2066, or 0 for a display formula that is the whole paragraph.
    pub start: u32,
    /// The byte offset where the formula ends. That is the end of its U+2069 once it has closed. An
    /// open formula and a display formula that is the whole paragraph end at the end of the text or
    /// before the separator that ends the paragraph there.
    pub end: u32,
    /// The formula's identity, which is the offset of its opening delimiter in the source text, in
    /// UTF-16 code units, and which its inline boxes in the display list keep.
    pub identity: u32,
    /// Whether the formula's closing delimiter has arrived.
    pub closed: bool,
    /// Whether the formula is a display formula rather than an inline one.
    ///
    /// A display formula that starts the text is the whole paragraph, without U+2066 and U+2069.
    /// One after other text, such as the marker of a list item, lies between them as an inline
    /// formula does.
    pub display: bool,
    /// Whether the formula lays out as its source without the core reading it, which a host asks
    /// for an open formula that `rmd_display_list_formulas_shown_as_source` named earlier in its
    /// parser's generation, so that the formula never turns from its source into its box.
    pub shows_source: bool,
}

/// The fonts that set the text of a paragraph's formulas, such as that of `\text`, by the indices
/// that `rmd_font_state_add_font` gave them.
///
/// Each one is an instance at the paragraph's point size with the paragraph's features. A
/// character that the math font lacks sets in `regular`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdTextFonts {
    /// The font of upright text, which `\text`, `\textrm` and `\mbox` take.
    pub regular: u16,
    /// The font of `\textbf`.
    pub bold: u16,
    /// The font of `\textit` and `\emph`.
    pub italic: u16,
    /// The font of `\textbf` inside `\textit`, and of `\textit` inside `\textbf`.
    pub bold_italic: u16,
    /// The font of `\textsf`.
    pub sans_serif: u16,
    /// The font of `\texttt`.
    pub monospace: u16,
}

/// Gives the index of a font of the same state at another point size, as
/// `CTFontCreateCopyWithAttributes` makes one.
///
/// `font` is the index of a font that a formula's glyphs take, which is the math font, a text
/// font or a font that fallback picked, and `point_size` is the size that the glyphs need, such
/// as that of a script. `out_font` points to a `uint16_t` of the core that it has set to 0. The
/// callback writes there the index of an instance of the same font at `point_size`, with the
/// same variations, features and matrix, and returns true, or returns false when it has none. It
/// may call `rmd_font_state_add_font` on the same state to add that instance, and the core holds
/// no lock of the state while it runs. `out_font` is valid only during the call.
pub type RmdSizedFontCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        font: u16,
        point_size: f32,
        out_font: *mut u16,
    ) -> bool,
>;

/// The formulas of a paragraph and what they typeset with.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFormulas {
    /// The formulas, in the order of the text.
    pub formulas: *const RmdFormula,
    /// The number of `formulas`.
    pub formula_count: usize,
    /// The index of the math font, a font with a `MATH` table, at the point size of display and
    /// text style.
    pub math_font: u16,
    /// The fonts that set the text of the formulas.
    pub text_fonts: RmdTextFonts,
    /// The index of the `math` text style in the host's theme, which the formulas' glyphs take.
    pub style: u16,
    /// The index of the `mathError` text style, which the glyphs that show source which could not
    /// be typeset take.
    pub error_style: u16,
    /// The index of the color role of the formulas' rules in the host's theme.
    pub rule_color: u16,
    /// What `sized_font` gives fonts with, such as an object of the host. The caller keeps it
    /// valid until `rmd_display_list_create` returns, and the core never retains or releases it.
    pub context: *mut c_void,
    /// Gives a font at another point size, or is null when the host has none to give.
    pub sized_font: RmdSizedFontCallback,
}

impl RmdFormulas {
    /// Returns the formulas of `list` with what they typeset with.
    pub(super) fn with<'a>(&self, list: &'a [ParagraphFormula]) -> Formulas<'a> {
        Formulas {
            list,
            math_font: self.math_font,
            text_fonts: self.text_fonts.into(),
            style: self.style,
            error_style: self.error_style,
            rule_color: self.rule_color,
        }
    }
}

impl From<&RmdFormula> for ParagraphFormula {
    fn from(formula: &RmdFormula) -> Self {
        Self {
            range: formula.start..formula.end,
            identity: formula.identity,
            is_closed: formula.closed,
            is_display: formula.display,
            shows_source: formula.shows_source,
        }
    }
}

impl From<TextFonts> for RmdTextFonts {
    fn from(fonts: TextFonts) -> Self {
        Self {
            regular: fonts.regular,
            bold: fonts.bold,
            italic: fonts.italic,
            bold_italic: fonts.bold_italic,
            sans_serif: fonts.sans_serif,
            monospace: fonts.monospace,
        }
    }
}

impl From<RmdTextFonts> for TextFonts {
    fn from(fonts: RmdTextFonts) -> Self {
        Self {
            regular: fonts.regular,
            bold: fonts.bold,
            italic: fonts.italic,
            bold_italic: fonts.bold_italic,
            sans_serif: fonts.sans_serif,
            monospace: fonts.monospace,
        }
    }
}
