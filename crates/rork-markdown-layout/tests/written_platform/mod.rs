//! A platform with the one font of [`written_font`](crate::written_font), which lays out the
//! elements of a document.
//!
//! Every character is 5 points wide and every line 10 points high. The text of a list item starts 9
//! points from its edge, and a quote is indented by 10 points. The lines of code do not wrap.

use std::sync::Arc;

use rork_markdown_core::{MathDelimiters, Parser, TextMetrics};
use rork_markdown_layout::block_text::{self, Bounds, ImageRequest, MeasuredLine};
use rork_markdown_layout::content::{DocumentContent, DocumentContentChange};
use rork_markdown_layout::document::{
    BlockValues, CodeViewKind, DocumentLayout, DocumentStyle, ElementRequest, FragmentMetrics,
};
use rork_markdown_layout::element_layout::{
    ElementHost, ElementLayouts, LaidOutElement, Simplification, TextSources,
};
use rork_markdown_layout::font_state::{self, CellPlacement, FontState, FormulaFonts};
use rork_markdown_layout::fragment::{FragmentLines, LineStart, RowMetrics};
use rork_markdown_layout::images::{Image, ImageSize, ImageSizes};
use rork_markdown_layout::style::{
    CodeSpanStyle, FontTraits, LIST_LEVELS, LayoutStyle, LineHeight, LinkStyle, ListStyle, Padding,
    QuoteStyle, StyleFont, TextStyle,
};
use rork_markdown_layout::table::TableMeasures;

use crate::written_font::{Result, font_with};

const BODY: TextStyle = TextStyle {
    font: 0,
    point_size: 10.0,
    x_height: 5.0,
    color: 0,
    line_height: LineHeight::Natural,
};

const LIST: ListStyle = ListStyle {
    indent: None,
    marker_spacing: 4.0,
    paragraph_spacing: 6.0,
    number_color: 0,
    bullet_size: None,
    task_box_size: 10.0,
};

const NO_PADDING: Padding = Padding {
    top: 0.0,
    left: 0.0,
    bottom: 0.0,
    right: 0.0,
};

const STYLE: LayoutStyle = LayoutStyle {
    body: BODY,
    quote: QuoteStyle {
        text: BODY,
        indent: 10.0,
        paragraph_spacing: 6.0,
        rule_width: 3.0,
    },
    bulleted_lists: [LIST; LIST_LEVELS],
    ordered_lists: [LIST; LIST_LEVELS],
    hidden_color: 0,
    code: BODY,
    code_line_width: Some(10_000.0),
    thematic_break: BODY,
    headings: [BODY; 6],
    table: BODY,
    table_header: BODY,
    is_table_header_bold: false,
    code_span: CodeSpanStyle {
        font: None,
        color: None,
        background: None,
    },
    link: LinkStyle {
        color: None,
        is_underlined: false,
    },
    inline_formula_color: None,
    formula_font: None,
    formula_color: None,
    heading_padding: [NO_PADDING; 6],
    code_padding: NO_PADDING,
    formula_padding: NO_PADDING,
    thematic_break_padding: NO_PADDING,
    code_tab_interval: 20.0,
    tab_interval: 30.0,
    thematic_break_height: 2.0,
    point_length: 1.0,
};

/// What the text of an element asks the platform.
pub struct Fonts {
    state: Arc<FontState>,
    /// The size of the box of every image, or `None` when the images show their alternative texts.
    pub image_size: Option<(f64, f64)>,
    /// What the document knows about its pictures, whose images then get boxes by the rules of
    /// every platform, also in tables.
    pub pictures: Option<ImageSizes>,
    /// The images of the element that is laid out.
    images: Vec<Image>,
}

impl block_text::Host for Fonts {
    fn font(&mut self, _: u32, _: FontTraits) -> Option<StyleFont> {
        Some(StyleFont::with_metrics(0, 8.0, 2.0, 0.0))
    }

    fn formula_fonts(&mut self, _: u32) -> Option<FormulaFonts> {
        None
    }

    fn image_size(&mut self, request: &ImageRequest) -> Option<(f64, f64)> {
        let Some(pictures) = &self.pictures else {
            return self.image_size;
        };
        let mut images = self.images.iter();
        let image = images.find(|image| image.record == request.record)?;
        let size = pictures.box_of(image, request, 1.0, || ImageSize::Unknown)?;
        Some((size.width, size.height))
    }

    fn measure(&mut self, text: &str, font: u16) -> Option<MeasuredLine> {
        self.state.measure(text, font)
    }

    fn bullet_bounds(&mut self, _: u32) -> Bounds {
        Bounds {
            x: 1.0,
            y: 2.0,
            width: 3.0,
            height: 3.0,
        }
    }
}

struct NoOtherFonts;

impl font_state::Host for NoOtherFonts {
    fn sized_font(&self, _: u16, _: f32) -> Option<u16> {
        None
    }

    fn splits_ligature(&self, _: u16, _: &[u16], _: usize) -> bool {
        false
    }
}

/// The platform, which can put the cells of every table at some places.
pub struct Platform {
    state: Arc<FontState>,
    pub fonts: Fonts,
    cells: Option<Arc<[CellPlacement]>>,
    /// When a view of the app shows a block of code, or `None` when the document draws it itself.
    pub code_view: Option<CodeViewKind>,
}

/// What the platform keeps for an element, which is all of its layout.
pub struct Shown(pub Option<Arc<LaidOutElement>>);

