//! Splits text that shows as the source writes it into parts of whole lines.

use std::ops::Range;

use rork_markdown_core::TextCounts;

use super::elements::{
    ChangedElements, ElementCounts, LINES_PER_ELEMENT, TextElement, TextElements,
};
use super::{ChangedPart, DocumentContentChange, PLAIN_TEXT_PART, PartChange, narrow};

/// The parts of the text that comes after the blocks.
#[derive(Clone, Debug, Default)]
pub(super) struct PlainText {
    parts: Vec<TextElements>,
    /// The offset of the text in the source, in UTF-16 code units.
    start: u32,
    /// The length of the text in bytes.
    length: usize,
    /// The offset in the text of the first byte of the last part.
    last_part: usize,
}

impl PlainText {
    pub(super) fn len(&self) -> usize {
        self.parts.len()
    }

    pub(super) fn part(&self, index: usize) -> Option<(u64, &TextElements)> {
        self.parts
            .get(index)
            .map(|elements| (PLAIN_TEXT_PART | index as u64, elements))
    }

    /// Splits a text that starts at an offset in the source, and adds what changed to `change`.
    ///
    /// Only the last part grows when text arrives at the end, so the parts before it stay as they
    /// are. A text that starts elsewhere or is shorter is split again from its start, and so is any
    /// text when `grows` is false.
    pub(super) fn follow(
        &mut self,
        text: &str,
        start: u32,
        grows: bool,
        blocks: usize,
        change: &mut DocumentContentChange,
    ) {
        let goes_on = grows && start == self.start && text.len() >= self.length;
        if goes_on && text.len() == self.length {
            return;
        }
        let (mut index, mut position) = if goes_on {
            (self.parts.len().saturating_sub(1), self.last_part)
        } else {
            (0, 0)
        };
        let mut units = match self
            .parts
            .get(index)
            .and_then(|part| part.elements().first())
        {
            Some(last) if goes_on => last.text_start,
            _ => start,
        };
        self.start = start;
        self.length = text.len();
        self.last_part = 0;
        while position < text.len() {
            let (lines, line_breaks) = part_lines(text, position);
            let id = PLAIN_TEXT_PART | index as u64;
            let shown = text.get(lines.clone()).unwrap_or("");
            let counts = ElementCounts {
                half_ems: narrow(TextCounts::from_bytes(shown.as_bytes()).half_ems),
                paragraphs: 1,
                line_breaks,
            };
            let element = TextElement::plain_text(id, shown, units, counts);
            units += narrow(element.text.len());
            let part_change = if let Some(part) = self.parts.get_mut(index) {
                part.follow_plain_text(element).map(ChangedElements::change)
            } else {
                self.parts.push(TextElements::plain_text(element));
                Some(PartChange::New)
            };
            if let Some(part_change) = part_change {
                change.parts.push(ChangedPart {
                    index: blocks + index,
                    id,
                    change: part_change,
                    same_element_count: 0,
                });
            }
            self.last_part = position;
            position = lines.end;
            index += 1;
        }
        let gone = index..self.parts.len();
        let ids = gone.map(|index| PLAIN_TEXT_PART | index as u64);
        change.removed.extend(ids);
        self.parts.truncate(index);
    }
}

/// Returns the range of the part that starts at an offset, and the number of its line breaks.
///
/// A part ends after [`LINES_PER_ELEMENT`] lines if text follows.
fn part_lines(text: &str, start: usize) -> (Range<usize>, u32) {
    let bytes = text.as_bytes();
    let mut line_breaks = 0;
    for (index, &byte) in bytes.iter().enumerate().skip(start) {
        let ends_line = byte == b'\n' || (byte == b'\r' && bytes.get(index + 1) != Some(&b'\n'));
        line_breaks += u32::from(ends_line);
        if ends_line && line_breaks as usize == LINES_PER_ELEMENT {
            return (start..index + 1, line_breaks);
        }
    }
    (start..bytes.len(), line_breaks)
}
