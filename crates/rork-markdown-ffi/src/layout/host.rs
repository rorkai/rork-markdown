//! The callbacks that lay out the elements of blocks.
//!
//! The core asks the host for the fonts and the style of each text, builds the text and lays it
//! out. It hands the result to the host, which makes an object from it, such as the one that draws
//! the element. The core keeps these objects until no document, job or store of layouts shows them.

use std::ffi::c_void;
use std::ptr;
use std::sync::Arc;

use rork_markdown_core::RecordKind;
use rork_markdown_layout::block_text::{Attachment, CodeColor, ImageRequest};
use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::document::{
    BlockRequest, CodeViewKind, ElementRequest, FragmentMetrics, HeldSelection, SelectionLines,
    TouchTargets,
};
use rork_markdown_layout::element_layout::{
    ElementHost, LaidOutElement, Simplification, TextSources,
};
use rork_markdown_layout::fragment::{FragmentLines, LineStart, RowMetrics};
use rork_markdown_layout::table::TableMeasures;

use super::block_text::{TextCallbacks, TextFunctions};
use super::document_style::RmdDocumentStyle;
use super::fragment::OwnedParagraph;
use super::{
    Callbacks, RmdAttributedText, RmdBulletBoundsCallback, RmdCodeColor, RmdFontState,
    RmdFormulaFontsCallback, RmdFragmentLine, RmdImageRoom, RmdImageSizeCallback,
    RmdLayoutFragment, RmdLayoutStyle, RmdReleaseCallback, RmdSizedFontCallback, RmdSpan,
    RmdSplitsLigatureCallback, RmdStyleFontCallback, values,
};
use crate::content::RmdTextElement;
use crate::table::RmdTableMeasures;

/// How much of its style a text gives up, so that text that a font state refuses still shows.
pub type RmdSimplification = u32;

/// The text keeps its style.
pub const RMD_SIMPLIFICATION_NONE: RmdSimplification = 0_u32;

/// The text takes fonts of the system. Formulas show their source, and images their alternative
/// text.
pub const RMD_SIMPLIFICATION_SYSTEM_FONTS: RmdSimplification = 1_u32;

/// The text also loses the styles of its paragraphs, and each character that starts outside ASCII
/// shows as a question mark.
pub const RMD_SIMPLIFICATION_PLAIN_TEXT: RmdSimplification = 2_u32;

/// An element that a callback is about.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdElementRequest {
    /// The id of the block that holds the element.
    pub block: u64,
    /// Tells the block apart from an earlier one of the document with the same id.
    pub version: u64,
    /// The index of the element in the block.
    pub index: usize,
    /// The element, which the callback can keep with `rmd_text_element_copy`.
    pub element: *const RmdTextElement,
    /// What the host keeps for the style of the block, as it gave it to
    /// `rmd_document_style_create`. It stays valid until the callback returns, so an object that
    /// needs it longer keeps a reference of its own.
    pub style: *mut c_void,
    /// The distance in points from the left edge of the document to where the block ends, which
    /// lists and quotes that start at the right make smaller than the width of the document.
    pub width: f64,
    /// Whether the element is a row of a table inside a quote, whose text can take the font of the
    /// quote.
    pub is_quoted_row: bool,
    /// Whether a job lays out the element, which can also do what its first draw would do.
    pub is_in_job: bool,
}

/// What the text of an element takes from the host.
#[derive(Debug)]
#[repr(C)]
pub struct RmdTextSources {
    /// The state that lays out the text.
    pub fonts: *const RmdFontState,
    /// The style of the text.
    pub style: *const RmdLayoutStyle,
    /// The colors of the lines of an element in a code block, in the order of its text, or null.
    pub code_colors: *const RmdCodeColor,
    /// The number of `code_colors`.
    pub code_color_count: usize,
    /// Whether an image gets a box of the size that `image_size` gives, rather than showing its
    /// alternative text.
    ///
    /// An image whose address has not ended yet then shows nothing. The host sets it to false when
    /// it draws no images.
    pub shows_images: bool,
}

