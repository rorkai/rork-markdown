//! Turns a part of a text into what a screen reader says for it.

use std::ops::Range;

use rork_markdown_core::RecordKind;
use rork_markdown_math::{Formula as Math, Mode, Spoken};

use super::marks::{Mark, MarkKind, marks};
use super::parts::{AccessibilityKind, AccessibilityPart, characters, is_space, slice};
use crate::block_text::{BlockText, Formula, FormulaKind};
use crate::content::TextElement;
use crate::excerpt::SelectedText;

/// A stretch of what a screen reader says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpokenRun {
    /// Text that is read as it is.
    ///
    /// Beside a formula it has a space where a letter or a digit would touch the words of the
    /// formula.
    Text(String),
    /// The bullet of a list item, which a platform leaves out when it tells the place of the item.
    Bullet,
    /// A formula, whose tokens the platform turns into words.
    Formula(Vec<Spoken>),
}

/// U+200B, which also holds the place of a cell, an item or a line of code without text.
const ZERO_WIDTH_SPACE: u16 = 0x200B;

/// Returns what a screen reader says for one of the [`parts`](super::parts) of the text of an
/// element.
///
/// An image is its alternative text, and a line break inside a paragraph is a line feed. The number
/// of a list item has a space after it. Spaces at the ends are left out, and so are the boxes of
/// tasks, whose state the platform says. A link without words, such as one around an image without
/// an alternative text, is its address. The result is empty for a part that says nothing, such as an
/// empty cell, and for a button, whose word belongs to the language of the reader. It is empty for a
/// view of the app too, whose code is in several elements when it is long.
#[must_use]
pub fn spoken_text(
    element: &TextElement,
    text: &BlockText,
    part: &AccessibilityPart,
) -> Vec<SpokenRun> {
    if part.kind == AccessibilityKind::CodeLanguage {
        let name = element.code_language_name().unwrap_or_default();
        return vec![SpokenRun::Text(name.to_owned())];
    }
    let range = &part.range;
    let whole = SelectedText::whole(element, text);
    let mut runs = Vec::new();
    let mut written = String::new();
    let mut start = range.start;
    for Mark {
        range: marked,
        kind,
    } in marks(text, range)
    {
        let run = match kind {
            MarkKind::Heading { .. } | MarkKind::Link { .. } => continue,
            MarkKind::Formula(index) => {
                Some(SpokenRun::Formula(tokens(&text.formulas[index], text)))
            }
            MarkKind::Bullet => Some(SpokenRun::Bullet),
            MarkKind::Image(_) | MarkKind::TaskBox { .. } => None,
        };
        write(&mut written, &whole, start..marked.start);
        start = marked.end;
        if let MarkKind::Image(index) = kind {
            let words = whole.alternative_text(&text.attachments[index]);
            written.extend(characters(&words));
        }
        if let Some(run) = run {
            let is_formula = matches!(run, SpokenRun::Formula(_));
            let follows_formula = matches!(runs.last(), Some(SpokenRun::Formula(_)));
            let touches = written
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
            if is_formula && (touches || written.is_empty() && follows_formula) {
                written.push(' ');
            }
            end_text(&mut runs, &mut written);
            runs.push(run);
        }
    }
    write(&mut written, &whole, start..range.end);
    end_text(&mut runs, &mut written);
    trim(&mut runs);
    let destination = match part.kind {
        AccessibilityKind::Link { destination } => Some(destination),
        AccessibilityKind::Cell { destination, .. } => destination,
        _ => None,
    };
    if runs.is_empty()
        && let Some(address) = destination.and_then(|index| element.string(index))
    {
        runs.push(SpokenRun::Text(address.to_owned()));
    }
    runs
}

/// Adds the text written so far as a run, apart from the words of the formula before it.
fn end_text(runs: &mut Vec<SpokenRun>, written: &mut String) {
    if written.is_empty() {
        return;
    }
    let follows_formula = matches!(runs.last(), Some(SpokenRun::Formula(_)));
    if follows_formula && written.starts_with(char::is_alphanumeric) {
        written.insert(0, ' ');
    }
    runs.push(SpokenRun::Text(std::mem::take(written)));
}

/// Takes the spaces from both ends of the text, with the runs that hold nothing else.
fn trim(runs: &mut Vec<SpokenRun>) {
    while let Some(SpokenRun::Text(text)) = runs.last_mut() {
        text.truncate(text.trim_end_matches(is_space).len());
        if !text.is_empty() {
            break;
        }
        runs.pop();
    }
    let mut blank = 0;
    for run in runs.iter_mut() {
        match run {
            SpokenRun::Bullet => {}
            SpokenRun::Formula(_) => break,
            SpokenRun::Text(text) => {
                let start = text.len() - text.trim_start_matches(is_space).len();
                text.drain(..start);
                if !text.is_empty() {
                    break;
                }
                blank += 1;
            }
        }
    }
    if blank > 0 {
        runs.retain(|run| !matches!(run, SpokenRun::Text(text) if text.is_empty()));
    }
}

/// Writes a range of the text without anything to replace.
///
/// A tab stands after a number or between two of them. Code keeps its tabs.
fn write(written: &mut String, whole: &SelectedText<'_>, mut range: Range<u32>) {
    let root = whole.element.records.first().map(|root| root.kind);
    let is_code = matches!(root, Some(RecordKind::Code | RecordKind::Html));
    while !range.is_empty() {
        let units = slice(whole.text, &range);
        let place = units.iter().position(|&unit| unit == ZERO_WIDTH_SPACE);
        let place = place.map(|place| range.start + u32::try_from(place).unwrap_or(0));
        let end = place.map_or(range.end, |place| {
            place + u32::from(!whole.is_placeholder(place))
        });
        let read = characters(slice(whole.text, &(range.start..end)));
        written.extend(read.map(|character| match character {
            '\u{2028}' => '\n',
            '\t' if !is_code => ' ',
            character => character,
        }));
        range.start = place.map_or(range.end, |place| place + 1);
    }
}

/// Returns the tokens of a formula, or its source as one of them when it does not show as a formula.
fn tokens(formula: &Formula, text: &BlockText) -> Vec<Spoken> {
    let content: Vec<u16> = formula.content(&text.text).collect();
    let content = String::from_utf16_lossy(&content);
    let mode = if formula.kind == FormulaKind::Inline {
        Mode::Inline
    } else {
        Mode::Display
    };
    let parsed = if formula.is_closed {
        Math::parse(&content, mode)
    } else {
        Math::parse_open(&content, mode)
    };
    match parsed {
        Ok(parsed) if !formula.shows_source => parsed.spoken_form(),
        _ => vec![Spoken::Text(content)],
    }
}
