use std::fmt::Write as _;

/// Quotes text the way that fixture steps and transcripts write it.
pub fn quote(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            control if control.is_control() => {
                let _ = write!(quoted, "\\u{{{:X}}}", u32::from(control));
            }
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// Reads a string that [`quote`] wrote, and returns it with the rest of the line after it.
pub fn unquote(text: &str) -> Option<(String, &str)> {
    let mut characters = text.strip_prefix('"')?.char_indices();
    let mut unquoted = String::new();
    while let Some((index, character)) = characters.next() {
        match character {
            '"' => return Some((unquoted, &text[index + 2..])),
            '\\' => match characters.next()?.1 {
                '"' => unquoted.push('"'),
                '\\' => unquoted.push('\\'),
                'n' => unquoted.push('\n'),
                'r' => unquoted.push('\r'),
                't' => unquoted.push('\t'),
                'u' => {
                    let rest = &text[index + 3..];
                    let digits = rest.strip_prefix('{')?.split_once('}')?.0;
                    unquoted.push(char::from_u32(u32::from_str_radix(digits, 16).ok()?)?);
                    for _ in 0..digits.len() + 2 {
                        characters.next();
                    }
                }
                _ => return None,
            },
            other => unquoted.push(other),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{quote, unquote};

    #[test]
    fn quoting_round_trips_escapes_and_wide_characters() {
        let text = "a \"b\" \\ \n\r\t \u{1B} é 😀";
        let quoted = quote(text);
        assert_eq!(quoted, "\"a \\\"b\\\" \\\\ \\n\\r\\t \\u{1B} é 😀\"");
        assert_eq!(
            unquote(&format!("{quoted} rest")),
            Some((text.to_owned(), " rest"))
        );
    }
}
