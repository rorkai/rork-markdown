//! The text of a selection for the clipboard.

use std::cmp::Ordering;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::RecordKind;

use super::{DocumentLayout, DocumentText, FragmentId, TextPosition, TextSelection};
use crate::block_text::BlockText;
use crate::content::TextElement;
use crate::excerpt::{self, SelectedText};

/// The selected part of a document, which a host writes in the forms that the clipboard takes.
///
/// It keeps the text of its moment, also after the document changed.
#[derive(Clone, Debug, Default)]
pub struct CopiedText {
    elements: Vec<CopiedElement>,
    /// Whether the selection goes on in another document.
    goes_on: bool,
}

/// An element that a selection reaches.
#[derive(Clone, Debug)]
struct CopiedElement {
    part: u64,
    is_marker: bool,
    element: Arc<TextElement>,
    /// The first element of a table or of a block of code, whose header row or language the others
    /// need, unless this is that element.
    first: Option<Arc<TextElement>>,
    text: Arc<BlockText>,
    range: Range<u32>,
}

impl CopiedText {
    /// Returns the selection as [plain text](excerpt::plain_text).
    #[must_use]
    pub fn plain_text(&self) -> String {
        self.plain_text_that_goes_on(self.goes_on)
    }

    pub(crate) fn plain_text_that_goes_on(&self, goes_on: bool) -> String {
        excerpt::plain_text(&self.selection(), goes_on)
    }

    /// Returns the selection as [Markdown](excerpt::markdown), which is empty without text.
    #[must_use]
    pub fn markdown(&self) -> String {
        self.markdown_that_goes_on(self.goes_on)
    }

    pub(crate) fn markdown_that_goes_on(&self, goes_on: bool) -> String {
        excerpt::source_range(&self.selection()).map_or_else(String::new, |range| {
            excerpt::markdown(&self.selected_elements(), &range, goes_on)
        })
    }

    /// Returns the selection as [HTML](excerpt::html), or `None` when it has no formatting.
    #[must_use]
    pub fn html(&self) -> Option<String> {
        self.html_that_goes_on(self.goes_on)
    }

    pub(crate) fn html_that_goes_on(&self, goes_on: bool) -> Option<String> {
        let range = excerpt::source_range(&self.selection())?;
        excerpt::html(&self.selected_elements(), &range, goes_on)
    }

    /// Returns whether the selection holds any text.
    pub(crate) fn has_text(&self) -> bool {
        self.elements.iter().any(|copied| !copied.range.is_empty())
    }

    /// Returns the kinds of the first and of the last selected block of the document.
    pub(crate) fn outer_blocks(&self) -> [Option<RecordKind>; 2] {
        let elements = self.selected_elements();
        [elements.first(), elements.last()].map(|element| {
            let element = element?;
            let mut records = element.card_containers.iter().chain(&element.records);
            records.next().map(|record| record.kind)
        })
    }

    fn selection(&self) -> Vec<SelectedText<'_>> {
        self.elements
            .iter()
            .map(|copied| SelectedText {
                part: copied.part,
                is_marker: copied.is_marker,
                element: &copied.element,
                text: &copied.text,
                range: copied.range.clone(),
            })
            .collect()
    }

    /// Returns the elements with selected text, where the first element of each table and block of
    /// code comes before the others.
    fn selected_elements(&self) -> Vec<&TextElement> {
        let mut elements: Vec<&TextElement> = Vec::new();
        for copied in self
            .elements
            .iter()
            .filter(|copied| !copied.range.is_empty())
        {
            let is_new = elements
                .last()
                .is_none_or(|above| above.block != copied.element.block);
            let first = copied.first.as_deref().filter(|_| is_new);
            elements.extend(first);
            elements.push(&copied.element);
        }
        elements
    }
}

impl<T> DocumentText<'_, T> {
    /// Takes the text of a selection for the clipboard, which needs no lines.
    ///
    /// A selection inside a single block pastes into a line, so it leaves out what stands around its
    /// text, such as the marks of a heading or a quote. When the selection goes on in another
    /// document, a single block keeps them, as each block of a selection of several blocks does. The
    /// document `> Later` between two others is therefore copied as `> Later`, and `## Plan` has
    /// HTML with a heading.
    ///
    /// The copy is empty when the document no longer has an end that lies inside it.
    pub fn copied(&mut self, selection: &TextSelection) -> CopiedText {
        let mut elements = Vec::new();
        let order = |range: &Range<TextPosition>| {
            let order = self.document.position_order(range.start, range.end);
            order == Some(Ordering::Less)
        };
        let Some(range) = self.selected_range(selection).filter(order) else {
            return CopiedText::default();
        };
        let mut next = Some(range.start.fragment);
        while let Some(id) = next {
            if let Some(text) = self.texts.text(id)
                && let Some(element) = self.document.element(id)
            {
                let end = u32::try_from(text.text.len()).unwrap_or(u32::MAX);
                let start = if id == range.start.fragment {
                    range.start.offset
                } else {
                    0
                };
                let end = if id == range.end.fragment {
                    range.end.offset.min(end)
                } else {
                    end
                };
                elements.push(CopiedElement {
                    part: id.block,
                    is_marker: self.document.is_marker(id),
                    element: Arc::clone(element),
                    first: self.document.first_element(id).cloned(),
                    text,
                    range: start.min(end)..end,
                });
            }
            next = Some(id)
                .filter(|&id| id != range.end.fragment)
                .and_then(|id| self.document.element_beside(Some(id), true));
        }
        CopiedText {
            elements,
            goes_on: selection.goes_on(),
        }
    }
}

impl<T> DocumentLayout<T> {
    /// Returns the element that a fragment shows, or the latest text of one that is not laid out, or
    /// `None` when the document no longer has it.
    #[must_use]
    pub fn element(&self, id: FragmentId) -> Option<&Arc<TextElement>> {
        let block = &self.blocks[self.index_of_version(id.block, id.version)?];
        let position = id.element.checked_sub(block.first_fragment);
        let placed = position.and_then(|position| block.fragments.get(position));
        placed.map_or_else(
            || block.elements.items().get(id.element),
            |placed| Some(&placed.fragment.element),
        )
    }

    /// Returns the first element of the table or the block of code that an element belongs to, which
    /// holds the header row or the language, or `None` for the first element itself and for any other
    /// block.
    fn first_element(&self, id: FragmentId) -> Option<&Arc<TextElement>> {
        let root = self.element(id)?.records.first()?.kind;
        let is_shared = matches!(root, RecordKind::Table | RecordKind::Code) && id.element > 0;
        self.element(FragmentId { element: 0, ..id })
            .filter(|_| is_shared)
    }
}
