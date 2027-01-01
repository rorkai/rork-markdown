//! The elements of a block with what a document reads of all of them together.

use std::ops::Range;
use std::sync::{Arc, OnceLock};

use rork_markdown_core::{Record, RecordKind};

use super::TextElement;
use crate::block_text::{IS_LOOSE, lines, segment_text, source};
use crate::content::{LINES_PER_ELEMENT, PartContent};
use crate::display_list::WritingDirection;
use crate::script_sample::{SampledScript, ScriptVotes};

const LINE_FEED: u16 = 0x0A;
const CARRIAGE_RETURN: u16 = 0x0D;

/// The elements of a block or of a part of one, at least one of them.
#[derive(Clone, Debug)]
pub(super) struct Elements {
    items: Vec<Arc<TextElement>>,
    /// The counts of the elements before each element, and at the end those of all of them.
    sums: Vec<ElementCounts>,
    /// The script of most of the text, once something asked for it.
    script: OnceLock<Option<SampledScript>>,
}

/// The counts of the text of some elements, which estimate their height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ElementCounts {
    /// The width of the text in half ems.
    pub(super) half_ems: usize,
    /// The number of paragraphs, headings, table rows and lines of code.
    pub(super) paragraphs: usize,
    pub(super) line_breaks: usize,
    /// The number of elements that hold an image outside the cells of a table.
    with_images: usize,
}

impl Elements {
    pub(super) fn new(items: &[Arc<TextElement>]) -> Self {
        let mut elements = Self {
            items: items.to_vec(),
            sums: vec![ElementCounts::default()],
            script: OnceLock::new(),
        };
        elements.add_counts();
        elements
    }

    /// Replaces the elements from an index on, but not the last `same_count` of them.
    pub(super) fn replace(&mut self, first: usize, items: &[Arc<TextElement>], same_count: usize) {
        let end = self.items.len().saturating_sub(same_count);
        let first = first.min(end);
        self.items.splice(first..end, items.iter().cloned());
        self.sums.truncate(first + 1);
        self.add_counts();
        self.script = OnceLock::new();
    }

    /// Adds the counts of the elements that have none yet.
    fn add_counts(&mut self) {
        let mut sum = self.sums.last().copied().unwrap_or_default();
        for item in self.items.iter().skip(self.sums.len() - 1) {
            sum.half_ems += item.counts.half_ems as usize;
            sum.paragraphs += item.counts.paragraphs as usize;
            sum.line_breaks += item.counts.line_breaks as usize;
            sum.with_images += usize::from(item.has_images);
            self.sums.push(sum);
        }
    }

    /// Returns the script of most of the text, or `None` when it has no sentence to measure or when
    /// the text does not wrap like a paragraph.
    pub(super) fn script(&self) -> Option<SampledScript> {
        *self
            .script
            .get_or_init(|| self.script_in(0..self.items.len()))
    }

    /// Returns the script of most of the text of some elements, as [`script`](Self::script) does for
    /// all of them.
    pub(super) fn script_in(&self, range: Range<usize>) -> Option<SampledScript> {
        let items = self.items.get(range).unwrap_or_default();
        self.wraps_like_paragraphs().then(|| script_of(items))?
    }

    /// Returns whether the elements hold paragraphs in the size of the body, also in lists and
    /// quotes.
    pub(super) fn wraps_like_paragraphs(&self) -> bool {
        !matches!(
            self.kind(),
            Some(
                RecordKind::Heading
                    | RecordKind::Code
                    | RecordKind::Math
                    | RecordKind::Table
                    | RecordKind::ThematicBreak
            )
        )
    }

    /// Returns whether the elements are the items of a list without space between them.
    pub(super) fn is_tight_list(&self) -> bool {
        let list = self.root().filter(|root| root.kind == RecordKind::List);
        list.is_some_and(|list| list.flags & IS_LOOSE == 0)
    }

    pub(super) fn len(&self) -> usize {
        self.items.len()
    }

    pub(super) fn items(&self) -> &[Arc<TextElement>] {
        &self.items
    }

    /// Returns the counts of the text of some elements.
    pub(super) fn counts(&self, range: Range<usize>) -> ElementCounts {
        let last = self.items.len();
        let start = self.sums[range.start.min(last)];
        let end = self.sums[range.end.min(last)];
        ElementCounts {
            half_ems: end.half_ems.saturating_sub(start.half_ems),
            paragraphs: end.paragraphs.saturating_sub(start.paragraphs),
            line_breaks: end.line_breaks.saturating_sub(start.line_breaks),
            with_images: end.with_images.saturating_sub(start.with_images),
        }
    }

