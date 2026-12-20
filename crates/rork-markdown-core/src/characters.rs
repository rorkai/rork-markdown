//! The facts about single characters that `CommonMark` takes from Unicode and the HTML Standard.
//!
//! The answers come from tables that `make tables` generates from pinned copies of the Unicode
//! Character Database and of the HTML Standard's named character references. `NOTICE` names the
//! versions and carries their licenses.

mod tables;

use std::cmp::Ordering;

/// Returns the text that a named character reference stands for, or `None` when the HTML Standard
/// defines no reference with that name.
///
/// The name comes without its leading `&` and trailing `;`, and it is case-sensitive, so `amp` and
/// `AMP` both stand for `&` while `Amp` stands for nothing. Only the names that the HTML Standard
/// defines with a trailing semicolon count, because `CommonMark` recognizes a reference only when
/// one ends it. The text holds one or two characters.
#[must_use]
pub fn entity(name: &str) -> Option<&'static str> {
    tables::ENTITIES
        .binary_search_by(|(candidate, _)| candidate.cmp(&name))
        .ok()
        .and_then(|index| tables::ENTITIES.get(index))
        .map(|(_, text)| *text)
}

/// Returns the full case folding of a character, or `None` when the character folds to itself.
///
/// The folding is the one that `CommonMark` compares link labels by, made of the mappings that the
/// Unicode Character Database marks common or full. It can hold up to three characters, as `ß`
/// folds to `ss`.
#[must_use]
pub fn case_fold(character: char) -> Option<&'static str> {
    tables::CASE_FOLDING
        .binary_search_by(|(candidate, _)| candidate.cmp(&character))
        .ok()
        .and_then(|index| tables::CASE_FOLDING.get(index))
        .map(|(_, folding)| *folding)
}

/// Returns whether a character is a Unicode punctuation character as `CommonMark` defines one, which
/// is any character in the general categories P and S.
#[must_use]
pub fn is_punctuation(character: char) -> bool {
    in_ranges(&tables::PUNCTUATION, character)
}

/// Returns whether a character is a Unicode whitespace character as `CommonMark` defines one, which
/// is a tab, a line feed, a form feed, a carriage return or any character in the general category
/// Zs.
#[must_use]
pub fn is_whitespace(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\u{c}' | '\r')
        || in_ranges(&tables::SPACE_SEPARATORS, character)
}

/// Returns whether a character is in the Unicode general categories Lt, N, M or Cf. Such a
/// character reads as part of the word around it. It is a titlecase letter, a digit or another
/// number, a mark that shows as part of the character before it, or a format character such as a
/// zero-width joiner that shows nothing between the characters around it.
#[must_use]
pub fn is_word_part(character: char) -> bool {
    in_ranges(&tables::WORD_PARTS, character)
}

/// Returns whether a character is a prepended concatenation mark or another character whose
/// `Grapheme_Cluster_Break` is Prepend, which joins the character after it into one grapheme
/// cluster.
#[must_use]
pub fn is_prepend(character: char) -> bool {
    in_ranges(&tables::PREPEND, character)
}

/// Returns whether a character's `East_Asian_Width` is Wide or Fullwidth, so that it takes about
/// an em, twice the width of most other characters.
#[must_use]
pub fn is_wide(character: char) -> bool {
    in_ranges(&tables::WIDE, character)
}

/// Returns the width of UTF-8 text in half ems, two for each Wide or Fullwidth character and one
/// for every other character.
///
/// The width estimates how much of a line the text takes before it is laid out. Eight bytes of
/// ASCII add eight half ems at once, so only text outside ASCII goes through its bytes one by one.
#[must_use]
pub fn width_in_half_ems(text: &[u8]) -> usize {
    let (words, rest) = text.as_chunks::<8>();
    let mut width = 0;
    for (number, word) in words.iter().enumerate() {
        if u64::from_le_bytes(*word) & HIGH_BITS == 0 {
            width += 8;
        } else {
            width += (8 * number..8 * number + 8)
                .map(|byte| half_ems_at(text, byte))
                .sum::<usize>();
        }
    }
    width
        + (text.len() - rest.len()..text.len())
            .map(|byte| half_ems_at(text, byte))
            .sum::<usize>()
}

