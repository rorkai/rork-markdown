//! The layout of the elements of a document in a style and in the fonts of the system.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rork_markdown_layout::attributed_text::StyledParagraphs;
use rork_markdown_layout::block_text::{
    self, BlockText, BlockTextOptions, Bounds, FormulaKind, ImageRequest, MarkerWidths,
    MeasuredLine,
};
use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::document::{
    CardInsets, DocumentStyle, ElementRequest, FragmentMetrics, Host, LayoutElements,
};
use rork_markdown_layout::font_state::{
    CellPlacement, ElementLayout, ElementText, Error, FormulaFonts, RowPlacement, TextFormula,
};
use rork_markdown_layout::fragment::{FragmentLines, LineStart, RowMetrics, TextRun};
use rork_markdown_layout::style::{FontTraits, LayoutStyle, StyleFont};
use rork_markdown_layout::table::{CellWidths, RowWidths, TableColumns, TableMeasures};
use rork_markdown_layout::typesetter::ParagraphStyle;

use crate::drawing::{self, Drawing, Frame, TextShapes};
use crate::font_state::{FontState, FontStyle};
use crate::style::{self, Color, Sizes};

/// The space to the left of the text of a row and the width of the text.
///
/// The cells lie in the columns of the table, which count that space, and each cell breaks its lines
/// to fit its column.
const ROW: (f64, f64) = (0.0, f64::INFINITY);

/// What the document keeps for an element that is laid out.
#[derive(Clone)]
pub struct Fragment {
    pub drawing: Drawing,
    /// Where the card that holds the element lies.
    pub card_insets: CardInsets,
    /// Where the lines of the element start, which takes 16 bytes for each line.
    line_starts: Box<[LineStart]>,
}

