//! Reads character references and backslash escapes, which show as the text they stand for.

use crate::characters;

/// The longest name of a named character reference that the HTML Standard defines.
const NAME_LIMIT: u8 = 31;

/// What a state machine makes of one more byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Continue,
    Fail,
    Done,
}

/// A character reference after its `&`.
#[derive(Clone, Copy, Debug)]
pub enum Reference {
    Start,
    /// A name of the given length so far.
    Name(u8),
    Hash,
    HexStart,
    Decimal {
        digits: u8,
        value: u32,
    },
    Hex {
        digits: u8,
        value: u32,
    },
}

impl Reference {
    pub fn step(&mut self, byte: u8) -> Step {
        let next = match (*self, byte) {
            (Self::Start, b'#') => Self::Hash,
            (Self::Start, _) if byte.is_ascii_alphabetic() => Self::Name(1),
            (Self::Name(length), _) if length < NAME_LIMIT && byte.is_ascii_alphanumeric() => {
                Self::Name(length + 1)
            }
            (Self::Hash, b'x' | b'X') => Self::HexStart,
            (Self::Hash, b'0'..=b'9') => Self::Decimal {
                digits: 1,
                value: u32::from(byte - b'0'),
            },
            (Self::Decimal { digits, value }, b'0'..=b'9') if digits < 7 => Self::Decimal {
                digits: digits + 1,
                value: value * 10 + u32::from(byte - b'0'),
            },
            (Self::HexStart, _) if byte.is_ascii_hexdigit() => Self::Hex {
                digits: 1,
                value: hex(byte),
            },
            (Self::Hex { digits, value }, _) if digits < 6 && byte.is_ascii_hexdigit() => {
                Self::Hex {
                    digits: digits + 1,
                    value: value * 16 + hex(byte),
                }
            }
            (Self::Name(_) | Self::Decimal { .. } | Self::Hex { .. }, b';') => return Step::Done,
            _ => return Step::Fail,
        };
        *self = next;
        Step::Continue
    }

    /// Returns the text that a complete reference stands for, with `name` the bytes between its
    /// `&` and its `;`, or `None` for a name that the HTML Standard does not define.
    ///
    /// A number stands for U+FFFD when it is 0 or names no Unicode scalar value.
    pub fn text<'a>(self, name: &str, buffer: &'a mut [u8; 4]) -> Option<&'a str> {
        let value = match self {
            Self::Name(_) => return characters::entity(name),
            Self::Decimal { value, .. } | Self::Hex { value, .. } => value,
            _ => 0,
        };
        let character = char::from_u32(value)
            .filter(|&character| character != '\0')
            .unwrap_or('\u{FFFD}');
        Some(character.encode_utf8(buffer))
    }
}

/// Returns the value of an ASCII hexadecimal digit.
fn hex(byte: u8) -> u32 {
    char::from(byte).to_digit(16).unwrap_or(0)
}

/// Reads a character reference that starts with the `&` at `start`, appends the text it stands
/// for to `shown` and returns where it ends, or returns `None` and appends nothing when no
/// reference that the HTML Standard defines starts there.
pub fn reference(text: &str, start: usize, shown: &mut String) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut state = Reference::Start;
    let mut end = start + 1;
    loop {
        match state.step(*bytes.get(end)?) {
            Step::Continue => end += 1,
            Step::Fail => return None,
            Step::Done => break,
        }
    }
    let mut buffer = [0; 4];
    shown.push_str(state.text(&text[start + 1..end], &mut buffer)?);
    Some(end + 1)
}

/// Returns text with its backslash escapes and character references replaced by what they stand
/// for and each NUL by U+FFFD, as a link destination or title shows it.
pub fn unescape(text: &str) -> String {
    resolve(text, true)
}

/// Returns text with its character references replaced by what they stand for, as the
/// destination of a URI autolink shows it.
pub fn decode(text: &str) -> String {
    resolve(text, false)
}

/// Appends text to `shown` with its character references replaced by what they stand for, as
/// [`decode`] returns it.
pub fn decode_into(text: &str, shown: &mut String) {
    resolve_into(text, false, shown);
}

fn resolve(text: &str, backslashes: bool) -> String {
    let mut shown = String::with_capacity(text.len());
    resolve_into(text, backslashes, &mut shown);
    shown
}

fn resolve_into(text: &str, backslashes: bool, shown: &mut String) {
    let bytes = text.as_bytes();
    let mut copied = 0;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' if backslashes && bytes.get(index + 1).is_some_and(u8::is_ascii_punctuation) => {
                shown.push_str(&text[copied..index]);
                copied = index + 1;
                index += 2;
            }
            b'&' => {
                shown.push_str(&text[copied..index]);
                copied = index;
                if let Some(end) = reference(text, index, shown) {
                    copied = end;
                    index = end;
                } else {
                    index += 1;
                }
            }
            0 => {
                shown.push_str(&text[copied..index]);
                shown.push('\u{FFFD}');
                index += 1;
                copied = index;
            }
            _ => index += 1,
        }
    }
    shown.push_str(&text[copied..]);
}
