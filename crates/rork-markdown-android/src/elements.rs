//! The layout of the elements of a document in a style and in the fonts of the system.

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rork_markdown_core::RecordKind;
use rork_markdown_layout::block_text::{self, Bounds, CodeColor, ImageRequest, MeasuredLine};
use rork_markdown_layout::code_highlights::colors_of_element;
use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::document::{
    CardInsets, CodeViewKind, DocumentStyle, ElementRequest, FragmentMetrics, HeldSelection,
    TouchTargets, Touchable,
};
use rork_markdown_layout::element_layout::{
    ElementHost, LaidOutElement, Simplification, TextSources,
};
use rork_markdown_layout::font_state::FormulaFonts;
use rork_markdown_layout::fragment::{FragmentLines, LineStart, RowMetrics, right_of_lines};
use rork_markdown_layout::math::TextFonts;
use rork_markdown_layout::style::{FontTraits, LayoutStyle, StyleFont};
use rork_markdown_layout::table::{TableColumns, TableMeasures};

use crate::Failure;
use crate::callbacks;
use crate::code_header::{HeaderStyle, HeaderText, line_of};
use crate::drawing::{self, Drawing};
use crate::font_state::{FontState, FontStyle};
use crate::formula::WideFormula;
use crate::images::{Images, PlacedImage, Row};
use crate::style::{self, Color, LONGEST_CODE_LINE, Sizes, TextSizes};

/// What the document keeps for an element that is laid out.
#[derive(Clone)]
pub struct Fragment {
    /// The text with the shapes in it.
    pub drawing: Drawing,
    /// The columns of the table that the element is a row of, or `None` for any other element.
    pub columns: Option<Arc<TableColumns>>,
    /// The lines of the text that scroll on cards of their own.
    pub formulas: Box<[WideFormula]>,
    /// The images that have boxes, in the order of the text.
    pub images: Box<[PlacedImage]>,
    /// The row above the code whose first lines these are, or `None` for anything else.
    pub code_header: Option<Box<HeaderText>>,
    /// How far the widest line of code reaches to the right with the space after it, or 0 for
    /// anything else.
    pub code_right: f64,
    /// Where the card that holds the element lies.
    pub card_insets: CardInsets,
    /// What the text gave up of its style, so that a selection finds the same text again.
    pub simplification: Simplification,
    /// Where the lines of the element start, which takes 16 bytes for each line.
    ///
    /// Each layout makes its own, so they also tell the lines that a selection keeps from those of
    /// another layout.
    line_starts: Arc<[LineStart]>,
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
    /// The row above code, or `None` in a style without one.
    code_header: Option<HeaderStyle>,
    style_fonts: StyleFonts,
    /// The columns of the table whose row was laid out last, which its rows share.
    columns: Option<Arc<TableColumns>>,
    code_colors: CodeColors,
    /// The colors of the element that is laid out.
    element_colors: Vec<CodeColor>,
    /// The elements that were laid out last, or `None` for a document whose new text does not fade
    /// in.
    recent: Option<RecentElements>,
    /// The selection, which keeps the lines of the elements with its ends.
    selection: Option<HeldSelection<[LineStart]>>,
    /// Whether the app draws some code with views of its own.
    has_code_views: bool,
    stop: Stop,
}

/// Some elements with their lines, from the one that was laid out last.
///
/// The drawing of a document has no lines, and new text fades in at the places of its words. Another
/// layout of a long paragraph after each update would take too long for a frame.
type RecentElements = VecDeque<(Arc<TextElement>, Arc<LaidOutElement>)>;

/// How many elements stay, which are more than an update of a growing text lays out.
const MOST_RECENT: usize = 32;

/// The colors that the highlighter of the app gave the blocks of code, by the ids of the blocks and
/// the numbers that tell them apart from earlier ones with the same id.
///
/// A job shares them with its document.
pub type CodeColors = Arc<HashMap<(u64, u64), Arc<[CodeColor]>>>;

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
    /// The fonts of the formulas in such text, which take more work to find.
    formula_fonts: Vec<(u32, Option<FormulaFonts>)>,
    /// The images of the text, or `None` when all of them show their alternative texts.
    images: Option<Images>,
}

