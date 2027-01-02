//! The text of a selection for the clipboard.

use std::cmp::Ordering;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use rork_markdown_core::{Record, RecordKind};

use super::block::Block;
use super::text::length;
use super::{DocumentLayout, DocumentText, FragmentId, TextPosition, TextSelection};
use crate::block_text::BlockText;
use crate::content::TextElement;
use crate::excerpt::{self, SelectedText};

/// The selected part of a document, which a host writes in the forms that the clipboard takes.
///
/// It keeps the text of its moment, also after the document changed. Taking a selection costs little
/// beside writing it, because most elements that are selected whole build their text only then.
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
    /// The text as the document shows it with the selected part of it. Without one,
    /// [`selected`](Self::selected) builds the text of an element that is selected whole.
    selected: OnceLock<SelectedPart>,
}

/// The text of an element with the part of it that is selected.
#[derive(Clone, Debug, Default)]
struct SelectedPart {
    text: Arc<BlockText>,
    range: Range<u32>,
}

impl CopiedElement {
    /// Returns the text with its selected part, and builds it for an element that is selected whole.
    fn selected(&self) -> &SelectedPart {
        self.selected.get_or_init(|| {
            let text = BlockText::without_fonts(&self.element).unwrap_or_default();
            let range = 0..length(&text);
            SelectedPart {
                text: Arc::new(text),
                range,
            }
        })
    }

    fn selected_text(&self) -> SelectedText<'_> {
        let selected = self.selected();
        SelectedText {
            part: self.part,
            is_marker: self.is_marker,
            element: &self.element,
            text: &selected.text,
            range: selected.range.clone(),
        }
    }
}

impl CopiedText {
    /// Returns whether the selection holds any text, which one of a thematic break or of empty code
    /// does not.
    ///
    /// Without text there is nothing to copy, so the selection is empty in every form, unless it goes
    /// on in another document. The answer costs little, because the search ends at the first text.
    #[must_use]
    pub fn has_text(&self) -> bool {
        let mut elements = self.elements.iter();
        elements.any(|copied| copied.selected_text().has_text())
    }

    /// Returns the selection as [plain text](excerpt::plain_text).
    #[must_use]
    pub fn plain_text(&self) -> String {
        if self.holds_nothing() {
            return String::new();
        }
        self.plain_text_that_goes_on(self.goes_on)
    }

    pub(crate) fn plain_text_that_goes_on(&self, goes_on: bool) -> String {
        excerpt::plain_text(&self.selection(), goes_on)
    }

    /// Returns the selection as [Markdown](excerpt::markdown), which is empty without text.
    #[must_use]
    pub fn markdown(&self) -> String {
        if self.holds_nothing() {
            return String::new();
        }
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
        if self.holds_nothing() {
            return None;
        }
        self.html_that_goes_on(self.goes_on)
    }

    pub(crate) fn html_that_goes_on(&self, goes_on: bool) -> Option<String> {
        let range = excerpt::source_range(&self.selection())?;
        excerpt::html(&self.selected_elements(), &range, goes_on)
    }

    fn holds_nothing(&self) -> bool {
        !self.goes_on && !self.has_text()
    }

    /// Returns whether the selection holds a part of any element, which can also be a thematic break
    /// or empty code.
    pub(crate) fn holds_part(&self) -> bool {
        self.elements
            .iter()
            .any(|copied| !copied.selected().range.is_empty())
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
            .map(CopiedElement::selected_text)
            .collect()
    }

    /// Returns the elements with selected text, where the first element of each table and block of
    /// code comes before the others.
    fn selected_elements(&self) -> Vec<&TextElement> {
        let mut elements: Vec<&TextElement> = Vec::new();
        for copied in self
            .elements
            .iter()
            .filter(|copied| !copied.selected().range.is_empty())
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
        CopiedText {
            elements: self.copied_elements(selection).collect(),
            goes_on: selection.goes_on(),
        }
    }

    /// Returns what [`CopiedText::has_text`] tells about a copy of a selection, without the copy.
    ///
    /// It looks at no element after the first text, so it also fits a selection that moves with a
    /// finger.
    pub fn has_text_to_copy(&mut self, selection: &TextSelection) -> bool {
        let mut elements = self.copied_elements(selection);
        elements.any(|copied| copied.selected_text().has_text())
    }

    /// Returns whether the [plain text](CopiedText::plain_text) of a copy of a selection has at most
    /// `length` UTF-16 code units.
    ///
    /// It looks at no element after the one that exceeds the length, so the answer costs little for a
    /// long document, unless a single element is much longer than that.
    pub fn copy_fits(&mut self, selection: &TextSelection, length: usize) -> bool {
        let mut copied_length = 0;
        let mut space_below = 0;
        let mut above: Option<CopiedElement> = None;
        for copied in self.copied_elements(selection) {
            let selected = copied.selected_text();
            let Some(shown) = selected.shown_text() else {
                continue;
            };
            if let Some(above) = &above {
                space_below += selected.separator(&above.selected_text()).len();
            }
            if !shown.is_empty {
                copied_length += std::mem::take(&mut space_below) + shown.units.len();
            }
            if copied_length > length {
                return false;
            }
            if above.is_some() || !shown.is_empty {
                above = Some(copied);
            }
        }
        true
    }

