//! Inline formulas, which open with a single `$` or with `\(`.
//!
//! A formula's content is opaque, as a code span's is, so a backslash only pairs with the byte
//! after it. A single `$` opens only before a character other than whitespace and `$`, after none
//! of an ASCII letter, an ASCII digit and `$`, and where the rendered text shows no Prepend
//! character right before it, which would join the `$` into its grapheme cluster. It closes at
//! the first `$` of its line that no backslash escapes, unless whitespace comes right before that
//! `$` or a byte comes after it that a closing `$` may not have after it. The opening `$` then
//! shows as text, and the cursor reads the bytes after it again. `\(` opens at once and closes at
//! the first `\)`, or shows as an escaped parenthesis once its content ends without one.
//!
//! While a single `$` waits, its record shows its source and carries the waiting flag, until
//! [`WAIT_LIMIT`] code units have arrived after it. The text after it then shows as it is, and a
//! valid closing `$` later on the line still makes it a formula. A closing `$` that is the last
//! byte to arrive closes the formula at once, which the bytes after it can still undo.

use super::{Act, At, Inlines, Outcome, Pending};
use crate::characters;
use crate::document::RecordKind;
use crate::math::{Opener, PendingCommand, SOURCE_LIMIT, WAIT_LIMIT};
use crate::model::{Model, Run, at, record};
use crate::source::Source;

/// The first character of an inline formula's rendered text, LEFT-TO-RIGHT ISOLATE.
const ISOLATE: &str = "\u{2066}";

/// The last character of a closed inline formula's rendered text, POP DIRECTIONAL ISOLATE.
const POP_ISOLATE: &str = "\u{2069}";

/// An inline formula at the cursor that waits for more bytes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Formula {
    opener: Opener,
    /// Where reading resumes.
    at: At,
    /// Whether the byte before `at` is a backslash that no backslash before it escapes.
    escaped: bool,
    /// The closing `$` of a single `$` formula, while the bytes after it have not decided yet
    /// whether it closes.
    closer: Option<usize>,
    hold: PendingCommand,
}

/// What the model shows of a formula that waits at the cursor.
#[derive(Clone, Copy, Debug)]
pub(super) enum FormulaPreview {
    /// The record of a single `$` that waits, at this index, with the run of its text.
    Waiting { record: usize, run: Run },
    /// The record of a formula whose closing `$` at this offset waits for the bytes after it.
    Closed(usize),
    /// The record of an open formula or code span, at this index, with the run of its content
    /// and the position up to which the content shows.
    Open { record: usize, run: Run, end: At },
}

impl Inlines {
    /// Reads a backslash at the cursor that may open a formula with `\(`.
    pub(super) fn begin_parenthesis(&mut self, source: &Source) -> Outcome {
        let bytes = source.text().as_bytes();
        if self.cursor + 1 < self.limit() && bytes[self.cursor + 1] == b'(' {
            let at = At::on_cursor_line(self.cursor + 2);
            self.parenthesis(source, Formula::new(Opener::Parenthesis, at))
        } else {
            self.backslash(bytes)
        }
    }

    /// Reads a `$` at the cursor.
    pub(super) fn begin_dollar(&mut self, source: &Source, model: &Model) -> Outcome {
        let first = self.line_first();
        let joined = source.text()[first..self.cursor]
            .chars()
            .next_back()
            .is_some_and(|before| before.is_ascii_alphanumeric() || before == '$')
            || model
                .character_before(source, self.cursor)
                .is_some_and(characters::is_prepend);
        if joined {
            return Outcome::Act(Act::Text(self.cursor + 1));
        }
        let at = At::on_cursor_line(self.cursor + 1);
        self.dollar(source, Formula::new(Opener::Dollar, at))
    }

    /// Reads on in a formula that waits at the cursor.
    pub(super) fn formula(&mut self, source: &Source, formula: Formula) -> Outcome {
        if formula.opener == Opener::Dollar {
            self.dollar(source, formula)
        } else {
            self.parenthesis(source, formula)
        }
    }

