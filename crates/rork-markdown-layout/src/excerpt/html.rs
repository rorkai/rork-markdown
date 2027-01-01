//! The HTML of a selection.

use std::ops::Range;

use rork_markdown_core::{Record, RecordKind};

use crate::analysis::{always_divides, grapheme_cluster_ends};
use crate::block_text::{MAX_DEPTH, delimiters, is_break, size, visible_lines};
use crate::content::{SHOWS_WAITING_TEXT, WAITS};

use super::joined::JoinedRecords;
use super::with_line_feeds;

/// The start of code inside a line, whose spaces HTML would join without the style.
const CODE_OPENING: &str = "<code style=\"white-space: pre-wrap\">";

const LINE_FEED: u16 = 0x0A;
const CARRIAGE_RETURN: u16 = 0x0D;
const LEFT_TO_RIGHT_ISOLATE: u16 = 0x2066;
const POP_DIRECTIONAL_ISOLATE: u16 = 0x2069;

/// Writes the selected part of one block.
///
/// An index names a record of the block.
pub(super) struct HtmlWriter<'a> {
    joined: &'a JoinedRecords<'a>,
    range: Range<u32>,
    /// Whether the writer writes inside a table cell, in which `<br>` breaks a line.
    is_in_cell: bool,
}

impl<'a> HtmlWriter<'a> {
    pub(super) fn new(joined: &'a JoinedRecords<'a>, range: Range<u32>) -> Self {
        Self {
            joined,
            range,
            is_in_cell: false,
        }
    }

    pub(super) fn is_selected(&self, index: usize) -> bool {
        let record = self.record(index);
        record.start < self.range.end && record.end > self.range.start
    }

    /// Adds the selected part of a record without the blocks around it that it does not need.
    pub(super) fn add_innermost(&self, index: usize, html: &mut String) {
        let selected: Vec<usize> = self.selected_children(index).collect();
        match (self.record(index).kind, &selected[..]) {
            (RecordKind::Paragraph | RecordKind::Heading | RecordKind::Cell, _) => {
                self.add_content(index, html);
            }
            (RecordKind::Code, _) if !self.shown_text(index).contains('\n') => {
                html.push_str(CODE_OPENING);
                self.add_content(index, html);
                html.push_str("</code>");
            }
            (RecordKind::Quote, &[block]) => self.add_innermost(block, html),
            (RecordKind::List | RecordKind::Table, &[item]) => {
                let mut blocks = self.selected_children(item);
                match (blocks.next(), blocks.next()) {
                    (None, _) if self.record(index).kind == RecordKind::List => {}
                    (Some(block), None) if !self.holds_marker(item) => {
                        self.add_innermost(block, html);
                    }
                    _ => self.add(index, html),
                }
            }
            _ => self.add(index, html),
        }
    }

    /// Adds the selected part of a block with its tags.
    pub(super) fn add(&self, index: usize, html: &mut String) {
        self.enclose(index, html, |html| self.add_content(index, html));
    }

    /// Puts what `add_content` adds between the tags of a record, or adds nothing when that adds
    /// nothing.
    ///
    /// An empty list item counts too, so that the items after it keep their numbers.
    fn enclose(&self, index: usize, html: &mut String, add_content: impl FnOnce(&mut String)) {
        let start = html.len();
        let closing = self.open(index, html);
        let content = html.len();
        add_content(html);
        if html.len() == content && self.record(index).kind != RecordKind::Item {
            html.truncate(start);
        } else {
            html.push_str(closing);
        }
    }

