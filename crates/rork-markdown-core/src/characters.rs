//! The facts about single characters that `CommonMark` takes from Unicode and the HTML Standard.
//!
//! The answers come from tables that `make tables` generates from pinned copies of the Unicode
//! Character Database and of the HTML Standard's named character references. `NOTICE` names the
//! versions and carries their licenses.

mod strings;
mod tables;

use std::cmp::Ordering;

use strings::{StringMap, byte_count};

/// Returns the text that a named character reference stands for, or `None` when the HTML Standard
/// defines no reference with that name.
///
/// The name comes without its leading `&` and trailing `;`, and it is case-sensitive, so `amp` and
/// `AMP` both stand for `&` while `Amp` stands for nothing. Only the names that the HTML Standard
/// defines with a trailing semicolon count, because `CommonMark` recognizes a reference only when
/// one ends it. The text holds one or two characters.
#[must_use]
pub fn entity(name: &str) -> Option<&'static str> {
    ENTITIES.get(name)
}

static ENTITIES: StringMap<{ tables::ENTITIES.len() }, { byte_count(&tables::ENTITIES) }> =
    StringMap::new(&tables::ENTITIES);

/// Returns the full case folding of a character, or `None` when the character folds to itself.
///
/// The folding is the one that `CommonMark` compares link labels by, made of the mappings that the
/// Unicode Character Database marks common or full. It can hold up to three characters, as `ß`
/// folds to `ss`.
#[must_use]
pub fn case_fold(character: char) -> Option<&'static str> {
    CASE_FOLDING.get(character.encode_utf8(&mut [0; 4]))
}

static CASE_FOLDING: StringMap<
    { tables::CASE_FOLDING.len() },
    { byte_count(&tables::CASE_FOLDING) },
> = StringMap::new(&tables::CASE_FOLDING);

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
/// The width estimates how much of a line the text takes before it is laid out. It reads the
/// text eight bytes at a time, so only the lead bytes of characters of three or four bytes go
/// through a table one by one.
#[must_use]
pub fn width_in_half_ems(text: &[u8]) -> usize {
    if text.is_ascii() {
        return text.len();
    }
    let (words, rest) = text.as_chunks::<8>();
    let words = words
        .iter()
        .enumerate()
        .map(|(number, word)| word_half_ems(text, 8 * number, u64::from_le_bytes(*word)));
    let start = text.len() - rest.len();
    words.sum::<usize>()
        + (start..text.len())
            .map(|index| half_ems_at(text, index))
            .sum::<usize>()
}

/// The high bit of each byte of a word of eight bytes.
pub(crate) const HIGH_BITS: u64 = 0x8080_8080_8080_8080;

/// Returns the width in half ems of the characters that start in the eight bytes of `text` from
/// `offset`, which `word` holds in little-endian order.
///
/// Each byte that does not continue a character adds one half em. A byte continues a character
/// when its top two bits are `10`, and a byte of the form `111xxxxx` leads three or four bytes, so
/// bit operations on the whole word find both, and only those leads look up the table.
pub(crate) fn word_half_ems(text: &[u8], offset: usize, word: u64) -> usize {
    if word & HIGH_BITS == 0 {
        return 8;
    }
    let continuations = (word & !(word << 1) & HIGH_BITS).count_ones() as usize;
    let mut leads = word & (word << 1) & (word << 2) & HIGH_BITS;
    let mut wide = 0;
    while leads != 0 {
        let index = offset + leads.trailing_zeros() as usize / 8;
        wide += usize::from(is_wide_at(text, index));
        leads &= leads - 1;
    }
    8 - continuations + wide
}

/// Returns the width in half ems of the character whose UTF-8 encoding starts at `index` of
/// `text`, or 0 at a byte that continues a character.
pub(crate) fn half_ems_at(text: &[u8], index: usize) -> usize {
    match text.get(index) {
        Some(&lead) if lead & 0xC0 == 0x80 => 0,
        Some(_) => 1 + usize::from(is_wide_at(text, index)),
        None => 0,
    }
}

/// Returns whether the character whose UTF-8 encoding starts at `index` of `text` is Wide or
/// Fullwidth.
///
/// Wide characters start at U+1100, so a lead byte below `0xE1` never starts one. A lead byte
/// whose sequence `text` cuts short or that is not valid UTF-8 starts none either. A character in
/// the Basic Multilingual Plane reads one bit of a table instead of the ranges.
fn is_wide_at(text: &[u8], index: usize) -> bool {
    let Some(&lead) = text.get(index) else {
        return false;
    };
    if lead < 0xE1 {
        return false;
    }
    if lead < 0xF0 {
        let (Some(&second), Some(&third)) = (text.get(index + 1), text.get(index + 2)) else {
            return false;
        };
        if second & 0xC0 != 0x80 || third & 0xC0 != 0x80 {
            return false;
        }
        let scalar = usize::from(lead & 0x0F) << 12
            | usize::from(second & 0x3F) << 6
            | usize::from(third & 0x3F);
        return BASIC_WIDE[scalar / 64] >> (scalar % 64) & 1 == 1;
    }
    text.get(index..index + 4)
        .and_then(|bytes| str::from_utf8(bytes).ok())
        .and_then(|character| character.chars().next())
        .is_some_and(is_wide)
}

/// One bit for each code point of the Basic Multilingual Plane, set for the Wide and Fullwidth
/// characters, with bit `n % 64` of word `n / 64` for code point `n`.
static BASIC_WIDE: [u64; 1024] = basic_wide();

const fn basic_wide() -> [u64; 1024] {
    let mut words = [0; 1024];
    let mut range = 0;
    while range < tables::WIDE.len() {
        let (first, last) = tables::WIDE[range];
        let mut scalar = first as u32;
        while scalar <= last as u32 && scalar < 0x1_0000 {
            words[scalar as usize / 64] |= 1 << (scalar % 64);
            scalar += 1;
        }
        range += 1;
    }
    words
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
    use super::{
        case_fold, entity, is_punctuation, is_whitespace, is_wide, tables, width_in_half_ems,
    };

    #[test]
    fn a_lead_byte_without_its_continuation_bytes_counts_one_half_em() {
        assert_eq!(width_in_half_ems(&[0xE4, 0x41, 0x41]), 3);
        assert_eq!(width_in_half_ems(&[0xE4, 0xB8, 0x41]), 2);
        assert_eq!(width_in_half_ems(&[0xF0, 0x84, 0xB8, 0x80]), 1);
        assert_eq!(width_in_half_ems(&[0xF8, 0x84, 0xB8, 0x80]), 1);
        assert_eq!(width_in_half_ems(&[0xF0, 0x9F, 0x8D, 0x41]), 2);
    }

    #[test]
    fn counts_each_character_as_wide_exactly_when_its_range_is() {
        for character in (0..=0x10_FFFF).filter_map(char::from_u32) {
            let text = format!("ab{character}");
            assert_eq!(
                width_in_half_ems(text.as_bytes()),
                3 + usize::from(is_wide(character)),
                "U+{:04X}",
                u32::from(character)
            );
        }
    }

    #[test]
    fn finds_every_entry_of_its_tables() {
        for (name, text) in tables::ENTITIES {
            assert_eq!(entity(name), Some(text), "{name}");
        }
        for (character, folding) in tables::CASE_FOLDING {
            assert_eq!(case_fold(character.parse().unwrap()), Some(folding));
        }
    }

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
