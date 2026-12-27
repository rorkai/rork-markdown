//! Emphasis, strikethrough and code spans that show before the run that closes them arrives.
//!
//! Most runs of `*`, `**`, `***` and `~~` that may open emphasis or strikethrough do so, so a run
//! that starts a word hides at once and the text after it shows in its style. A single backtick
//! does the same for a code span. When the content ends and a run never closed, its delimiters show
//! as text and its style goes away, so a finished document reads as `CommonMark` says.
//!
//! The records of these styles are the innermost open records of the model. A closing run that
//! ends the innermost one at the end of the text closes its record in place, so nothing that
//! shows moves. Any other match first takes back the styles of the runs that it used or passed
//! over, and then wraps its content as it does for runs that show as text.

use super::delimiters::Match;
use super::formula::FormulaPreview;
use super::{At, Inlines, show_code_break, show_text};
use crate::characters;
use crate::document::RecordKind;
use crate::model::{DEPTH_LIMIT, Model, Run, Wrap, at, count, record};
use crate::source::Source;

/// The levels that the records inside a style take before any runs match there, which are those
/// of a link or a code span and its text.
const INNER_LEVELS: usize = 2;

/// The styles that a run of delimiters opened before the run that closes them arrived.
#[derive(Clone, Copy, Debug)]
pub(super) struct UnclosedStyles {
    /// The index of the run in the list of delimiters.
    run: usize,
    /// The depth of the outermost record that the run opened.
    depth: usize,
    /// Whether the run would continue the text segment before it if it showed as text.
    joined: bool,
}

impl Inlines {
    /// Opens the styles of the run of `byte` from `start` to the cursor, which can open and shows
    /// as text so far, when it starts a word.
    ///
    /// `run` is its index in the list of delimiters, and `joined` says whether it continues the
    /// text segment before it. The run stays text after a bracket that waits, because no run can
    /// close it until the bracket is decided, and inside a style of its own kind that is open
    /// already, where its style would change nothing that shows. So does a `*` before a period, as
    /// in `*.txt`.
    pub(super) fn open_early(
        &mut self,
        model: &mut Model,
        source: &Source,
        byte: u8,
        start: usize,
        run: usize,
        joined: bool,
    ) {
        let kinds: &[RecordKind] = match (byte, self.cursor - start) {
            (b'*', 1) => &[RecordKind::Emphasis],
            (b'*', 2) => &[RecordKind::Strong],
            (b'*', 3) => &[RecordKind::Emphasis, RecordKind::Strong],
            (b'~', 2) => &[RecordKind::Strikethrough],
            _ => return,
        };
        let depth = model.depth();
        let outside = self.outside(model);
        let before = source.text()[self.line_first()..start].chars().next_back();
        let after = source.text()[self.cursor..].chars().next();
        if self.delimiters.bracket().is_some()
            || self.delimiters.remaining(run) < self.cursor - start
            || !starts_word(before, after)
            || self.cursor - start == 1 && after == Some('.')
            || (outside..depth).any(|open| {
                model
                    .open_record(open)
                    .is_some_and(|record| kinds.contains(&record.kind))
            })
            || depth + kinds.len() + INNER_LEVELS > DEPTH_LIMIT + 1
        {
            return;
        }
        model.cut(at(source, start));
        let mut from = start;
        for &kind in kinds {
            model.open(record(kind, at(source, from), at(source, self.cursor)));
            from += delimiters_of(kind);
        }
        self.early.push(UnclosedStyles { run, depth, joined });
        self.run = Run::new(self.cursor);
    }

    /// Returns the depth of the content's own records, outside every style that is open early.
    pub(super) fn outside(&self, model: &Model) -> usize {
        self.early
            .first()
            .map_or_else(|| model.depth(), |early| early.depth)
    }

    /// Extends the open styles to the end of the record that holds them, which already reaches the
    /// end of the line when a construct that waited is decided there.
    pub(super) fn reach_early(&self, model: &mut Model) {
        let holder = self
            .early
            .first()
            .and_then(|early| early.depth.checked_sub(1))
            .and_then(|depth| model.open_record(depth));
        if let Some(end) = holder.map(|record| record.end) {
            model.raise(end);
        }
    }

    /// Closes the innermost open style in place when `found` ends it at the end of the text, and
    /// returns whether it did. Otherwise takes back every open style that `found` ends, crosses
    /// or passes over.
    ///
    /// `closer` is where the run at the end of the text starts that closes it. What the match
    /// leaves of that run shows as text after the style. `wraps` are the containers of earlier
    /// matches, which go into the style before it closes.
    pub(super) fn close_early(
        &mut self,
        model: &mut Model,
        source: &Source,
        found: &Match,
        closer: usize,
        wraps: &mut Vec<Wrap>,
    ) -> bool {
        let start = at(source, found.start);
        while let Some(&UnclosedStyles { depth, .. }) = self.early.last() {
            let innermost = model.depth() - 1;
            let (Some(first), Some(last)) = (
                model.open_record(depth).copied(),
                model.open_record(innermost).copied(),
            ) else {
                break;
            };
            if start >= last.start + count(delimiters_of(last.kind)) {
                break;
            }
            if found.content_end >= closer && start == last.start && found.kind == last.kind {
                if !wraps.is_empty() {
                    model.wrap(wraps);
                    wraps.clear();
                }
                model.cut(at(source, found.content_end));
                model.close_at(at(source, found.end));
                if innermost == depth {
                    self.early.pop();
                }
                self.run = Run::new(found.end);
                self.show(model, source, self.cursor);
                return true;
            }
            self.take_back(model);
            if start >= first.start {
                break;
            }
        }
        false
    }

