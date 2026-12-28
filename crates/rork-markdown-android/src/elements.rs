//! The layout of the elements of a document in a style and in the fonts of the system.

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rork_markdown_layout::attributed_text::StyledParagraphs;
use rork_markdown_layout::block_text::{self, Bounds, ImageRequest, MeasuredLine};
use rork_markdown_layout::document::{
    CardInsets, DocumentStyle, ElementRequest, FragmentMetrics, TouchTargets, Touchable,
};
use rork_markdown_layout::element_layout::{
    ElementHost, LaidOutElement, Simplification, TextSources,
};
use rork_markdown_layout::font_state::{ElementText, FormulaFonts};
use rork_markdown_layout::fragment::{FragmentLines, LineStart, RowMetrics, TextRun};
use rork_markdown_layout::style::{FontTraits, LayoutStyle, StyleFont};
use rork_markdown_layout::table::{TableColumns, TableMeasures};
use rork_markdown_layout::typesetter::ParagraphStyle;

use crate::Failure;
use crate::drawing::{self, Drawing};
use crate::font_state::{FontState, FontStyle};
use crate::style::{self, Color, Sizes};

/// What the document keeps for an element that is laid out.
#[derive(Clone)]
pub struct Fragment {
    /// The text with the shapes in it.
    pub drawing: Drawing,
    /// The columns of the table that the element is a row of, or `None` for any other element.
    pub columns: Option<Arc<TableColumns>>,
    /// Where the card that holds the element lies.
    pub card_insets: CardInsets,
    /// Where the lines of the element start, which takes 16 bytes for each line.
    line_starts: Box<[LineStart]>,
    /// The links and the boxes of tasks, for the touches on them.
    targets: TouchTargets,
}

impl Touchable for Fragment {
    fn touch_targets(&self) -> &TouchTargets {
        &self.targets
    }
}

impl FragmentLines for Fragment {
    fn line_starts(&self) -> impl Iterator<Item = LineStart> {
        self.line_starts.iter().copied()
    }
}

/// When a layout stops that no frame needs whole.
#[derive(Clone)]
pub enum Stop {
    /// Nothing stops the layout, because the caller needs it whole.
    Never,
    /// The time that a frame has for text outside the visible area is over.
    At(Instant),
    /// The document has no use for the results of the job any more.
    Set(Arc<AtomicBool>),
}

/// The elements of a document in one style and in one font state, which
/// [`ElementLayouts`](rork_markdown_layout::element_layout::ElementLayouts) lays out.
#[derive(Clone)]
pub struct Elements {
    fonts: FontState,
    style: LayoutStyle,
    /// The style of the elements in a quote, whose tables have the color of its text.
    quoted_style: LayoutStyle,
    document_style: Arc<DocumentStyle>,
    style_fonts: StyleFonts,
    /// The columns of the table whose row was laid out last, which its rows share.
    columns: Option<Arc<TableColumns>>,
    stop: Stop,
}

/// Finds the fonts that a text needs while it is built.
///
/// It lies apart from the font state, because it notes each font that it finds while the state is
/// lent to the layout.
#[derive(Clone)]
struct StyleFonts {
    fonts: FontState,
    sizes: Sizes,
    /// The fonts that some text took so far, by their numbers in the style.
    found: Vec<(u32, FontTraits, Option<StyleFont>)>,
}