    /// Reads on in a formula that a single `$` at the cursor opens.
    fn dollar(&mut self, source: &Source, mut formula: Formula) -> Outcome {
        let text = source.text();
        let bytes = text.as_bytes();
        let limit = self.limit();
        let line_ended = self.closed();
        let settled = self.settled();
        let fail = Outcome::Act(Act::Text(self.cursor + 1));
        if let Some(closer) = formula.closer {
            return match closes(bytes, closer, limit, settled) {
                Some(true) => closed_at(Opener::Dollar, closer + 1),
                Some(false) => fail,
                None => self.wait(Pending::Formula(formula)),
            };
        }
        let mut offset = formula.at.offset;
        if offset == self.cursor + 1 {
            if offset == limit {
                return if settled {
                    fail
                } else {
                    self.wait(Pending::Formula(formula))
                };
            }
            let next = text[offset..].chars().next();
            if next.is_some_and(|next| next == '$' || next.is_whitespace()) {
                return fail;
            }
        }
        while offset < limit {
            let byte = bytes[offset];
            offset += 1;
            if std::mem::take(&mut formula.escaped) {
                continue;
            }
            if byte == b'\\' {
                formula.escaped = true;
            } else if byte == b'$' {
                let closer = offset - 1;
                let spaced = text[..closer]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace);
                return match closes(bytes, closer, limit, settled) {
                    _ if spaced => fail,
                    Some(true) => closed_at(Opener::Dollar, closer + 1),
                    Some(false) => fail,
                    None => {
                        formula.closer = Some(closer);
                        self.wait(Pending::Formula(formula))
                    }
                };
            }
        }
        if line_ended {
            return fail;
        }
        formula.at = At::on_cursor_line(offset);
        self.wait(Pending::Formula(formula))
    }

    /// Reads on in a formula that `\(` at the cursor opens.
    fn parenthesis(&mut self, source: &Source, mut formula: Formula) -> Outcome {
        let bytes = source.text().as_bytes();
        let fail = Outcome::Act(Act::Escape);
        if let Some(terminators) = &self.terminators
            && terminators
                .formula
                .is_none_or(|last| last < formula.at.offset)
        {
            return fail;
        }
        loop {
            let offset = formula.at.offset;
            let Some(byte) = self.next_byte(bytes, &mut formula.at) else {
                break;
            };
            formula.hold.step(byte, offset);
            if std::mem::take(&mut formula.escaped) {
                if byte == b')' {
                    return Outcome::Act(Act::Formula {
                        opener: Opener::Parenthesis,
                        end: formula.at,
                    });
                }
            } else if byte == b'\\' {
                formula.escaped = true;
            }
        }
        if self.terminators.is_some() {
            return fail;
        }
        self.wait(Pending::Formula(formula))
    }

    /// Shows the formula that waits at the cursor, and keeps what the model already shows of it
    /// while its state stays the same.
    pub(super) fn show_waiting_formula(
        &mut self,
        model: &mut Model,
        source: &Source,
        formula: Formula,
    ) {
        let waits =
            source.utf16_offset(self.received) - source.utf16_offset(self.cursor + 1) < WAIT_LIMIT;
        let same = match (self.shown, formula.opener, formula.closer) {
            (Some(FormulaPreview::Closed(shown)), _, Some(closer)) => shown == closer,
            (Some(FormulaPreview::Waiting { .. }), Opener::Dollar, None) => waits,
            (Some(FormulaPreview::Open { .. }), Opener::Parenthesis, _) => true,
            (None, Opener::Dollar, None) => self.tail.is_some() && !waits,
            _ => false,
        };
        if !same {
            if self.shown.take().is_some() | self.tail.take().is_some() {
                model.cut(at(source, self.cursor));
            }
            self.shown = match (formula.opener, formula.closer) {
                (_, Some(closer)) => {
                    let end = At::on_cursor_line(closer + 1);
                    self.show_formula(model, source, Opener::Dollar, end);
                    self.tail = Some(Run::new(closer + 1));
                    Some(FormulaPreview::Closed(closer))
                }
                (Opener::Dollar, None) if waits => Some(self.open_waiting(model, source)),
                (Opener::Dollar, None) => None,
                _ => Some(self.open_formula(model, source)),
            };
        }
        match &mut self.shown {
            Some(FormulaPreview::Waiting { record, run }) => {
                let depth = model.depth();
                model.reopen(*record);
                model.show(source, run, self.read);
                model.close(depth);
            }
            Some(FormulaPreview::Open { record, run, end }) => {
                let spaced =
                    formula.at.line == self.lines.len() && self.received > formula.at.offset;
                let target = formula.content_end(source, self.cursor, spaced);
                let depth = model.depth();
                model.reopen(*record);
                let mut position = *end;
                while position.line < target.line {
                    let line = self.lines[position.line];
                    show_content(model, source, run, line.end, self.pipes);
                    model.show(source, run, line.ending_end);
                    position = At {
                        line: position.line + 1,
                        offset: self
                            .lines
                            .get(position.line + 1)
                            .map_or(self.first, |line| line.first),
                    };
                    *run = Run::new(position.offset);
                }
                if position.offset < target.offset {
                    show_content(model, source, run, target.offset, self.pipes);
                    position.offset = target.offset;
                }
                *end = position;
                model.raise(at(source, formula.at.offset));
                model.close(depth);
            }
            Some(FormulaPreview::Closed(_)) => {
                if let Some(tail) = &mut self.tail {
                    model.show(source, tail, self.read);
                }
            }
            None => self.show_tail(model, source),
        }
    }

    /// Opens the record of a single `$` that waits at the cursor.
    fn open_waiting(&self, model: &mut Model, source: &Source) -> FormulaPreview {
        let start = at(source, self.cursor);
        let mut waiting = record(RecordKind::InlineMath, start, start);
        waiting.flags = 2;
        waiting.values[0] = Opener::Dollar as u32;
        let depth = model.depth();
        let index = model.open(waiting);
        model.close(depth);
        FormulaPreview::Waiting {
            record: index,
            run: Run::new(self.cursor),
        }
    }

    /// Opens the record of a formula that `\(` at the cursor opens, with the segment that shows
    /// its opening delimiter.
    fn open_formula(&self, model: &mut Model, source: &Source) -> FormulaPreview {
        let start = self.cursor + 2;
        let mut open = record(
            RecordKind::InlineMath,
            at(source, self.cursor),
            at(source, start),
        );
        open.flags = 1;
        open.values[0] = Opener::Parenthesis as u32;
        let depth = model.depth();
        let index = model.open(open);
        push_replaced(model, source, self.cursor, start, ISOLATE);
        model.close(depth);
        FormulaPreview::Open {
            record: index,
            run: Run::new(start),
            end: At::on_cursor_line(start),
        }
    }

    /// Shows a closed formula that the delimiter at the cursor opens and that ends at `end`.
    pub(super) fn show_formula(&self, model: &mut Model, source: &Source, opener: Opener, end: At) {
        let length = if opener == Opener::Dollar { 1 } else { 2 };
        let mut closed = record(
            RecordKind::InlineMath,
            at(source, self.cursor),
            at(source, end.offset),
        );
        closed.values[0] = opener as u32;
        let depth = model.depth();
        model.open(closed);
        push_replaced(model, source, self.cursor, self.cursor + length, ISOLATE);
        let content_end = At {
            offset: end.offset - length,
            ..end
        };
        for piece in self.pieces(self.cursor + length, content_end) {
            let mut run = Run::new(piece.start);
            show_content(model, source, &mut run, piece.end, self.pipes);
            if let Some((_, ending_end)) = piece.ending {
                model.show(source, &mut run, ending_end);
            }
        }
        push_replaced(model, source, content_end.offset, end.offset, POP_ISOLATE);
        model.close(depth);
    }
}