impl Elements {
    /// Returns `None` when the core cannot read a font of the style.
    ///
    /// Without `images`, every image shows its alternative text.
    pub fn new(fonts: &FontState, sizes: &Sizes, images: Option<Images>) -> Option<Self> {
        let mut found = Vec::new();
        let mut font = |number: u32| {
            let font = style_font(fonts, sizes, number, FontTraits::default())?;
            found.push((number, FontTraits::default(), Some(font)));
            Some(font)
        };
        let digits = fonts.state.measure("0000", font(style::CODE)?.index());
        let code_header = if sizes.code_header.is_some() {
            let size = sizes.font(style::CODE_HEADER).size;
            Some(HeaderStyle::new(&font(style::CODE_HEADER)?, sizes, size))
        } else {
            None
        };
        let header = code_header.as_ref().map(|style| &style.header);
        let mut is_missing = false;
        let mut heights: Vec<(u16, f64)> = Vec::new();
        let code_tab_interval = digits.map_or(0.0, |line| line.width);
        let [style, quoted_style] = sizes.layout_styles(code_tab_interval, header, |number| {
            let font = font(number).map(|font| font.index());
            is_missing |= font.is_none();
            font.map_or(0.0, |font| {
                let known = heights.iter().find(|known| known.0 == font).copied();
                let (_, height) = known.unwrap_or_else(|| {
                    let height = (font, ink(fonts, "x", font).height);
                    heights.push(height);
                    height
                });
                height
            })
        });
        (!is_missing).then(|| Self {
            fonts: fonts.clone(),
            style,
            quoted_style,
            document_style: sizes.document_style(header),
            code_header,
            style_fonts: StyleFonts {
                fonts: fonts.clone(),
                sizes: sizes.clone(),
                found,
                formula_fonts: Vec::new(),
                images,
            },
            columns: None,
            code_colors: CodeColors::default(),
            element_colors: Vec::new(),
            recent: None,
            selection: None,
            has_code_views: false,
            stop: Stop::Never,
        })
    }

    /// Sets when a layout stops that no frame needs whole.
    pub fn set_stop(&mut self, stop: Stop) {
        self.stop = stop;
    }

    /// Asks the app from now on which code it draws with views of its own, or no longer.
    pub const fn set_code_views(&mut self, has_code_views: bool) {
        self.has_code_views = has_code_views;
    }

    /// Returns the colors that the code has now.
    pub const fn code_colors(&self) -> &CodeColors {
        &self.code_colors
    }

    /// Lays out code in other colors from now on.
    pub fn set_code_colors(&mut self, colors: CodeColors) {
        self.code_colors = colors;
    }

    /// Returns the colors for a change, which a job that runs does not see.
    pub fn code_colors_mut(&mut self) -> &mut HashMap<(u64, u64), Arc<[CodeColor]>> {
        Arc::make_mut(&mut self.code_colors)
    }

    /// Reads the images of an element, unless the document shows their alternative texts.
    fn read_images(&mut self, element: &ElementRequest<'_>) {
        let Some(images) = &mut self.style_fonts.images else {
            return;
        };
        let records = &element.element.records;
        let is_row = records.first().map(|root| root.kind) == Some(RecordKind::Table);
        let row = is_row.then_some(Row {
            table: (element.block.block, element.block.version),
            index: element.index,
        });
        images.read(element.element, row);
    }

    /// Lays out the images from now on with what the document knows about them.
    pub fn set_images(&mut self, images: Option<Images>) {
        self.style_fonts.images = images;
    }

