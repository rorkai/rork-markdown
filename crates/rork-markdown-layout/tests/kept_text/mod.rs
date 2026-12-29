//! Gives the texts of a document that the platform of [`written_platform`](crate::written_platform)
//! laid out.

use std::sync::Arc;

use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::document::{DocumentLayout, FragmentId, LaidOutText};
use rork_markdown_layout::element_layout::{ElementLayouts, LaidOutElement, Simplification};

use crate::written_platform::{Platform, Shown, document_style};

/// The texts that the platform keeps with the fragments.
pub struct KeptText<'a>(pub &'a DocumentLayout<Shown>);

impl LaidOutText for KeptText<'_> {
    fn laid_out(&mut self, element: FragmentId) -> Option<Arc<LaidOutElement>> {
        self.0.fragment(element)?.fragment.value.0.clone()
    }

    fn text(&mut self, element: FragmentId) -> Option<Arc<BlockText>> {
        let element = &self.0.fragment(element)?.fragment.element;
        let mut platform = Platform::new(None).ok()?;
        let mut layouts = ElementLayouts::new(&mut platform);
        let style = document_style();
        let text = layouts.text(element, &style, self.0.width(), Simplification::None)?;
        Some(Arc::new(text))
    }
}
