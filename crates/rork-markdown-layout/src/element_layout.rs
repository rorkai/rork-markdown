//! The layout of the elements of a document in the fonts of a font state.
//!
//! [`ElementLayouts`] builds the text of each element that a document or a job asks for, lays it
//! out and finds the sizes that place it among the others. The platform implements
//! [`ElementHost`], which gives the fonts and the style and makes the object that the document
//! keeps for each element, such as the one that draws it.

mod metrics;
mod row;

use std::any::Any;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use rork_markdown_core::RecordKind;

use crate::attributed_text::{StyledParagraphs, TextShape};
use crate::block_text::{
    self, BlockText, BlockTextOptions, Bounds, CellRoom, CodeColor, FormulaKind, ImageRequest,
    MeasuredLine,
};
use crate::content::TextElement;
use crate::document::{
    BlockRequest, CodeViewKind, DocumentStyle, ElementRequest, FragmentId, FragmentMetrics, Host,
    LayoutElements,
};
use crate::font_state::{
    self, CellPlacement, ElementLayout, ElementText, Error, FontState, FormulaFonts, TextFormula,
};
use crate::fragment::RowMetrics;
use crate::script_sample::{SampledScript, ScriptSample};
use crate::style::{FontTraits, LayoutStyle, StyleFont};
use crate::table::{CellWidths, RowWidths, TableMeasures};

use row::MeasuredRows;

/// How much of its style a text gives up, so that text that a font state refuses still shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Simplification {
    /// The text keeps its style.
    #[default]
    None,
    /// The text takes fonts of the system. Formulas show their source, and images their alternative
    /// text.
    SystemFonts,
    /// The text also loses the styles of its paragraphs, and each character that starts outside
    /// ASCII shows as a question mark.
    PlainText,
}

impl Simplification {
    /// The styles that a text tries, one after another.
    const ALL: [Self; 3] = [Self::None, Self::SystemFonts, Self::PlainText];
}

/// What the text of an element takes from the platform.
///
/// A platform without a font for formulas returns `None` from
/// [`formula_fonts`](block_text::Host::formula_fonts) of `text`. Its formulas then show their
/// source.
pub struct TextSources<'a> {
    /// The state that lays out the text.
    pub fonts: &'a FontState,
    /// The style of the text.
    pub style: &'a LayoutStyle,
    /// The colors of the lines of an element in a code block, in the order of its text.
    pub code_colors: &'a [CodeColor],
    /// Whether images get boxes of the sizes that `text` gives, rather than showing their
    /// alternative text.
    pub shows_images: bool,
    /// Finds the fonts of the style in the state while the text is built.
    pub text: &'a mut dyn block_text::Host,
    /// Answers what the state asks while it lays out the text.
    pub layout: &'a dyn font_state::Host,
}

impl fmt::Debug for TextSources<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TextSources")
            .field("style", &self.style)
            .field("shows_images", &self.shows_images)
            .finish_non_exhaustive()
    }
}

/// The host of a text that gives up its style, whose formulas show their source.
struct WithoutFormulaFonts<'a>(&'a mut dyn block_text::Host);

impl block_text::Host for WithoutFormulaFonts<'_> {
    fn font(&mut self, font: u32, traits: FontTraits) -> Option<StyleFont> {
        self.0.font(font, traits)
    }

    fn formula_fonts(&mut self, _: u32) -> Option<FormulaFonts> {
        None
    }

    fn image_size(&mut self, image: &ImageRequest) -> Option<(f64, f64)> {
        self.0.image_size(image)
    }

    fn measure(&mut self, text: &str, font: u16) -> Option<MeasuredLine> {
        self.0.measure(text, font)
    }

    fn bullet_bounds(&mut self, font: u32) -> Bounds {
        self.0.bullet_bounds(font)
    }
}