/// The high bit of each byte of a word of eight bytes.
pub(crate) const HIGH_BITS: u64 = 0x8080_8080_8080_8080;

/// Returns the width in half ems of the character whose UTF-8 encoding starts at `index` of
/// `text`, or 0 at a byte that continues a character.
///
/// A Wide or Fullwidth character takes two half ems and every other character one. Wide
/// characters start at U+1100, so only a lead byte of three or four bytes needs the table. A lead
/// byte whose sequence `text` cuts short or that does not encode a character takes one half em.
pub(crate) fn half_ems_at(text: &[u8], index: usize) -> usize {
    let Some(&lead) = text.get(index) else {
        return 0;
    };
    if lead & 0xC0 == 0x80 {
        return 0;
    }
    if lead < 0xE1 {
        return 1;
    }
    let (length, bits) = if lead < 0xF0 {
        (3, u32::from(lead & 0x0F))
    } else {
        (4, u32::from(lead & 0x07))
    };
    let Some(rest) = text.get(index + 1..index + length) else {
        return 1;
    };
    let scalar = rest
        .iter()
        .fold(bits, |scalar, &byte| (scalar << 6) | u32::from(byte & 0x3F));
    char::from_u32(scalar).map_or(1, |character| 1 + usize::from(is_wide(character)))
}

fn in_ranges(ranges: &[(char, char)], character: char) -> bool {
    ranges
        .binary_search_by(|&(first, last)| {
            if last < character {
                Ordering::Less
            } else if first > character {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        })
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::{case_fold, entity, is_punctuation, is_whitespace};

    #[test]
    fn finds_references_by_their_exact_name() {
        assert_eq!(entity("amp"), Some("&"));
        assert_eq!(entity("AMP"), Some("&"));
        assert_eq!(entity("Amp"), None);
        assert_eq!(entity("AElig"), Some("Æ"));
        assert_eq!(entity("ngE"), Some("\u{2267}\u{338}"));
        assert_eq!(entity("zwnj"), Some("\u{200c}"));
        assert_eq!(entity("&amp;"), None);
        assert_eq!(entity(""), None);
    }

    #[test]
    fn folds_characters_the_way_link_labels_compare() {
        assert_eq!(case_fold('A'), Some("a"));
        assert_eq!(case_fold('ß'), Some("ss"));
        assert_eq!(case_fold('ẞ'), Some("ss"));
        assert_eq!(case_fold('ﬃ'), Some("ffi"));
        assert_eq!(case_fold('Σ'), Some("σ"));
        assert_eq!(case_fold('ς'), Some("σ"));
        assert_eq!(case_fold('a'), None);
        assert_eq!(case_fold('1'), None);
    }

    #[test]
    fn counts_symbols_as_punctuation() {
        for character in ['!', '~', '$', '+', '`', '¿', '€', '😀', '\u{2010}'] {
            assert!(is_punctuation(character), "{character:?}");
        }
        for character in ['a', ' ', '0', '\u{0}', 'é', '\u{10ffff}'] {
            assert!(!is_punctuation(character), "{character:?}");
        }
    }

    #[test]
    fn counts_space_separators_and_four_controls_as_whitespace() {
        for character in [
            ' ', '\t', '\n', '\u{c}', '\r', '\u{a0}', '\u{2003}', '\u{3000}',
        ] {
            assert!(is_whitespace(character), "{character:?}");
        }
        for character in ['\u{b}', '\u{85}', '\u{200b}', '\u{2028}', '\u{feff}', 'a'] {
            assert!(!is_whitespace(character), "{character:?}");
        }
    }
}