    fn record(&self, index: usize) -> &'a Record {
        &self.joined.records()[index]
    }

    /// Returns the children of a record that the selection holds or cuts, without the thematic
    /// breaks, which no copy holds.
    fn selected_children(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        let children = self.joined.children(index);
        children.filter(|child| {
            self.record(*child).kind != RecordKind::ThematicBreak && self.is_selected(*child)
        })
    }

    /// Returns whether a record is an item whose marker the selection holds.
    fn holds_marker(&self, index: usize) -> bool {
        let record = self.record(index);
        record.kind == RecordKind::Item
            && self.joined.has_marker(index)
            && self.range.start <= record.start
    }

    /// Adds the selected text of a block with the tags inside it.
    ///
    /// Each cell of a selected row counts, so that the cells after an empty one stay in their
    /// columns.
    fn add_content(&self, index: usize, html: &mut String) {
        let record = self.record(index);
        match record.kind {
            RecordKind::Code => escape(&self.shown_text(index), "\n", html),
            _ if record.depth >= MAX_DEPTH => escape(&self.shown_text(index), "<br>", html),
            RecordKind::Quote | RecordKind::List | RecordKind::Table => {
                for child in self.selected_children(index) {
                    self.add(child, html);
                }
            }
            RecordKind::Item => self.add_item(index, html),
            RecordKind::Row => {
                let (opening, closing) = if record.flags & 1 != 0 {
                    ("<th>", "</th>")
                } else {
                    ("<td>", "</td>")
                };
                for cell in self.joined.children(index) {
                    html.push_str(opening);
                    self.for_cell(cell).add_inlines(cell, html);
                    html.push_str(closing);
                }
            }
            RecordKind::Cell => self.for_cell(index).add_inlines(index, html),
            RecordKind::Paragraph | RecordKind::Heading => self.add_inlines(index, html),
            _ => escape(&self.shown_text(index), "<br>", html),
        }
    }

    /// Adds the selected text of a paragraph, a heading or a cell with its inline tags.
    fn add_inlines(&self, block: usize, html: &mut String) {
        let mut texts = Vec::new();
        let records = self.joined.descendants(block);
        let mut index = records.start;
        while index < records.end {
            if self.is_text(index) {
                texts.push((index, self.shown_text(index)));
                index += size(self.record(index));
            } else {
                index += 1;
            }
        }
        join_clusters(&mut texts);
        for child in self.selected_children(block) {
            self.add_inline(child, &texts, html);
        }
    }

    /// Adds an inline element with its tags.
    ///
    /// `texts` holds what each record that has no tags inside it shows, by the index of the record.
    fn add_inline(&self, index: usize, texts: &[(usize, String)], html: &mut String) {
        if let Ok(found) = texts.binary_search_by_key(&index, |(record, _)| *record) {
            escape(&texts[found].1, "<br>", html);
            return;
        }
        self.enclose(index, html, |html| {
            for child in self.selected_children(index) {
                self.add_inline(child, texts, html);
            }
        });
    }

    /// Returns whether an inline record shows only text, without tags inside it.
    fn is_text(&self, index: usize) -> bool {
        let record = self.record(index);
        record.depth >= MAX_DEPTH
            || matches!(
                record.kind,
                RecordKind::Text
                    | RecordKind::Replaced
                    | RecordKind::Image
                    | RecordKind::InlineHtml
                    | RecordKind::InlineMath
            )
    }

    /// Adds the blocks of a list item, whose first paragraph gets no tag of its own.
    ///
    /// The box of a task is a character, because a text view on iOS 27.2 drops the `<input>` of a
    /// form when it pastes HTML (2026-12-23). An item whose text is selected only in part has its
    /// box too, as every other item then has its bullet or number.
    fn add_item(&self, index: usize, html: &mut String) {
        match self.record(index).flags & 0b11 {
            0b01 => html.push_str("\u{2610} "),
            0b11 => html.push_str("\u{2611} "),
            _ => {}
        }
        for (position, block) in self.selected_children(index).enumerate() {
            if position == 0 && self.record(block).kind == RecordKind::Paragraph {
                self.add_content(block, html);
            } else {
                self.add(block, html);
            }
        }
    }

    /// Adds the opening tag of a record, and returns the closing one.
    fn open(&self, index: usize, html: &mut String) -> &'static str {
        let record = self.record(index);
        let (opening, closing) = match record.kind {
            RecordKind::Paragraph | RecordKind::Html | RecordKind::Math => ("<p>", "</p>"),
            RecordKind::Heading => match record.values[0] {
                1 => ("<h1>", "</h1>"),
                2 => ("<h2>", "</h2>"),
                3 => ("<h3>", "</h3>"),
                4 => ("<h4>", "</h4>"),
                5 => ("<h5>", "</h5>"),
                _ => ("<h6>", "</h6>"),
            },
            RecordKind::Quote => ("<blockquote>", "</blockquote>"),
            RecordKind::Code => ("<pre><code>", "</code></pre>"),
            RecordKind::List if record.flags & 1 != 0 => {
                let first = self
                    .joined
                    .children(index)
                    .position(|item| self.is_selected(item));
                let number = self.joined.number(first.unwrap_or(0), index);
                if number != 1 {
                    html.extend(["<ol start=\"", &number.to_string(), "\">"]);
                    return "</ol>";
                }
                ("<ol>", "</ol>")
            }
            RecordKind::List => ("<ul>", "</ul>"),
            RecordKind::Item => ("<li>", "</li>"),
            RecordKind::Table => ("<table>", "</table>"),
            RecordKind::Row => ("<tr>", "</tr>"),
            RecordKind::Emphasis => ("<em>", "</em>"),
            RecordKind::Strong => ("<strong>", "</strong>"),
            RecordKind::Strikethrough => ("<s>", "</s>"),
            RecordKind::CodeSpan => (CODE_OPENING, "</code>"),
            RecordKind::Link => {
                let address = self.joined.string(index, 0);
                if !opens_elsewhere(address) {
                    return "";
                }
                html.push_str("<a href=\"");
                escape(address, "&#10;", html);
                ("\">", "</a>")
            }
            _ => ("", ""),
        };
        html.push_str(opening);
        closing
    }
}