    /// Returns the elements in a range that hold an image.
    pub(super) fn with_images(
        &self,
        range: Range<usize>,
    ) -> impl Iterator<Item = &Arc<TextElement>> {
        let count = self.counts(range.clone()).with_images;
        let items = self.items.get(range).unwrap_or_default().iter();
        items.filter(|item| item.has_images).take(count)
    }

    /// Returns the range from the first to the last element that holds an image, or one with some
    /// address.
    pub(super) fn range_with_images(&self, source: Option<&str>) -> Option<Range<usize>> {
        let first = self.sums.partition_point(|sum| sum.with_images == 0);
        let first = first.checked_sub(1).filter(|_| first < self.sums.len())?;
        let holds_image = |element: &Arc<TextElement>| {
            element.has_images
                && source.is_none_or(|source| {
                    let mut records = element.records.iter();
                    records.any(|record| {
                        record.kind == RecordKind::Image
                            && element.string(record.values[0]).unwrap_or_default() == source
                    })
                })
        };
        let items = &self.items[first..];
        let start = first + items.iter().position(holds_image)?;
        let end = first + items.iter().rposition(holds_image)? + 1;
        Some(start..end)
    }

    /// Returns the record at the root of the block, or that of the card for a part that is a card.
    fn root(&self) -> Option<&Record> {
        self.items.first()?.records.first()
    }

    pub(super) fn kind(&self) -> Option<RecordKind> {
        self.root().map(|root| root.kind)
    }

    /// Returns the level of a heading, or 0 for another block.
    pub(super) fn heading_level(&self) -> u32 {
        let heading = self.root().filter(|root| root.kind == RecordKind::Heading);
        heading.map_or(0, |heading| heading.values[0])
    }

    pub(super) fn content(&self) -> PartContent {
        let first = self.items.first();
        first.map_or(PartContent::Text, |first| first.content)
    }

    /// Returns whether the elements are only the markers of the list items that start with the card
    /// in the next part.
    pub(super) fn is_marker(&self) -> bool {
        self.content() == PartContent::Marker
    }

    /// Returns whether a card lies inside lists and quotes.
    pub(super) fn has_card_containers(&self) -> bool {
        let first = self.items.first();
        first.is_some_and(|first| !first.card_containers.is_empty())
    }

    /// Returns whether a card lies inside a quote.
    pub(super) fn is_quoted(&self) -> bool {
        self.items.first().is_some_and(|first| {
            let mut containers = first.card_containers.iter();
            containers.any(|container| container.kind == RecordKind::Quote)
        })
    }

    pub(super) fn is_right_to_left(&self) -> bool {
        let direction = self.items.first().and_then(|first| first.direction);
        direction == Some(WritingDirection::RightToLeft)
    }

    /// Returns the word that names the language of a code block.
    pub(super) fn code_language(&self) -> Option<&str> {
        self.items.first()?.code_language()
    }

    /// Returns the index of the line of a code block that holds the record at an index in the block.
    pub(super) fn code_line_holding(&self, record: usize) -> usize {
        if record == 0 {
            return 0;
        }
        let after = self
            .items
            .partition_point(|item| item.first_record as usize <= record);
        let index = after.saturating_sub(1);
        let Some(element) = self.items.get(index) else {
            return 0;
        };
        let first = element.first_record as usize + usize::from(element.children.is_none());
        let before = record.saturating_sub(first);
        let records = element.records.iter().skip(1).take(before);
        index * LINES_PER_ELEMENT + records.filter(|record| ends_line(element, record)).count()
    }

    /// Returns a run of the lines of a code block, without the indexes past the last line.
    pub(super) fn code_lines(&self, range: Range<usize>) -> Vec<Box<[u16]>> {
        code_lines(&self.items, range)
    }

    /// Returns the number of lines of a code block that a highlighter can color.
    ///
    /// The last line counts only once it has ended or the text is complete. The time this takes grows
    /// with the last element, because every other element holds [`LINES_PER_ELEMENT`] lines.
    pub(super) fn ended_line_count(&self, is_complete: bool) -> usize {
        let Some((last, before)) = self.items.split_last() else {
            return 0;
        };
        let records = last.records.iter().skip(1);
        let mut ended = before.len() * LINES_PER_ELEMENT;
        let mut is_open = false;
        for unit in records.filter_map(|record| last_unit(last, record)) {
            is_open = !is_line_end(unit);
            ended += usize::from(!is_open);
        }
        ended + usize::from(is_open && is_complete)
    }