/// Gives what the text of an element takes, before the core builds it.
///
/// The core asks with `RMD_SIMPLIFICATION_NONE` first and with a simpler style only while the state
/// refuses the text. For all rows of a table, the host gives the same state without a
/// simplification, because a row keeps the lines that it was measured on. `out_sources` points to
/// sources without values. The callback fills them in and returns true, or returns false when it
/// has no such style. What they point to stays valid until the next call of the callback or the end
/// of the call or the run that it belongs to. The other callbacks are about this element until
/// then. `element` stays valid until the callback returns.
///
/// The core also asks for the first element of a card inside lists and quotes, to find where the
/// card starts. That request names no block, so its `version` is 0, and the text of the element does
/// not follow.
pub type RmdTextSourcesCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        element: *const RmdElementRequest,
        simplification: RmdSimplification,
        out_sources: *mut RmdTextSources,
    ) -> bool,
>;

/// Returns whether to go on, which the core asks before each block, between the elements of a block
/// and before each row of a table that it measures.
///
/// A layout that estimates the columns of a table from some of its rows measures them all without
/// asking. After the first false, the core asks no more in this run. The callback has to be quick.
/// `rmd_document_layout_take_job` tells when a job of a document may stop.
pub type RmdShouldContinueCallback = Option<unsafe extern "C" fn(context: *mut c_void) -> bool>;

/// The sizes of an element, in points from the top of its box.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdFragmentMetrics {
    /// The height of the box that holds every line.
    pub height: f64,
    /// The distance from the top of the box to where the next element of the block starts.
    pub advance: f64,
    /// The space above the element when another one of its block comes before it.
    pub leading_spacing: f64,
    /// The heights of the ink, where the start exceeds the end without ink.
    pub ink: RmdSpan,
}

/// An element that the core laid out.
#[derive(Debug)]
#[repr(C)]
pub struct RmdLaidOutElement {
    /// The element and its block.
    pub request: RmdElementRequest,
    /// The text, which the host owns and frees with `rmd_attributed_text_free`, or null when the
    /// font state refuses the text in every style. Such an element takes no room, apart from a
    /// table row that keeps the height that it shows.
    pub text: *mut RmdAttributedText,
    /// The lines and what they draw, which the host owns and frees with `rmd_layout_fragment_free`,
    /// or null with `text`.
    pub fragment: *mut RmdLayoutFragment,
    /// The columns that a table row lies in, which stay valid until the callback returns, or null
    /// for any other element.
    pub table: *const RmdTableMeasures,
    /// The sizes of the element.
    pub metrics: RmdFragmentMetrics,
    /// What the text gave up of its style. The latest sources with this simplification are those
    /// that the text is laid out in.
    pub simplification: RmdSimplification,
}

/// Makes the object that a host keeps for an element, such as the one that draws it.
///
/// `element` stays valid until the callback returns. The host takes over its text and its fragment
/// and frees them itself. The core keeps the object that the callback returns until it passes it to
/// the `release` of its callbacks. An object can be null. `out_byte_count` points to a 0, where the
/// callback can write about how many bytes the object takes. `rmd_document_layout_take_dropped` and
/// `rmd_document_layout_share_blocks` add them up.
pub type RmdMakeFragmentCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        element: *const RmdLaidOutElement,
        out_byte_count: *mut usize,
    ) -> *mut c_void,
>;

