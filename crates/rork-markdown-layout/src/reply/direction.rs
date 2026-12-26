//! The direction that the letters of a text give it.

use std::ops::RangeInclusive;

use icu_properties::CodePointSetData;
use icu_properties::props::Alphabetic;

use crate::display_list::WritingDirection;

/// The blocks of the scripts that run right to left, with their digits and marks.
const RIGHT_TO_LEFT: [RangeInclusive<char>; 6] = [
    '\u{0590}'..='\u{08FF}',
    '\u{200F}'..='\u{200F}',
    '\u{FB1D}'..='\u{FDFF}',
    '\u{FE70}'..='\u{FEFC}',
    '\u{10800}'..='\u{10FFF}',
    '\u{1E800}'..='\u{1EFFF}',
];

/// Finds the direction that the first letter of a paragraph gives it.
///
/// A line takes its direction from its first strong character, as UAX #9 says. This rule is another
/// one. It looks for a letter, so the flag before an Arabic word leaves the direction to the word.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FirstLetter {
    /// The number of isolates that the text so far opened and did not close.
    open_isolates: usize,
}

impl FirstLetter {
    /// Returns the direction of the first letter or directional mark outside directional isolates
    /// in the next part of the paragraph, or `None` without one.
    pub(crate) fn direction(&mut self, text: &str) -> Option<WritingDirection> {
        let letters = CodePointSetData::new::<Alphabetic>();
        for character in text.chars() {
            match character {
                '\u{2066}'..='\u{2068}' => self.open_isolates += 1,
                '\u{2069}' => self.open_isolates = self.open_isolates.saturating_sub(1),
                _ if self.open_isolates > 0 => {}
                '\u{200E}' => return Some(WritingDirection::LeftToRight),
                '\u{200F}' | '\u{061C}' => return Some(WritingDirection::RightToLeft),
                _ if letters.contains(character) => {
                    let is_right_to_left =
                        RIGHT_TO_LEFT.iter().any(|range| range.contains(&character));
                    return Some(if is_right_to_left {
                        WritingDirection::RightToLeft
                    } else {
                        WritingDirection::LeftToRight
                    });
                }
                _ => {}
            }
        }
        None
    }
}