    /// Returns the first lines of a code block, or `None` for another block.
    pub(super) fn first_lines(&self, line_count: usize) -> Option<CodeLines> {
        (self.kind() == Some(RecordKind::Code)).then(|| {
            let count = line_count.div_ceil(LINES_PER_ELEMENT).max(1);
            CodeLines {
                elements: self.items.iter().take(count).cloned().collect(),
                line_count,
            }
        })
    }

    /// Returns the lines of a code block joined by line feeds, or `None` for another block.
    pub(super) fn code(&self) -> Option<Vec<u16>> {
        let is_code = self.kind() == Some(RecordKind::Code);
        is_code.then(|| self.code_lines(0..usize::MAX).join(&LINE_FEED))
    }
}

/// The first lines of a code block, which another thread can read while the document changes.
#[derive(Clone, Debug)]
pub struct CodeLines {
    elements: Box<[Arc<TextElement>]>,
    line_count: usize,
}

impl CodeLines {
    /// Returns the word that names the language of the block.
    #[must_use]
    pub fn language(&self) -> Option<&str> {
        self.elements.first()?.code_language()
    }

    /// Returns the lines in UTF-16 as the layout shows them, without what ends them in the source.
    #[must_use]
    pub fn lines(&self) -> Vec<Box<[u16]>> {
        code_lines(&self.elements, 0..self.line_count)
    }
}

/// Returns a run of the lines of a code block, without the indexes past the last line.
pub(super) fn code_lines(items: &[Arc<TextElement>], range: Range<usize>) -> Vec<Box<[u16]>> {
    let mut result = Vec::new();
    if range.is_empty() {
        return result;
    }
    let first = range.start / LINES_PER_ELEMENT;
    for (index, element) in items.iter().enumerate().skip(first) {
        let start = index * LINES_PER_ELEMENT;
        if start >= range.end {
            break;
        }
        let text = segment_text(element, element.records.get(1..).unwrap_or_default());
        let skipped = range.start.saturating_sub(start);
        let shown = lines(&text).take(range.end - start).skip(skipped);
        result.extend(shown.map(Box::from));
    }
    result
}

/// Returns the script of a few characters that are spread over the text of some elements, or `None`
/// without elements.
pub(super) fn script_of(items: &[Arc<TextElement>]) -> Option<SampledScript> {
    if items.is_empty() {
        return None;
    }
    let mut votes = ScriptVotes::default();
    for vote in 0..ScriptVotes::COUNT {
        let item = &items[vote * items.len() / ScriptVotes::COUNT];
        votes.add(&item.text, vote * item.text.len() / ScriptVotes::COUNT);
    }
    votes.script()
}

/// Returns the last code unit that a record of a code block shows.
fn last_unit(element: &TextElement, record: &Record) -> Option<u16> {
    match record.kind {
        RecordKind::Text => source(element, record.start..record.end).last().copied(),
        RecordKind::Replaced => element.string(record.values[0])?.encode_utf16().last(),
        _ => None,
    }
}

fn ends_line(element: &TextElement, record: &Record) -> bool {
    last_unit(element, record).is_some_and(is_line_end)
}

const fn is_line_end(unit: u16) -> bool {
    matches!(unit, LINE_FEED | CARRIAGE_RETURN)
}

/// The language and a run of the lines of a code block, which tell whether a change altered them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CodeExcerpt {
    language: Option<Box<str>>,
    range: Range<usize>,
    lines: Vec<Box<[u16]>>,
}

impl CodeExcerpt {
    pub(super) fn new(elements: &Elements, range: Range<usize>) -> Self {
        Self {
            language: elements.code_language().map(Box::from),
            lines: elements.code_lines(range.clone()),
            range,
        }
    }

    /// Copies the language and all lines of a code block.
    pub(super) fn of_every_line(elements: &Elements) -> Self {
        Self::new(elements, 0..usize::MAX)
    }

    /// Returns whether some elements are code with the same language and the same lines.
    pub(super) fn matches(&self, elements: &Elements) -> bool {
        elements.kind() == Some(RecordKind::Code)
            && elements.code_language() == self.language.as_deref()
            && elements.code_lines(self.range.clone()) == self.lines
    }
}