/// The text of a selection.
impl HtmlWriter<'_> {
    /// Returns the selected part of the text that the document shows for a record.
    ///
    /// The zero-width spaces are left out, as in the plain copy, and each line break is a line
    /// feed.
    fn shown_text(&self, index: usize) -> String {
        let mut text = Vec::new();
        self.add_text(index, &mut text);
        let text = with_line_feeds(&text);
        let is_other =
            |character| matches!(character, '\u{85}' | '\u{200B}' | '\u{2028}' | '\u{2029}');
        if !text.contains(is_other) {
            return text;
        }
        text.chars()
            .filter(|character| *character != '\u{200B}')
            .map(
                |character| {
                    if is_other(character) { '\n' } else { character }
                },
            )
            .collect()
    }

    /// Adds the selected part of the text of a record.
    fn add_text(&self, index: usize, text: &mut Vec<u16>) {
        if !self.is_selected(index) {
            return;
        }
        let record = self.record(index);
        if record.depth >= MAX_DEPTH && record.size != 1 {
            self.add_segments(index, text);
            return;
        }
        match record.kind {
            RecordKind::Text | RecordKind::Replaced => self.add_segment(index, text),
            RecordKind::ThematicBreak => {}
            RecordKind::InlineMath if record.flags & WAITS != 0 => {
                if record.flags & SHOWS_WAITING_TEXT != 0 {
                    self.add_segments(index, text);
                }
            }
            RecordKind::InlineMath => self.add_formula(index, text),
            RecordKind::Math if !self.is_split(index) => self.add_formula(index, text),
            RecordKind::Code | RecordKind::Html | RecordKind::Math => {
                self.add_segments(index, text);
                let last = self.joined.children(index).last();
                if last.is_some_and(|last| self.record(last).end <= self.range.end) {
                    drop_line_break(text);
                }
            }
            RecordKind::Image if self.holds_only_box(index) => {
                let image = Self {
                    range: record.start..record.end,
                    ..*self
                };
                image.add_children(index, text);
            }
            RecordKind::InlineHtml if self.is_in_cell && self.is_break(index) => {
                text.push(LINE_FEED);
            }
            _ => self.add_children(index, text),
        }
    }

    fn add_children(&self, index: usize, text: &mut Vec<u16>) {
        for child in self.joined.children(index) {
            self.add_text(child, text);
        }
    }

    /// Adds the selected part of the segments under a record, one after the other.
    fn add_segments(&self, index: usize, text: &mut Vec<u16>) {
        for record in self.joined.descendants(index) {
            if self.is_selected(record) {
                self.add_segment(record, text);
            }
        }
    }

    /// Adds the selected part of a segment, or nothing for another record.
    ///
    /// A selection that starts inside the source of a character reference starts after the
    /// character that it shows.
    fn add_segment(&self, index: usize, text: &mut Vec<u16>) {
        let record = self.record(index);
        match record.kind {
            RecordKind::Text => {
                let start = record.start.max(self.range.start);
                let end = record.end.min(self.range.end);
                text.extend_from_slice(self.joined.source(index, start..end));
            }
            RecordKind::Replaced if record.start >= self.range.start => {
                text.extend(self.joined.string(index, 0).encode_utf16());
            }
            _ => {}
        }
    }

    /// Adds the source of a formula, which comes whole.
    ///
    /// A display formula shows nothing until it has a line with text.
    fn add_formula(&self, index: usize, text: &mut Vec<u16>) {
        let records = self.joined.descendants(index);
        let record = self.record(index);
        let whole = Self {
            range: record.start..record.end,
            ..*self
        };
        let mut content = Vec::new();
        whole.add_segments(index, &mut content);
        let is_display = record.kind == RecordKind::Math;
        if is_display && visible_lines(&content).next().is_none() {
            return;
        }
        let formula = &self.joined.records()[index..records.end];
        let (opening, closing) = delimiters(self.joined.element(index), formula, &content);
        text.extend(opening);
        if is_display {
            for (position, line) in visible_lines(&content).enumerate() {
                if position > 0 {
                    text.push(LINE_FEED);
                }
                text.extend_from_slice(line);
            }
        } else {
            let content = content
                .strip_prefix(&[LEFT_TO_RIGHT_ISOLATE])
                .unwrap_or(&content);
            let content = content
                .strip_suffix(&[POP_DIRECTIONAL_ISOLATE])
                .unwrap_or(content);
            text.extend_from_slice(content);
        }
        text.extend(closing);
    }

    /// Returns whether a display formula is a long block that shows its source line by line in
    /// several elements.
    fn is_split(&self, index: usize) -> bool {
        index == 0 && self.joined.element(index).children.is_some()
    }

    /// Returns whether the selection holds the box of an image and ends with it.
    ///
    /// The box comes from the characters before the alternative text, and a selection never ends
    /// there when the document shows that text in place of a box.
    fn holds_only_box(&self, image: usize) -> bool {
        let first = self.joined.children(image).next();
        first.is_some_and(|first| self.range.end <= self.record(first).start)
    }

    /// Returns a writer for the part of the selection inside a cell.
    ///
    /// It ends with the last text of the cell, because the document leaves out the line breaks
    /// after that.
    fn for_cell(&self, cell: usize) -> Self {
        let records = self.joined.descendants(cell);
        let mut end = self.record(cell).start;
        let mut index = records.start;
        while index < records.end {
            let record = self.record(index);
            if self.is_break(index) {
                index += size(record);
                continue;
            }
            if record.kind.is_segment() {
                end = record.end;
            }
            index += 1;
        }
        Self {
            range: self.range.start..self.range.end.min(end),
            is_in_cell: true,
            ..*self
        }
    }

    fn is_break(&self, index: usize) -> bool {
        let record = self.record(index);
        record.kind == RecordKind::InlineHtml && is_break(self.joined.element(index), record)
    }
}

