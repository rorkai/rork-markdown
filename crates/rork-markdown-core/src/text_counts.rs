//! The counts of a document's text that estimate its height before it is laid out.

use crate::characters::{self, HIGH_BITS};

/// The counts of a document's text that estimate its height before its blocks are known.
///
/// Each character counts as it counts in the width that the text segments of a patch carry. The
/// count reads the Markdown source, so it also counts the syntax that segments leave out, such as
/// the `*` around emphasis.
///
/// ```
/// use rork_markdown_core::TextCounts;
///
/// let counts = TextCounts::from_bytes("日本\n\nab  \n   \n".as_bytes());
/// assert_eq!(counts.half_ems, 15);
/// assert_eq!(counts.lines, 2);
/// assert_eq!(counts.paragraphs, 2);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextCounts {
    /// The width of the text in half ems, two for each Wide or Fullwidth character and one for
    /// every other character, line breaks included.
    pub half_ems: usize,

    /// The number of lines that hold text, ended by a line feed, a carriage return or both.
    ///
    /// A line of spaces holds no text.
    pub lines: usize,

    /// The number of runs of lines between blank lines.
    pub paragraphs: usize,
}

impl TextCounts {
    /// Counts UTF-8 text.
    ///
    /// It reads the text eight bytes at a time. Bit operations on a word give its width, and only
    /// the lead bytes of characters of three or four bytes look up a table. One comparison tells
    /// whether a word without a line break holds more than spaces, so only a word with a line
    /// break goes through its bytes one by one, and the count is fastest when lines are long.
    /// Bytes that are not UTF-8 count one half em for each byte that does not continue a
    /// character.
    #[must_use]
    pub fn from_bytes(text: &[u8]) -> Self {
        let mut lines = LineCounter::default();
        let mut half_ems = 0;
        let (words, rest) = text.as_chunks::<8>();
        for (number, bytes) in words.iter().enumerate() {
            let word = u64::from_le_bytes(*bytes);
            half_ems += characters::word_half_ems(text, 8 * number, word);
            if holds(word, b'\n') || holds(word, b'\r') {
                for &byte in bytes {
                    lines.read(byte);
                }
            } else {
                lines.read_without_break(word != SPACES);
            }
        }
        let start = text.len() - rest.len();
        for (offset, &byte) in rest.iter().enumerate() {
            half_ems += characters::half_ems_at(text, start + offset);
            lines.read(byte);
        }
        lines.end();
        Self {
            half_ems,
            lines: lines.lines,
            paragraphs: lines.paragraphs,
        }
    }

    /// Estimates the height of the text in points when it wraps at a width.
    ///
    /// Every line of the text can wrap onto more lines, and on average the last of these is half
    /// full. So the text fills half a line for each of its lines plus its width over the width of a
    /// line, and never fewer lines than it has. Even at a width of 0, a line is half an em wide.
    /// `image_height` is the height that its images take beyond their lines. The result is rounded
    /// up to a whole point.
    ///
    /// The counts can also be those of a parsed block or a part of it. Each paragraph, heading and
    /// table row then counts as a paragraph, and `lines` is their number plus that of the line
    /// breaks. A code block has its number of lines, no paragraphs and an infinite width, which
    /// estimates it as if no line wraps. Every block has at least one line, also without text.
    ///
    /// # Example
    ///
    /// ```
    /// use rork_markdown_core::{TextCounts, TextMetrics};
    ///
    /// let counts = TextCounts { half_ems: 100, lines: 1, paragraphs: 1 };
    /// let metrics = TextMetrics {
    ///     point_size: 20.0,
    ///     line_height: 25.0,
    ///     paragraph_spacing: 10.0,
    ///     block_spacing: 15.0,
    /// };
    /// assert_eq!(counts.estimated_height(&metrics, 400.0, 0.0), 85.0);
    /// assert_eq!(counts.estimated_height(&metrics, f64::INFINITY, 0.0), 35.0);
    /// ```
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "The counts of any text that fits in memory stay far below 2^53."
    )]
    pub fn estimated_height(&self, metrics: &TextMetrics, width: f64, image_height: f64) -> f64 {
        let half_ems_per_line = (width / (metrics.point_size * 0.5)).max(1.0);
        let starts = self.lines as f64;
        let lines = starts.max(starts / 2.0 + self.half_ems as f64 / half_ems_per_line);
        let gaps = self.paragraphs.saturating_sub(1) as f64;
        let text = lines * metrics.line_height + self.paragraphs as f64 * metrics.paragraph_spacing;
        (text + gaps * metrics.block_spacing + image_height).ceil()
    }
}

