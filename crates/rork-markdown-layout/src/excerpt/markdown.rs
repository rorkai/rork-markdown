//! The Markdown of a selection.

use std::borrow::Cow;
use std::ops::Range;

use rork_markdown_core::{Record, RecordKind};

use crate::block_text::{IS_OPEN, is_break};
use crate::content::{SHOWS_WAITING_TEXT, WAITS};

use super::escape::{
    code_span, escaped, escaped_lines, escaping, escaping_block_start, fenced, indent, list_item,
};
use super::joined::JoinedRecords;
use super::with_line_feeds;

const LINE_FEED: u16 = 0x0A;
const CARRIAGE_RETURN: u16 = 0x0D;
const BACKSLASH: u16 = 0x5C;

/// Writes the selected part of one block.
///
/// An index names a record of the block.
pub(super) struct MarkdownWriter<'a> {
    joined: &'a JoinedRecords<'a>,
    range: Range<u32>,
    /// Whether the document shows the source of the block as it is.
    is_plain_text: bool,
    /// The kinds of the bold, italic and struck text around the record, with a bit for each.
    enclosing: u64,
}

/// Returns the bit of a kind in the kinds around a record.
fn bit(kind: RecordKind) -> u64 {
    1 << kind as u32
}

/// Where the Markdown of some text goes, and where the document shows the text.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Paragraph,
    /// A paragraph that gets the text of one table cell.
    ///
    /// A `<br>` tag shows a line break only in a table, so it becomes a line break of the
    /// paragraph. The first break is two spaces at the end of the line, because a backslash would
    /// become a part of an address before it.
    ParagraphFromCell,
    /// A table, where a vertical bar needs a backslash even inside code.
    Table,
}

/// The Markdown of inline records, with the line breaks at its ends apart from the text.
///
/// A line break at the end of an element moves out of it, because a delimiter such as `**` does not
/// count beside white space. At the end of a block it goes away.
#[derive(Default)]
struct Inline {
    /// The line breaks before the text, or all of them without a text.
    start_breaks: String,
    text: String,
    end_breaks: String,
}

impl Inline {
    /// Adds a line break with its mark.
    ///
    /// A break right after another one gets a backslash, because the empty line between them would
    /// end the paragraph. One that shows as a space goes away there.
    fn add_break(&mut self, line_break: &str) {
        let breaks = if self.text.is_empty() {
            &mut self.start_breaks
        } else {
            &mut self.end_breaks
        };
        if breaks.is_empty() {
            breaks.push_str(line_break);
        } else if line_break != "\n" {
            breaks.push_str("\\\n");
        }
    }

    /// Adds the Markdown of the next record.
    fn append(&mut self, next: &Self) {
        for line_break in next.start_breaks.split_inclusive('\n') {
            self.add_break(line_break);
        }
        if !next.text.is_empty() {
            self.text.push_str(&self.end_breaks);
            self.text.push_str(&next.text);
            self.end_breaks.clone_from(&next.end_breaks);
        }
    }
}

impl From<String> for Inline {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

/// Where a selection leaves out the text beside a text segment.
#[derive(Clone, Copy)]
struct Cuts {
    /// Whether it leaves out the text before the segment, or the start of the segment.
    start: bool,
    /// Whether it leaves out the text after the segment, or the end of the segment.
    end: bool,
    /// Whether the segment belongs to a link that the selection cuts.
    is_in_link: bool,
}

impl<'a> MarkdownWriter<'a> {
    pub(super) fn new(
        joined: &'a JoinedRecords<'a>,
        range: Range<u32>,
        is_plain_text: bool,
    ) -> Self {
        Self {
            joined,
            range,
            is_plain_text,
            enclosing: 0,
        }
    }

    /// Returns whether the selection holds some of a record's text, all of a record without text,
    /// or the marker of an item.
    ///
    /// A formula and an image come whole when the selection holds any of their source, but a
    /// display formula without any text yet does not count.
    pub(super) fn holds_part(&self, index: usize) -> bool {
        let record = self.record(index);
        if record.start >= self.range.end || record.end <= self.range.start {
            return false;
        }
        if record.kind == RecordKind::Math {
            return !self.whole(index).shown_text(index).trim().is_empty();
        }
        record.kind.is_segment()
            || self.comes_whole(index)
            || self.holds_marker(index)
            || (record.start >= self.range.start && record.end <= self.range.end)
            || self.held_children(index).next().is_some()
    }