impl Formula {
    const fn new(opener: Opener, at: At) -> Self {
        Self {
            opener,
            at,
            escaped: false,
            closer: None,
            hold: PendingCommand::new(),
        }
    }

    /// Returns where the content that shows ends while the formula is open, which leaves out
    /// what the core holds back. Once the source from the opener at `start` on is past
    /// [`SOURCE_LIMIT`], that is only a backslash that may begin the closing delimiter.
    /// `spaced` says that spaces or tabs that do not show follow what the formula read.
    fn content_end(&self, source: &Source, start: usize, spaced: bool) -> At {
        let end = self.at;
        let held = if source.utf16_offset(end.offset) - source.utf16_offset(start) > SOURCE_LIMIT {
            self.escaped.then(|| end.offset - 1)
        } else if spaced {
            self.hold.start_before_spaces()
        } else {
            self.hold.start()
        };
        held.map_or(end, |offset| At { offset, ..end })
    }
}

/// Returns the act of a formula that the delimiter at the cursor opens and that ends at `end` on
/// the cursor's line.
fn closed_at(opener: Opener, end: usize) -> Outcome {
    Outcome::Act(Act::Formula {
        opener,
        end: At::on_cursor_line(end),
    })
}

/// Returns whether a `$` at `closer` closes the formula before it, or `None` while the bytes
/// after it that decide have not arrived. `settled` says that the line ended or that a space or
/// a tab follows the content up to `limit`.
///
/// A closing `$` cannot come right before an ASCII letter or digit, `_`, `{`, `(`, `@`, `#`,
/// another `$` or a period followed by a digit.
fn closes(bytes: &[u8], closer: usize, limit: usize, settled: bool) -> Option<bool> {
    let next = closer + 1;
    if next >= limit {
        return settled.then_some(true);
    }
    match bytes[next] {
        b'$' | b'_' | b'{' | b'(' | b'@' | b'#' => Some(false),
        b'.' if next + 1 >= limit => settled.then_some(true),
        b'.' => Some(!bytes[next + 1].is_ascii_digit()),
        byte => Some(!byte.is_ascii_alphanumeric()),
    }
}

/// Shows a formula's content from the end of `run` up to `to`. In a table cell, where `pipes`
/// says so, each `\|` shows as the `|` that TeX reads.
fn show_content(model: &mut Model, source: &Source, run: &mut Run, to: usize, pipes: bool) {
    if pipes {
        let bytes = source.text().as_bytes();
        let mut from = run.end;
        while let Some(pipe) = bytes[from..to].iter().position(|&byte| byte == b'|') {
            let pipe = from + pipe;
            if pipe > run.end && bytes[pipe - 1] == b'\\' {
                model.show(source, run, pipe - 1);
                push_replaced(model, source, pipe - 1, pipe + 1, "|");
                *run = Run::new(pipe + 1);
            }
            from = pipe + 1;
        }
    }
    model.show(source, run, to);
}

/// Adds a replaced segment that covers `start..end` and shows `shown`.
fn push_replaced(model: &mut Model, source: &Source, start: usize, end: usize, shown: &str) {
    let mut replaced = record(RecordKind::Replaced, at(source, start), at(source, end));
    replaced.values[0] = model.intern(shown);
    model.push(replaced);
}