/// The text of an element with its layout.
#[derive(Clone, Debug)]
pub struct LaidOutElement {
    /// The text with its attributes.
    ///
    /// The shapes of the layout count in the order of [`BlockText::drawn_shapes`].
    pub text: BlockText,
    /// The lines and what they draw.
    pub layout: ElementLayout,
    /// What the text gave up of its style.
    pub simplification: Simplification,
    /// The places of the cells of a table row, at least one for each cell, or nothing for any other
    /// element.
    pub cells: Arc<[CellPlacement]>,
}

/// A platform that gives the elements of a document their fonts and draws them.
pub trait ElementHost {
    /// What the platform keeps for an element, such as the object that draws it.
    type Fragment;

    /// Returns what the text of an element takes in a simplification of its style, or `None` when
    /// the platform has no such style.
    ///
    /// The text asks for a simpler style only while the state refuses it. For one table, each call
    /// without a simplification gives the same state, because the rows keep the lines that they
    /// were measured on.
    fn sources(
        &mut self,
        element: &ElementRequest<'_>,
        simplification: Simplification,
    ) -> Option<TextSources<'_>>;

    /// Returns the space around the text of a table row.
    fn row_metrics(&self, row: &ElementRequest<'_>, table: &TableMeasures) -> RowMetrics;

    /// Returns other places for the cells of a table row than the columns of the table, or `None`
    /// to put them into the columns.
    ///
    /// A platform whose tables do not scroll makes wide columns narrower this way. Such a row
    /// always has room for its text.
    fn cell_places(
        &mut self,
        row: &ElementRequest<'_>,
        table: &TableMeasures,
    ) -> Option<Arc<[CellPlacement]>> {
        let _ = (row, table);
        None
    }

    /// Makes what the document keeps for an element.
    ///
    /// `table` holds the columns that a table row lies in, and is `None` for any other element.
    /// `laid_out` is `None` for an element that the state refuses in every style, which takes no
    /// room. Any other element is laid out in what the last call of [`sources`](Self::sources) with
    /// its simplification gave.
    fn fragment(
        &mut self,
        element: &ElementRequest<'_>,
        table: Option<&Arc<TableMeasures>>,
        laid_out: Option<LaidOutElement>,
        metrics: &FragmentMetrics,
    ) -> Self::Fragment;

    /// Returns the size of the box of an image in an element that has only an estimated height, as
    /// [`Host::image_size`] describes.
    fn image_size(
        &mut self,
        element: &Arc<TextElement>,
        image: &ImageRequest,
        text_size: u32,
    ) -> Option<(f64, f64)> {
        let _ = (element, image, text_size);
        None
    }

    /// Returns whether images in the cells of tables get boxes too, as
    /// [`Host::shows_images_in_cells`] describes.
    fn shows_images_in_cells(&self) -> bool;

    /// Returns whether the app draws any code blocks with views of its own.
    fn has_code_views(&self) -> bool {
        false
    }

    /// Returns when a view of the app shows the code blocks in a language, as [`Host::code_view`]
    /// describes.
    fn code_view(&mut self, language: Option<&str>) -> Option<CodeViewKind> {
        let _ = language;
        None
    }

    /// Returns a number for how the elements of a block look, as
    /// [`LayoutElements::appearance`] describes.
    fn appearance(&mut self, block: &BlockRequest<'_>) -> u64 {
        let _ = block;
        0
    }

    /// Returns whether to go on, as [`LayoutElements::should_continue`] describes.
    fn should_continue(&mut self) -> bool {
        true
    }

    /// Returns whether a panic while the text of an element is built and laid out ends the whole
    /// layout.
    ///
    /// After any other panic there, the element tries again and can take a simpler style. A platform
    /// whose answers can fail raises such a panic to get out of the layout. It goes on in the
    /// caller of [`ElementLayouts`], and the platform gets no further question.
    fn ends_layout(panic: &(dyn Any + Send)) -> bool
    where
        Self: Sized,
    {
        let _ = panic;
        false
    }
}

/// Lays out elements for a job or for a call that a frame waits for.
///
/// It keeps the lines of the rows that it measured until the next block, so that a cell whose text
/// fits its column lays out once. Make one for each job and for each call, because nothing else
/// lets go of the rows of the last table.
#[derive(Debug)]
pub struct ElementLayouts<'a, H> {
    host: &'a mut H,
    rows: MeasuredRows,
}