    /// Returns elements that lay out the images of an element in the boxes that its fragment shows,
    /// or `None` when they do that already because there are no images.
    pub fn with_boxes_of(&self, fragment: &Fragment, element: &TextElement) -> Option<Self> {
        let images = self.style_fonts.images.as_ref();
        if !element.has_images || (images.is_none() && fragment.images.is_empty()) {
            return None;
        }
        let mut elements = self.clone();
        let images = elements.style_fonts.images.take().unwrap_or_default();
        elements.style_fonts.images = Some(images.with_shown_boxes(&fragment.images));
        Some(elements)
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

    /// Returns the row above code, or `None` in a style without one.
    pub const fn code_header(&self) -> Option<&HeaderStyle> {
        self.code_header.as_ref()
    }

    /// Takes over what a finished job found, so that the next rows of its table share their columns
    /// and the next formulas need not look for their fonts again.
    pub fn share_findings_of(&mut self, job: &Self) {
        if job.columns.is_some() {
            self.columns.clone_from(&job.columns);
        }
        for (element, laid_out) in job.recent.iter().flatten().rev() {
            let mut known = self.recent.iter().flatten();
            if !known.any(|(_, known)| Arc::ptr_eq(known, laid_out)) {
                self.add_recent(element, Arc::clone(laid_out));
            }
        }
        if job.is_for(&self.fonts, self.sizes()) {
            let (known, found) = (&mut self.style_fonts, &job.style_fonts);
            if known.found.len() < found.found.len() {
                known.found.clone_from(&found.found);
            }
            if known.formula_fonts.len() < found.formula_fonts.len() {
                known.formula_fonts.clone_from(&found.formula_fonts);
            }
        }
    }

    /// Keeps the elements that are laid out last from now on, without those so far.
    pub fn keep_recent(&mut self) {
        self.recent = Some(RecentElements::new());
    }

    /// Whether the elements that are laid out last are kept.
    pub fn keeps_recent(&self) -> bool {
        self.recent.is_some()
    }

    /// Lets go of the elements that were laid out last, and keeps no others.
    pub fn forget_recent(&mut self) {
        self.recent = None;
    }

    /// Returns the latest layout of an element, or `None` when that is too long ago.
    pub fn recent(&self, element: &Arc<TextElement>) -> Option<Arc<LaidOutElement>> {
        let mut recent = self.recent.iter().flatten();
        let (_, laid_out) = recent.find(|(recent, _)| Arc::ptr_eq(recent, element))?;
        Some(Arc::clone(laid_out))
    }

    /// Lets a selection keep the lines of the elements that hold its ends, or ends that with `None`.
    pub fn set_selection(&mut self, selection: Option<HeldSelection<[LineStart]>>) {
        self.selection = selection;
    }

    /// Returns the selection that keeps lines.
    pub const fn selection(&self) -> Option<&HeldSelection<[LineStart]>> {
        self.selection.as_ref()
    }

    /// Returns the lines of a fragment that holds an end of the selection, or `None` when no layout
    /// left them.
    pub fn selected_lines(&self, fragment: &Fragment) -> Option<Arc<LaidOutElement>> {
        self.selection.as_ref()?.of(&fragment.line_starts)
    }

    fn add_recent(&mut self, element: &Arc<TextElement>, laid_out: Arc<LaidOutElement>) {
        if let Some(recent) = &mut self.recent {
            recent.truncate(MOST_RECENT - 1);
            recent.push_front((Arc::clone(element), laid_out));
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
    let TextSizes {
        typeface,
        weight,
        size,
        ..
    } = sizes.font(number);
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
        typeface,
        weight,
        italic: traits.is_italic,
        has_monospaced_digits: traits.has_monospaced_digits,
        size: size.to_bits(),
    })?;
    let instances = fonts.state.fonts();
    Some(StyleFont::new(index, instances.get(usize::from(index))?))
}

/// Returns the math font in the size that makes its lowercase x as tall as that of a text, or `None`
/// when the app does not have it.
///
/// `font` is the font of the text and `size` its size.
fn math_font(fonts: &FontState, font: u16, size: f32) -> Option<u16> {
    let math = fonts.fonts.math_font(size)?;
    let height = |font| ink(fonts, "x", font).height;
    let (text_height, math_height) = (height(font), height(math));
    if text_height <= 0.0 || math_height <= 0.0 {
        return Some(math);
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "A font has a size of 32 bits."
    )]
    let scale = (text_height / math_height) as f32;
    fonts.fonts.math_font(size * scale)
}

