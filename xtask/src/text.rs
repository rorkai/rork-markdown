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

/// Returns whether a character a reader sees is a letter or a number, which its first scalar
/// decides.
pub fn is_letter_or_number(character: &str) -> bool {
    character
        .chars()
        .next()
        .is_some_and(|scalar| scalar.is_alphabetic() || scalar.is_numeric())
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
