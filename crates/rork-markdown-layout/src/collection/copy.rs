//! The text of a selection over several items for the clipboard.

use rork_markdown_core::RecordKind;

use crate::document::CopiedText;
use crate::excerpt;

/// The selected text of several items, in the forms that the clipboard takes.
///
/// A host adds the items of a selection from top to bottom. The copy has an empty line between two
/// of them. An item without text, such as a view of the app that gives none, leaves no gap.
///
/// Text of one item alone is copied as its document copies it, so a part of a line pastes into a
/// line.
#[derive(Clone, Debug, Default)]
pub struct CopiedItems {
    items: Vec<CopiedItem>,
}

#[derive(Clone, Debug)]
enum CopiedItem {
    Document(CopiedText),
    /// The text that an app gives for its view.
    View(String),
}

impl CopiedItems {
    /// Creates a copy without items.
    #[must_use]
    pub const fn new() -> Self {
        Self { items: Vec::new() }
    }

    /// Adds the selected part of a document.
    pub fn push_document(&mut self, text: CopiedText) {
        self.items.push(CopiedItem::Document(text));
    }

    /// Adds the text that stands for a view of the app.
    pub fn push_view(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !text.trim().is_empty() {
            self.items.push(CopiedItem::View(text));
        }
    }

    /// Returns whether any item has text, as [`CopiedText::has_text`] describes.
    ///
    /// Without text the copy is empty in every form.
    #[must_use]
    pub fn has_text(&self) -> bool {
        let mut items = self.items.iter();
        items.any(|item| match item {
            CopiedItem::Document(text) => text.has_text(),
            CopiedItem::View(_) => true,
        })
    }

    /// Returns the items that the selection holds a part of, or none when it has no text.
    fn selected_items(&self) -> Vec<&CopiedItem> {
        if !self.has_text() {
            return Vec::new();
        }
        let items = self.items.iter();
        items
            .filter(|item| match item {
                CopiedItem::Document(text) => text.holds_part(),
                CopiedItem::View(_) => true,
            })
            .collect()
    }

    /// Returns the selection as [plain text](excerpt::plain_text).
    #[must_use]
    pub fn plain_text(&self) -> String {
        let items = self.selected_items();
        let goes_on = items.len() > 1;
        let items = items.into_iter().map(|item| match item {
            CopiedItem::Document(text) => text.plain_text_that_goes_on(goes_on),
            CopiedItem::View(text) => text.clone(),
        });
        let texts: Vec<String> = items.filter(|text| !text.is_empty()).collect();
        texts.join("\n\n")
    }

    /// Returns the selection as [Markdown](excerpt::markdown).
    ///
    /// The text of a view shows there as it is. An empty comment stands between two lists that
    /// Markdown would join, as `CommonMark` advises.
    #[must_use]
    pub fn markdown(&self) -> String {
        let items = self.selected_items();
        let goes_on = items.len() > 1;
        let mut markdown = String::new();
        let mut above = None;
        for item in items {
            let (text, first, last) = match item {
                CopiedItem::Document(text) => {
                    let [first, last] = text.outer_blocks();
                    (text.markdown_that_goes_on(goes_on), first, last)
                }
                CopiedItem::View(text) => (excerpt::markdown_of_text(text), None, None),
            };
            if text.is_empty() {
                continue;
            }
            if !markdown.is_empty() {
                markdown.push_str("\n\n");
                if [above, first] == [Some(RecordKind::List); 2] {
                    markdown.push_str("<!-- -->\n\n");
                }
            }
            markdown.push_str(&text);
            above = last;
        }
        markdown
    }

    /// Returns the selection as [HTML](excerpt::html), or `None` when it has no formatting.
    #[must_use]
    pub fn html(&self) -> Option<String> {
        let items = self.selected_items();
        let goes_on = items.len() > 1;
        if let [CopiedItem::View(_)] = items[..] {
            return None;
        }
        let items = items.into_iter().filter_map(|item| match item {
            CopiedItem::Document(text) => text.html_that_goes_on(goes_on),
            CopiedItem::View(text) => Some(excerpt::html_of_text(text)),
        });
        let html: String = items.collect();
        (!html.is_empty()).then_some(html)
    }
}