/// Moves the characters that finish a grapheme cluster to the text that the cluster starts in.
///
/// A link can end between a letter and its accent, and the document then shows both with the
/// attributes of the letter. Most texts start with a character that always starts a cluster of its
/// own, and need no search.
fn join_clusters(texts: &mut [(usize, String)]) {
    let mut before: Option<char> = None;
    let goes_on = texts.iter().any(|(_, text)| {
        let mut characters = text.chars();
        let Some(first) = characters.next() else {
            return false;
        };
        let can_go_on = before.is_some_and(|before| !always_divides(before, first));
        before = Some(characters.next_back().unwrap_or(first));
        can_go_on
    });
    if !goes_on {
        return;
    }
    let all: String = texts.iter().map(|(_, text)| text.as_str()).collect();
    let mut ends = grapheme_cluster_ends(&all).peekable();
    let (mut start, mut end) = (0, 0);
    for (_, text) in texts {
        end += text.len();
        while ends.next_if(|cluster| *cluster < end).is_some() {}
        let next = ends
            .peek()
            .copied()
            .filter(|_| end > start)
            .unwrap_or(start);
        all[start..next].clone_into(text);
        start = next;
    }
}

/// Removes the line break at the end of a text.
fn drop_line_break(text: &mut Vec<u16>) {
    if text.last() == Some(&LINE_FEED) {
        text.pop();
    }
    if text.last() == Some(&CARRIAGE_RETURN) {
        text.pop();
    }
}

/// Returns whether another app can open an address, which it cannot when the address is relative or
/// runs a script.
fn opens_elsewhere(address: &str) -> bool {
    let schemes = ["http", "https", "mailto", "tel"];
    address.split_once(':').is_some_and(|(scheme, _)| {
        schemes
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known))
    })
}

/// Adds text that stands for itself between tags and in an attribute.
pub(super) fn escape(text: &str, line_break: &str, html: &mut String) {
    for character in text.chars() {
        match character {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' => html.push_str("&quot;"),
            '\n' => html.push_str(line_break),
            _ => html.push(character),
        }
    }
}