/// What the core asks its host while it lays out elements.
///
/// The core calls everything but `release` on the thread of the call that lays out, and holds no
/// lock while a callback runs.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdLayoutCallbacks {
    /// What the callbacks work with, such as an object of the host. For a run of a job, it stays
    /// valid until the run ends, and the core never retains or releases it. A document owns it.
    pub context: *mut c_void,
    /// Gives the fonts and the style of an element.
    pub sources: RmdTextSourcesCallback,
    /// Finds the fonts of a style.
    pub font: RmdStyleFontCallback,
    /// Finds the fonts of formulas, or is null to show the source of every formula.
    pub formula_fonts: RmdFormulaFontsCallback,
    /// Gives the sizes of images, or is null to show the alternative text of every image. The
    /// images in tables always show theirs.
    pub image_size: RmdImageSizeCallback,
    /// Finds where a font draws its bullet.
    pub bullet_bounds: RmdBulletBoundsCallback,
    /// Gives a font of a formula at another point size, or is null when the host has none to give.
    pub sized_font: RmdSizedFontCallback,
    /// Tells which ligatures the core divides, or is null to divide none.
    pub splits_ligature: RmdSplitsLigatureCallback,
    /// Tells whether to go on, or is null to go on to the end.
    pub should_continue: RmdShouldContinueCallback,
    /// Makes the object for an element.
    pub make_fragment: RmdMakeFragmentCallback,
    /// Releases an object of `make_fragment` without a context.
    ///
    /// The core calls it on the thread of the call that lets go of the object, which can be any
    /// thread. An object that holds a view of the app therefore has to let go of it on the main
    /// thread itself.
    pub release: RmdReleaseCallback,
}

/// Gives the size of the box of an image in an element that has only an estimated height.
///
/// `element` stays valid until the callback returns, and `image` is the index of the record of the
/// image in it. `room` is the room that the image has, which is valid only during the call.
/// `text_size` is that of the style of the block. `out_width` and `out_height` point to numbers that
/// are 0. The callback writes there the size in points and returns true, or returns false when the
/// image shows its alternative text. A size that is not positive and finite counts as false. The
/// core asks only for images that share their lines with no text.
pub type RmdEstimatedImageSizeCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        element: *const RmdTextElement,
        image: usize,
        room: *const RmdImageRoom,
        text_size: u32,
        out_width: *mut f64,
        out_height: *mut f64,
    ) -> bool,
>;

/// When a view of the app shows a code block.
pub type RmdCodeViewKind = u32;

/// Never, so the built-in block shows it.
pub const RMD_CODE_VIEW_NONE: RmdCodeViewKind = 0_u32;

/// Once a later block or the end of the document has closed it. The built-in block shows until the
/// view has a height.
pub const RMD_CODE_VIEW_WHEN_CLOSED: RmdCodeViewKind = 1_u32;

/// From its first line on.
pub const RMD_CODE_VIEW_LIVE: RmdCodeViewKind = 2_u32;

/// Returns when a view of the app shows the code blocks in a language.
///
/// `language` points to the `length` UTF-8 bytes of the word that names the language, without a
/// terminating zero, and is null for a block that names none. It stays valid until the callback
/// returns.
pub type RmdCodeViewCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        language: *const u8,
        length: usize,
    ) -> RmdCodeViewKind,
>;

/// Returns a number for how a block looks, which is the same for two blocks of the same text only if
/// their layouts are.
///
/// Documents that share a `RmdRecentLayouts` compare it. It stands for what the core does not
/// compare itself, such as the fonts of the style, the colors of the code and how the app draws
/// images.
pub type RmdAppearanceCallback =
    Option<unsafe extern "C" fn(context: *mut c_void, block: u64, version: u64) -> u64>;

/// What a document layout asks its host.
///
/// The core calls everything but the `release` of `layout` on the thread that calls the document.
/// A call on the document from one of them returns `RMD_RECURSIVE_CALL`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdDocumentCallbacks {
    /// What lays out the elements that a frame waits for. Every callback gets the `context` of this
    /// one.
    pub layout: RmdLayoutCallbacks,
    /// Gives the sizes of images for estimated heights, or is null when every image shows its
    /// alternative text.
    pub estimated_image_size: RmdEstimatedImageSizeCallback,
    /// Tells which code blocks a view of the app shows, or is null for none.
    pub code_view: RmdCodeViewCallback,
    /// Numbers how blocks look, or is null when every block with the same text looks the same.
    pub appearance: RmdAppearanceCallback,
    /// Releases the `context` of `layout`, or is null when nothing has to release it.
    pub release_context: RmdReleaseCallback,
}

