//! What a selection needs from a document.

use std::cmp::Ordering;

use rork_markdown_layout::document::{CopiedText, DocumentText, TextPosition, TextSelection};

use super::RmdDocumentLayout;
use super::texts::CopiedTexts;
use crate::{Function, RMD_POISONED, RMD_RECURSIVE_CALL, RmdStatus};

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
            let mut texts = CopiedTexts {
                layout: &state.layout,
                platform: state.platform(),
            };
            DocumentText::new(&state.layout, &[], &mut texts).copied(selection)
        })
    }
}
