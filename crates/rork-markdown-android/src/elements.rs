//! The layout of the elements of a document in a style and in the fonts of the system.

use std::any::Any;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rork_markdown_layout::attributed_text::StyledParagraphs;
use rork_markdown_layout::block_text::{self, Bounds, ImageRequest, MeasuredLine};
use rork_markdown_layout::document::{CardInsets, DocumentStyle, ElementRequest, FragmentMetrics};
use rork_markdown_layout::element_layout::{
    ElementHost, LaidOutElement, Simplification, TextSources,
};
use rork_markdown_layout::font_state::{CellPlacement, ElementText, FormulaFonts};
use rork_markdown_layout::fragment::{FragmentLines, LineStart, RowMetrics, TextRun};
use rork_markdown_layout::style::{FontTraits, LayoutStyle, StyleFont};
use rork_markdown_layout::table::{TableColumns, TableMeasures};
use rork_markdown_layout::typesetter::ParagraphStyle;

use crate::Failure;
use crate::drawing::{self, Drawing, Frame};
use crate::font_state::{FontState, FontStyle};
use crate::style::{self, Color, Sizes};

/// What the document keeps for an element that is laid out.
#[derive(Clone)]
pub struct Fragment {
    pub drawing: Drawing,
    /// Where the card that holds the element lies.
    pub card_insets: CardInsets,
    /// Where the lines of the element start, which takes 16 bytes for each line.
    line_starts: Box<[LineStart]>,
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
    narrowed: Option<NarrowedColumns>,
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

/// The columns of the table that got narrower last, which each of its rows takes.
#[derive(Clone)]
struct NarrowedColumns {
    columns: TableColumns,
    room: Range<f64>,
    places: Arc<[CellPlacement]>,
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
            narrowed: None,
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

    /// Returns the places of columns that are too wide for their room together.
    fn narrowed(&mut self, columns: &TableColumns, room: &Range<f64>) -> Arc<[CellPlacement]> {
        let known = self.narrowed.as_ref();
        if let Some(known) = known.filter(|known| known.columns == *columns && known.room == *room)
        {
            return Arc::clone(&known.places);
        }
        let padding = self.sizes().cell_padding;
        let places: Arc<[_]> = narrowed(columns, padding.left + padding.right, room).into();
        self.narrowed = Some(NarrowedColumns {
            columns: columns.clone(),
            room: room.clone(),
            places: Arc::clone(&places),
        });
        places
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

    /// Every row has a line above it, except the header row.
    fn row_metrics(&self, row: &ElementRequest<'_>, table: &TableMeasures) -> RowMetrics {
        let padding = self.sizes().cell_padding;
        let border_width = if row.index == 0 {
            0.0
        } else {
            self.sizes().rule
        };
        RowMetrics {
            top_padding: padding.top + border_width,
            bottom_padding: padding.bottom,
            border_width,
            is_right_to_left: table.columns().is_right_to_left,
            drawing_shift: style::DRAWING_SHIFT,
        }
    }

    /// Until tables scroll, the columns of a table that is wider than its room get narrower, so
    /// that all of its text shows.
    fn cell_places(
        &mut self,
        row: &ElementRequest<'_>,
        table: &TableMeasures,
    ) -> Option<Arc<[CellPlacement]>> {
        let columns = table.columns();
        columns.scrolls.then(|| self.narrowed(columns, &room(row)))
    }

    fn fragment(
        &mut self,
        element: &ElementRequest<'_>,
        table: Option<&Arc<TableMeasures>>,
        laid_out: Option<LaidOutElement>,
        _: &FragmentMetrics,
    ) -> Fragment {
        let sizes = self.sizes();
        let mut drawing = Drawing::default();
        let mut width = room(element).end;
        if let Some(table) = table {
            width = element.block.width;
            let columns = table.columns();
            let edges = if columns.scrolls {
                room(element)
            } else {
                columns.left..columns.right
            };
            if element.index > 0 {
                let line = Frame {
                    left: edges.start.round(),
                    top: 0.0,
                    right: edges.end.round(),
                    bottom: sizes.rule,
                };
                drawing.fill(Color::Rule.number(), 0.0, line);
            }
        }
        let mut line_starts = Box::default();
        if let Some(LaidOutElement { text, layout, .. }) = laid_out {
            drawing::draw_text(&mut drawing, &text, &layout, sizes, width);
            line_starts = layout.fragment.line_starts().collect();
        }
        Fragment {
            drawing,
            card_insets: element.block.card_insets.clone(),
            line_starts,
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

/// Returns where the content of a block can lie between its cards.
fn room(element: &ElementRequest<'_>) -> Range<f64> {
    let insets = &element.block.card_insets;
    insets.left()..element.block.width - insets.right()
}

/// Returns the places of columns that are too wide for their room together.
///
/// A column that needs less than an equal share of the room keeps its width, and the others share
/// what is left. `sides` is the space beside the text of a column, half of it on each side. It takes
/// at most a third of an equal share, so that the text of many columns still has room.
fn narrowed(columns: &TableColumns, sides: f64, room: &Range<f64>) -> Vec<CellPlacement> {
    let columns = &columns.columns;
    let count = |columns: usize| f64::from(u32::try_from(columns).unwrap_or(u32::MAX));
    let mut order: Vec<usize> = (0..columns.len()).collect();
    order.sort_by(|first, second| columns[*first].width.total_cmp(&columns[*second].width));
    let mut places = vec![CellPlacement::default(); columns.len()];
    let width = (room.end - room.start).max(1.0);
    let sides = sides.min(width / count(columns.len()) / 3.0);
    let mut rest = width - sides * count(columns.len());
    for (index, column) in order.iter().enumerate() {
        let share = rest / count(columns.len() - index);
        let width = columns[*column].width.min(share);
        rest -= width;
        places[*column] = CellPlacement {
            left: 0.0,
            width,
            text_width: f64::INFINITY,
        };
    }
    order.sort_by(|first, second| columns[*first].left.total_cmp(&columns[*second].left));
    let mut left = room.start + sides / 2.0;
    for column in order {
        places[column].left = left;
        left += sides + places[column].width;
    }
    places
}
