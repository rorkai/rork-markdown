//! The texts and lines that a selection needs again and again, which the drawing of a document does
//! not keep.

use std::any::Any;
use std::sync::Arc;

use super::{BlockRequest, CodeViewKind, DocumentStyle, ElementRequest, FragmentMetrics};
use crate::block_text::{BlockText, ImageRequest};
use crate::content::TextElement;
use crate::element_layout::{ElementHost, LaidOutElement, Simplification, TextSources};
use crate::font_state::CellPlacement;
use crate::fragment::RowMetrics;
use crate::table::TableMeasures;

/// How many elements stay with their lines. A screen shows fewer.
const MOST_ELEMENTS: usize = 128;

/// How many UTF-16 code units the elements that stay can have together. Their lines take about 20
/// bytes for each, and a screen shows far fewer.
const MOST_UNITS: usize = 100_000;

/// How many elements stay whatever their length, so that two long paragraphs on one screen do not
/// drive each other out.
const LEAST_ELEMENTS: usize = 8;

/// How many texts stay that no line was asked for, such as those of the ends of a selection that
/// scrolled away.
const MOST_TEXTS: usize = 4;

/// Keeps what the latest questions about a selection needed, which a moving finger asks for again.
///
/// A host that draws elements without keeping their lines lays an element out again to answer such a
/// question. It keeps the result here for as long as there is a selection.
#[derive(Debug, Default)]
pub struct KeptTexts {
    /// From the element that was asked for last.
    elements: Vec<KeptElement>,
    /// From the text that was asked for last.
    texts: Vec<KeptText>,
    frame: u64,
}

#[derive(Debug)]
struct KeptElement {
    serial: u64,
    /// The frame that needed the element last.
    frame: u64,
    element: Arc<LaidOutElement>,
}

#[derive(Debug)]
struct KeptText {
    element: Arc<TextElement>,
    look: TextLook,
    text: Arc<BlockText>,
}

/// What the text of an element depends on besides the element.
///
/// The width and the style decide how many markers have room in the first line of an item that
/// starts with further lists.
#[derive(Clone, Debug)]
pub struct TextLook {
    /// The width of the block.
    pub width: f64,
    /// The style of the block.
    pub style: Arc<DocumentStyle>,
    /// The serial number of the fragment that shows the element, or `None` for an element that is not
    /// laid out. A fragment decides which of its images have boxes and how much of the style its
    /// text gives up.
    pub fragment: Option<u64>,
}

impl PartialEq for TextLook {
    fn eq(&self, other: &Self) -> bool {
        self.width.total_cmp(&other.width).is_eq()
            && Arc::ptr_eq(&self.style, &other.style)
            && self.fragment == other.fragment
    }
}

impl KeptTexts {
    /// Lets go of the elements that the frame before this one did not need.
    pub fn start_frame(&mut self) {
        self.frame += 1;
        let earliest = self.frame.saturating_sub(1);
        self.elements.retain(|kept| kept.frame >= earliest);
    }

    /// Returns the lines of the fragment with a serial number, and lays them out when they are not
    /// kept.
    pub fn element(
        &mut self,
        serial: u64,
        lay_out: impl FnOnce() -> Option<Arc<LaidOutElement>>,
    ) -> Option<Arc<LaidOutElement>> {
        let index = self.elements.iter().position(|kept| kept.serial == serial);
        if let Some(index) = index {
            self.elements[..=index].rotate_right(1);
            self.elements[0].frame = self.frame;
        } else {
            let element = lay_out()?;
            let frame = self.frame;
            self.elements.insert(
                0,
                KeptElement {
                    serial,
                    frame,
                    element,
                },
            );
            self.drop_elements_past_the_limits();
        }
        Some(Arc::clone(&self.elements[0].element))
    }

    fn drop_elements_past_the_limits(&mut self) {
        let mut units = 0;
        let mut count = 0;
        self.elements.retain(|kept| {
            units += kept.element.text.text.len();
            count += 1;
            count <= LEAST_ELEMENTS || (count <= MOST_ELEMENTS && units <= MOST_UNITS)
        });
    }

    /// Returns the text of an element, and builds it when it is not kept.
    pub fn text(
        &mut self,
        element: &Arc<TextElement>,
        look: TextLook,
        build: impl FnOnce() -> Option<BlockText>,
    ) -> Option<Arc<BlockText>> {
        let index = self
            .texts
            .iter()
            .position(|kept| Arc::ptr_eq(&kept.element, element) && kept.look == look);
        if let Some(index) = index {
            self.texts[..=index].rotate_right(1);
        } else {
            let text = Arc::new(build()?);
            let element = Arc::clone(element);
            self.texts.truncate(MOST_TEXTS - 1);
            self.texts.insert(
                0,
                KeptText {
                    element,
                    look,
                    text,
                },
            );
        }
        Some(Arc::clone(&self.texts[0].text))
    }
}

/// A platform that gives the lines of an element in place of what the document keeps for it.
///
/// [`lay_out_again`](super::DocumentLayout::lay_out_again) with this platform returns the lines that
/// the element shows.
#[derive(Debug)]
pub struct LineHost<'a, H>(pub &'a mut H);

impl<H: ElementHost> ElementHost for LineHost<'_, H> {
    type Fragment = Option<LaidOutElement>;

    fn sources(
        &mut self,
        element: &ElementRequest<'_>,
        simplification: Simplification,
    ) -> Option<TextSources<'_>> {
        self.0.sources(element, simplification)
    }

    fn row_metrics(&self, row: &ElementRequest<'_>, table: &TableMeasures) -> RowMetrics {
        self.0.row_metrics(row, table)
    }

    fn cell_places(
        &mut self,
        row: &ElementRequest<'_>,
        table: &TableMeasures,
    ) -> Option<Arc<[CellPlacement]>> {
        self.0.cell_places(row, table)
    }

    fn fragment(
        &mut self,
        _: &ElementRequest<'_>,
        _: Option<&Arc<TableMeasures>>,
        laid_out: Option<LaidOutElement>,
        _: &FragmentMetrics,
    ) -> Self::Fragment {
        laid_out
    }

    fn image_size(
        &mut self,
        element: &Arc<TextElement>,
        image: &ImageRequest,
        text_size: u32,
    ) -> Option<(f64, f64)> {
        self.0.image_size(element, image, text_size)
    }

    fn shows_images_in_cells(&self) -> bool {
        self.0.shows_images_in_cells()
    }

    fn has_code_views(&self) -> bool {
        self.0.has_code_views()
    }

    fn code_view(&mut self, language: Option<&str>) -> Option<CodeViewKind> {
        self.0.code_view(language)
    }

    fn appearance(&mut self, block: &BlockRequest<'_>) -> u64 {
        self.0.appearance(block)
    }

    fn should_continue(&mut self) -> bool {
        self.0.should_continue()
    }

    fn ends_layout(panic: &(dyn Any + Send)) -> bool {
        H::ends_layout(panic)
    }
}
