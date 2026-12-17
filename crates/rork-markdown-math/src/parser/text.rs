//! The text inside a formula, from `\text` and its relatives, where spaces count and dollar signs
//! open a formula again.

use super::{Context, Font, Parser};
use crate::Variant;
use crate::list::{Text, TextRun};

impl Parser<'_> {
    /// Reads the argument of a text command, which is a group or a single character, as text in
    /// the style `variant`.
    pub(super) fn text_argument(&mut self, variant: Variant) -> Text {
        let mut text = Text::default();
        self.skip_spaces();
        if self.ends_list() {
            return text;
        }
        match self.peek() {
            Some('{') => {
                self.bump();
                if self.enter() {
                    self.text_group(&mut text, variant);
                    self.leave();
                }
            }
            Some('}' | '$' | '&') | None => {}
            Some('\\') => {
                if self.enter() {
                    self.text_command(&mut text, variant);
                    self.leave();
                }
            }
            Some(character) => {
                self.bump();
                append(&mut text, character, variant);
            }
        }
        text
    }

    /// Reads text until the brace that closes the group whose `{` the parser has read.
    fn text_group(&mut self, text: &mut Text, variant: Variant) {
        while let Some(character) = self.peek() {
            match character {
                '}' => {
                    self.bump();
                    return;
                }
                '{' => {
                    self.bump();
                    if !self.enter() {
                        return;
                    }
                    self.text_group(text, variant);
                    self.leave();
                }
                '$' => {
                    self.bump();
                    if !self.enter() {
                        return;
                    }
                    let (list, _) = self.list(Context::TextMath, Font::default());
                    self.leave();
                    text.runs.push(TextRun::Math(list));
                }
                '\\' => self.text_command(text, variant),
                '%' => {
                    while let Some(character) = self.bump() {
                        if character == '\n' {
                            break;
                        }
                    }
                }
                ' ' | '\t' | '\n' | '\r' => {
                    while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
                        self.bump();
                    }
                    append(text, ' ', variant);
                }
                '~' => {
                    self.bump();
                    append(text, '\u{A0}', variant);
                }
                character => {
                    self.bump();
                    append(text, character, variant);
                }
            }
        }
    }

    /// Reads a command inside text, whose backslash comes next.
    fn text_command(&mut self, text: &mut Text, variant: Variant) {
        let start = self.position;
        self.bump();
        let Some(first) = self.bump() else {
            text.runs.push(TextRun::Undefined(start..self.position));
            return;
        };
        if !first.is_ascii_alphabetic() {
            match first {
                '{' | '}' | '$' | '%' | '&' | '#' | '_' => append(text, first, variant),
                ' ' | '\t' | '\n' | '\r' => append(text, ' ', variant),
                ',' => append(text, '\u{2009}', variant),
                '\\' => {}
                _ => text.runs.push(TextRun::Undefined(start..self.position)),
            }
            return;
        }
        while self.peek().is_some_and(|next| next.is_ascii_alphabetic()) {
            self.bump();
        }
        let name = self
            .source
            .get(start + 1..self.position)
            .unwrap_or_default();
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.bump();
        }
        let nested = match name {
            "text" | "textrm" | "textup" | "textnormal" | "mbox" => Some(Variant::Normal),
            "textbf" => Some(match variant {
                Variant::Italic | Variant::BoldItalic => Variant::BoldItalic,
                _ => Variant::Bold,
            }),
            "textit" | "emph" => Some(match variant {
                Variant::Bold | Variant::BoldItalic => Variant::BoldItalic,
                _ => Variant::Italic,
            }),
            "textsf" => Some(Variant::SansSerif),
            "texttt" => Some(Variant::Monospace),
            _ => None,
        };
        if let Some(nested) = nested {
            let inner = self.text_argument(nested);
            for run in inner.runs {
                match run {
                    TextRun::Characters {
                        text: characters,
                        variant,
                    } => {
                        for character in characters.chars() {
                            append(text, character, variant);
                        }
                    }
                    run => text.runs.push(run),
                }
            }
            return;
        }
        let spelled = match name {
            "quad" => "\u{2003}",
            "qquad" => "\u{2003}\u{2003}",
            "enspace" => "\u{2002}",
            "textbackslash" => "\\",
            "ldots" | "dots" | "textellipsis" => "…",
            "textendash" => "–",
            "textemdash" => "—",
            "textdegree" => "°",
            "S" => "§",
            "P" => "¶",
            "dag" => "†",
            "ddag" => "‡",
            "copyright" => "©",
            "pounds" => "£",
            _ => {
                text.runs.push(TextRun::Undefined(start..self.position));
                return;
            }
        };
        for character in spelled.chars() {
            append(text, character, variant);
        }
    }
}

/// Appends a character to the last run of `text` when it has the same style, or starts a run.
fn append(text: &mut Text, character: char, variant: Variant) {
    if let Some(TextRun::Characters {
        text: characters,
        variant: last,
    }) = text.runs.last_mut()
        && *last == variant
    {
        characters.push(character);
        return;
    }
    text.runs.push(TextRun::Characters {
        text: character.to_string(),
        variant,
    });
}
