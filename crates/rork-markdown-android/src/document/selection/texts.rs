//! The texts and lines that a selection needs, which the drawing of a document does not keep.

use std::any::Any;
use std::sync::Arc;

use rork_markdown_layout::analysis::BreakIterator;
use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::document::{
    DocumentLayout, DocumentStyle, ElementRequest, FragmentId, FragmentMetrics, LaidOutText,
};
use rork_markdown_layout::element_layout::{
    ElementHost, ElementLayouts, LaidOutElement, Simplification, TextSources,
};
use rork_markdown_layout::fragment::RowMetrics;
use rork_markdown_layout::table::TableMeasures;

use crate::elements::{Elements, Fragment};
use crate::font_state::SystemBreaks;

/// How many texts stay that no line was asked for, such as those of the ends of a selection that
/// scrolled away.
const MOST_TEXTS: usize = 4;

/// What a selection asked for last, which a finger asks for again as it moves.
#[derive(Default)]
pub struct KeptTexts {
    /// The elements with their lines by the serial numbers of their fragments, and the number of
    /// the frame that needed each one last.
    elements: Vec<(u64, u64, Arc<LaidOutElement>)>,
    /// The texts of elements, from the one that was asked for last.
    ///
    /// The text of an element with images also depends on which of them have boxes, so it belongs to
    /// the fragment with this serial number.
    texts: Vec<(Arc<TextElement>, Option<u64>, Arc<BlockText>)>,
    /// The width and the style of the document that `texts` belong to, which decide how many
    /// markers have room in the first line of an item that starts with further lists.
    look: Option<(f64, Arc<DocumentStyle>)>,
    frame: u64,
}

impl KeptTexts {
    /// Lets go of the elements that the frame before this one did not need.
    pub fn start_frame(&mut self) {
        self.frame += 1;
        let earliest = self.frame.saturating_sub(1);
        self.elements.retain(|(_, frame, _)| *frame >= earliest);
    }

    /// Lets go of the texts of another width or style.
    fn take_look(&mut self, width: f64, style: &Arc<DocumentStyle>) {
        let is_same = self.look.as_ref().is_some_and(|(kept_width, kept_style)| {
            kept_width.total_cmp(&width).is_eq() && Arc::ptr_eq(kept_style, style)
        });
        if !is_same {
            self.texts.clear();
            self.look = Some((width, Arc::clone(style)));
        }
    }
}

/// The texts of a document for one question about a selection.
pub struct SelectedTexts<'a> {
    layout: &'a DocumentLayout<Fragment>,
    elements: &'a mut Elements,
    kept: &'a mut KeptTexts,
}

impl<'a> SelectedTexts<'a> {
    pub fn new(
        layout: &'a DocumentLayout<Fragment>,
        elements: &'a mut Elements,
        kept: &'a mut KeptTexts,
    ) -> Self {
        Self {
            layout,
            elements,
            kept,
        }
    }

    /// Returns the lines of an element without another layout, or `None` when it was laid out too
    /// long ago.
    pub fn recent(&self, id: FragmentId) -> Option<Arc<LaidOutElement>> {
        self.elements.recent(self.layout.element(id)?)
    }
}

impl LaidOutText for SelectedTexts<'_> {
    fn laid_out(&mut self, id: FragmentId) -> Option<Arc<LaidOutElement>> {
        let place = self.layout.fragment(id)?;
        let serial = place.serial;
        let frame = self.kept.frame;
        let mut kept = self.kept.elements.iter_mut();
        if let Some((_, last_frame, element)) = kept.find(|(kept, ..)| *kept == serial) {
            *last_frame = frame;
            return Some(Arc::clone(element));
        }
        let shown = place.fragment.value.as_ref()?;
        let mut as_shown = self.elements.with_boxes_of(shown, self.layout.element(id)?);
        let mut lines = Lines(as_shown.as_mut().unwrap_or(self.elements));
        let mut layouts = ElementLayouts::new(&mut lines);
        let element = Arc::new(self.layout.lay_out_again(id, &mut layouts)??);
        self.kept
            .elements
            .push((serial, frame, Arc::clone(&element)));
        Some(element)
    }

    fn text(&mut self, id: FragmentId) -> Option<Arc<BlockText>> {
        let element = self.layout.element(id)?;
        let place = self.layout.fragment(id);
        let shown = place
            .as_ref()
            .and_then(|place| place.fragment.value.as_ref());
        let serial = place.as_ref().filter(|_| element.has_images);
        let serial = serial.map(|place| place.serial);
        let style = self.elements.document_style();
        let width = self.layout.width();
        self.kept.take_look(width, &style);
        let kept = &mut self.kept.texts;
        let index = kept.iter().position(|(kept, kept_serial, _)| {
            Arc::ptr_eq(kept, element) && *kept_serial == serial
        });
        if let Some(index) = index {
            kept[..=index].rotate_right(1);
            return Some(Arc::clone(&kept[0].2));
        }
        let simplification = shown.map_or(Simplification::None, |shown| shown.simplification);
        let mut as_shown = shown.and_then(|shown| self.elements.with_boxes_of(shown, element));
        let mut layouts = ElementLayouts::new(as_shown.as_mut().unwrap_or(self.elements));
        let text = layouts.text(element, &style, width, simplification)?;
        let text = Arc::new(text);
        kept.truncate(MOST_TEXTS - 1);
        kept.insert(0, (Arc::clone(element), serial, Arc::clone(&text)));
        Some(text)
    }

    fn break_iterator(&self) -> Option<Arc<dyn BreakIterator>> {
        Some(Arc::new(SystemBreaks))
    }
}

/// Lays out elements as a document does, and keeps their lines in place of a drawing.
struct Lines<'a>(&'a mut Elements);

impl ElementHost for Lines<'_> {
    type Fragment = Option<LaidOutElement>;

    fn sources(
        &mut self,
        element: &ElementRequest<'_>,
        simplification: Simplification,
    ) -> Option<TextSources<'_>> {
        self.0.sources(element, simplification)
    }

    fn shows_images_in_cells(&self) -> bool {
        self.0.shows_images_in_cells()
    }

    fn row_metrics(&self, row: &ElementRequest<'_>, table: &TableMeasures) -> RowMetrics {
        self.0.row_metrics(row, table)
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

    fn ends_layout(panic: &(dyn Any + Send)) -> bool {
        Elements::ends_layout(panic)
    }
}