impl FragmentLines for Shown {
    fn line_starts(&self) -> impl Iterator<Item = LineStart> {
        let laid_out = self.0.as_ref();
        laid_out
            .into_iter()
            .flat_map(|laid_out| laid_out.layout.fragment.line_starts())
    }
}

impl ElementHost for Platform {
    type Fragment = Shown;

    fn sources(
        &mut self,
        request: &ElementRequest<'_>,
        _: Simplification,
    ) -> Option<TextSources<'_>> {
        if self.fonts.pictures.is_some() {
            self.fonts.images = Image::all_in(request.element);
        }
        Some(TextSources {
            fonts: &self.state,
            style: &STYLE,
            code_colors: &[],
            shows_images: self.fonts.image_size.is_some() || self.fonts.pictures.is_some(),
            text: &mut self.fonts,
            layout: &NoOtherFonts,
        })
    }

    fn row_metrics(&self, _: &ElementRequest<'_>, _: &TableMeasures) -> RowMetrics {
        RowMetrics {
            top_padding: 3.0,
            bottom_padding: 4.0,
            border_width: 1.0,
            is_right_to_left: false,
            drawing_shift: 0.0,
        }
    }

    fn cell_places(
        &mut self,
        _: &ElementRequest<'_>,
        _: &TableMeasures,
    ) -> Option<Arc<[CellPlacement]>> {
        self.cells.clone()
    }

    fn fragment(
        &mut self,
        _: &ElementRequest<'_>,
        _: Option<&Arc<TableMeasures>>,
        laid_out: Option<LaidOutElement>,
        _: &FragmentMetrics,
    ) -> Shown {
        Shown(laid_out.map(Arc::new))
    }

    fn shows_images_in_cells(&self) -> bool {
        self.fonts.pictures.is_some()
    }

    fn has_code_views(&self) -> bool {
        self.code_view.is_some()
    }

    fn code_view(&mut self, _: Option<&str>) -> Option<CodeViewKind> {
        self.code_view
    }
}

impl Platform {
    /// Creates the platform, which puts the cells of every table at `cells`.
    pub fn new(cells: Option<&[CellPlacement]>) -> Result<Self> {
        let state = FontState::new();
        state.add_font(font_with(None)?);
        let state = Arc::new(state);
        Ok(Self {
            fonts: Fonts {
                state: Arc::clone(&state),
                image_size: None,
                pictures: None,
                images: Vec::new(),
            },
            state,
            cells: cells.map(Arc::from),
            code_view: None,
        })
    }
}

/// Returns the style of every document.
pub fn document_style() -> Arc<DocumentStyle> {
    let text = TextMetrics {
        point_size: 10.0,
        line_height: 10.0,
        paragraph_spacing: 6.0,
        block_spacing: 6.0,
    };
    Arc::new(DocumentStyle {
        body: text,
        table: text,
        quoted_table: text,
        cell_left_padding: 5.0,
        cell_right_padding: 5.0,
        code: text,
        letter_height: 8.0,
        thematic_break_height: 2.0,
        text_size: 0,
        spacing: BlockValues::default(),
        padding: BlockValues::default(),
        has_background: BlockValues::default(),
        code_header_baseline: None,
        drawing_shift: 0.0,
        point_length: 1.0,
    })
}

/// A document that is 100 points wide and whose text arrives piece by piece.
pub struct WrittenDocument {
    pub platform: Platform,
    pub parser: Parser,
    pub content: DocumentContent,
    pub layout: DocumentLayout<Shown>,
    /// Whether the layout takes the text for final, also while the parser goes on.
    pub is_complete: bool,
}

impl WrittenDocument {
    /// Creates an empty document with the cells of its tables at `cells`.
    pub fn new(cells: Option<&[CellPlacement]>) -> Result<Self> {
        Ok(Self {
            platform: Platform::new(cells)?,
            parser: Parser::with_math(MathDelimiters::ALL),
            content: DocumentContent::new(),
            layout: DocumentLayout::new(100.0, document_style()),
            is_complete: true,
        })
    }

    /// Adds text and lays out all that changed. The text can go on unless it is finished.
    pub fn push(&mut self, markdown: &str, is_finished: bool) {
        self.add(markdown, is_finished);
        let mut elements = ElementLayouts::new(&mut self.platform);
        while let Some(job) = self.layout.take_job(&mut elements) {
            let generation = job.generation();
            let results = job.run(&mut elements);
            self.layout.install(results, generation, &mut elements);
        }
    }

    /// Adds text without laying it out.
    pub fn add(&mut self, markdown: &str, is_finished: bool) {
        let _ = self.parser.push(markdown.as_bytes());
        if is_finished {
            let _ = self.parser.finish();
        }
        let change = self.content.update(&mut self.parser);
        self.apply(&change);
    }

    /// Gives the layout what changed in the content.
    pub fn apply(&mut self, change: &DocumentContentChange) {
        let mut elements = ElementLayouts::new(&mut self.platform);
        self.layout.apply(
            &self.content,
            change,
            false,
            self.is_complete,
            &mut elements,
        );
    }
}

/// Lays out a whole document with the cells of its tables at `cells`.
///
/// The text of an unfinished document can go on, as after a formula without its closing delimiter.
/// Each formula shows its source, because the font has no `MATH` table.
pub fn lay_out(
    markdown: &str,
    is_finished: bool,
    cells: Option<&[CellPlacement]>,
) -> Result<DocumentLayout<Shown>> {
    let mut document = WrittenDocument::new(cells)?;
    document.push(markdown, is_finished);
    Ok(document.layout)
}