/// The part of an element to lay out and the width for it.
#[derive(Clone, Copy, Debug)]
struct TextArea {
    /// The index of the record of a table cell, or `None` for the whole element.
    cell: Option<usize>,
    /// The width of the block.
    width: f64,
    /// The width that the lines break to fit, or infinity for none.
    line_width: f64,
    /// The space between the edge of the document and the padding of the block.
    inset: f64,
}

impl<'a, H: ElementHost> ElementLayouts<'a, H> {
    /// Creates layouts for a platform.
    pub fn new(host: &'a mut H) -> Self {
        Self {
            host,
            rows: MeasuredRows::default(),
        }
    }

    /// Builds the text of an element once more without its lines, with
    /// [what each record shows](BlockText::record_ranges), or returns `None` when the platform
    /// refuses it.
    ///
    /// The text is that of a layout of the element at the same width that gave up as much of the
    /// style. A copy takes the texts of all selected elements from here, because the platform keeps
    /// none of those that lie off the screen.
    pub fn text(
        &mut self,
        element: &Arc<TextElement>,
        style: &Arc<DocumentStyle>,
        width: f64,
        simplification: Simplification,
    ) -> Option<BlockText> {
        let id = FragmentId {
            block: element.block,
            version: 0,
            element: 0,
        };
        self.text_at(id, element, style, width, simplification)
    }

    /// Builds the text of an element as [`text`](Self::text) does, for a platform that finds what it
    /// keeps for the element by its place in the document.
    pub fn text_at(
        &mut self,
        id: FragmentId,
        element: &Arc<TextElement>,
        style: &Arc<DocumentStyle>,
        width: f64,
        simplification: Simplification,
    ) -> Option<BlockText> {
        let block = BlockRequest::of_element(element, style, width).at(id);
        let request = block.element(id.element);
        let area = TextArea {
            cell: None,
            width,
            line_width: if width > 0.0 { width } else { f64::INFINITY },
            inset: 0.0,
        };
        catch_refusal::<H, _>(|| {
            let cell_room = self.cell_room(&request);
            let sources = &mut self.host.sources(&request, simplification)?;
            build(sources, &request, area, cell_room, simplification, true)
        })
    }

    /// Returns the room for the images in the cells of a row, or `None` for a platform that does not
    /// show them.
    fn cell_room(&self, request: &ElementRequest<'_>) -> Option<CellRoom> {
        let shows_images = self.host.shows_images_in_cells() && request.element.has_images;
        shows_images.then(|| request.cell_room())
    }

    /// Builds the text of an element or of a table cell and passes it to `lay_out`, first in its
    /// style and then in simpler ones while the state refuses it.
    ///
    /// A panic counts as a refusal, so that a fault in the layout of one element does not take the
    /// others with it.
    fn lay_out<T>(
        &mut self,
        request: &ElementRequest<'_>,
        area: impl Fn(&LayoutStyle) -> TextArea,
        lay_out: impl Fn(&TextSources<'_>, &BlockText, &ElementText<'_>) -> Result<T, Error>,
    ) -> Option<(BlockText, T, Simplification)> {
        let cell_room = self.cell_room(request);
        let mut attempt = |simplification| {
            let mut sources = self.host.sources(request, simplification)?;
            let area = area(sources.style);
            let text = build(
                &mut sources,
                request,
                area,
                cell_room,
                simplification,
                false,
            )?;
            let result = with_element_text(
                &text,
                sources.style.thematic_break_height,
                simplification == Simplification::PlainText,
                |input| lay_out(&sources, &text, input),
            );
            Some((text, result.ok()?, simplification))
        };
        let mut attempts = Simplification::ALL.into_iter();
        attempts.find_map(|style| catch_refusal::<H, _>(|| attempt(style)))
    }
}