/// Returns where the ink of a text lies from its start on the baseline, or no place when it has
/// none.
fn ink(fonts: &FontState, text: &str, font: u16) -> Bounds {
    let fragment = line_of(fonts, text, font, Color::Text).1.fragment;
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

impl StyleFonts {
    /// Returns the fonts of the formulas in a text whose font has a number in the style, or `None`
    /// when the app has no math font.
    fn find_formula_fonts(&mut self, font: u32) -> Option<FormulaFonts> {
        let size = self.sizes.font(font).size;
        let mut face = |is_bold, is_italic| {
            let traits = FontTraits {
                is_bold,
                is_italic,
                ..FontTraits::default()
            };
            Some(block_text::Host::font(self, font, traits)?.index())
        };
        let regular = face(false, false)?;
        let (bold, italic, bold_italic) =
            (face(true, false)?, face(false, true)?, face(true, true)?);
        let fonts = &self.fonts.fonts;
        let plain = |typeface: u32| {
            fonts.font(FontStyle {
                typeface,
                weight: 400,
                italic: false,
                has_monospaced_digits: false,
                size: size.to_bits(),
            })
        };
        Some(FormulaFonts {
            math: math_font(&self.fonts, regular, size)?,
            text: TextFonts {
                regular,
                bold,
                italic,
                bold_italic,
                sans_serif: plain(style::SANS_SERIF)?,
                monospace: plain(style::MONOSPACE)?,
            },
        })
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

    fn formula_fonts(&mut self, font: u32) -> Option<FormulaFonts> {
        if let Some((_, known)) = self.formula_fonts.iter().find(|known| known.0 == font) {
            return *known;
        }
        let found = self.find_formula_fonts(font);
        self.formula_fonts.push((font, found));
        found
    }

    fn image_size(&mut self, image: &ImageRequest) -> Option<(f64, f64)> {
        self.images.as_mut()?.box_of(image, self.sizes.density)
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
        self.read_images(element);
        self.element_colors.clear();
        let block = (element.block.block, element.block.version);
        if let Some(colors) = self.code_colors.get(&block) {
            let colors = colors_of_element(colors, element.index);
            self.element_colors.extend(colors);
        }
        (simplification != Simplification::SystemFonts).then(|| TextSources {
            fonts: &self.fonts.state,
            style: if is_quoted {
                &self.quoted_style
            } else {
                &self.style
            },
            code_colors: &self.element_colors,
            shows_images: self.style_fonts.images.is_some(),
            text: &mut self.style_fonts,
            layout: &*self.fonts.fonts,
        })
    }

    fn shows_images_in_cells(&self) -> bool {
        self.style_fonts.images.is_some()
    }

    /// The text of every row stays clear of the line above it, which is the border of the card above
    /// the header row.
    fn row_metrics(&self, _: &ElementRequest<'_>, table: &TableMeasures) -> RowMetrics {
        let padding = self.sizes().table_block.padding;
        let border_width = self.sizes().table_border;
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
        let mut formulas = Box::default();
        let mut images = Box::default();
        let mut line_starts = Arc::default();
        let mut targets = TouchTargets::default();
        let mut simplification = Simplification::None;
        let is_code =
            element.element.records.first().map(|root| root.kind) == Some(RecordKind::Code);
        let mut code_right = 0.0;
        if let Some(laid_out) = laid_out {
            simplification = laid_out.simplification;
            let LaidOutElement { text, layout, .. } = &laid_out;
            if is_code {
                let padding = self.sizes().code_padding(None).right;
                let limit = LONGEST_CODE_LINE - padding;
                let lines = layout.fragment.lines.iter();
                let edges = lines.map(|line| (line.left + line.width, line.reach));
                code_right = right_of_lines(edges, limit) + padding;
            }
            let insets = &element.block.card_insets;
            let width = element.block.width - insets.right();
            let groups = drawing::line_groups(layout);
            if table.is_none() {
                formulas = WideFormula::all_in(layout, &groups);
            }
            self.read_images(element);
            if let Some(known) = &self.style_fonts.images {
                images =
                    PlacedImage::all_in(known, &text.attachments, layout, &groups, table.is_some());
            }
            drawing::draw_text(
                &mut drawing,
                &mut formulas,
                text,
                layout,
                &groups,
                self.sizes(),
                width,
            );
            if let Some(known) = &mut self.style_fonts.images {
                known.forget_row();
            }
            line_starts = layout.fragment.line_starts().collect();
            targets = TouchTargets::from_layout(text, layout);
            drop(groups);
            let selection = self.selection.as_ref();
            let selection = selection.filter(|selection| selection.has_end_in(element.id()));
            if selection.is_some() || self.keeps_recent() {
                let laid_out = Arc::new(laid_out);
                if let Some(selection) = selection {
                    selection.keep(element.id(), &line_starts, &laid_out);
                }
                self.add_recent(element.element, laid_out);
            }
        }
        let insets = &element.block.card_insets;
        let header = self.code_header.filter(|_| is_code && element.index == 0);
        let code_header = header.map(|style| {
            let width = element.block.width - insets.left() - insets.right();
            Box::new(style.text(element.element, &self.fonts, self.sizes(), width))
        });
        Fragment {
            drawing,
            code_header,
            code_right,
            columns: table.map(|table| self.shared_columns(table.columns())),
            formulas,
            images,
            card_insets: element.block.card_insets.clone(),
            simplification,
            line_starts,
            targets,
        }
    }

    fn image_size(
        &mut self,
        element: &Arc<TextElement>,
        image: &ImageRequest,
        _: u32,
    ) -> Option<(f64, f64)> {
        self.style_fonts.images.as_mut()?.read(element, None);
        block_text::Host::image_size(&mut self.style_fonts, image)
    }

    fn has_code_views(&self) -> bool {
        self.has_code_views
    }

    /// Only calls of the main thread change the text, so Kotlin gets this question there.
    fn code_view(&mut self, language: Option<&str>) -> Option<CodeViewKind> {
        self.has_code_views
            .then(|| callbacks::code_view(language))
            .flatten()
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
