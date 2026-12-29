//! The heights that blocks have before they are laid out.

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{Record, RecordKind, TextCounts, TextMetrics};

use super::elements::Elements;
use super::{Host, TextElement};
use crate::block_text::{
    ImageRequest, box_size, breaks_line, descendants, segment_text, size, waits_for_address,
};
use crate::document::DocumentStyle;

/// The distances of a style that the estimates of a block read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct EstimateMetrics {
    body: TextMetrics,
    table: TextMetrics,
    code: TextMetrics,
    letter_height: f64,
    thematic_break_height: f64,
    text_size: u32,
    point_length: f64,
}

impl EstimateMetrics {
    /// Returns the distances for a block, whose rows take the font of the quote around them.
    ///
    /// The parts of one block have no space between blocks.
    pub(super) fn new(style: &DocumentStyle, elements: &Elements) -> Self {
        let in_block = |metrics| TextMetrics {
            block_spacing: 0.0,
            ..metrics
        };
        let table = if elements.is_quoted() {
            style.quoted_table
        } else {
            style.table
        };
        Self {
            body: in_block(style.body),
            table: in_block(table),
            code: in_block(style.code),
            letter_height: style.letter_height,
            thematic_break_height: style.thematic_break_height,
            text_size: style.text_size,
            point_length: style.point_length,
        }
    }

    /// Estimates the height of some elements of a block in whole points, which is 0 for none.
    ///
    /// An image that shares its line with no text counts with the height of its box.
    pub(super) fn height(
        &self,
        elements: &Elements,
        range: Range<usize>,
        width: f64,
        host: &mut dyn Host,
    ) -> f64 {
        if range.is_empty() {
            return 0.0;
        }
        let kind = elements.kind();
        if kind == Some(RecordKind::ThematicBreak) {
            return self.thematic_break_height.ceil();
        }
        let counts = elements.counts(range.clone());
        if kind == Some(RecordKind::Code) {
            let counts = TextCounts {
                half_ems: counts.half_ems,
                lines: counts.paragraphs.max(1),
                paragraphs: 0,
            };
            return counts.estimated_height(&self.code, f64::INFINITY, 0.0);
        }
        let mut images = 0.0;
        for element in elements.with_images(range) {
            images = self.add_images(images, element, width, host);
        }
        let metrics = if kind == Some(RecordKind::Table) {
            &self.table
        } else {
            &self.body
        };
        let counts = TextCounts {
            half_ems: counts.half_ems,
            lines: (counts.paragraphs + counts.line_breaks).max(1),
            paragraphs: counts.paragraphs,
        };
        counts.estimated_height(metrics, width, images)
    }

    /// Adds to a height how much higher than a line of text those images of an element are that
    /// share their lines with no text.
    fn add_images(
        &self,
        height: f64,
        element: &Arc<TextElement>,
        width: f64,
        host: &mut dyn Host,
    ) -> f64 {
        let mut height = height;
        for record in images_without_text(element) {
            let request = ImageRequest {
                record,
                maximum_width: width.max(self.point_length),
                line_height: self.letter_height,
            };
            let image = box_size(host.image_size(element, &request, self.text_size));
            let image_height = image.map_or(0.0, |(_, height)| height);
            height += (image_height - self.body.line_height).max(0.0);
        }
        height
    }
}

/// Returns the indexes of the records of the images that share their lines with no text.
fn images_without_text(element: &TextElement) -> Vec<usize> {
    let mut found = Vec::new();
    for (index, record) in element.records.iter().enumerate() {
        if matches!(record.kind, RecordKind::Paragraph | RecordKind::Heading) {
            find_images_without_text(element, descendants(&element.records, index), &mut found);
        }
    }
    found
}

/// Adds the images among the records of a paragraph that share their lines with no text.
fn find_images_without_text(
    element: &TextElement,
    paragraph: Range<usize>,
    found: &mut Vec<usize>,
) {
    let mut line_start = found.len();
    let mut has_text = false;
    let mut index = paragraph.start;
    while index < paragraph.end {
        let record = &element.records[index];
        if record.kind == RecordKind::Image {
            if !waits_for_address(element, record) {
                found.push(index);
            }
            index += size(record);
            continue;
        }
        for character in shown_text(element, record) {
            if breaks_line(character) {
                if has_text {
                    found.truncate(line_start);
                }
                line_start = found.len();
                has_text = false;
            } else {
                has_text |= !is_whitespace(character);
            }
        }
        index += 1;
    }
    if has_text {
        found.truncate(line_start);
    }
}

fn shown_text(element: &TextElement, record: &Record) -> Vec<u16> {
    segment_text(element, std::slice::from_ref(record))
}

/// Returns whether a code unit is a character with the `White_Space` property, all of which lie in
/// the Basic Multilingual Plane.
fn is_whitespace(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(char::is_whitespace)
}

/// The estimated heights of the elements of a block, summed from the first one.
///
/// The estimated places of elements without a fragment follow these sums. They hold for one width
/// and the distances of one style.
#[derive(Clone, Debug, Default)]
pub(super) struct EstimatedHeights {
    basis: Option<(f64, EstimateMetrics)>,
    /// The sum of the heights before each element, from the second element on.
    sums: Vec<f64>,
}

impl EstimatedHeights {
    /// Returns the estimated height of the elements before an index.
    pub(super) fn before(&self, index: usize) -> f64 {
        let last = index.min(self.sums.len());
        last.checked_sub(1).map_or(0.0, |last| self.sums[last])
    }

    /// Sums the heights of the elements that have no sum yet.
    pub(super) fn sum(
        &mut self,
        elements: &Elements,
        width: f64,
        metrics: &EstimateMetrics,
        host: &mut dyn Host,
    ) {
        let basis = Some((width, *metrics));
        if self.basis != basis {
            self.basis = basis;
            self.sums.clear();
        }
        for index in self.sums.len()..elements.len() {
            let height = metrics.height(elements, index..index + 1, width, host);
            self.sums.push(self.before(index) + height);
        }
    }

    /// Discards the sums that hold the height of an element or of one after it.
    pub(super) fn discard(&mut self, first: usize) {
        self.sums.truncate(first);
    }
}
