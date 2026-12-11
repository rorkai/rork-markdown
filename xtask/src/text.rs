use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

/// Returns the lines of a text, split at LF, CRLF or CR, without their line endings.
pub fn lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::to_owned)
        .collect()
}

/// Returns whether a character a reader sees is whitespace, which its first scalar decides.
pub fn is_whitespace(character: &str) -> bool {
    character.chars().next().is_some_and(char::is_whitespace)
}

/// The ideographs that Unicode gives a numeric value although they are letters, such as 一 and
/// 十, listed because `char::is_numeric` covers only the number categories.
const IDEOGRAPHIC_NUMERALS: [char; 91] = [
    '\u{3405}',
    '\u{3483}',
    '\u{382A}',
    '\u{3B4D}',
    '\u{4E00}',
    '\u{4E03}',
    '\u{4E07}',
    '\u{4E09}',
    '\u{4E24}',
    '\u{4E5D}',
    '\u{4E8C}',
    '\u{4E94}',
    '\u{4E96}',
    '\u{4EAC}',
    '\u{4EBF}',
    '\u{4EC0}',
    '\u{4EDF}',
    '\u{4EE8}',
    '\u{4F0D}',
    '\u{4F70}',
    '\u{4FE9}',
    '\u{5006}',
    '\u{5104}',
    '\u{5146}',
    '\u{5169}',
    '\u{516B}',
    '\u{516D}',
    '\u{5341}',
    '\u{5343}',
    '\u{5344}',
    '\u{5345}',
    '\u{534C}',
    '\u{53C1}',
    '\u{53C2}',
    '\u{53C3}',
    '\u{53C4}',
    '\u{56DB}',
    '\u{58F1}',
    '\u{58F9}',
    '\u{5E7A}',
    '\u{5EFE}',
    '\u{5EFF}',
    '\u{5F0C}',
    '\u{5F0D}',
    '\u{5F0E}',
    '\u{5F10}',
    '\u{62D0}',
    '\u{62FE}',
    '\u{634C}',
    '\u{67D2}',
    '\u{6D1E}',
    '\u{6F06}',
    '\u{7396}',
    '\u{767E}',
    '\u{7695}',
    '\u{79ED}',
    '\u{8086}',
    '\u{842C}',
    '\u{8CAE}',
    '\u{8CB3}',
    '\u{8D30}',
    '\u{920E}',
    '\u{94A9}',
    '\u{9621}',
    '\u{9646}',
    '\u{964C}',
    '\u{9678}',
    '\u{96F6}',
    '\u{F96B}',
    '\u{F973}',
    '\u{F978}',
    '\u{F9B2}',
    '\u{F9D1}',
    '\u{F9D3}',
    '\u{F9FD}',
    '\u{20001}',
    '\u{20064}',
    '\u{200E2}',
    '\u{20121}',
    '\u{2092A}',
    '\u{20983}',
    '\u{2098C}',
    '\u{2099C}',
    '\u{20AEA}',
    '\u{20AFD}',
    '\u{20B19}',
    '\u{22390}',
    '\u{22998}',
    '\u{23B1B}',
    '\u{2626D}',
    '\u{2F890}',
];

/// Returns whether a character a reader sees is a letter or a number, which its first scalar
/// decides.
pub fn is_letter_or_number(character: &str) -> bool {
    is_number(character) || character.chars().next().is_some_and(char::is_alphabetic)
}

/// Returns whether a character a reader sees is a number, which is true when Unicode gives its
/// first scalar a numeric value, as for 7, ², ½, ③, Ⅳ and 十.
pub fn is_number(character: &str) -> bool {
    character
        .chars()
        .next()
        .is_some_and(|scalar| scalar.is_numeric() || IDEOGRAPHIC_NUMERALS.contains(&scalar))
}

/// Returns whether a text holds a run of characters, comparing whole characters, so a dash with
/// a mark joined to it is not a dash.
pub fn contains_characters(text: &str, run: &str) -> bool {
    let characters: Vec<&str> = text.graphemes(true).collect();
    let run: Vec<&str> = run.graphemes(true).collect();
    characters
        .windows(run.len())
        .any(|window| window == run.as_slice())
}

/// Returns whether a text holds nothing but whitespace, which an empty text does.
pub fn is_blank(text: &str) -> bool {
    text.graphemes(true).all(is_whitespace)
}

/// Returns the text without the whitespace at its end.
pub fn trimming_trailing_whitespace(text: &str) -> &str {
    let mut end = text.len();
    for character in text.graphemes(true).rev() {
        if !is_whitespace(character) {
            break;
        }
        end -= character.len();
    }
    &text[..end]
}

/// Returns the characters a reader sees in a text, counting each grapheme cluster once.
pub fn character_count(text: &str) -> usize {
    text.graphemes(true).count()
}

/// Returns whether the first character a reader sees in a text is exactly `character`.
pub fn starts_with_character(text: &str, character: &str) -> bool {
    text.graphemes(true).next() == Some(character)
}

/// Returns whether the last character a reader sees in a text is exactly `character`.
pub fn ends_with_character(text: &str, character: &str) -> bool {
    text.graphemes(true).next_back() == Some(character)
}

/// Returns the words of a text that hold a letter or a number, split at whitespace.
pub fn word_count(text: &str) -> usize {
    let mut count = 0;
    let mut counted = false;
    for character in text.graphemes(true) {
        if is_whitespace(character) {
            counted = false;
        } else if !counted && is_letter_or_number(character) {
            count += 1;
            counted = true;
        }
    }
    count
}

/// Returns the runs of characters between whitespace in a text, whatever they hold.
pub fn word_count_by_whitespace(text: &str) -> usize {
    let mut count = 0;
    let mut inside = false;
    for character in text.graphemes(true) {
        if is_whitespace(character) {
            inside = false;
        } else if !inside {
            count += 1;
            inside = true;
        }
    }
    count
}

/// Compiles a regular expression that this crate holds as a constant.
///
/// # Panics
///
/// Panics when the pattern is invalid. The tests of every rule that uses a pattern compile it.
#[expect(
    clippy::expect_used,
    reason = "every pattern is a constant that the tests of its rule compile"
)]
pub fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a constant pattern compiles")
}
