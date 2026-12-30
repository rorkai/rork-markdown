//! The colors that a highlighter gives the lines of a block of code.
//!
//! A highlighter colors parts of the whole code of a block, and these parts can overlap and go over
//! several lines. The layout needs the colors of each line, because it lays out a long block in
//! pieces. [`line_colors`] cuts the parts of the highlighter to the lines, and
//! [`first_changed_line`] finds where the colors of a later call start to differ.
//!
//! Code that streams changes many times each second, and a highlighter can be slow. [`HighlightCalls`]
//! decides when the next call for a block starts.

use std::collections::{BinaryHeap, HashMap};
use std::hash::Hash;
use std::ops::Range;

use crate::block_text::CodeColor;
use crate::content::LINES_PER_ELEMENT;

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

/// Returns the colors of an element, whose lines count from its first one.
///
/// `colors` are those of the whole code in the order of [`line_colors`], and `element` is the index of
/// the element in the block. The time that the call takes grows with the colors of the element.
pub fn colors_of_element(
    colors: &[CodeColor],
    element: usize,
) -> impl Iterator<Item = CodeColor> + '_ {
    let first = element * LINES_PER_ELEMENT;
    let start = colors.partition_point(|color| (color.line as usize) < first);
    let of_element = colors[start..].iter().map_while(move |color| {
        let line = (color.line as usize).checked_sub(first)?;
        (line < LINES_PER_ELEMENT).then(|| (u32::try_from(line).unwrap_or(u32::MAX), color))
    });
    of_element.map(|(line, color)| CodeColor {
        line,
        ..color.clone()
    })
}

/// Returns the first line whose colors differ, or `None` when both color every line alike.
///
/// Both are in the order of the code, as [`line_colors`] returns them.
#[must_use]
pub fn first_changed_line(earlier: &[CodeColor], latest: &[CodeColor]) -> Option<u32> {
    let same = earlier.iter().zip(latest).take_while(|(a, b)| a == b);
    let same = same.count();
    let next = [earlier.get(same), latest.get(same)];
    next.into_iter().flatten().map(|color| color.line).min()
}

/// The calls of a highlighter for the blocks of code of a document.
///
/// A block has one call at a time. After a call, the host waits as long as the call took and then
/// ends the pause, so the calls for one block take at most half of one core, however slow the
/// highlighter is. Lines that end in the meantime wait for the next call, which receives all of them.
///
/// `K` names a block. A block that takes the place of another one needs another name.
#[derive(Clone, Debug)]
pub struct HighlightCalls<K> {
    blocks: HashMap<K, BlockCalls>,
    /// The number of the call that started last.
    latest: u64,
}

/// The calls for one block.
#[derive(Clone, Copy, Debug, Default)]
struct BlockCalls {
    /// The number of lines that the latest call received, or `None` when the block has no colors of
    /// the present highlighter.
    received: Option<usize>,
    /// The number of the call that runs or that the block still pauses after.
    running: Option<u64>,
    /// Whether that call received code or used a highlighter that the block no longer has.
    is_outdated: bool,
    /// Whether the block needs another call after that one.
    needs_call: bool,
}

