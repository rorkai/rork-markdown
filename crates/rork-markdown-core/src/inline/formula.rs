//! Inline formulas keep TeX commands and punctuation as source text.

use super::{Act, At, Inlines, Outcome, Pending, show_text};
use crate::document::RecordKind;
use crate::model::{Model, Run, at, record};
use crate::source::Source;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Delimiter {
    Dollar,
    Double,
    Parenthesis,
    Bracket,
}

impl Delimiter {
    fn escaped(self) -> bool {
        matches!(self, Self::Parenthesis | Self::Bracket)
    }

    fn length(self) -> usize {
        if self == Self::Dollar { 1 } else { 2 }
    }
}

impl Inlines {
    pub(super) fn begin_formula(&mut self, source: &Source) -> Outcome {
        let bytes = source.text().as_bytes();
        let prefix = &bytes[self.cursor..self.limit()];
        let delimiter = match prefix {
            [b'$' | b'\\'] if !self.closed() => return self.wait(Pending::Again),
            [b'\\', b'(', ..] => Delimiter::Parenthesis,
            [b'\\', b'[', ..] if self.cursor == self.line_first() => Delimiter::Bracket,
            [b'\\', ..] => return self.backslash(bytes),
            [b'$', b'$', ..] => Delimiter::Double,
            _ => {
                let first = source.text()[self.cursor + 1..self.limit()].chars().next();
                if first.is_none_or(char::is_whitespace) {
                    return Outcome::Act(Act::Text(self.cursor + 1));
                }
                Delimiter::Dollar
            }
        };
        let from = At::on_cursor_line(self.cursor + delimiter.length());
        self.formula(source, delimiter, from)
    }

    pub(super) fn formula(
        &mut self,
        source: &Source,
        delimiter: Delimiter,
        mut pos: At,
    ) -> Outcome {
        let bytes = source.text().as_bytes();
        let fail = Outcome::Act(if delimiter.escaped() {
            Act::Escape
        } else {
            Act::Text(self.cursor + delimiter.length())
        });
        loop {
            let marker = pos;
            let Some(byte) = self.next_byte(bytes, &mut pos) else {
                break;
            };
            if matches!(byte, b'\r' | b'\n') && delimiter == Delimiter::Dollar {
                return fail;
            }
            if byte == b'\\' {
                let Some(next) = self.next_byte(bytes, &mut pos) else {
                    pos = marker;
                    break;
                };
                if delimiter == Delimiter::Dollar && matches!(next, b'\r' | b'\n') {
                    return fail;
                }
                match (delimiter, next) {
                    (Delimiter::Parenthesis, b'(') | (Delimiter::Bracket, b'[') => return fail,
                    (Delimiter::Parenthesis, b')') | (Delimiter::Bracket, b']') => {
                        return self.end_formula(delimiter, pos);
                    }
                    _ => {}
                }
            } else if byte == b'$' && !delimiter.escaped() {
                if delimiter == Delimiter::Double {
                    let after = pos;
                    let Some(next) = self.next_byte(bytes, &mut pos) else {
                        pos = marker;
                        break;
                    };
                    if next != b'$' {
                        pos = after;
                        continue;
                    }
                } else {
                    if pos.offset == self.limit() && !self.closed() {
                        pos = marker;
                        break;
                    }
                    if bytes.get(pos.offset).is_some_and(u8::is_ascii_digit) {
                        let before = &bytes[self.cursor + 1..marker.offset];
                        if price_range(before) {
                            return Outcome::Act(Act::Text(pos.offset));
                        }
                        return fail;
                    }
                    if source.text()[..marker.offset]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_whitespace)
                    {
                        return fail;
                    }
                }
                return self.end_formula(delimiter, pos);
            }
        }
        if self.terminators.is_some() || (delimiter == Delimiter::Dollar && self.closed()) {
            return fail;
        }
        self.wait(Pending::Formula { delimiter, pos })
    }

    fn end_formula(&self, delimiter: Delimiter, end: At) -> Outcome {
        let length = delimiter.length();
        if end.offset == self.cursor + 2 * length {
            return Outcome::Act(if delimiter.escaped() {
                Act::Escape
            } else {
                Act::Text(end.offset)
            });
        }
        Outcome::Act(Act::Formula { length, end })
    }

    pub(super) fn show_formula(&self, model: &mut Model, source: &Source, length: usize, end: At) {
        let depth = model.depth();
        model.open(record(
            RecordKind::InlineMath,
            at(source, self.cursor),
            at(source, end.offset),
        ));
        let until = At {
            offset: end.offset - length,
            ..end
        };
        if until.line == 0 {
            show_text(
                model,
                source,
                &mut Run::new(self.cursor + length),
                until.offset,
                self.pipes,
            );
        } else {
            for piece in self.pieces(self.cursor + length, until) {
                let to = piece.ending.map_or(piece.end, |(_, after)| after);
                show_text(model, source, &mut Run::new(piece.start), to, self.pipes);
            }
        }
        model.close(depth);
    }
}

fn price_range(before: &[u8]) -> bool {
    before.strip_suffix(b"-").is_some_and(|amount| {
        amount.first().is_some_and(u8::is_ascii_digit)
            && amount
                .iter()
                .all(|b| b.is_ascii_digit() || matches!(b, b',' | b'.'))
    })
}
