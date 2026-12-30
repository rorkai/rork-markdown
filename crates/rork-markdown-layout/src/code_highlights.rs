//! The colors that a highlighter gives the lines of a block of code.
//!
//! A highlighter colors parts of the whole code of a block, and these parts can overlap and go over
//! several lines. The layout needs the colors of each line, because it lays out a long block in
//! pieces. [`line_colors`] cuts the parts of the highlighter to the lines.

use std::collections::BinaryHeap;
use std::ops::Range;

use crate::block_text::CodeColor;

/// A part of some code that a highlighter colors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeHighlight {
    /// The offsets of the part in UTF-16 code units from the start of the code.
    ///
    /// They can lie past the end of the code. A range that ends before it starts colors nothing.
    pub range: Range<u32>,
    /// The host's number of the color.
    pub color: u32,
}

/// Returns the colors of the lines of some code, in the order of the code.
///
/// The highlighter received the lines with a line feed between them, and `line_lengths` holds the
/// number of UTF-16 code units of each line without its line feed. The lines of the result count
/// from the first line of the code.
///
/// Where highlights overlap, the last one of them shows, and the others color what it leaves free. A
/// highlight that goes over several lines is cut where they end, so an empty line has no colors. No
/// two parts overlap, so there are at most as many as twice the highlights and the lines together.
///
/// # Examples
///
/// ```
/// use rork_markdown_layout::block_text::CodeColor;
/// use rork_markdown_layout::code_highlights::{CodeHighlight, line_colors};
///
/// // The code is "let a\nb".
/// let highlights = [
///     CodeHighlight { range: 0..7, color: 1 },
///     CodeHighlight { range: 0..3, color: 2 },
/// ];
/// let expected = [
///     CodeColor { line: 0, range: 0..3, color: 2 },
///     CodeColor { line: 0, range: 3..5, color: 1 },
///     CodeColor { line: 1, range: 0..1, color: 1 },
/// ];
/// assert_eq!(line_colors(&highlights, &[5, 1]), expected);
/// ```
#[must_use]
pub fn line_colors(highlights: &[CodeHighlight], line_lengths: &[u32]) -> Vec<CodeColor> {
    let mut colors = Vec::new();
    let mut lines = (0..).zip(line_lengths);
    let mut line = lines.next();
    let mut line_start = 0_u32;
    for part in shown_parts(highlights) {
        while let Some((index, &length)) = line {
            let line_end = line_start.saturating_add(length);
            let start = part.range.start.max(line_start);
            let end = part.range.end.min(line_end);
            if start < end {
                colors.push(CodeColor {
                    line: index,
                    range: start - line_start..end - line_start,
                    color: part.color,
                });
            }
            if part.range.end <= line_end {
                break;
            }
            line_start = line_end.saturating_add(1);
            line = lines.next();
        }
    }
    colors
}

/// Returns the parts of the code that show the color of one highlight each, in the order of the
/// code.
///
/// It goes once over the places where highlights start and end, and the heap holds those that go
/// over the present place. The time therefore does not grow with how far highlights overlap.
fn shown_parts(highlights: &[CodeHighlight]) -> Vec<CodeHighlight> {
    let filled = highlights.iter().enumerate();
    let filled = filled.filter(|(_, highlight)| !highlight.range.is_empty());
    let mut starts: Vec<_> = filled
        .map(|(index, highlight)| (highlight.range.start, index))
        .collect();
    let mut places: Vec<_> = starts
        .iter()
        .flat_map(|&(start, index)| [start, highlights[index].range.end])
        .collect();
    starts.sort_unstable();
    places.sort_unstable();
    places.dedup();

    let mut parts: Vec<CodeHighlight> = Vec::new();
    let mut open = BinaryHeap::new();
    let mut starts = starts.into_iter().peekable();
    for (position, &place) in places.iter().enumerate() {
        while let Some((_, index)) = starts.next_if(|(start, _)| *start == place) {
            open.push(index);
        }
        while open
            .peek()
            .is_some_and(|&index| highlights[index].range.end <= place)
        {
            open.pop();
        }
        let (Some(&shown), Some(&next)) = (open.peek(), places.get(position + 1)) else {
            continue;
        };
        let color = highlights[shown].color;
        match parts.last_mut() {
            Some(last) if last.range.end == place && last.color == color => last.range.end = next,
            _ => parts.push(CodeHighlight {
                range: place..next,
                color,
            }),
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn highlight(range: Range<u32>, color: u32) -> CodeHighlight {
        CodeHighlight { range, color }
    }

    fn color(line: u32, range: Range<u32>, color: u32) -> CodeColor {
        CodeColor { line, range, color }
    }

    #[test]
    fn the_last_of_the_highlights_that_overlap_shows() {
        let highlights = [
            highlight(0..10, 1),
            highlight(2..8, 2),
            highlight(4..6, 3),
            highlight(5..5, 4),
        ];
        let expected = [
            color(0, 0..2, 1),
            color(0, 2..4, 2),
            color(0, 4..6, 3),
            color(0, 6..8, 2),
            color(0, 8..10, 1),
        ];
        assert_eq!(line_colors(&highlights, &[10]), expected);
    }

    #[test]
    fn a_highlight_over_lines_colors_each_without_its_line_feed() {
        let expected = [color(0, 2..3, 7), color(2, 0..4, 7), color(3, 0..1, 7)];
        assert_eq!(line_colors(&[highlight(2..11, 7)], &[3, 0, 4, 5]), expected);
    }

    #[test]
    fn a_highlight_past_the_end_of_the_code_ends_with_it() {
        let highlights = [highlight(3..u32::MAX, 1), highlight(20..30, 2)];
        let expected = [color(0, 3..5, 1), color(1, 0..2, 1)];
        assert_eq!(line_colors(&highlights, &[5, 2]), expected);
        assert_eq!(line_colors(&highlights, &[]), []);
    }

    #[test]
    fn highlights_to_the_end_of_the_code_leave_one_color_on_each_line() {
        let count = 200;
        let starts = (0..count).map(|line| line * 5);
        let highlights: Vec<_> = starts
            .zip(1..)
            .map(|(start, color)| highlight(start..count * 5, color))
            .collect();
        let expected: Vec<_> = (0..count).map(|line| color(line, 0..4, line + 1)).collect();
        assert_eq!(line_colors(&highlights, &[4; 200]), expected);
    }
}