/// Builds the text of an element or of a table cell from the sources of a style.
fn build(
    sources: &mut TextSources<'_>,
    request: &ElementRequest<'_>,
    area: TextArea,
    cell_room: Option<CellRoom>,
    simplification: Simplification,
    locates_records: bool,
) -> Option<BlockText> {
    let root = request.element.records.first().map(|root| root.kind);
    let is_row = root == Some(RecordKind::Table);
    let keeps_style = simplification == Simplification::None;
    let marker_widths = sources.fonts.marker_widths();
    let options = BlockTextOptions {
        cell: area.cell,
        width: area.width,
        wrapping_width: area.line_width,
        inset: area.inset,
        code_colors: sources.code_colors,
        source_formulas: &request.block.source_formulas,
        shows_images: sources.shows_images && keeps_style,
        cell_room: cell_room.filter(|_| is_row && keeps_style && sources.shows_images),
        is_plain_text: simplification == Simplification::PlainText,
        locates_records,
        marker_widths: &marker_widths,
    };
    let mut without_formulas = WithoutFormulaFonts(&mut *sources.text);
    let host: &mut dyn block_text::Host = if keeps_style {
        &mut *without_formulas.0
    } else {
        &mut without_formulas
    };
    BlockText::new(request.element, sources.style, &options, host)
}

/// Runs an attempt to lay out an element, and returns nothing when it panics.
///
/// A panic that ends the whole layout for the platform goes on.
fn catch_refusal<H: ElementHost, T>(attempt: impl FnOnce() -> Option<T>) -> Option<T> {
    catch_unwind(AssertUnwindSafe(attempt)).unwrap_or_else(|panic| {
        if H::ends_layout(&*panic) {
            resume_unwind(panic);
        }
        None
    })
}

