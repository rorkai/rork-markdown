//! The texts and lines that a selection needs, which the drawing of a document does not keep.

use std::sync::Arc;

use rork_markdown_layout::analysis::BreakIterator;
use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::document::{
    DocumentLayout, FragmentId, KeptTexts, LaidOutText, LineHost, TextLook,
};
use rork_markdown_layout::element_layout::{ElementLayouts, LaidOutElement, Simplification};

use crate::elements::{Elements, Fragment};
use crate::font_state::SystemBreaks;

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
        self.kept.element(place.serial, || {
            let shown = place.fragment.value.as_ref()?;
            let known = self.elements.selected_lines(shown);
            if known.is_some() {
                return known;
            }
            let mut as_shown = self.elements.with_boxes_of(shown, self.layout.element(id)?);
            let mut lines = LineHost(as_shown.as_mut().unwrap_or(self.elements));
            let mut layouts = ElementLayouts::new(&mut lines);
            self.layout.lay_out_again(id, &mut layouts)?.map(Arc::new)
        })
    }

    fn text(&mut self, id: FragmentId) -> Option<Arc<BlockText>> {
        let element = self.layout.element(id)?;
        let place = self.layout.fragment(id);
        let shown = place
            .as_ref()
            .and_then(|place| place.fragment.value.as_ref());
        let look = TextLook {
            width: self.layout.width(),
            style: self.elements.document_style(),
            fragment: place.as_ref().map(|place| place.serial),
        };
        self.kept.text(element, look.clone(), || {
            let simplification = shown.map_or(Simplification::None, |shown| shown.simplification);
            let mut as_shown = shown.and_then(|shown| self.elements.with_boxes_of(shown, element));
            let mut layouts = ElementLayouts::new(as_shown.as_mut().unwrap_or(self.elements));
            layouts.text(element, &look.style, look.width, simplification)
        })
    }

    fn break_iterator(&self) -> Option<Arc<dyn BreakIterator>> {
        Some(Arc::new(SystemBreaks))
    }
}
