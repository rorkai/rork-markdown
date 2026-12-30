//! Finds the part of the source that a selection shows, for a copy with its formatting.

use std::ops::Range;

use rork_markdown_core::{Record, RecordKind};

use super::SelectedText;
use crate::block_text::source;
use crate::content::WAITS;

const ZERO_WIDTH_SPACE: u16 = 0x200B;
/// U+FFFC, which holds the place of an image.
const OBJECT_REPLACEMENT: u16 = 0xFFFC;

/// Returns the UTF-16 offsets in the source of the text that a selection shows, or `None` when it
/// shows none.
///
/// The selection holds its elements in the order of the document. Their texts tell what each record
/// shows, as [`BlockText::record_ranges`](crate::block_text::BlockText::record_ranges) describes. A
/// selection that starts with the first character of an element also holds the source before it,
/// such as the marker of its list item, and one that ends with the last character the source after
/// it. The parser can hold back the end of a text that still arrives, and that part does not count.
/// The end can lie inside a formula, which [`markdown`](super::markdown) and [`html`](super::html)
/// then write as a whole.
#[must_use]
pub fn source_range(selection: &[SelectedText<'_>]) -> Option<Range<u32>> {
    let mut selected = selection.iter().filter(|part| !part.range.is_empty());
    let first = selected.next()?;
    let last = selected.next_back().unwrap_or(first);
    let root = first.element.records.first()?;
    let start = if first.range.start > 0 {
        SourceOffsets::new(first).start(first.range.start)?
    } else {
        root.start
    };
    let is_whole = last.range.end as usize >= last.text.text.len();
    let may_hide_text = last
        .element
        .records
        .iter()
        .any(|record| record.kind == RecordKind::Image || waits(record));
    let end = if is_whole && !may_hide_text {
        last.element.records.first()?.end
    } else {
        let offsets = SourceOffsets::new(last);
        if is_whole {
            offsets.end_of_all()?
        } else {
            offsets.end(last.range.end)?
        }
    };
    (start < end).then_some(start..end)
}

/// Returns the offset in the source that each code unit of the text of an element comes from, as
/// [`SourceOffsets`] describes.
pub(crate) fn source_offsets(element: &SelectedText<'_>) -> Vec<i64> {
    SourceOffsets::new(element).sources
}

/// The offset in the source that each code unit of a text comes from.
///
/// The offsets never decrease. The marker of a list item comes from the start of the item, as does
/// what any other block draws before its text. The break before a paragraph comes from the code unit
/// before the paragraph, which is -1 at the start of the document.
pub(crate) struct SourceOffsets {
    sources: Vec<i64>,
    /// The offset in the text where only separators follow, such as the tabs after the last cell
    /// with text.
    separators_start: usize,
    /// The end in the source of the last formula or image that shows.
    whole_end: i64,
}

impl SourceOffsets {
    pub(crate) fn new(selected: &SelectedText<'_>) -> Self {
        let records: &[Record] = &selected.element.records;
        let ranges = &selected.text.record_ranges;
        let shown = |index: usize| ranges.get(index).filter(|range| !range.is_empty());
        let mut next_shown = vec![records.len(); records.len()];
        let mut next = records.len();
        for index in (0..records.len()).rev() {
            next_shown[index] = next;
            if shown(index).is_some() {
                next = index;
            }
        }
        let mut offsets = Self {
            sources: Vec::with_capacity(selected.text.text.len()),
            separators_start: 0,
            whole_end: 0,
        };
        let mut index = 0;
        while let Some(record) = records.get(index) {
            let start = i64::from(record.start);
            let end = index.saturating_add(record.size.max(1) as usize);
            let end = end.min(records.len());
            let Some(range) = shown(index) else {
                index += 1;
                continue;
            };
            offsets.fill(range.start, start - 1);
            let text = &selected.text.text[range.start as usize..range.end as usize];
            let is_split = index == 0 && selected.element.children.is_some();
            let is_whole = !is_split && shows_whole(record, text);
            if !is_whole && next_shown[index] < end {
                if record.kind == RecordKind::Item
                    && let Some(child) = shown(next_shown[index])
                {
                    offsets.fill(child.start, start);
                }
                index += 1;
                continue;
            }
            if !draws_without_text(record.kind) && text.iter().copied().all(is_invisible) {
                offsets.fill(range.end, start - 1);
            } else {
                if is_whole {
                    offsets.whole_end = i64::from(record.end);
                } else if record.kind != RecordKind::Item {
                    offsets.add_segments(selected, &records[index..end], text);
                }
                let is_image = record.kind == RecordKind::Image;
                offsets.fill(range.end, if is_image { start + 1 } else { start });
            }
            index = end;
        }
        offsets.separators_start = offsets.sources.len();
        let last = offsets.sources.last().copied().unwrap_or(0);
        offsets.fill(
            u32::try_from(selected.text.text.len()).unwrap_or(u32::MAX),
            last,
        );
        offsets
    }

    /// Notes that all of the text up to an offset that has no source yet comes from one place.
    fn fill(&mut self, end: u32, source: i64) {
        let end = self.sources.len().max(end as usize);
        self.sources.resize(end, source);
    }

    /// Notes where the text of the segments among some records comes from, and nothing when `text`
    /// is not that of the segments.
    ///
    /// The text has one code unit for a CRLF. Code shows a zero-width space for an empty line and
    /// leaves out the last line break. A segment with other text than its source comes from its
    /// start.
    fn add_segments(&mut self, selected: &SelectedText<'_>, records: &[Record], text: &[u16]) {
        let element = selected.element;
        let mut shown = Vec::new();
        for record in records.iter().filter(|record| record.kind.is_segment()) {
            let replaced: Vec<u16>;
            let is_replaced = record.kind == RecordKind::Replaced;
            let units = if is_replaced {
                let string = element.string(record.values[0]).unwrap_or("");
                replaced = string.encode_utf16().collect();
                &replaced
            } else {
                source(element, record.start..record.end)
            };
            let mut index = 0;
            while index < units.len() && shown.len() < text.len() {
                let offset = if is_replaced { 0 } else { index };
                shown.push(i64::from(record.start) + i64::try_from(offset).unwrap_or(i64::MAX));
                let unit = text[shown.len() - 1];
                if unit == ZERO_WIDTH_SPACE && units[index] != unit {
                    continue;
                }
                index += if units[index..].starts_with(&[0x0D, 0x0A]) {
                    2
                } else {
                    1
                };
            }
            if !units[index..].iter().copied().all(is_white_space) {
                return;
            }
        }
        self.sources.extend(shown);
    }

    /// Returns where the part of the source starts that the text from an offset on shows.
    fn start(&self, offset: u32) -> Option<u32> {
        let source = *self.sources.get(offset as usize)?;
        if (offset as usize) < self.separators_start {
            Some(u32::try_from(source).unwrap_or(0))
        } else {
            self.end_of_all()
        }
    }

    /// Returns where the part of the source ends that the text up to an offset shows.
    fn end(&self, offset: u32) -> Option<u32> {
        let last = (offset as usize).checked_sub(1)?;
        u32::try_from(self.sources.get(last)? + 1).ok()
    }

    /// Returns the offset in the source that the code unit at an index of the text comes from, or
    /// `None` past the end of the text and for the break before a paragraph at the start of the
    /// document.
    pub(crate) fn source_of(&self, index: usize) -> Option<u32> {
        u32::try_from(*self.sources.get(index)?).ok()
    }

    /// Returns the index of the first code unit that comes from an offset in the source or after it,
    /// or the length of the text when all of it comes from before the offset.
    pub(crate) fn offset_of(&self, source: u32) -> usize {
        self.sources
            .partition_point(|&found| found < i64::from(source))
    }

    /// Returns the offset in the source after the last code unit that the text comes from, or `None`
    /// without text.
    pub(crate) fn end_of_all(&self) -> Option<u32> {
        let last = self.sources.last()? + 1;
        u32::try_from(last.max(self.whole_end)).ok()
    }
}

/// Returns whether a record is an inline formula whose text shows until its end arrives.
fn waits(record: &Record) -> bool {
    record.kind == RecordKind::InlineMath && record.flags & WAITS != 0
}

/// Returns whether a record shows a formula or the box of an image, which come from one place in
/// their source as a whole.
fn shows_whole(record: &Record, text: &[u16]) -> bool {
    match record.kind {
        RecordKind::Math | RecordKind::InlineMath => !waits(record),
        RecordKind::Image => text == [OBJECT_REPLACEMENT],
        _ => false,
    }
}

/// Returns whether a block draws something before its text arrives, which is a marker, a line or a
/// background.
fn draws_without_text(kind: RecordKind) -> bool {
    matches!(
        kind,
        RecordKind::Quote
            | RecordKind::List
            | RecordKind::Item
            | RecordKind::Code
            | RecordKind::Table
            | RecordKind::Row
            | RecordKind::ThematicBreak
    )
}

fn is_white_space(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(char::is_whitespace)
}

/// Returns whether a code unit is a zero-width space, which stands in a paragraph without text, or
/// a mark for the direction of a formula.
fn is_invisible(unit: u16) -> bool {
    unit == ZERO_WIDTH_SPACE || (0x2066..=0x2069).contains(&unit)
}