    /// Writes the selection without the blocks around it that it does not need.
    pub(super) fn innermost_markdown(&self) -> String {
        if self.is_plain_text {
            return self.markdown(0);
        }
        let index = self.innermost(0);
        match self.record(index).kind {
            RecordKind::Cell => self.paragraph(index),
            RecordKind::Heading if !self.holds_whole(index) => self.paragraph(index),
            RecordKind::Code if !self.holds_whole(index) => {
                let code = self.shown_text(index);
                if code.trim().is_empty() {
                    String::new()
                } else if code.contains('\n') {
                    fenced(&code, self.joined.string(index, 0))
                } else {
                    code_span(&code)
                }
            }
            _ => self.markdown(index),
        }
    }

    /// Writes the selected part of a block.
    pub(super) fn markdown(&self, index: usize) -> String {
        match self.record(index).kind {
            RecordKind::Paragraph if self.is_plain_text => self.selected_source(index),
            RecordKind::Paragraph => self.paragraph(index),
            RecordKind::Heading => self.heading(index),
            RecordKind::Quote => self.quote(index),
            RecordKind::List => self.list(index),
            RecordKind::Code => fenced(&self.shown_text(index), self.joined.string(index, 0)),
            RecordKind::Math => self.math(index),
            RecordKind::Table => self.table(index),
            RecordKind::Html => {
                let text = self.shown_text(index);
                if self.holds_whole(index) {
                    text
                } else {
                    escaped_lines(&text)
                }
            }
            _ => self.source(index).trim().to_owned(),
        }
    }

    /// Returns a writer for all of a record.
    fn whole(&self, index: usize) -> Self {
        let record = self.record(index);
        Self {
            range: record.start..record.end,
            ..*self
        }
    }

    fn record(&self, index: usize) -> &'a Record {
        &self.joined.records()[index]
    }

    /// Returns the children of a record that the selection holds or cuts.
    fn held_children(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        let children = self.joined.children(index);
        children.filter(|child| self.holds_part(*child))
    }

    /// Returns the source in a range that the element of a record holds.
    fn source_in(&self, index: usize, range: Range<u32>) -> String {
        with_line_feeds(self.joined.source(index, range))
    }

    /// Returns all of the source of a record.
    fn source(&self, index: usize) -> String {
        let record = self.record(index);
        self.source_in(index, record.start..record.end)
    }

    /// Returns the selected source of a record that shows it as it is.
    fn selected_source(&self, index: usize) -> String {
        let record = self.record(index);
        let start = record.start.max(self.range.start);
        self.source_in(index, start..record.end.min(self.range.end))
    }

    /// Returns the code unit of the source before an offset, or `None` when the element of a record
    /// does not hold it.
    fn code_unit_before(&self, offset: u32, index: usize) -> Option<u16> {
        let before = offset.checked_sub(1)?..offset;
        self.joined.source(index, before).first().copied()
    }

    /// Returns whether a record is an image or a formula, which a selection never cuts.
    fn comes_whole(&self, index: usize) -> bool {
        let record = self.record(index);
        record.kind == RecordKind::Image
            || (record.kind == RecordKind::InlineMath && record.flags & WAITS == 0)
    }

    /// Returns whether a record is an item whose marker the selection holds.
    ///
    /// A marker at the end of a longer selection does not count, because a marker without text
    /// below a line of text would be a part of that line or make it a heading. The same goes for
    /// several markers of nested lists on one line.
    fn holds_marker(&self, index: usize) -> bool {
        let record = self.record(index);
        record.kind == RecordKind::Item
            && self.joined.has_marker(index)
            && self.range.contains(&record.start)
            && (record.start == self.range.start || self.last_marker(index) + 1 < self.range.end)
    }

    /// Returns the start of the last marker on the line of an item, which can be the marker of a
    /// nested list.
    fn last_marker(&self, item: usize) -> u32 {
        let mut last = item;
        let mut container = item;
        while let Some(first) = self.joined.children(container).next()
            && matches!(
                self.record(first).kind,
                RecordKind::Quote | RecordKind::List | RecordKind::Item
            )
        {
            if self.record(first).kind == RecordKind::Item {
                last = first;
            }
            container = first;
        }
        self.record(last).start
    }

