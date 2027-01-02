//! Writes a selection as plain text.

use std::ops::Range;

use rork_markdown_core::{Record, RecordKind};

use crate::block_text::{Attachment, BlockText, Formula, TextMarkerKind, segment_text};
use crate::content::{PART_BLOCK_BITS, PLAIN_TEXT_PART, TextElement};

use super::push_utf16;

const LINE_FEED: u16 = 0x0A;
/// U+2028, which breaks a line inside a paragraph and stands for each line break of a formula.
const LINE_SEPARATOR: u16 = 0x2028;
/// U+200B, which holds the place of a cell or an item without text.
const ZERO_WIDTH_SPACE: u16 = 0x200B;
const CHECKED_BOX: u16 = 0x2611;
const OPEN_BOX: u16 = 0x2610;

/// The selected part of the text of an element.
#[derive(Clone, Debug)]
pub struct SelectedText<'a> {
    /// The id of the part of the document that holds the element.
    pub part: u64,
    /// Whether the element is the markers beside the card in the next part.
    pub is_marker: bool,
    /// The element, which has the alternative texts of its images.
    pub element: &'a TextElement,
    /// The text of the element.
    pub text: &'a BlockText,
    /// The selected offsets in that text. A formula that the range touches comes whole.
    pub range: Range<u32>,
}