impl Fragment {
    fn new(drawing: Drawing, layout: &ElementLayout, card_insets: &CardInsets) -> Self {
        Self {
            drawing,
            card_insets: card_insets.clone(),
            line_starts: layout.fragment.line_starts().collect(),
        }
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

/// Lays out elements in one style and in one font state.
#[derive(Clone)]
pub struct Elements {
    fonts: FontState,
    sizes: Sizes,
    style: LayoutStyle,
    document_style: Arc<DocumentStyle>,
    marker_widths: Arc<MarkerWidths>,
    /// The fonts of the style that some text took so far, by their numbers.
    found: Vec<(u32, FontTraits, Option<StyleFont>)>,
    narrowed: Option<NarrowedColumns>,
    stop: Stop,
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
        (!is_missing).then(|| Self {
            fonts: fonts.clone(),
            sizes: sizes.clone(),
            style,
            document_style: sizes.document_style(),
            marker_widths: fonts.state.marker_widths(),
            found,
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
        Arc::ptr_eq(&self.fonts.state, &fonts.state) && self.sizes == *sizes
    }

    pub fn sizes(&self) -> &Sizes {
        &self.sizes
    }

    pub fn document_style(&self) -> Arc<DocumentStyle> {
        Arc::clone(&self.document_style)
    }

    /// Builds the text of an element and lays it out.
    ///
    /// A text that the core refuses takes the style of plain text. One that it refuses then too
    /// takes no room, because the rest of the document can still show.
    fn layout<T: Default>(
        &mut self,
        request: &ElementRequest<'_>,
        (inset, width): (f64, f64),
        layout: impl Fn(&Self, &BlockText, &ElementText<'_>) -> Result<T, Error>,
    ) -> (BlockText, T) {
        let marker_widths = Arc::clone(&self.marker_widths);
        let mut style = self.style;
        if !request.block.card_insets.quote_rules.is_empty() {
            style.table.color = Color::QuotedText.number();
            style.table_header.color = Color::QuotedText.number();
        }
        for is_plain_text in [false, true] {
            let options = BlockTextOptions {
                cell: None,
                width,
                wrapping_width: width,
                inset,
                code_colors: &[],
                source_formulas: &[],
                shows_images: false,
                is_plain_text,
                locates_records: false,
                marker_widths: &marker_widths,
            };
            let Some(text) = BlockText::new(request.element, &style, &options, self) else {
                continue;
            };
            let shapes = TextShapes::new(&text, &self.sizes);
            let styles: Vec<StyledParagraphs<'_>> = text.paragraphs().collect();
            let formulas: Vec<TextFormula> = text
                .formulas
                .iter()
                .map(|formula| TextFormula {
                    range: formula.range.clone(),
                    identity: formula.identity,
                    fonts: None,
                    source_font: formula.source_font,
                    is_closed: formula.is_closed,
                    is_display: formula.kind != FormulaKind::Inline,
                    shows_source: true,
                })
                .collect();
            let input = ElementText {
                text: &text.text,
                runs: &text.runs,
                styles: &styles,
                formulas: &formulas,
                shapes: shapes.heights(),
                cells: &text.cells,
                left_padding: text.padding.left,
                right_padding: text.padding.right,
                is_plain_text,
                ..ElementText::default()
            };
            if let Ok(layout) = layout(self, &text, &input) {
                drop(styles);
                return (text, layout);
            }
        }
        (BlockText::default(), T::default())
    }

    /// Returns the places of columns that are too wide for their room together.
    fn narrowed(&mut self, columns: &TableColumns, room: &Range<f64>) -> Arc<[CellPlacement]> {
        let known = self.narrowed.as_ref();
        if let Some(known) = known.filter(|known| known.columns == *columns && known.room == *room)
        {
            return Arc::clone(&known.places);
        }
        let padding = self.sizes.cell_padding;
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

impl block_text::Host for Elements {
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

impl Host for Elements {
    fn card_insets(
        &mut self,
        element: &Arc<TextElement>,
        _: &Arc<DocumentStyle>,
        width: f64,
    ) -> Vec<f64> {
        let marker_widths = Arc::clone(&self.marker_widths);
        let style = self.style;
        block_text::card_insets(element, &style, width, &marker_widths, self).unwrap_or_default()
    }

    fn image_size(&mut self, _: &Arc<TextElement>, _: &ImageRequest, _: u32) -> Option<(f64, f64)> {
        None
    }
}

impl LayoutElements<Fragment> for Elements {
    /// Lays out an element with the line spacing of its first paragraph above it, so that the items
    /// of a list are as far apart as the lines of an item.
    fn element(&mut self, request: &ElementRequest<'_>) -> (FragmentMetrics, Fragment) {
        let insets = &request.block.card_insets;
        let width = request.block.width - insets.right();
        let (text, layout) = self.layout(request, (insets.left(), width), |elements, _, input| {
            let fonts = &elements.fonts;
            fonts.state.layout_element(input, &*fonts.fonts)
        });
        let mut drawing = Drawing::default();
        let shapes = TextShapes::new(&text, &self.sizes);
        drawing::draw_text(&mut drawing, &text, &layout, &shapes, &self.sizes, width);
        let fragment = Fragment::new(drawing, &layout, insets);
        let first = text.paragraphs().next();
        let line_spacing = first.map(|first| first.style.line_spacing);
        let leading_spacing = text.leading_spacing + line_spacing.unwrap_or(0.0);
        (metrics(&layout, leading_spacing), fragment)
    }

    /// Lays out a row with a line above it, except above the header row.
    ///
    /// Until tables scroll, the columns of a table that is wider than its room get narrower, so
    /// that all of its text shows.
    fn row(
        &mut self,
        request: &ElementRequest<'_>,
        table: &Arc<TableMeasures>,
        minimum_height: f64,
    ) -> (FragmentMetrics, Fragment) {
        let insets = &request.block.card_insets;
        let room = insets.left()..request.block.width - insets.right();
        let padding = self.sizes.cell_padding;
        let columns = table.columns();
        let (cells, edges) = if columns.scrolls {
            (self.narrowed(columns, &room), room)
        } else {
            let cells = columns.columns.iter().map(|column| CellPlacement {
                left: column.left,
                width: column.width,
                text_width: f64::INFINITY,
            });
            (cells.collect(), columns.left..columns.right)
        };
        let is_header = request.index == 0;
        let border_width = if is_header { 0.0 } else { self.sizes.rule };
        let row_metrics = RowMetrics {
            top_padding: padding.top + border_width,
            bottom_padding: padding.bottom,
            border_width,
            is_right_to_left: columns.is_right_to_left,
            drawing_shift: style::DRAWING_SHIFT,
        };
        let (text, layout) = self.layout(request, ROW, |elements, text, input| {
            let fonts = &elements.fonts;
            let placement = RowPlacement {
                cells: &cells[..text.cells.len().min(cells.len())],
                metrics: row_metrics,
                least_wrapping_width: 0.0,
            };
            let row = fonts
                .state
                .layout_row(input, None, &placement, &*fonts.fonts)?;
            Ok(row.unwrap_or_default())
        });
        let mut drawing = Drawing::default();
        if !is_header {
            let line = Frame {
                left: edges.start.round(),
                top: 0.0,
                right: edges.end.round(),
                bottom: border_width,
            };
            drawing.fill(Color::Rule.number(), 0.0, line);
        }
        let shapes = TextShapes::default();
        drawing::draw_text(
            &mut drawing,
            &text,
            &layout,
            &shapes,
            &self.sizes,
            request.block.width,
        );
        let fragment = Fragment::new(drawing, &layout, insets);
        let metrics = metrics(&layout, 0.0);
        let height = metrics.height.max(minimum_height);
        let metrics = FragmentMetrics {
            height,
            advance: height,
            can_overflow: false,
            ..metrics
        };
        (metrics, fragment)
    }

    fn row_widths(&mut self, request: &ElementRequest<'_>) -> Option<RowWidths> {
        let (_, widths) = self.layout(request, ROW, |elements, _, input| {
            let fonts = &elements.fonts;
            let row = fonts.state.measure_row(input, &*fonts.fonts)?;
            Ok(row.widths())
        });
        Some(widths)
    }

    fn cell_widths(&mut self, request: &ElementRequest<'_>, column: usize) -> Option<CellWidths> {
        let widths = self.row_widths(request)?;
        widths.cells.into_iter().find(|cell| cell.column == column)
    }

    fn has_room(&mut self, _: &ElementRequest<'_>, _: &TableMeasures) -> bool {
        true
    }

    fn should_continue(&mut self) -> bool {
        match &self.stop {
            Stop::Never => true,
            Stop::At(end) => Instant::now() < *end,
            Stop::Set(is_stopped) => !is_stopped.load(Ordering::Relaxed),
        }
    }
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

/// Returns the sizes of a laid-out element that place it and its neighbors.
///
/// An element without ink keeps the elements around it clear of its lines.
fn metrics(layout: &ElementLayout, leading_spacing: f64) -> FragmentMetrics {
    let fragment = &layout.fragment;
    let joined =
        |heights: (f64, f64), other: (f64, f64)| (heights.0.min(other.0), heights.1.max(other.1));
    let lines = || fragment.lines.iter();
    let boxes = lines()
        .map(|line| (line.top, line.top + line.height))
        .reduce(joined);
    let glyphs = lines().filter_map(|line| line.ink).reduce(joined);
    let clear_ink = if glyphs.is_some() {
        fragment.clear_ink
    } else {
        boxes
    };
    let painted = lines().filter_map(|line| line.painted);
    let ink = glyphs.or(boxes).into_iter().chain(painted).reduce(joined);
    FragmentMetrics {
        height: fragment.height,
        advance: fragment.advance,
        leading_spacing,
        ink,
        clear_ink,
        can_overflow: true,
        first_baseline: fragment.lines.first().map(|line| line.baseline),
        is_wide: false,
        open_formulas: Box::default(),
    }
}
