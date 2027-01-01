//! The heights that blocks have before they are laid out.

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{RecordKind, TextCounts, TextMetrics};

use super::elements::{ElementCounts, Elements};
use super::{Host, TextElement};
use crate::block_text::{ImageRequest, box_size};
use crate::document::DocumentStyle;
use crate::images::images_without_text;
use crate::script_sample::LineFill;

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
    /// How the text fills its lines, or `None` until the document learned its script.
    fill: Option<LineFill>,
}

impl EstimateMetrics {
    /// Returns the distances for a block, whose rows take the font of the quote around them.
    ///
    /// The parts of one block have no space between blocks.
    pub(super) fn new(style: &DocumentStyle, elements: &Elements, fill: Option<LineFill>) -> Self {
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
            fill,
        }
    }

    /// Returns the same distances for text that fills its lines in another way.
    pub(super) const fn with_fill(self, fill: LineFill) -> Self {
        Self {
            fill: Some(fill),
            ..self
        }
    }

    /// Estimates the height of some elements of a block in whole points, which is 0 for none.
    ///
    /// An image that shares its line with no text counts with the height of its box, except in a
    /// table. The app would have to size the images of every row of a long table at once.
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
        if kind != Some(RecordKind::Table) {
            for element in elements.with_images(range.clone()) {
                images = self.add_images(images, element, width, host);
            }
        }
        if elements.wraps_like_paragraphs() {
            let follows_text = range.start > 0;
            return self.text_height(elements, &counts, follows_text, width, images);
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

    /// Estimates the height of paragraphs in the size of the body.
    ///
    /// The space of a paragraph separates it from the one before it, so the first paragraph of a
    /// block has none, and neither have the items of a list without space between them.
    fn text_height(
        &self,
        elements: &Elements,
        counts: &ElementCounts,
        follows_text: bool,
        width: f64,
        images: f64,
    ) -> f64 {
        let spacing = if elements.is_tight_list() {
            0.0
        } else {
            self.body.paragraph_spacing
        };
        let mut metrics = TextMetrics {
            paragraph_spacing: 0.0,
            block_spacing: spacing,
            ..self.body
        };
        let mut width = width;
        if let Some(fill) = self.fill {
            metrics.point_size = fill.half_em * 2.0;
            metrics.line_height = fill.line_height;
            width = fill.text_per_line;
        }
        let counts = TextCounts {
            half_ems: counts.half_ems,
            lines: (counts.paragraphs + counts.line_breaks).max(1),
            paragraphs: counts.paragraphs + usize::from(follows_text),
        };
        counts.estimated_height(&metrics, width, images)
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
                cell: None,
            };
            let image = box_size(host.image_size(element, &request, self.text_size));
            let image_height = image.map_or(0.0, |(_, height)| height);
            height += (image_height - self.body.line_height).max(0.0);
        }
        height
    }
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