/// The context of the callbacks of a document, which is released when this is dropped.
#[derive(Debug)]
pub(super) struct OwnedContext {
    context: *mut c_void,
    release_context: RmdReleaseCallback,
}

impl OwnedContext {
    pub(super) const fn new(callbacks: &RmdDocumentCallbacks) -> Self {
        Self {
            context: callbacks.layout.context,
            release_context: callbacks.release_context,
        }
    }
}

impl Drop for OwnedContext {
    fn drop(&mut self) {
        release(self.context, self.release_context);
    }
}

/// What a document, a job or a store of layouts keeps for an element that is laid out.
///
/// They share one object, which the host gets back when the last of them lets go of it.
#[derive(Clone, Debug)]
pub(super) struct Fragment(Arc<Object>);

/// An object of the host with the lines of its element and what a touch finds there.
#[derive(Debug)]
struct Object {
    pointer: *mut c_void,
    release: RmdReleaseCallback,
    byte_count: usize,
    drawn: Arc<Drawn>,
    touch_targets: TouchTargets,
}

/// The lines that an object of the host draws.
///
/// They share the storage of the fragment that the host gets, so they take no memory of their own.
#[derive(Debug)]
pub(super) struct Drawn {
    pub(super) lines: Arc<[RmdFragmentLine]>,
    pub(super) paragraphs: Arc<[OwnedParagraph]>,
    /// The number of UTF-16 code units in the text of the lines.
    pub(super) text_length: usize,
    pub(super) simplification: Simplification,
    /// The boxes of images by the offsets of the images in the source, in increasing order, or `None`
    /// for text that was laid out without any renderer of images.
    images: Option<Box<[(u32, ImageBox)]>>,
}

/// The host moves a job to another thread as a pointer, which hides from the compiler that both
/// threads share the lines of a selection.
const _: () = {
    const fn is_shared_by_threads<T: Send + Sync>() {}
    is_shared_by_threads::<SelectionLines<Drawn>>();
};

/// The width and the height of the box of an image.
pub(super) type ImageBox = (f32, f32);

/// What the images show in the text of a fragment that the core builds again.
enum ShownImages {
    /// Every image shows its alternative text, also one whose address is still arriving.
    AlternativeTexts,
    /// The images of these records have boxes, in increasing order.
    Boxes(Arc<[(usize, ImageBox)]>),
}

// SAFETY: `make_fragment` promises that `release` takes its objects on any thread. The core reads
// nothing through the pointer.
unsafe impl Send for Object {}

// SAFETY: As above. A shared object only gives its pointer to the host.
unsafe impl Sync for Object {}

impl Drop for Object {
    fn drop(&mut self) {
        release(self.pointer, self.release);
    }
}

impl Fragment {
    /// Returns the object of the host, which stays valid while the core keeps the fragment.
    pub(super) fn pointer(&self) -> *mut c_void {
        self.0.pointer
    }

    /// Returns about how many bytes the object of the host takes.
    pub(super) fn byte_count(&self) -> usize {
        self.0.byte_count
    }

    /// Returns the lines that the object of the host draws.
    pub(super) fn drawn(&self) -> &Arc<Drawn> {
        &self.0.drawn
    }

    /// Returns the links and the boxes of tasks in these lines.
    pub(super) fn touch_targets(&self) -> &TouchTargets {
        &self.0.touch_targets
    }
}

impl FragmentLines for Fragment {
    fn line_starts(&self) -> impl Iterator<Item = LineStart> {
        self.0.drawn.lines.iter().map(|line| LineStart {
            top: line.top,
            text_start: line.text_start,
        })
    }
}