impl Elements {
    /// Returns `None` when the core cannot read a font of the style.
    pub fn new(fonts: &FontState, sizes: &Sizes) -> Option<Self> {
        let mut found = Vec::new();
        let mut font = |number: u32| {
            let font = style_font(fonts, sizes, number, FontTraits::default())?;
            found.push((number, FontTraits::default(), Some(font)));
            Some(font.index())
        };
        let digits = fonts.state.measure("0000", font(style::CODE)?);
        let mut is_missing = false;
        let style = sizes.layout_style(digits.map_or(0.0, |line| line.width), |number| {
            let font = font(number);
            is_missing |= font.is_none();
            font.map_or(0.0, |font| ink(fonts, "x", font).height)
        });
        let mut quoted_style = style;
        quoted_style.table.color = Color::QuotedText.number();
        quoted_style.table_header.color = Color::QuotedText.number();
        (!is_missing).then(|| Self {
            fonts: fonts.clone(),
            style,
            quoted_style,
            document_style: sizes.document_style(),
            style_fonts: StyleFonts {
                fonts: fonts.clone(),
                sizes: sizes.clone(),
                found,
            },
            columns: None,
            stop: Stop::Never,
        })
    }

    /// Sets when a layout stops that no frame needs whole.
    pub fn set_stop(&mut self, stop: Stop) {
        self.stop = stop;
    }

    /// Returns whether the elements lay out in the fonts of a state and in some sizes.
    pub fn is_for(&self, fonts: &FontState, sizes: &Sizes) -> bool {
        Arc::ptr_eq(&self.fonts.state, &fonts.state) && *self.sizes() == *sizes
    }

    pub fn sizes(&self) -> &Sizes {
        &self.style_fonts.sizes
    }

    pub fn document_style(&self) -> Arc<DocumentStyle> {
        Arc::clone(&self.document_style)
    }

    /// Takes over the columns of a finished job, so that the next rows of its table share them.
    pub fn share_columns_of(&mut self, job: &Self) {
        if job.columns.is_some() {
            self.columns.clone_from(&job.columns);
        }
    }

    /// Returns the columns of a table, which are the same value for each of its rows.
    fn shared_columns(&mut self, columns: &TableColumns) -> Arc<TableColumns> {
        let known = self.columns.as_ref();
        if let Some(known) = known.filter(|known| ***known == *columns) {
            return Arc::clone(known);
        }
        let columns = Arc::new(columns.clone());
        self.columns = Some(Arc::clone(&columns));
        columns
    }
}

/// Returns the font that a style takes for a face of one of its fonts, or `None` when the core
/// cannot read it.
fn style_font(
    fonts: &FontState,
    sizes: &Sizes,
    number: u32,
    traits: FontTraits,
) -> Option<StyleFont> {
    let (family, weight, size) = sizes.font(number);
    let weight = if traits.is_bold {
        weight.max(sizes.bold_weight)
    } else {
        weight
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "The weight lies between 1 and 1000."
    )]
    let weight = weight.clamp(1.0, 1000.0) as u16;
    let index = fonts.fonts.font(FontStyle {
        family: family.into(),
        weight,
        italic: traits.is_italic,
        has_monospaced_digits: traits.has_monospaced_digits,
        size: size.to_bits(),
    })?;
    let instances = fonts.state.fonts();
    Some(StyleFont::new(index, instances.get(usize::from(index))?))
}

/// Returns where the ink of a text lies from its start on the baseline, or no place when it has
/// none.
fn ink(fonts: &FontState, text: &str, font: u16) -> Bounds {
    let text: Vec<u16> = text.encode_utf16().collect();
    let end = u32::try_from(text.len()).unwrap_or(0);
    let runs = [TextRun {
        end,
        font,
        ..TextRun::default()
    }];
    let styles = [StyledParagraphs {
        end,
        style: ParagraphStyle {
            width: f64::INFINITY,
            ..ParagraphStyle::default()
        },
    }];
    let input = ElementText {
        text: &text,
        runs: &runs,
        styles: &styles,
        ..ElementText::default()
    };
    let layout = fonts.state.layout_element(&input, &*fonts.fonts);
    let fragment = layout.unwrap_or_default().fragment;
    let line = fragment.lines.first().copied().unwrap_or_default();
    let (Some((top, bottom)), Some((left, right))) = (line.ink, fragment.glyph_ink.drawn) else {
        return Bounds::default();
    };
    Bounds {
        x: left - line.left,
        y: line.baseline - bottom,
        width: right - left,
        height: bottom - top,
    }
}