    /// Returns whether the selection holds all text of a record and the marker of each list item
    /// in it.
    fn holds_whole(&self, index: usize) -> bool {
        let mut first = index;
        while !self.comes_whole(first)
            && let Some(child) = self.joined.children(first).next()
        {
            if self.record(first).kind == RecordKind::Item && !self.holds_marker(first) {
                return false;
            }
            first = child;
        }
        let mut last = index;
        while !self.comes_whole(last)
            && let Some(child) = self.joined.children(last).last()
        {
            last = child;
        }
        let record = self.record(last);
        let shows_source = record.kind != RecordKind::Replaced && !self.comes_whole(last);
        let mut end = if shows_source {
            record.end
        } else {
            record.start + 1
        };
        while end > record.start
            && matches!(
                self.code_unit_before(end, last),
                Some(LINE_FEED | CARRIAGE_RETURN)
            )
        {
            end -= 1;
        }
        self.record(first).start >= self.range.start && end <= self.range.end
    }

    /// Returns the innermost block or table cell that holds the selection.
    fn innermost(&self, index: usize) -> usize {
        let held: Vec<usize> = self.held_children(index).collect();
        match (self.record(index).kind, &held[..]) {
            (RecordKind::Quote, &[block]) => self.innermost(block),
            (RecordKind::List, &[item]) if !self.holds_marker(item) => {
                let mut blocks = self.held_children(item);
                match (blocks.next(), blocks.next()) {
                    (Some(block), None) => self.innermost(block),
                    _ => index,
                }
            }
            (RecordKind::Table, rows) => {
                let mut cells = rows.iter().flat_map(|row| self.held_children(*row));
                match (cells.next(), cells.next()) {
                    (Some(cell), None) => cell,
                    _ => index,
                }
            }
            _ => index,
        }
    }
}

