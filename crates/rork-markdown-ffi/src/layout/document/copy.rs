//! What a selection needs from a document.

use std::cmp::Ordering;
use std::slice;
use std::sync::Arc;

use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::document::{
    CopiedText, DocumentLayout, DocumentText, FragmentId, LaidOutText, TextPosition, TextSelection,
};
use rork_markdown_layout::element_layout::{ElementLayouts, LaidOutElement, Simplification};

use super::super::host::{Fragment, Platform};
use super::RmdDocumentLayout;
use crate::{Function, RMD_POISONED, RMD_RECURSIVE_CALL, RmdStatus};

/// The texts of a document for a copy, which needs no lines.
struct Texts<'a> {
    layout: &'a DocumentLayout<Fragment>,
    platform: Platform<'a>,
}

impl LaidOutText for Texts<'_> {
    fn laid_out(&mut self, _: FragmentId) -> Option<Arc<LaidOutElement>> {
        None
    }

    fn text(&mut self, id: FragmentId) -> Option<Arc<BlockText>> {
        let element = self.layout.element(id)?;
        let block = self.layout.block(id.block)?;
        let style = self.layout.style_of_block(&block);
        let width = block.fragments_width.unwrap_or(self.layout.width());
        let place = self.layout.fragment(id);
        let shown = place.and_then(|place| place.fragment.value.as_ref());
        self.platform.keep_images_of(shown, element);
        let simplifications = match shown {
            Some(shown) => slice::from_ref(&shown.drawn().simplification),
            None => &[
                Simplification::None,
                Simplification::SystemFonts,
                Simplification::PlainText,
            ],
        };
        let mut layouts = ElementLayouts::new(&mut self.platform);
        let mut texts = simplifications.iter();
        texts
            .find_map(|&simplification| layouts.text_at(id, element, style, width, simplification))
            .map(Arc::new)
    }
}

impl RmdDocumentLayout {
    /// Returns the order of two places in the text, or `None` when the document no longer has one of
    /// them.
    ///
    /// The call fails while another one on the document runs and after a panic.
    pub(in crate::layout) fn position_order(
        &self,
        first: TextPosition,
        second: TextPosition,
    ) -> Result<Option<Ordering>, RmdStatus> {
        if self.is_poisoned.get() {
            return Err(RMD_POISONED);
        }
        let state = self.state.try_borrow().map_err(|_| RMD_RECURSIVE_CALL)?;
        Ok(state.layout.position_order(first, second))
    }

    /// Takes the text of a selection for the clipboard.
    pub(in crate::layout) fn copied(
        &self,
        function: Function,
        selection: &TextSelection,
    ) -> Result<CopiedText, RmdStatus> {
        self.ask(function, |state| {
            let mut texts = Texts {
                layout: &state.layout,
                platform: state.platform(),
            };
            DocumentText::new(&state.layout, &[], &mut texts).copied(selection)
        })
    }
}