impl<K: Copy + Eq + Hash> HighlightCalls<K> {
    /// Creates the calls of a document that has none yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            blocks: HashMap::new(),
            latest: 0,
        }
    }

    /// Returns the number of a call for the first lines of a block, which the host then makes.
    ///
    /// The result is `None` when the latest call received the same lines. It is also `None` during a
    /// call and the pause after it, and [`end_pause`](Self::end_pause) then asks for another one.
    pub fn start(&mut self, block: K, line_count: usize) -> Option<u64> {
        let calls = self.blocks.entry(block).or_default();
        if line_count == calls.received.unwrap_or(0) {
            return None;
        }
        if calls.running.is_some() {
            calls.needs_call = true;
            return None;
        }
        self.latest += 1;
        *calls = BlockCalls {
            received: Some(line_count),
            running: Some(self.latest),
            ..BlockCalls::default()
        };
        calls.running
    }

    /// Lets the next call for a block receive its lines again, because its code or the highlighter is
    /// another one now.
    pub fn restart(&mut self, block: K) {
        if let Some(calls) = self.blocks.get_mut(&block) {
            calls.received = None;
            calls.is_outdated = true;
        }
    }

    /// Lets the next call for every block receive its lines again.
    pub fn restart_all(&mut self) {
        for calls in self.blocks.values_mut() {
            calls.received = None;
            calls.is_outdated = true;
        }
    }

    /// Returns whether the colors of a call fit its block.
    #[must_use]
    pub fn is_current(&self, block: K, call: u64) -> bool {
        let calls = self.blocks.get(&block);
        calls.is_some_and(|calls| calls.running == Some(call) && !calls.is_outdated)
    }

    /// Ends the pause after a call, and returns whether the block needs another one.
    pub fn end_pause(&mut self, block: K, call: u64) -> bool {
        let calls = self.blocks.get_mut(&block);
        let Some(calls) = calls.filter(|calls| calls.running == Some(call)) else {
            return false;
        };
        calls.running = None;
        std::mem::take(&mut calls.needs_call)
    }

    /// Forgets the calls for the blocks that a document no longer has.
    pub fn retain(&mut self, mut is_kept: impl FnMut(K) -> bool) {
        self.blocks.retain(|block, _| is_kept(*block));
    }
}

impl<K: Copy + Eq + Hash> Default for HighlightCalls<K> {
    fn default() -> Self {
        Self::new()
    }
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

    #[test]
    fn colors_change_from_the_first_line_that_differs() {
        let earlier = [color(0, 0..3, 1), color(2, 0..3, 1), color(4, 0..3, 1)];
        assert_eq!(first_changed_line(&earlier, &earlier), None);
        assert_eq!(first_changed_line(&earlier, &earlier[..2]), Some(4));
        assert_eq!(first_changed_line(&[], &earlier), Some(0));
        let mut latest = earlier.to_vec();
        latest[2] = color(3, 0..1, 1);
        assert_eq!(first_changed_line(&earlier, &latest), Some(3));
        assert_eq!(first_changed_line(&latest, &earlier), Some(3));
    }

    #[test]
    fn an_element_has_the_colors_of_its_own_lines() {
        let colors = [31, 32, 33, 63, 64].map(|line| color(line, 0..3, line));
        let of = |element| colors_of_element(&colors, element).collect::<Vec<_>>();
        assert_eq!(of(0), [color(31, 0..3, 31)]);
        let expected = [color(0, 0..3, 32), color(1, 0..3, 33), color(31, 0..3, 63)];
        assert_eq!(of(1), expected);
        assert_eq!(of(2), [color(0, 0..3, 64)]);
        assert_eq!(of(3), []);
    }

    #[test]
    fn lines_that_end_during_a_call_wait_for_the_end_of_its_pause() {
        let mut calls = HighlightCalls::new();
        assert_eq!(calls.start("a", 0), None);
        let first = calls.start("a", 1).unwrap();
        assert_eq!(calls.start("a", 2), None);
        assert_eq!(calls.start("a", 3), None);
        assert!(calls.start("b", 1).is_some());
        assert!(calls.is_current("a", first));
        assert!(calls.end_pause("a", first));
        let second = calls.start("a", 3).unwrap();
        assert!(!calls.is_current("a", first));
        assert!(!calls.end_pause("a", first));
        assert!(!calls.end_pause("a", second));
        assert_eq!(calls.start("a", 3), None);
    }

    #[test]
    fn a_call_for_code_that_changed_has_no_colors_to_give() {
        let mut calls = HighlightCalls::new();
        let first = calls.start("a", 2).unwrap();
        calls.restart("a");
        assert_eq!(calls.start("a", 2), None);
        assert!(!calls.is_current("a", first));
        assert!(calls.end_pause("a", first));
        let second = calls.start("a", 2).unwrap();
        assert!(calls.is_current("a", second));
        assert!(!calls.end_pause("a", second));
        calls.restart_all();
        assert!(calls.start("a", 2).is_some());
        calls.retain(|block| block != "a");
        assert!(!calls.is_current("a", second + 1));
    }
}