/// Passes a text to a closure in the form that a font state takes.
fn with_element_text<T>(
    text: &BlockText,
    thematic_break_height: f64,
    is_plain_text: bool,
    then: impl FnOnce(&ElementText<'_>) -> T,
) -> T {
    let styles: Vec<StyledParagraphs<'_>> = text.paragraphs().collect();
    let formulas: Vec<TextFormula> = text.formulas.iter().map(TextFormula::from).collect();
    let shapes: Vec<TextShape> = text
        .drawn_shapes()
        .iter()
        .map(|shape| shape.text_shape(thematic_break_height))
        .collect();
    then(&ElementText {
        text: &text.text,
        runs: &text.runs,
        styles: &styles,
        formulas: &formulas,
        formula_fonts: &text.formula_fonts,
        attachments: &text.attachments,
        shapes: &shapes,
        cells: &text.cells,
        left_padding: text.padding.left,
        right_padding: text.padding.right,
        scrolls_formulas: false,
        is_plain_text,
    })
}

impl From<&block_text::Formula> for TextFormula {
    fn from(formula: &block_text::Formula) -> Self {
        Self {
            range: formula.range.clone(),
            identity: formula.identity,
            fonts: formula.fonts,
            source_font: formula.source_font,
            is_closed: formula.is_closed,
            is_display: formula.kind != FormulaKind::Inline,
            shows_source: formula.shows_source,
        }
    }
}

impl<H: ElementHost> LayoutElements<H::Fragment> for ElementLayouts<'_, H> {
    fn element(&mut self, request: &ElementRequest<'_>) -> (FragmentMetrics, H::Fragment) {
        let insets = &request.block.card_insets;
        let width = request.block.width - insets.right();
        let kind = request.element.records.first().map(|root| root.kind);
        let area = |style: &LayoutStyle| {
            let block = if width > 0.0 { width } else { f64::INFINITY };
            let code = style.code_line_width;
            TextArea {
                cell: None,
                width,
                line_width: code
                    .filter(|_| kind == Some(RecordKind::Code))
                    .unwrap_or(block),
                inset: insets.left(),
            }
        };
        let scrolls_formulas = !matches!(kind, Some(RecordKind::Code | RecordKind::Math));
        let laid_out = self.lay_out(request, area, |sources, text, input| {
            let input = ElementText {
                scrolls_formulas,
                ..*input
            };
            let layout = sources.fonts.layout_element(&input, sources.layout)?;
            let metrics = metrics::of_element(kind, text, &layout, sources.style, width);
            Ok((layout, metrics))
        });
        let Some((text, (layout, metrics), simplification)) = laid_out else {
            let metrics = FragmentMetrics {
                can_overflow: true,
                ..FragmentMetrics::default()
            };
            let fragment = self.host.fragment(request, None, None, &metrics);
            return (metrics, fragment);
        };
        let laid_out = LaidOutElement {
            text,
            layout,
            simplification,
            cells: Arc::default(),
        };
        let fragment = self.host.fragment(request, None, Some(laid_out), &metrics);
        (metrics, fragment)
    }

    fn row(
        &mut self,
        request: &ElementRequest<'_>,
        table: &Arc<TableMeasures>,
        minimum_height: f64,
    ) -> (FragmentMetrics, H::Fragment) {
        let laid_out = self.row_in_columns(request, table);
        let metrics = metrics::of_row(laid_out.as_ref(), minimum_height);
        let fragment = self.host.fragment(request, Some(table), laid_out, &metrics);
        (metrics, fragment)
    }

    fn row_widths(&mut self, request: &ElementRequest<'_>) -> Option<RowWidths> {
        self.measure_row(request)
    }

    fn cell_widths(&mut self, request: &ElementRequest<'_>, column: usize) -> Option<CellWidths> {
        self.measure_cell(request, column)
    }

    fn has_room(&mut self, request: &ElementRequest<'_>, table: &TableMeasures) -> bool {
        self.row_fits(request, table)
    }

    fn appearance(&mut self, block: &BlockRequest<'_>) -> u64 {
        self.host.appearance(block)
    }

    /// Finds the font of the body in the sources of the element.
    ///
    /// The sentence takes a simpler style like the text itself.
    fn sample(
        &mut self,
        script: SampledScript,
        element: &Arc<TextElement>,
        style: &Arc<DocumentStyle>,
    ) -> Option<Arc<ScriptSample>> {
        let block = BlockRequest::of_element(element, style, 0.0);
        let request = block.element(0);
        let mut attempt = |simplification| {
            let sources = self.host.sources(&request, simplification)?;
            let body = &sources.style.body;
            let font = sources.text.font(body.font, FontTraits::default())?;
            sources.fonts.script_sample(script, body, &font)
        };
        let mut attempts = Simplification::ALL.into_iter();
        attempts.find_map(|style| catch_refusal::<H, _>(|| attempt(style)))
    }

    fn should_continue(&mut self) -> bool {
        self.host.should_continue()
    }
}

impl<H: ElementHost> Host for ElementLayouts<'_, H> {
    /// Finds the fonts of the markers around the card in the sources of its element.
    ///
    /// The insets take a simpler style like the text itself, and are empty if every style fails.
    fn card_insets(
        &mut self,
        element: &Arc<TextElement>,
        style: &Arc<DocumentStyle>,
        width: f64,
    ) -> Vec<f64> {
        let block = BlockRequest::of_element(element, style, width);
        let request = block.element(0);
        let mut attempt = |simplification| {
            let sources = self.host.sources(&request, simplification)?;
            let widths = sources.fonts.marker_widths();
            block_text::card_insets(element, sources.style, width, &widths, sources.text)
        };
        let mut attempts = Simplification::ALL.into_iter();
        let insets = attempts.find_map(|style| catch_refusal::<H, _>(|| attempt(style)));
        insets.unwrap_or_default()
    }

    fn image_size(
        &mut self,
        element: &Arc<TextElement>,
        image: &ImageRequest,
        text_size: u32,
    ) -> Option<(f64, f64)> {
        self.host.image_size(element, image, text_size)
    }

    fn shows_images_in_cells(&self) -> bool {
        self.host.shows_images_in_cells()
    }

    fn has_code_views(&self) -> bool {
        self.host.has_code_views()
    }

    fn code_view(&mut self, language: Option<&str>) -> Option<CodeViewKind> {
        self.host.code_view(language)
    }
}