    /// Returns the elements that a selection reaches, each of which is built when it is its turn.
    fn copied_elements(
        &mut self,
        selection: &TextSelection,
    ) -> impl Iterator<Item = CopiedElement> {
        let document = self.document;
        let order = |range: &Range<TextPosition>| {
            let order = document.position_order(range.start, range.end);
            order == Some(Ordering::Less)
        };
        let range = self.reach(selection).filter(order);
        let ends = [selection.start, selection.end];
        let elements = range
            .into_iter()
            .flat_map(|range| document.elements_between(range.start.fragment, range.end.fragment));
        elements.filter_map(move |(id, block)| {
            let element = block.element(id.element)?;
            let ends = ends.map(|end| end.filter(|end| end.fragment == id).map(|end| end.offset));
            Some(CopiedElement {
                part: id.block,
                is_marker: block.is_marker(),
                element: Arc::clone(element),
                first: block.first_element(id.element).cloned(),
                selected: self.selected_part(id, element, ends)?,
            })
        })
    }

    /// Returns the first and the last place that a selection can reach, or `None` when the document
    /// has no text or no longer has an end that lies inside it.
    ///
    /// The last place of a selection that goes on below the document is past the end of the text, so
    /// that no element has to build its text for it.
    fn reach(&self, selection: &TextSelection) -> Option<Range<TextPosition>> {
        let outer = |is_start: bool| {
            let fragment = self.document.element_beside(None, is_start)?;
            let offset = if is_start { 0 } else { u32::MAX };
            Some(TextPosition { fragment, offset })
        };
        let start = selection.start.or_else(|| outer(true))?;
        let end = selection.end.or_else(|| outer(false))?;
        self.has_ends(selection).then_some(start..end)
    }

    /// Returns the selected part of an element with the offsets of the ends that lie in it, or `None`
    /// when the element shows no text.
    ///
    /// The part of an element without any end is not built yet, unless its text depends on the
    /// platform.
    fn selected_part(
        &mut self,
        id: FragmentId,
        element: &TextElement,
        [start, end]: [Option<u32>; 2],
    ) -> Option<OnceLock<SelectedPart>> {
        if start.is_none() && end.is_none() && !depends_on_platform(element) {
            return Some(OnceLock::new());
        }
        let text = self.texts.text(id)?;
        let length = length(&text);
        let end = end.map_or(length, |end| end.min(length));
        let range = start.unwrap_or(0).min(end)..end;
        Some(OnceLock::from(SelectedPart { text, range }))
    }
}

/// Returns whether the characters of an element depend on its platform or on the width of the document.
///
/// An image has a box or shows its alternative text. An item that starts with another list, or with a
/// quote around one, leaves out its marker when that has no room.
fn depends_on_platform(element: &TextElement) -> bool {
    let starts_with_list = |records: &[Record]| {
        records[0].kind == RecordKind::Item
            && matches!(records[1].kind, RecordKind::List | RecordKind::Quote)
    };
    element.has_images || element.records.windows(2).any(starts_with_list)
}

impl<T> DocumentLayout<T> {
    /// Returns the element that a fragment shows, or the latest text of one that is not laid out, or
    /// `None` when the document no longer has it.
    #[must_use]
    pub fn element(&self, id: FragmentId) -> Option<&Arc<TextElement>> {
        self.blocks[self.index_of_version(id.block, id.version)?].element(id.element)
    }

    /// Returns the elements with text from one to another that is not above it, each with its block.
    fn elements_between(
        &self,
        first: FragmentId,
        last: FragmentId,
    ) -> impl Iterator<Item = (FragmentId, &Block<T>)> {
        let index = |id: FragmentId| self.index_of_version(id.block, id.version);
        let blocks = index(first).zip(index(last));
        let blocks = blocks.and_then(|(first, last)| self.blocks.get(first..=last));
        blocks.unwrap_or_default().iter().flat_map(move |block| {
            let start = if block.id == first.block {
                first.element
            } else {
                0
            };
            let end = if block.id == last.block {
                last.element + 1
            } else {
                block.text_element_count()
            };
            let id_of = |element| FragmentId {
                block: block.id,
                version: block.version,
                element,
            };
            (start..end).map(move |element| (id_of(element), block))
        })
    }
}

impl<T> Block<T> {
    /// Returns the element that a fragment shows, or the latest text of one that is not laid out.
    fn element(&self, index: usize) -> Option<&Arc<TextElement>> {
        let position = index.checked_sub(self.first_fragment);
        let placed = position.and_then(|position| self.fragments.get(position));
        placed.map_or_else(
            || self.elements.items().get(index),
            |placed| Some(&placed.fragment.element),
        )
    }

    /// Returns the first element of a table or a block of code, which holds the header row or the
    /// language, or `None` for that element itself and for any other block.
    fn first_element(&self, index: usize) -> Option<&Arc<TextElement>> {
        let root = self.element(index)?.records.first()?.kind;
        let is_shared = matches!(root, RecordKind::Table | RecordKind::Code) && index > 0;
        self.element(0).filter(|_| is_shared)
    }
}