/// The measures of a style that estimate the height of its text, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextMetrics {
    /// The point size of the text, which is one em.
    pub point_size: f64,

    /// The distance between the tops of two lines.
    pub line_height: f64,

    /// The space that each paragraph adds to its lines.
    pub paragraph_spacing: f64,

    /// The space that each paragraph after the first one adds.
    ///
    /// It is the space between two blocks for the counts of a source, where every paragraph stands
    /// for a block, and 0 for those of a parsed block.
    pub block_spacing: f64,
}

const LOW_BITS: u64 = 0x0101_0101_0101_0101;
const SPACES: u64 = 0x2020_2020_2020_2020;

/// Returns whether one of the eight bytes of a word equals a byte.
///
/// A byte equal to `byte` is zero in `differences`. Subtracting one from each byte sets the high
/// bit of a zero byte, and the mask keeps only the high bits that were clear before. Without a
/// zero byte nothing borrows, so no other byte sets its high bit.
fn holds(word: u64, byte: u8) -> bool {
    let differences = word ^ LOW_BITS.wrapping_mul(u64::from(byte));
    differences.wrapping_sub(LOW_BITS) & !differences & HIGH_BITS != 0
}

/// Counts lines and paragraphs as their bytes arrive.
#[derive(Default)]
struct LineCounter {
    lines: usize,
    paragraphs: usize,
    holds_text: bool,
    followed_text: bool,
    follows_return: bool,
}

impl LineCounter {
    fn read(&mut self, byte: u8) {
        if byte == b'\r' || (byte == b'\n' && !self.follows_return) {
            self.end_line();
        } else if byte != b' ' && byte != b'\n' {
            self.holds_text = true;
        }
        self.follows_return = byte == b'\r';
    }

    /// Reads bytes that hold no line feed or carriage return.
    fn read_without_break(&mut self, holds_text: bool) {
        self.holds_text |= holds_text;
        self.follows_return = false;
    }

    /// Ends the last line, which a text can end without a line break.
    fn end(&mut self) {
        if self.holds_text {
            self.lines += 1;
            if !self.followed_text {
                self.paragraphs += 1;
            }
        }
    }

    fn end_line(&mut self) {
        self.end();
        self.followed_text = self.holds_text;
        self.holds_text = false;
    }
}

#[cfg(test)]
mod tests {
    use super::TextCounts;
    use crate::characters::is_wide;

    #[test]
    fn counts_match_lines_and_widths_wherever_a_line_break_or_wide_character_falls() {
        let pieces = [
            "a", " ", "\n", "\r", "\r\n", "\t", "é", "日本", "😀", "\n\n", "  \n", "ｶ", "Ａ",
        ];
        for indent in 0..9 {
            for first in pieces {
                for second in pieces {
                    for third in pieces {
                        let text = format!("{}{first}{second}{third}", " ".repeat(indent));
                        assert_eq!(
                            TextCounts::from_bytes(text.as_bytes()),
                            counted(&text),
                            "{text:?}"
                        );
                    }
                }
            }
        }
    }

    /// Counts a text one character and one line at a time.
    fn counted(text: &str) -> TextCounts {
        let half_ems = text
            .chars()
            .map(|character| 1 + usize::from(is_wide(character)))
            .sum();
        let mut counts = TextCounts {
            half_ems,
            ..TextCounts::default()
        };
        let mut followed_text = false;
        for line in text.replace("\r\n", "\n").split(['\n', '\r']) {
            let holds_text = line.chars().any(|character| character != ' ');
            if holds_text {
                counts.lines += 1;
                if !followed_text {
                    counts.paragraphs += 1;
                }
            }
            followed_text = holds_text;
        }
        counts
    }
}