/// The blocks.
impl MarkdownWriter<'_> {
    /// Returns the text of a paragraph, or of the part of a heading or a table cell that stands on
    /// its own.
    fn paragraph(&self, index: usize) -> String {
        let place = if self.record(index).kind == RecordKind::Cell {
            Place::ParagraphFromCell
        } else {
            Place::Paragraph
        };
        let text = self.inline(index, place).text;
        let lines = text.trim().lines().enumerate().map(|(position, line)| {
            escaping_block_start(line.trim_start_matches([' ', '\t']), position > 0)
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    fn heading(&self, index: usize) -> String {
        let text = self.inline(index, Place::Paragraph).text;
        let text = text.trim();
        let level = self.record(index).values[0];
        if text.contains('\n') {
            let line = if level == 1 { "===" } else { "---" };
            return format!("{}\n{line}", self.paragraph(index));
        }
        let mut heading = "#".repeat(level as usize);
        if text.is_empty() {
            return heading;
        }
        heading.push(' ');
        let words = text.trim_end_matches('#');
        let ends_with_marks =
            words.len() < text.len() && words.chars().next_back().is_none_or(char::is_whitespace);
        heading.push_str(words);
        if ends_with_marks {
            heading.push('\\');
        }
        heading.push_str(&text[words.len()..]);
        heading
    }

    fn quote(&self, index: usize) -> String {
        let blocks: Vec<String> = self
            .held_children(index)
            .map(|block| self.markdown(block))
            .collect();
        indent(&blocks.join("\n\n"), ">", ">")
    }

    fn list(&self, index: usize) -> String {
        let list = self.record(index);
        let is_ordered = list.flags & 1 != 0;
        let separator = if list.flags & 2 != 0 { "\n\n" } else { "\n" };
        let delimiter = if list.values[1] == 0x29 { ')' } else { '.' };
        let bullet = self
            .joined
            .children(index)
            .find(|item| self.joined.has_marker(*item))
            .map_or_else(
                || "-".to_owned(),
                |item| {
                    let start = self.record(item).start;
                    self.source_in(item, start..start + 1)
                },
            );
        let items = self.joined.children(index).enumerate();
        let items = items.filter(|(_, item)| self.holds_part(*item));
        let items = items.map(|(position, item)| {
            let marker = if is_ordered {
                Cow::Owned(format!(
                    "{}{delimiter}",
                    self.joined.number(position, index)
                ))
            } else {
                Cow::Borrowed(bullet.as_str())
            };
            self.item(item, &marker, separator)
        });
        items.collect::<Vec<_>>().join(separator)
    }

    fn item(&self, index: usize, marker: &str, separator: &str) -> String {
        let held: Vec<usize> = self.held_children(index).collect();
        let blocks: Vec<String> = held.iter().map(|block| self.markdown(*block)).collect();
        let mut text = blocks.join(separator);
        let flags = self.record(index).flags;
        let starts_with_text = held
            .first()
            .is_none_or(|block| self.record(*block).kind == RecordKind::Paragraph);
        if flags & 1 != 0 && starts_with_text {
            let space = if text.is_empty() { "" } else { " " };
            let mark = if flags & 2 != 0 { 'x' } else { ' ' };
            text.insert_str(0, &format!("[{mark}]{space}"));
        }
        list_item(&text, marker)
    }

    fn table(&self, index: usize) -> String {
        let Some(header) = self.joined.children(index).next() else {
            return self.source(index);
        };
        let delimiters =
            self.joined
                .children(header)
                .map(|cell| match self.record(cell).values[0] {
                    1 => ":---",
                    2 => ":---:",
                    3 => "---:",
                    _ => "---",
                });
        let delimiters: Vec<&str> = delimiters.collect();
        let mut rows = vec![
            self.whole(header).row(header),
            format!("| {} |", delimiters.join(" | ")),
        ];
        let below = self.held_children(index).filter(|row| *row != header);
        rows.extend(below.map(|row| self.row(row)));
        rows.join("\n")
    }

    fn row(&self, index: usize) -> String {
        let cells = self.joined.children(index).map(|cell| {
            if self.holds_part(cell) {
                self.inline(cell, Place::Table).text.trim().to_owned()
            } else {
                String::new()
            }
        });
        format!("| {} |", cells.collect::<Vec<_>>().join(" | "))
    }

    fn math(&self, index: usize) -> String {
        let text = self.whole(index).shown_text(index);
        let text = text.trim();
        match self.record(index).values[0] {
            4 => format!("\\[\n{text}\n\\]"),
            5 => fenced(text, "math"),
            _ => format!("$$\n{text}\n$$"),
        }
    }

    /// Returns the selected part of the text that a block of code, math or HTML shows, without the
    /// line break at its end.
    fn shown_text(&self, index: usize) -> String {
        let segments = self.held_children(index).map(|segment| {
            if self.record(segment).kind == RecordKind::Replaced {
                Cow::Borrowed(self.joined.string(segment, 0))
            } else {
                Cow::Owned(self.selected_source(segment))
            }
        });
        let mut text: String = segments.collect();
        if text.ends_with('\n') {
            text.pop();
        }
        text
    }
}

/// The inline elements.
impl MarkdownWriter<'_> {
    /// Returns the selected part of the records inside a paragraph, a heading, a cell or an inline
    /// element, without the indentation and the quote marks that start the lines of the source.
    ///
    /// The Markdown can start or end with white space. The backslash before an escaped character
    /// stays, although no record holds it.
    ///
    /// Italic text inside italic text looks the same as the text around it, and so does struck text
    /// inside struck text. At the start or the end of that text its delimiters would join with
    /// those outside, so it is written without them. Bold text keeps its delimiters, because they
    /// nest where they meet.
    fn inline(&self, index: usize, place: Place) -> Inline {
        let parent = self.record(index);
        let is_in_code = parent.kind == RecordKind::CodeSpan;
        let is_in_cut_link = parent.kind == RecordKind::Link && !self.holds_whole(index);
        let mut content = Inline::default();
        let mut end = parent.start;
        let mut children = self.joined.children(index).peekable();
        while let Some(child) = children.next() {
            let record = self.record(child);
            let is_first = end == parent.start;
            let above = std::mem::replace(&mut end, record.end);
            if !self.holds_part(child) {
                continue;
            }
            if record.kind == RecordKind::Replaced && self.source(child) == "\n" {
                let before = self.source_in(child, above.max(self.range.start)..record.start);
                let is_mark = |character| matches!(character, '\\' | ' ');
                let mark = before.trim_start_matches(|character| !is_mark(character));
                content.add_break(&format!("{mark}\n"));
                continue;
            }
            if place == Place::ParagraphFromCell && self.is_break(child) {
                content.add_break("  \n");
                continue;
            }
            let is_escaped = record.start > above
                && record.start >= self.range.start
                && self.code_unit_before(record.start, child) == Some(BACKSLASH);
            let mut next = if record.kind == RecordKind::Text && !is_in_code {
                let next = children.peek().map(|next| self.record(*next).start);
                let cuts = Cuts {
                    start: record.start < self.range.start
                        || (above <= self.range.start && !is_first),
                    end: record.end > self.range.end
                        || next.is_some_and(|next| next >= self.range.end),
                    is_in_link: is_in_cut_link,
                };
                self.text(child, cuts, is_escaped).into()
            } else if record.kind != RecordKind::Strong
                && self.enclosing & bit(record.kind) != 0
                && (content.text.trim().is_empty() || self.is_blank(children.clone()))
            {
                self.inline(child, place)
            } else {
                self.element(child, is_in_code, place)
            };
            if is_escaped && (place == Place::Table || !is_in_code) {
                next.text.insert(0, '\\');
            }
            content.append(&next);
        }
        content
    }

    /// Returns whether the selection holds only white space of some siblings, or nothing.
    fn is_blank(&self, mut siblings: impl Iterator<Item = usize>) -> bool {
        siblings.all(|index| {
            let record = self.record(index);
            record.start >= self.range.end
                || (record.kind == RecordKind::Text
                    && self.selected_source(index).trim().is_empty())
        })
    }

    fn is_break(&self, index: usize) -> bool {
        let record = self.record(index);
        record.kind == RecordKind::InlineHtml && is_break(self.joined.element(index), record)
    }

    fn element(&self, index: usize, is_in_code: bool, place: Place) -> Inline {
        let record = self.record(index);
        let is_in_table = place == Place::Table;
        let text = match record.kind {
            RecordKind::Text => self.selected_source(index),
            RecordKind::Replaced => self.replaced(index, is_in_code, is_in_table),
            RecordKind::Emphasis
            | RecordKind::Strong
            | RecordKind::Strikethrough
            | RecordKind::CodeSpan => return self.delimited(index, place),
            RecordKind::Link => {
                let mut content = self.inline(index, place);
                if !content.text.trim().is_empty() {
                    content.text = self.link(index, &content.text, is_in_table);
                }
                return content;
            }
            RecordKind::Image => {
                let text = self.whole(index).inline(index, place).text;
                format!("!{}", self.link(index, &text, is_in_table))
            }
            RecordKind::InlineMath if record.flags & WAITS != 0 => {
                if record.flags & SHOWS_WAITING_TEXT == 0 {
                    return Inline::default();
                }
                return self.inline(index, place);
            }
            RecordKind::InlineMath => self.formula(index, is_in_table),
            RecordKind::InlineHtml
                if !(self.holds_whole(index) || is_in_table && self.is_break(index)) =>
            {
                escaped(&self.selected_source(index))
            }
            _ => self.source(index),
        };
        text.into()
    }

    /// Returns the selected part of a text segment, with a backslash before each character that
    /// would change its meaning because the selection leaves out the text beside it.
    ///
    /// The underscores of `snake_case_name` mean nothing in the source. In a part such as `_case_`,
    /// they would make the text italic. A bracket inside the text of a link would end that text if
    /// the selection leaves out the bracket that belongs to it.
    ///
    /// `is_escaped` tells whether the first character of the segment has a backslash already.
    fn text(&self, index: usize, cuts: Cuts, is_escaped: bool) -> String {
        let text = self.selected_source(index);
        if !cuts.start && !cuts.end && !cuts.is_in_link {
            return text;
        }
        let is_delimiter = |character| matches!(character, '\\' | '*' | '_' | '~' | '$' | '`');
        let is_mark = |character: char| character.is_whitespace() || is_delimiter(character);
        let start = if cuts.start {
            text.len() - text.trim_start_matches(is_mark).len()
        } else {
            0
        };
        let end = if cuts.end {
            text.trim_end_matches(is_mark).len()
        } else {
            text.len()
        };
        let mut escaped = String::with_capacity(text.len() + 2);
        for (offset, character) in text.char_indices() {
            let is_at_cut = is_delimiter(character) && (offset < start || offset >= end);
            let is_bracket = cuts.is_in_link && matches!(character, '[' | ']');
            if (is_at_cut || is_bracket) && !(is_escaped && offset == 0) {
                escaped.push('\\');
            }
            escaped.push(character);
        }
        escaped
    }

    /// Returns the source of a segment that shows something else, such as `&amp;` for `&`.
    ///
    /// In code, a line ending becomes the space that it shows, and outside a table a vertical bar
    /// loses the backslash that code there would show.
    fn replaced(&self, index: usize, is_in_code: bool, is_in_table: bool) -> String {
        let text = self.source(index);
        if is_in_code && (text == "\n" || (text == "\\|" && !is_in_table)) {
            return self.joined.string(index, 0).to_owned();
        }
        text
    }

    /// Returns a whole formula, with its closing delimiter also when that has not arrived yet.
    fn formula(&self, index: usize, is_in_table: bool) -> String {
        let segments = self.joined.children(index).map(|segment| {
            if self.record(segment).kind == RecordKind::Replaced {
                self.replaced(segment, true, is_in_table)
            } else {
                self.source(segment)
            }
        });
        let mut text: String = segments.collect();
        let record = self.record(index);
        if record.flags & IS_OPEN != 0 {
            text.push_str(if record.values[0] == 1 { "$" } else { "\\)" });
        }
        text
    }

    /// Returns the selected part of an element between delimiters such as `**`.
    ///
    /// The closing delimiter mirrors the opening one, because it may not have arrived yet. White
    /// space at the ends of the text moves out of the element, because a delimiter such as `**`
    /// does not count beside it. Only an element that the selection cuts or that still arrives has
    /// such white space. An element shows nothing as long as all of its text waits, such as the
    /// text of a link that is still open.
    fn delimited(&self, index: usize, place: Place) -> Inline {
        let record = self.record(index);
        let inside = Self {
            range: self.range.clone(),
            enclosing: self.enclosing | bit(record.kind),
            ..*self
        };
        let mut content = inside.inline(index, place);
        let Some(first) = self.joined.children(index).next() else {
            return content;
        };
        let start = self.source_in(index, record.start..self.record(first).start);
        let opening = start.split('\\').next().unwrap_or("");
        let closing: String = opening.chars().rev().collect();
        let is_code = record.kind == RecordKind::CodeSpan;
        if is_code && self.holds_whole(index) {
            let Inline {
                start_breaks,
                text,
                end_breaks,
            } = content;
            return format!("{opening}{start_breaks}{text}{end_breaks}{closing}").into();
        }
        let text = content.text.trim_start();
        let before = &content.text[..content.text.len() - text.len()];
        let text = text.trim_end();
        let after = &content.text[before.len() + text.len()..];
        if !text.is_empty() {
            content.text = if is_code {
                format!("{before}{}{after}", code_span(text))
            } else {
                format!("{before}{opening}{text}{closing}{after}")
            };
        }
        content
    }

    /// Returns a link around text, or the part after the exclamation mark of an image.
    ///
    /// A link whose address has not arrived yet gets an empty one, so that it stays a link.
    fn link(&self, index: usize, text: &str, is_in_table: bool) -> String {
        let record = self.record(index);
        let is_autolink = record.kind == RecordKind::Link && record.flags & 1 != 0;
        if is_autolink && self.holds_whole(index) {
            return self.source(index);
        }
        let last = self.joined.children(index).last();
        let text_end = last.map_or(record.end, |last| self.record(last).end);
        let end = self.source_in(index, text_end..record.end);
        if end.starts_with("](") && end.ends_with(')') && !end.contains('\n') {
            return format!("[{text}{end}");
        }
        let text = if is_autolink {
            Cow::Owned(self.selected_address(index))
        } else {
            Cow::Borrowed(text)
        };
        let address = self.joined.string(index, 0);
        let special = if address.contains(';') {
            "\\<>&"
        } else {
            "\\<>"
        };
        let mut target = escaping(special, address);
        let needs_brackets = |character: char| {
            character.is_whitespace() || matches!(character, '(' | ')' | '<' | '>')
        };
        if target.is_empty() || target.contains(needs_brackets) {
            target = format!("<{target}>");
        }
        let title = self.joined.string(index, 1);
        if !title.is_empty() {
            target = format!("{target} \"{}\"", escaping("\"\\", title));
        }
        if is_in_table {
            target = escaping("|", &target);
        }
        format!("[{text}]({target})")
    }

    /// Returns the selected part of the address that a link without a text of its own shows.
    fn selected_address(&self, link: usize) -> String {
        let segments = self.held_children(link).map(|segment| {
            if self.record(segment).kind == RecordKind::Replaced {
                self.source(segment)
            } else {
                escaping("\\`*_[]<~", &self.selected_source(segment))
            }
        });
        segments.collect()
    }
}