/// Gives an object back to the host.
pub(super) fn release(pointer: *mut c_void, release: RmdReleaseCallback) {
    let Some(release) = release.filter(|_| !pointer.is_null()) else {
        return;
    };
    // SAFETY: The object came from the host together with `release`, nothing uses it after this
    // call, and the host promises that `release` takes it on any thread.
    unsafe { release(pointer) };
}

/// The callbacks that lay out elements, without a missing one that every layout needs.
#[derive(Clone, Copy)]
pub(super) struct LayoutFunctions {
    context: *mut c_void,
    sources: unsafe extern "C" fn(
        *mut c_void,
        *const RmdElementRequest,
        RmdSimplification,
        *mut RmdTextSources,
    ) -> bool,
    make_fragment:
        unsafe extern "C" fn(*mut c_void, *const RmdLaidOutElement, *mut usize) -> *mut c_void,
    should_continue: RmdShouldContinueCallback,
    release: RmdReleaseCallback,
    text: TextFunctions,
    sized_font: RmdSizedFontCallback,
    splits_ligature: RmdSplitsLigatureCallback,
}

impl LayoutFunctions {
    /// Returns the callbacks, or `None` without one that every layout needs.
    pub(super) fn new(callbacks: &RmdLayoutCallbacks) -> Option<Self> {
        Some(Self {
            context: callbacks.context,
            sources: callbacks.sources?,
            make_fragment: callbacks.make_fragment?,
            should_continue: callbacks.should_continue,
            release: callbacks.release,
            text: TextFunctions::new(
                callbacks.context,
                callbacks.font,
                callbacks.formula_fonts,
                callbacks.image_size,
                callbacks.bullet_bounds,
            )?,
            sized_font: callbacks.sized_font,
            splits_ligature: callbacks.splits_ligature,
        })
    }
}

/// The callbacks of a document, without a missing one that every document needs.
#[derive(Clone, Copy)]
pub(super) struct DocumentFunctions {
    pub(super) layout: LayoutFunctions,
    estimated_image_size: RmdEstimatedImageSizeCallback,
    code_view: RmdCodeViewCallback,
    appearance: RmdAppearanceCallback,
}

impl DocumentFunctions {
    /// Returns the callbacks, or `None` without one that every document needs.
    pub(super) fn new(callbacks: &RmdDocumentCallbacks) -> Option<Self> {
        Some(Self {
            layout: LayoutFunctions::new(&callbacks.layout)?,
            estimated_image_size: callbacks.estimated_image_size,
            code_view: callbacks.code_view,
            appearance: callbacks.appearance,
        })
    }
}

/// What the app draws in a document itself.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct DrawnByApp {
    /// Whether views of the app show any code blocks.
    pub(super) code: bool,
    /// Whether the host gives images boxes, also in the cells of tables.
    pub(super) images: bool,
}

/// The host behind its callbacks, for one call that lays out or for one run of a job.
pub(super) struct Platform<'a> {
    functions: LayoutFunctions,
    /// The callbacks of a document, or `None` for a job.
    document: Option<DocumentFunctions>,
    drawn_by_app: DrawnByApp,
    /// The styles of the document, or that of the job.
    styles: &'a [RmdDocumentStyle],
    /// Whether `should_continue` returned false.
    has_stopped: bool,
    layout: Callbacks,
    /// What the latest sources gave, which nothing reads once the host gives others.
    text: Option<TextCallbacks<'a>>,
    /// What the images show in the fragment whose text the core builds again, or `None` to ask the
    /// host about each image.
    shown_images: Option<ShownImages>,
    /// Whether the latest sources give images boxes.
    gives_boxes: bool,
    code_colors: Vec<CodeColor>,
    /// The measures that the rows of a table lie in, in the form that the host reads.
    table: Option<RmdTableMeasures>,
    /// The selection with an end in the document, which keeps the lines of the element there.
    selection: Option<HeldSelection<Drawn>>,
}

