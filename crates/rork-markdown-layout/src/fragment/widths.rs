//! The widths of an element's text that decide how wide a column of a table is.

use std::ops::Range;

use super::text::{Text, parts};
use super::{LayoutInput, Line};
use crate::geometry::LineGroups;
use crate::table::MeasuredWords;

/// How far apart in points two parts of a word can lie and still count as touching.
const TOUCHING_TOLERANCE: f64 = 0.01;

/// The widths in whole points of a cell's text on lines that do not wrap.
///
/// [`CellWidths`](crate::table::CellWidths) tells what the width of a column takes from them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextWidths {
    /// The width of the widest line with the white space at its end.
    pub text: f64,
    /// The width of the widest measured word, which is at most that of the text.
    pub word: f64,
    /// The width of the widest piece of a formula that no line can break, or 0 without formulas.
    ///
    /// A piece counts with the space between it and the piece before it on its line.
    pub piece: f64,
}

impl TextWidths {
    /// Measures the text of an element on the lines that [`layout`](super::layout) gave it.
    ///
    /// `words` are the ranges that `measured` finds in the text, each on one line and in the order
    /// of the text. A line can end before each piece of a formula but the first, so the parts of a
    /// word on both sides count on their own.
    #[must_use]
    pub fn measure<G: LineGroups + ?Sized>(
        input: &LayoutInput<'_, G>,
        lines: &[Line],
        words: &[Range<u32>],
        measured: MeasuredWords,
    ) -> Self {
        let mut text = Text::new(input, lines.len());
        let mut words = words.iter().peekable();
        let mut widths = Self::default();
        let mut extents = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            widths.text = widths.text.max(line.reach).max(line.left + line.width);
            let mut inline_box_starts = Vec::new();
            for (group, part) in parts(text.line_groups(line.paragraph), line) {
                for inline_box in group
                    .inline_boxes_of(&part)
                    .filter(|inline_box| !inline_box.is_attachment)
                {
                    widths.piece = widths
                        .piece
                        .max(f64::from(inline_box.right - inline_box.left));
                    if inline_box.text_start > inline_box.object_text_start {
                        inline_box_starts.push(inline_box.text_start);
                    }
                }
            }
            let characters = text.characters(lines, index);
            if words.peek().is_none_or(|word| word.start >= characters.end) {
                continue;
            }
            inline_box_starts.sort_unstable();
            let start = text.paragraph_start(line.paragraph);
            let mut clusters = text.clusters(index, line).iter().peekable();
            while let Some(word) = words.next_if(|word| word.start < characters.end) {
                let from = match measured {
                    MeasuredWords::First => characters.start,
                    MeasuredWords::Every => word.start,
                };
                let (from, to) = (from.saturating_sub(start), word.end.saturating_sub(start));
                while clusters
                    .next_if(|cluster| cluster.text.end <= from)
                    .is_some()
                {}
                while let Some(cluster) = clusters.next_if(|cluster| cluster.text.start < to) {
                    if inline_box_starts.binary_search(&cluster.text.start).is_ok() {
                        widths.word = widths.word.max(joined_width(&mut extents));
                    }
                    let (left, right) = (f64::from(cluster.start), f64::from(cluster.end));
                    extents.push((left.min(right), left.max(right)));
                }
                widths.word = widths.word.max(joined_width(&mut extents));
            }
        }
        let text = widths.text.ceil();
        Self {
            text,
            word: widths.word.ceil().min(text),
            piece: widths.piece.ceil(),
        }
    }
}

/// Returns the width that some parts of a line take without the text between them, and empties
/// `parts`.
///
/// Text of both directions can put other words between the parts of one.
fn joined_width(parts: &mut Vec<(f64, f64)>) -> f64 {
    parts.sort_by(|first, second| first.0.total_cmp(&second.0));
    let mut width = 0.0;
    let mut end = f64::NEG_INFINITY;
    for (left, right) in parts.drain(..) {
        let start = if left > end + TOUCHING_TOLERANCE {
            left
        } else {
            end
        };
        width += (right - start).max(0.0);
        end = end.max(right);
    }
    width
}