/// Writes a selection as plain text, given its elements in the order of the document.
///
/// Two blocks have an empty line between them, and two lines of a block a line feed. A list item
/// starts with its bullet or its number and a tab, and a task with ☑ or ☐. The cells of a table have
/// tabs between them, and each row is one line. A formula is its source with its delimiters, and an
/// image is its alternative text. Thematic breaks are left out, so a selection of nothing else gives
/// an empty text.
///
/// A table cell that is selected alone keeps its line breaks. When the selection goes on in another
/// document, which `goes_on` tells, the cell is one line like every other row.
#[must_use]
pub fn plain_text(selection: &[SelectedText<'_>], goes_on: bool) -> String {
    let mut parts: Vec<(&SelectedText<'_>, Shown)> = selection
        .iter()
        .filter_map(|selected| Some((selected, selected.shown_text()?)))
        .collect();
    let held = |(_, text): &(&SelectedText<'_>, Shown)| !text.is_empty;
    parts.truncate(parts.iter().rposition(held).map_or(0, |last| last + 1));
    parts.drain(..parts.iter().position(held).unwrap_or(0));
    let is_alone = parts.len() == 1 && !goes_on;
    let mut copy = String::new();
    let mut above: Option<&SelectedText<'_>> = None;
    for (selected, mut text) in parts {
        copy.push_str(above.map_or("", |above| selected.separator(above)));
        let is_line = selected.is_row() && !(is_alone && selected.is_in_one_cell());
        for unit in &mut text.units {
            if *unit == LINE_SEPARATOR {
                *unit = if is_line { u16::from(b' ') } else { LINE_FEED };
            }
        }
        push_utf16(&text.units, &mut copy);
        above = Some(selected);
    }
    copy
}

/// What a copy has of a stretch of text.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    pub(crate) units: Vec<u16>,
    /// Whether the stretch is empty. One with only the zero-width space that holds a place is not,
    /// although it has no units.
    pub(crate) is_empty: bool,
}

impl<'a> SelectedText<'a> {
    /// Selects the whole text of an element.
    pub(crate) fn whole(element: &'a TextElement, text: &'a BlockText) -> Self {
        Self {
            part: element.block,
            is_marker: false,
            element,
            text,
            range: 0..length(&text.text),
        }
    }
}

impl SelectedText<'_> {
    /// Returns whether a copy of the element holds a character, which one of a thematic break or of
    /// empty code does not.
    pub(crate) fn has_text(&self) -> bool {
        self.shown_text().is_some_and(|text| !text.units.is_empty())
    }

    fn is_row(&self) -> bool {
        !self.text.cells.is_empty()
    }

    /// Returns whether the selection of a table row starts and ends in the same cell.
    fn is_in_one_cell(&self) -> bool {
        let cell = |offset: u32| {
            let cells = &self.text.cells;
            cells.partition_point(|cell| cell.range.start <= offset)
        };
        cell(self.range.start) == cell(self.range.end)
    }

    /// Returns what stands between the text of the element above and this one.
    ///
    /// Text that shows as its source comes in parts of whole lines, which end with their own line
    /// break, so nothing stands between two of these.
    ///
    /// Nothing stands between the marker of a list item and the card beside it, because the marker
    /// ends with a tab.
    pub(crate) fn separator(&self, above: &Self) -> &'static str {
        const BLOCK: u64 = (1 << PART_BLOCK_BITS) - 1;
        let is_plain_text = (self.part | above.part) & PLAIN_TEXT_PART != 0;
        if self.part & above.part & PLAIN_TEXT_PART != 0 {
            ""
        } else if self.part != above.part
            && (is_plain_text || (self.part ^ above.part) & BLOCK != 0)
        {
            "\n\n"
        } else if above.is_marker && self.part == above.part + (1 << PART_BLOCK_BITS) {
            ""
        } else {
            "\n"
        }
    }

    /// Returns the selected text without its thematic breaks, or `None` when it holds nothing else.
    ///
    /// A thematic break is a paragraph of one character. The line feed after it goes too.
    pub(crate) fn shown_text(&self) -> Option<Shown> {
        let text = &self.text.text;
        let end = self.range.end.min(length(text));
        let mut start = self.range.start.min(end);
        if self.text.thematic_breaks.is_empty() {
            return Some(self.described(start..end));
        }
        let is_break = |offset: u32| {
            let breaks = &self.text.thematic_breaks;
            breaks
                .binary_search_by_key(&offset, |found| found.offset)
                .is_ok()
        };
        let mut shown: Option<Shown> = None;
        loop {
            let rest = &text[index(start)..index(end)];
            let line = rest.iter().position(|&unit| unit == LINE_FEED);
            let line_end = line.map_or(end, |line| start + length(&rest[..line]));
            let follows_break = start.checked_sub(1).is_some_and(is_break);
            if !is_break(start) && !follows_break {
                let part = self.described(start..line_end);
                match &mut shown {
                    Some(shown) => {
                        shown.units.push(LINE_FEED);
                        shown.units.extend(part.units);
                        shown.is_empty = false;
                    }
                    None => shown = Some(part),
                }
            }
            if line.is_none() {
                return shown;
            }
            start = line_end + 1;
        }
    }

    /// Returns a stretch of the text in which boxes, formulas and images show what a reader copies.
    fn described(&self, range: Range<u32>) -> Shown {
        if range.is_empty() {
            return Shown {
                is_empty: true,
                ..Shown::default()
            };
        }
        let markers = &self.text.markers;
        let first = markers.partition_point(|marker| marker.range.start < range.start);
        let markers = markers[first..].iter();
        let in_range = markers.take_while(|marker| marker.range.start < range.end);
        let boxes = in_range.filter_map(|marker| {
            let TextMarkerKind::TaskBox { is_checked, .. } = marker.kind else {
                return None;
            };
            let drawn = if is_checked { CHECKED_BOX } else { OPEN_BOX };
            let start = marker.range.start;
            Some((start..start, vec![drawn]))
        });
        let formulas = &self.text.formulas;
        let first = formulas.partition_point(|formula| formula.range.end <= range.start);
        let formulas = formulas[first..]
            .iter()
            .take_while(|formula| formula.range.start < range.end)
            .map(|formula| (formula.range.clone(), self.source(formula)));
        let images = &self.text.attachments;
        let first = images.partition_point(|image| image.offset < range.start);
        let images = images[first..]
            .iter()
            .take_while(|image| image.offset < range.end)
            .map(|image| (image.offset..image.offset + 1, self.alternative_text(image)));
        let mut replaced: Vec<(Range<u32>, Vec<u16>)> =
            boxes.chain(formulas).chain(images).collect();
        replaced.sort_by_key(|(range, _)| range.start);
        let text = &self.text.text;
        let mut described = Vec::with_capacity(index(range.end - range.start));
        let mut start = range.start;
        let mut holds_place = false;
        let mut add_drawn = |range: Range<u32>, described: &mut Vec<u16>| {
            let units = &text[index(range.start)..index(range.end)];
            if !units.contains(&ZERO_WIDTH_SPACE) {
                described.extend_from_slice(units);
                return;
            }
            for (offset, &unit) in range.zip(units) {
                if unit == ZERO_WIDTH_SPACE && self.is_placeholder(offset) {
                    holds_place = true;
                } else {
                    described.push(unit);
                }
            }
        };
        for (replaced, replacement) in replaced {
            add_drawn(start..replaced.start.max(start), &mut described);
            described.extend(replacement);
            start = replaced.end.max(start);
        }
        add_drawn(start..range.end.max(start), &mut described);
        Shown {
            is_empty: described.is_empty() && !holds_place,
            units: described,
        }
    }

    /// Returns whether a zero-width space stands alone in its cell or on its line, where the layout
    /// puts one so that a cell, an item or a line of code without text has a height.
    pub(crate) fn is_placeholder(&self, offset: u32) -> bool {
        let text = &self.text.text;
        let cells = &self.text.cells;
        let next = cells.partition_point(|cell| cell.range.start <= offset);
        let cell = next.checked_sub(1).map(|cell| &cells[cell].range);
        let starts = |range: &Range<u32>| range.start == offset;
        let ends = |range: &Range<u32>| range.end == offset + 1;
        let is_line_feed = |offset: usize| text.get(offset).is_none_or(|&unit| unit == LINE_FEED);
        (cell.is_some_and(starts) || index(offset).checked_sub(1).is_none_or(is_line_feed))
            && (cell.is_some_and(ends) || is_line_feed(index(offset) + 1))
    }

    /// Returns a formula with its delimiters and with a line feed at each of its line breaks.
    fn source(&self, formula: &Formula) -> Vec<u16> {
        let opening = formula.opening.iter().copied();
        opening
            .chain(formula.content(&self.text.text))
            .chain(formula.closing.iter().copied())
            .collect()
    }

    /// Returns the alternative text of an image of the element.
    pub(crate) fn alternative_text(&self, image: &Attachment) -> Vec<u16> {
        let records: &[Record] = &self.element.records;
        let first = records.partition_point(|record| record.start < image.identity);
        let found = records[first..]
            .iter()
            .take_while(|record| record.start == image.identity)
            .position(|record| record.kind == RecordKind::Image);
        found.map_or_else(Vec::new, |found| {
            let found = first + found;
            let end = found.saturating_add(records[found].size as usize);
            segment_text(self.element, &records[found..end.min(records.len())])
        })
    }
}

fn index(offset: u32) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

fn length(text: &[u16]) -> u32 {
    u32::try_from(text.len()).unwrap_or(u32::MAX)
}