impl<'a> Platform<'a> {
    /// Returns the host of a job.
    pub(super) fn of_job(
        functions: LayoutFunctions,
        styles: &'a [RmdDocumentStyle],
        drawn_by_app: DrawnByApp,
    ) -> Self {
        Self {
            functions,
            document: None,
            drawn_by_app,
            styles,
            has_stopped: false,
            layout: Callbacks {
                context: functions.context,
                sized_font: functions.sized_font,
                splits_ligature: functions.splits_ligature,
            },
            text: None,
            shown_images: None,
            gives_boxes: false,
            code_colors: Vec::new(),
            table: None,
            selection: None,
        }
    }

    /// Lets a selection keep the lines of the elements that hold its ends.
    pub(super) fn with_selection(mut self, selection: Option<HeldSelection<Drawn>>) -> Self {
        self.selection = selection;
        self
    }

    /// Returns the host of a document.
    pub(super) fn of_document(
        functions: DocumentFunctions,
        styles: &'a [RmdDocumentStyle],
        drawn_by_app: DrawnByApp,
    ) -> Self {
        Self {
            document: Some(functions),
            ..Self::of_job(functions.layout, styles, drawn_by_app)
        }
    }

    /// Gives boxes to the images of an element that have them in its lines on the screen, or asks the
    /// host again without lines there.
    ///
    /// The host can know a picture by now whose place still holds its alternative text, or the other
    /// way round. Offsets in the text that shows would then point to other characters.
    pub(super) fn keep_images_of(&mut self, drawn: Option<&Drawn>, element: &TextElement) {
        self.shown_images = drawn.map(|drawn| {
            let Some(images) = &drawn.images else {
                return ShownImages::AlternativeTexts;
            };
            let records = element.records.iter().enumerate();
            let images_of_text = records.filter(|(_, record)| record.kind == RecordKind::Image);
            let shown = images_of_text.filter_map(|(index, record)| {
                let image = images.binary_search_by_key(&record.start, |(start, _)| *start);
                Some((index, images[image.ok()?].1))
            });
            ShownImages::Boxes(shown.collect())
        });
    }

    /// Returns the measures of a table in the form that the host reads.
    fn table(&mut self, measures: &Arc<TableMeasures>) -> &RmdTableMeasures {
        let known = self.table.take();
        let known = known.filter(|known| Arc::ptr_eq(known.measures(), measures));
        self.table
            .insert(known.unwrap_or_else(|| RmdTableMeasures::new(Arc::clone(measures))))
    }

    /// Returns what a callback is about, where `lent` is the element for as long as it runs.
    fn request(&self, element: &ElementRequest<'_>, lent: &RmdTextElement) -> RmdElementRequest {
        let block = element.block;
        let style = RmdDocumentStyle::find(self.styles, &block.style);
        RmdElementRequest {
            block: block.block,
            version: block.version,
            index: element.index,
            element: lent,
            style: style.map_or(ptr::null_mut(), RmdDocumentStyle::pointer),
            width: block.width - block.card_insets.right(),
            is_quoted_row: block.is_quoted_table(),
            is_in_job: block.is_in_job,
        }
    }
}

