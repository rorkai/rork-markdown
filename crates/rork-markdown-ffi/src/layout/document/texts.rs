//! The texts and the lines of a document that the core builds again for a selection.

use std::slice;
use std::sync::Arc;

use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::document::{
    DocumentLayout, FragmentId, KeptTexts, LaidOutText, LineHost, TextLook, TouchedText,
};
use rork_markdown_layout::element_layout::{ElementLayouts, LaidOutElement, Simplification};

use super::super::host::{Drawn, Fragment, Platform};
use super::super::selection_lines::SelectionLines;

/// The texts of a document for a copy, which needs no lines.
pub(super) struct CopiedTexts<'a> {
    pub(super) layout: &'a DocumentLayout<Fragment>,
    pub(super) platform: Platform<'a>,
}

impl LaidOutText for CopiedTexts<'_> {
    fn laid_out(&mut self, _: FragmentId) -> Option<Arc<LaidOutElement>> {
        None
    }

    fn text(&mut self, id: FragmentId) -> Option<Arc<BlockText>> {
        let look = look(self.layout, id)?;
        build(self.layout, &mut self.platform, id, &look).map(Arc::new)
    }
}

/// The texts and the lines of a document for a question about a selection, which are kept for the
/// next one.
///
/// Text whose lines the document let go of counts as not laid out, because the host draws nothing
/// there.
pub(super) struct SelectedTexts<'a> {
    pub(super) layout: &'a DocumentLayout<Fragment>,
    pub(super) platform: Platform<'a>,
    pub(super) kept: &'a mut KeptTexts,
    /// The lines that the latest layouts left for the selection.
    pub(super) lines: Option<&'a SelectionLines>,
}

impl LaidOutText for SelectedTexts<'_> {
    fn laid_out(&mut self, id: FragmentId) -> Option<Arc<LaidOutElement>> {
        let place = self.layout.fragment(id)?;
        let shown = place.fragment.value.as_ref()?;
        let element = self.layout.element(id)?;
        self.kept.element(place.serial, || {
            let known = self.lines.and_then(|lines| lines.of(shown.drawn()));
            if known.is_some() {
                return known;
            }
            self.platform
                .keep_images_of(Some(&**shown.drawn()), element);
            let mut lines = LineHost(&mut self.platform);
            let mut layouts = ElementLayouts::new(&mut lines);
            self.layout.lay_out_again(id, &mut layouts)?.map(Arc::new)
        })
    }

    fn text(&mut self, id: FragmentId) -> Option<Arc<BlockText>> {
        let element = self.layout.element(id)?;
        let look = look(self.layout, id)?;
        self.kept.text(element, look.clone(), || {
            build(self.layout, &mut self.platform, id, &look)
        })
    }
}

impl SelectedTexts<'_> {
    /// Lays out the element that a finger landed on as the reader saw it then, where `drawn` holds its
    /// lines.
    pub(super) fn earlier(
        platform: &mut Platform<'_>,
        touched: &TouchedText,
        drawn: Option<&Drawn>,
    ) -> Option<LaidOutElement> {
        platform.keep_images_of(drawn, touched.element());
        let mut lines = LineHost(platform);
        touched.lay_out(&mut ElementLayouts::new(&mut lines))
    }
}

/// Returns what decides on the text of an element as the document shows it.
fn look(layout: &DocumentLayout<Fragment>, id: FragmentId) -> Option<TextLook> {
    let block = layout.block(id.block)?;
    Some(TextLook {
        width: block.fragments_width.unwrap_or(layout.width()),
        style: Arc::clone(layout.style_of_block(&block)),
        fragment: layout.fragment(id).map(|place| place.serial),
    })
}

/// Builds the text of an element as the document shows it.
fn build(
    layout: &DocumentLayout<Fragment>,
    platform: &mut Platform<'_>,
    id: FragmentId,
    look: &TextLook,
) -> Option<BlockText> {
    let element = layout.element(id)?;
    let place = layout.fragment(id);
    let shown = place.and_then(|place| place.fragment.value.as_ref());
    let shown = shown.map(|shown| &**shown.drawn());
    platform.keep_images_of(shown, element);
    let simplifications = match shown {
        Some(shown) => slice::from_ref(&shown.simplification),
        None => &[
            Simplification::None,
            Simplification::SystemFonts,
            Simplification::PlainText,
        ],
    };
    let mut layouts = ElementLayouts::new(platform);
    let mut texts = simplifications.iter();
    texts.find_map(|&simplification| {
        layouts.text_at(id, element, &look.style, look.width, simplification)
    })
}
