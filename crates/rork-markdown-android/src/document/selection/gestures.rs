//! How a finger and a mouse change a selection, as in a `TextView`.

use std::cmp::Ordering;
use std::ops::Range;

use rork_markdown_layout::document::{Caret, DocumentText, TextPosition, TextUnit};
use rork_markdown_layout::geometry::Affinity;

use crate::elements::Fragment;

type Text<'a> = DocumentText<'a, Fragment>;

/// A handle under a finger.
///
/// It jumps to the end of a word while the selection grows, once it comes to the middle of the word.
/// In a word with an odd number of letters, it jumps one letter before the middle one ends, as in a
/// `TextView`. While the selection shrinks, the handle goes by characters.
#[derive(Clone, Copy)]
pub struct Handle {
    /// Whether it is the one at the end of the selection.
    pub is_end: bool,
    /// How far to the right of the handle the finger is, because the handle jumped to the end of a
    /// word.
    ahead: f64,
    /// Whether the handle came to a stop inside a word, whose other letters it then goes through
    /// one by one.
    is_in_word: bool,
}

impl Handle {
    pub const fn new(is_end: bool) -> Self {
        Self {
            is_end,
            ahead: 0.0,
            is_in_word: false,
        }
    }

    /// Returns the selection after the finger moved to a point.
    ///
    /// The two ends of a selection cannot cross, and one character stays selected.
    pub fn drag(
        &mut self,
        text: &mut Text<'_>,
        range: &Range<TextPosition>,
        x: f64,
        y: f64,
    ) -> Option<Range<TextPosition>> {
        let (place, other) = if self.is_end {
            (range.end, range.start)
        } else {
            (range.start, range.end)
        };
        let touched = text.caret_at(x, y)?.position;
        let next = if self.goes_on(text, place, touched) {
            let next = self.grown(text, place, touched);
            self.ahead = if next == touched {
                0.0
            } else {
                x - x_of(text, next, self.is_end).unwrap_or(x)
            };
            next
        } else {
            let beside = text.caret_at(x - self.ahead, y)?.position;
            if self.goes_on(text, beside, place) {
                beside
            } else {
                if beside != place {
                    self.ahead = x - x_of(text, place, self.is_end).unwrap_or(x);
                }
                place
            }
        };
        let word = text.word_at(next);
        self.is_in_word = word.is_some_and(|word| word.start != next && word.end != next);
        let next = if self.goes_on(text, other, next) {
            next
        } else {
            let caret = Caret {
                position: other,
                affinity: Affinity::Downstream,
            };
            let beside = if self.is_end {
                text.caret_after(caret, TextUnit::Character)
            } else {
                text.caret_before(caret, TextUnit::Character)
            };
            beside?.position
        };
        Some(if self.is_end {
            other..next
        } else {
            next..other
        })
    }

    /// Returns whether a handle that moves from one place to the other makes the selection larger.
    fn goes_on(self, text: &Text<'_>, from: TextPosition, to: TextPosition) -> bool {
        let expected = if self.is_end {
            Ordering::Greater
        } else {
            Ordering::Less
        };
        text.document().position_order(to, from) == Some(expected)
    }

    /// Returns where a selection ends that grows to a place.
    fn grown(self, text: &mut Text<'_>, from: TextPosition, touched: TextPosition) -> TextPosition {
        let Some(word) = text.word_at(touched).filter(|_| !self.is_in_word) else {
            return touched;
        };
        let half = (word.end.offset - word.start.offset) / 2;
        let (near, far, is_past_half) = if self.is_end {
            let is_past_half = touched.offset >= word.start.offset + half;
            (word.start, word.end, is_past_half)
        } else {
            let is_past_half = touched.offset <= word.end.offset - half;
            (word.end, word.start, is_past_half)
        };
        if is_past_half {
            far
        } else if self.goes_on(text, from, near) {
            near
        } else {
            from
        }
    }
}

/// Returns the distance from the left edge to an end of a selection.
fn x_of(text: &mut Text<'_>, position: TextPosition, is_end: bool) -> Option<f64> {
    text.caret_frame(caret(position, is_end))
        .map(|frame| frame.left)
}

/// Returns the caret at an end of a selection, whose end lies on the line of the text before it.
pub fn caret(position: TextPosition, is_end: bool) -> Caret {
    let affinity = if is_end {
        Affinity::Upstream
    } else {
        Affinity::Downstream
    };
    Caret { position, affinity }
}

/// Returns the range that holds two others.
pub fn joined(
    text: &Text<'_>,
    first: &Range<TextPosition>,
    second: &Range<TextPosition>,
) -> Option<Range<TextPosition>> {
    let start = match text.document().position_order(first.start, second.start)? {
        Ordering::Greater => second.start,
        _ => first.start,
    };
    let end = match text.document().position_order(first.end, second.end)? {
        Ordering::Less => second.end,
        _ => first.end,
    };
    Some(start..end)
}