    /// Takes back the innermost styles that one run opened, whose delimiters show as text.
    fn take_back(&mut self, model: &mut Model) {
        let innermost = model.open_record(model.depth() - 1).copied();
        if let (Some(early), Some(last)) = (self.early.pop(), innermost) {
            let content = last.start + count(delimiters_of(last.kind));
            model.unwrap(early.depth, content, early.joined);
        }
    }

    /// Takes back the open styles whose runs no longer wait to close them, and every open style
    /// when records `height` levels deep would sit too deep inside them.
    pub(super) fn take_back_settled(&mut self, model: &mut Model, height: u8) {
        while let Some(early) = self.early.last() {
            let waits: usize = (early.depth..model.depth())
                .filter_map(|depth| model.open_record(depth))
                .map(|record| delimiters_of(record.kind))
                .sum();
            if self.delimiters.remaining(early.run) == waits
                && model.depth() + usize::from(height) <= DEPTH_LIMIT + 1
            {
                return;
            }
            self.take_back(model);
        }
    }

    /// Takes back every open style, at the end of the content.
    pub(super) fn take_back_all(&mut self, model: &mut Model) {
        while !self.early.is_empty() {
            self.take_back(model);
        }
    }

    /// Shows the text after the opening run of `length` backticks at the cursor, while its code
    /// span waits for a closing run.
    ///
    /// A single backtick before a character other than whitespace or a combining mark shows the text
    /// in a code span.
    /// The bytes before `read` went through the search for the closing run, and the last `closing`
    /// of them are backticks, which stay hidden because they may close it. So does the last byte
    /// when it is a backslash that a `|` may follow in a table. Any other run shows the text as it is.
    pub(super) fn show_waiting_code(
        &mut self,
        model: &mut Model,
        source: &Source,
        length: usize,
        read: At,
        closing: usize,
    ) {
        let start = self.cursor + length;
        let next = source.text()[start..self.limit()].chars().next();
        if length != 1 || next.is_none_or(|next| characters::is_whitespace(next) || combines(next))
        {
            self.show_tail(model, source);
            return;
        }
        let (index, mut run, mut position) =
            if let Some(FormulaPreview::Open { record, run, end }) = self.shown {
                (record, run, end)
            } else {
                let depth = model.depth();
                let index = model.open(record(
                    RecordKind::CodeSpan,
                    at(source, self.cursor),
                    at(source, start),
                ));
                model.close(depth);
                (index, Run::new(start), At::on_cursor_line(start))
            };
        let mut end = read.offset - closing;
        if read.line == self.lines.len() {
            end = end.min(self.read);
            if self.pipes && end == self.received && source.text()[..end].ends_with('\\') {
                end -= 1;
            }
        }
        let depth = model.depth();
        model.reopen(index);
        while position.line < read.line {
            let line = self.lines[position.line];
            show_text(model, source, &mut run, line.end, self.pipes);
            show_code_break(model, source, line.end, line.ending_end);
            position = At {
                line: position.line + 1,
                offset: self
                    .lines
                    .get(position.line + 1)
                    .map_or(self.first, |line| line.first),
            };
            run = Run::new(position.offset);
        }
        if position.offset < end {
            show_text(model, source, &mut run, end, self.pipes);
            position.offset = end;
        }
        model.close(depth);
        self.shown = Some(FormulaPreview::Open {
            record: index,
            run,
            end: position,
        });
    }
}

/// Returns the number of delimiters that each side of a style takes.
fn delimiters_of(kind: RecordKind) -> usize {
    if kind == RecordKind::Emphasis { 1 } else { 2 }
}

/// Returns whether a run between `before` and `after` on its line starts a word, so that it more
/// likely opens than closes or stands for itself.
///
/// Wide characters come before a word too, because Chinese and Japanese put no space between
/// words. No word starts with punctuation that ends or separates words, as in `(*)`, or with a
/// mark that combines with the delimiter before it, as in the emoji `*️⃣`. A run alone in quotation
/// marks, as in `“*”`, stands for itself too.
fn starts_word(before: Option<char>, after: Option<char>) -> bool {
    let opens = |before| {
        characters::is_whitespace(before)
            || characters::is_wide(before)
            || "([{<>\"'“‘’„‚«‹¿¡–—*_~".contains(before)
    };
    let separates = |after| ")]},;:）］｝，；：〕〉》」』】、。".contains(after);
    let quoted = |after| {
        let quotes = ["\"\"", "''", "“”", "‘’", "„“", "‚‘", "«»", "‹›"];
        before.is_some_and(|before| quotes.iter().any(|pair| pair.chars().eq([before, after])))
    };
    before.is_none_or(opens)
        && !after.is_some_and(|after| separates(after) || combines(after) || quoted(after))
}

/// Returns whether a character can combine with the one before it, so that a delimiter between
/// them keeps it from the text before the delimiter.
///
/// The emoji modifiers and the halfwidth voiced sound marks extend a grapheme cluster without
/// being marks. Format characters count too, and so do the few titlecase letters, whose words
/// then show their opening delimiter until the closing one arrives.
fn combines(character: char) -> bool {
    characters::is_word_part(character) && !character.is_numeric()
        || matches!(
            character,
            '\u{1F3FB}'..='\u{1F3FF}' | '\u{FF9E}' | '\u{FF9F}'
        )
}
