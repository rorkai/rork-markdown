//! Finds the letters, the words and the paragraphs that a reader steps through in a spoken text.

use std::ops::Range;

use crate::analysis::BreakIterator;
use crate::document::TextUnit;
use crate::text_units::TextUnits;

/// Returns the unit of a spoken text after an offset, or the one before it, or `None` when the text
/// has no more on that side.
///
/// The offset is where the last step ended. From the middle of a word, the step takes the rest of
/// the word on that side, and from inside a character it takes all of that character. A step by paragraphs skips the empty ones. Lines are those that a line
/// feed ends, because the text has no layout, and a step by [`TextUnit::Document`] takes all the
/// rest.
///
/// # Examples
///
/// ```
/// use rork_markdown_layout::accessibility::text_beside;
/// use rork_markdown_layout::document::TextUnit;
///
/// let text: Vec<u16> = "Water, then sun".encode_utf16().collect();
/// assert_eq!(text_beside(&text, 5, TextUnit::Word, true, None), Some(7..11));
/// assert_eq!(text_beside(&text, 7, TextUnit::Word, false, None), Some(0..5));
/// assert_eq!(text_beside(&text, 15, TextUnit::Word, true, None), None);
/// ```
#[must_use]
pub fn text_beside(
    text: &[u16],
    offset: u32,
    unit: TextUnit,
    is_forward: bool,
    break_iterator: Option<&dyn BreakIterator>,
) -> Option<Range<u32>> {
    let units = TextUnits::of_text(text, break_iterator);
    let length = u32::try_from(text.len()).unwrap_or(u32::MAX);
    let character = if is_forward {
        units.character_with(offset)?
    } else {
        units.character_with(offset.min(length).checked_sub(1)?)?
    };
    let given = offset;
    let offset = if is_forward {
        character.start
    } else {
        character.end
    };
    match (unit, is_forward) {
        (TextUnit::Character, _) => Some(character),
        (TextUnit::Word, true) => {
            let end = units.word_end_after(offset)?;
            let word = units.word_at(end.checked_sub(1)?)?;
            Some(word.start.max(offset)..end)
        }
        (TextUnit::Word, false) => {
            let start = units.word_start_before(offset)?;
            let word = units.word_at(start)?;
            Some(start..word.end.min(offset))
        }
        (TextUnit::Line | TextUnit::Paragraph, true) => {
            let mut start = offset;
            while start < length {
                let paragraph = units.paragraph_at(start);
                if paragraph.end > start.max(given) {
                    return Some(start..paragraph.end);
                }
                start = paragraph.end + 1;
            }
            None
        }
        (TextUnit::Line | TextUnit::Paragraph, false) => {
            let mut end = offset;
            loop {
                let paragraph = units.paragraph_at(end);
                if paragraph.start < end {
                    return Some(paragraph.start..end.min(paragraph.end));
                }
                end = paragraph.start.checked_sub(1)?;
            }
        }
        (TextUnit::Document, true) => Some(offset..length),
        (TextUnit::Document, false) => Some(0..offset),
    }
}