impl block_text::Host for StyleFonts {
    fn font(&mut self, font: u32, traits: FontTraits) -> Option<StyleFont> {
        let known = |(number, face, _): &&(u32, FontTraits, Option<StyleFont>)| {
            *number == font && *face == traits
        };
        if let Some((_, _, found)) = self.found.iter().find(known) {
            return *found;
        }
        let found = style_font(&self.fonts, &self.sizes, font, traits);
        self.found.push((font, traits, found));
        found
    }

    fn formula_fonts(&mut self, _: u32) -> Option<FormulaFonts> {
        None
    }

    fn image_size(&mut self, _: &ImageRequest) -> Option<(f64, f64)> {
        None
    }

    fn measure(&mut self, text: &str, font: u16) -> Option<MeasuredLine> {
        self.fonts.state.measure(text, font)
    }

    fn bullet_bounds(&mut self, font: u32) -> Bounds {
        let font = self.font(font, FontTraits::default());
        font.map_or_else(Bounds::default, |font| {
            ink(&self.fonts, "\u{2022}", font.index())
        })
    }
}

impl ElementHost for Elements {
    type Fragment = Fragment;

    /// The first attempt already uses the fonts of the system, so there is no style that falls back
    /// to them.
    fn sources(
        &mut self,
        element: &ElementRequest<'_>,
        simplification: Simplification,
    ) -> Option<TextSources<'_>> {
        let is_quoted = !element.block.card_insets.quote_rules.is_empty();
        (simplification != Simplification::SystemFonts).then(|| TextSources {
            fonts: &self.fonts.state,
            style: if is_quoted {
                &self.quoted_style
            } else {
                &self.style
            },
            code_colors: &[],
            shows_images: false,
            text: &mut self.style_fonts,
            layout: &*self.fonts.fonts,
        })
    }

    /// The text of every row stays clear of the line above it, which is the border of the card above
    /// the header row.
    fn row_metrics(&self, _: &ElementRequest<'_>, table: &TableMeasures) -> RowMetrics {
        let padding = self.sizes().cell_padding;
        let border_width = self.sizes().card_border;
        RowMetrics {
            top_padding: padding.top + border_width,
            bottom_padding: padding.bottom,
            border_width,
            is_right_to_left: table.columns().is_right_to_left,
            drawing_shift: style::DRAWING_SHIFT,
        }
    }

    fn fragment(
        &mut self,
        element: &ElementRequest<'_>,
        table: Option<&Arc<TableMeasures>>,
        laid_out: Option<LaidOutElement>,
        _: &FragmentMetrics,
    ) -> Fragment {
        let mut drawing = Drawing::default();
        let mut line_starts = Box::default();
        let mut targets = TouchTargets::default();
        if let Some(LaidOutElement { text, layout, .. }) = laid_out {
            let insets = &element.block.card_insets;
            let width = element.block.width - insets.right();
            drawing::draw_text(&mut drawing, &text, &layout, self.sizes(), width);
            line_starts = layout.fragment.line_starts().collect();
            targets = TouchTargets::from_layout(&text, &layout);
        }
        Fragment {
            drawing,
            columns: table.map(|table| self.shared_columns(table.columns())),
            card_insets: element.block.card_insets.clone(),
            line_starts,
            targets,
        }
    }

    fn should_continue(&mut self) -> bool {
        match &self.stop {
            Stop::Never => true,
            Stop::At(end) => Instant::now() < *end,
            Stop::Set(is_stopped) => !is_stopped.load(Ordering::Relaxed),
        }
    }

    /// An exception of Kotlin has to go on in the call that started the layout, before anything
    /// calls Kotlin again.
    fn ends_layout(panic: &(dyn Any + Send)) -> bool {
        panic.is::<Failure>()
    }
}