impl ElementHost for Platform<'_> {
    type Fragment = Fragment;

    fn sources(
        &mut self,
        element: &ElementRequest<'_>,
        simplification: Simplification,
    ) -> Option<TextSources<'_>> {
        self.text = None;
        let lent = RmdTextElement::from(element.element);
        let request = self.request(element, &lent);
        let mut sources = RmdTextSources::EMPTY;
        // SAFETY: The caller of the export that got the callbacks guarantees that they keep the
        // promises of their types with their context during the call. The request and the sources
        // are valid until the callback returns.
        let has_sources = unsafe {
            (self.functions.sources)(
                self.functions.context,
                &raw const request,
                number(simplification),
                &raw mut sources,
            )
        };
        if !has_sources {
            return None;
        }
        // SAFETY: The callback promises that the state, the style and the colors are null or stay
        // valid until its next call or the end of the run. `text` keeps the state no longer.
        let (fonts, style, colors) = unsafe {
            (
                sources.fonts.as_ref()?,
                sources.style.as_ref()?,
                values(sources.code_colors, sources.code_color_count)?,
            )
        };
        self.code_colors.clear();
        self.code_colors.extend(colors.iter().map(CodeColor::from));
        let functions = self.functions.text;
        self.gives_boxes = match self.shown_images {
            Some(ShownImages::AlternativeTexts) => false,
            Some(ShownImages::Boxes(_)) => true,
            None => sources.shows_images && functions.has_images(),
        };
        let text = self.text.insert(TextCallbacks {
            state: &fonts.state,
            functions,
            shown_images: match &self.shown_images {
                Some(ShownImages::Boxes(records)) => Some(Arc::clone(records)),
                Some(ShownImages::AlternativeTexts) | None => None,
            },
        });
        Some(TextSources {
            fonts: &fonts.state,
            style: style.style(),
            code_colors: &self.code_colors,
            shows_images: self.gives_boxes,
            text,
            layout: &self.layout,
        })
    }

    fn shows_images_in_cells(&self) -> bool {
        self.drawn_by_app.images
    }

    fn row_metrics(&self, row: &ElementRequest<'_>, table: &TableMeasures) -> RowMetrics {
        let style = RmdDocumentStyle::find(self.styles, &row.block.style);
        RowMetrics {
            is_right_to_left: table.columns().is_right_to_left,
            ..style.map_or_else(RowMetrics::default, RmdDocumentStyle::row)
        }
    }

    fn fragment(
        &mut self,
        element: &ElementRequest<'_>,
        table: Option<&Arc<TableMeasures>>,
        laid_out: Option<LaidOutElement>,
        metrics: &FragmentMetrics,
    ) -> Fragment {
        let table = table.map_or(ptr::null(), |table| ptr::from_ref(self.table(table)));
        let id = element.id();
        let selection = self.selection.clone();
        let selection = selection.filter(|selection| selection.has_end_in(id));
        let selected = selection.and_then(|selection| Some((selection, laid_out.clone()?)));
        let mut drawn = Drawn {
            lines: Arc::default(),
            paragraphs: Arc::default(),
            text_length: 0,
            simplification: Simplification::PlainText,
            images: None,
        };
        let mut touch_targets = TouchTargets::default();
        let (mut text, mut fragment) = (ptr::null_mut(), ptr::null_mut());
        if let Some(laid_out) = laid_out {
            touch_targets = TouchTargets::from_layout(&laid_out.text, &laid_out.layout);
            let layout = RmdLayoutFragment::new(laid_out.layout);
            drawn = Drawn {
                lines: Arc::clone(layout.lines()),
                paragraphs: Arc::clone(layout.paragraphs()),
                text_length: laid_out.text.text.len(),
                simplification: laid_out.simplification,
                images: self.gives_boxes.then(|| {
                    let images = laid_out.text.attachments.iter();
                    let size = |image: &Attachment| (image.width, image.height + image.depth);
                    images.map(|image| (image.identity, size(image))).collect()
                }),
            };
            text = Box::into_raw(Box::new(RmdAttributedText::new(laid_out.text)));
            fragment = Box::into_raw(Box::new(layout));
        }
        let lent = RmdTextElement::from(element.element);
        let element = RmdLaidOutElement {
            request: self.request(element, &lent),
            text,
            fragment,
            table,
            metrics: RmdFragmentMetrics::from(metrics),
            simplification: number(drawn.simplification),
        };
        let mut byte_count = 0;
        // SAFETY: The caller of the export that got the callbacks guarantees that they keep the
        // promises of their types with their context during the call. What `element` points to is
        // valid until the callback returns, and the host takes over the text and the fragment.
        let pointer = unsafe {
            (self.functions.make_fragment)(
                self.functions.context,
                &raw const element,
                &raw mut byte_count,
            )
        };
        let drawn = Arc::new(drawn);
        if let Some((selection, lines)) = selected {
            selection.keep(id, &drawn, &Arc::new(lines));
        }
        Fragment(Arc::new(Object {
            pointer,
            release: self.functions.release,
            byte_count,
            drawn,
            touch_targets,
        }))
    }

    fn image_size(
        &mut self,
        element: &Arc<TextElement>,
        image: &ImageRequest,
        text_size: u32,
    ) -> Option<(f64, f64)> {
        let callback = self.document?.estimated_image_size?;
        let element = RmdTextElement::from(element);
        let room = RmdImageRoom::new(image);
        let (mut width, mut height) = (0.0, 0.0);
        // SAFETY: The caller of `rmd_document_layout_create` guarantees that the callback keeps the
        // promises of its type with its context until the document is freed. The element, the room
        // and the outputs are valid until the callback returns.
        let has_size = unsafe {
            callback(
                self.functions.context,
                &raw const element,
                image.record,
                &raw const room,
                text_size,
                &raw mut width,
                &raw mut height,
            )
        };
        has_size.then_some((width, height))
    }

    fn has_code_views(&self) -> bool {
        self.drawn_by_app.code
    }

    fn code_view(&mut self, language: Option<&str>) -> Option<CodeViewKind> {
        let callback = self
            .document?
            .code_view
            .filter(|_| self.drawn_by_app.code)?;
        let bytes = language.map_or(ptr::null(), str::as_ptr);
        // SAFETY: As in `image_size`. The language is readable until the callback returns.
        let kind = unsafe { callback(self.functions.context, bytes, language.map_or(0, str::len)) };
        match kind {
            RMD_CODE_VIEW_WHEN_CLOSED => Some(CodeViewKind::WhenClosed),
            RMD_CODE_VIEW_LIVE => Some(CodeViewKind::Live),
            _ => None,
        }
    }

    fn appearance(&mut self, block: &BlockRequest<'_>) -> u64 {
        let callback = self.document.and_then(|document| document.appearance);
        // SAFETY: As in `image_size`.
        callback.map_or(0, |callback| unsafe {
            callback(self.functions.context, block.block, block.version)
        })
    }

    /// Asks the host, unless it stopped this call already.
    fn should_continue(&mut self) -> bool {
        let callback = self.functions.should_continue.filter(|_| !self.has_stopped);
        let context = self.functions.context;
        // SAFETY: The caller of the export that got the callbacks guarantees that they keep the
        // promises of their types with their context during the call.
        self.has_stopped |= callback.is_some_and(|callback| unsafe { !callback(context) });
        !self.has_stopped
    }
}

impl RmdTextSources {
    const EMPTY: Self = Self {
        fonts: ptr::null(),
        style: ptr::null(),
        code_colors: ptr::null(),
        code_color_count: 0,
        shows_images: false,
    };
}

/// Returns a simplification as the C ABI holds it.
const fn number(simplification: Simplification) -> RmdSimplification {
    match simplification {
        Simplification::None => RMD_SIMPLIFICATION_NONE,
        Simplification::SystemFonts => RMD_SIMPLIFICATION_SYSTEM_FONTS,
        Simplification::PlainText => RMD_SIMPLIFICATION_PLAIN_TEXT,
    }
}

impl From<&FragmentMetrics> for RmdFragmentMetrics {
    fn from(metrics: &FragmentMetrics) -> Self {
        Self {
            height: metrics.height,
            advance: metrics.advance,
            leading_spacing: metrics.leading_spacing,
            ink: metrics.ink.into(),
        }
    }
}
