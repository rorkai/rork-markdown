//! The text of formulas, with the source around it.

use rork_markdown_core::{Record, RecordKind};

use crate::content::{SHOWS_WAITING_TEXT, TextElement, WAITS};
use crate::display_list::WritingDirection;
use crate::fragment::TextRun;
use crate::style::{LineHeight, TextStyle};

use super::inline::{Inline, ParagraphAttributes, descendants};
use super::{
    Builder, CARRIAGE_RETURN, Context, Formula, FormulaKind, LINE_FEED, LINE_SEPARATOR, lines,
    segment_text, source, to_u32,
};

/// The flag of a formula whose closing delimiter has not arrived.
pub(crate) const IS_OPEN: u16 = 1;

const GRAVE_ACCENT: u16 = 0x60;

/// U+2066 LEFT-TO-RIGHT ISOLATE, which starts a formula inside other text.
const LEFT_TO_RIGHT_ISOLATE: u16 = 0x2066;

/// U+2069 POP DIRECTIONAL ISOLATE, which ends a formula inside other text.
const POP_DIRECTIONAL_ISOLATE: u16 = 0x2069;

impl Builder<'_> {
    /// Adds a display formula as a paragraph of its own.
    ///
    /// One that starts a list item lies after the item's marker, on the same line while it fits
    /// there. Its paragraph has the line height and the direction of an item that starts with an
    /// inline formula.
    pub(super) fn add_display_formula(&mut self, index: usize, context: &Context) -> Option<()> {
        let style = self.style;
        let formula = TextStyle {
            font: style.formula_font.unwrap_or(context.text.font),
            color: style.formula_color.unwrap_or(context.text.color),
            line_height: LineHeight::Natural,
            ..context.text
        };
        let follows_marker = context.marker.is_some() || !context.outer_markers.is_empty();
        let mut paragraph = context.clone();
        if !follows_marker {
            paragraph.text = formula;
            paragraph.direction = Some(WritingDirection::LeftToRight);
        }
        let is_open = self.element.records[index].flags & IS_OPEN != 0;
        self.add_paragraph(&paragraph, |builder, attributes, _| {
            let source = builder.formula_text(index);
            let mut shown = Vec::with_capacity(source.len() + 2);
            if follows_marker {
                shown.push(LEFT_TO_RIGHT_ISOLATE);
            }
            let before = shown.len();
            for line in visible_lines(&source) {
                if shown.len() > before {
                    shown.push(LINE_FEED);
                }
                shown.extend_from_slice(line);
            }
            if shown.len() == before {
                return Some(());
            }
            if follows_marker && !is_open {
                shown.push(POP_DIRECTIONAL_ISOLATE);
            }
            let run = builder.run(Inline::default(), &formula)?;
            let start = builder.block.len();
            builder.add_text(&shown, run, Inline::default(), attributes);
            let kind = if follows_marker {
                FormulaKind::DisplayAfterMarker
            } else {
                FormulaKind::Display
            };
            let source_font = style.code.font;
            builder.end_formula(index, start, &source, kind, formula.font, source_font)
        })
    }

    /// Adds an inline formula.
    ///
    /// The text from a single `$` that waits stays hidden, until the wait takes too long and the
    /// text shows as any other.
    pub(super) fn add_inline_formula(
        &mut self,
        index: usize,
        inline: Inline,
        text: &TextStyle,
        attributes: &mut ParagraphAttributes,
    ) -> Option<()> {
        let flags = self.element.records[index].flags;
        let source = self.formula_text(index);
        if flags & WAITS != 0 {
            if flags & SHOWS_WAITING_TEXT != 0 {
                let run = self.run(inline, text)?;
                self.add_text(&source, run, inline, attributes);
            }
            return Some(());
        }
        let run = self.colors(inline, text);
        let run = TextRun {
            font: self.font(text.font)?.index(),
            color: self.style.inline_formula_color.unwrap_or(run.color),
            ..run
        };
        let start = self.block.len();
        self.add_text(&source, run, inline, attributes);
        let source_font = self.style.code_span.font.unwrap_or(text.font);
        self.end_formula(
            index,
            start,
            &source,
            FormulaKind::Inline,
            text.font,
            source_font,
        )
    }

    /// Notes the formula whose text starts at an offset and ends the text of the block.
    ///
    /// `content` is the text of the record's segments. The source takes the font of the text around
    /// the formula when the font state refuses `source_font`, because most formulas never show
    /// their source.
    fn end_formula(
        &mut self,
        index: usize,
        start: u32,
        content: &[u16],
        kind: FormulaKind,
        font: u32,
        source_font: u32,
    ) -> Option<()> {
        let record = &self.element.records[index];
        let fonts = self.fonts_of_formulas(font);
        let source_font = self.font(source_font).or_else(|| self.font(font))?.index();
        let records = &self.element.records;
        let formula = &records[index..descendants(records, index).end];
        let (opening, closing) = delimiters(self.element, formula, content);
        self.block.formulas.push(Formula {
            range: start..self.block.len(),
            identity: record.start,
            fonts,
            source_font,
            opening,
            closing,
            kind,
            is_closed: record.flags & IS_OPEN == 0,
            shows_source: self
                .options
                .source_formulas
                .binary_search(&record.start)
                .is_ok(),
        });
        Some(())
    }

    /// Returns the index of the fonts of formulas beside a font, and asks the host only once for
    /// each font.
    fn fonts_of_formulas(&mut self, font: u32) -> Option<u32> {
        if let Some(&(_, fonts)) = self.formula_fonts.iter().find(|known| known.0 == font) {
            return fonts;
        }
        let fonts = self.host.formula_fonts(font).map(|fonts| {
            self.block.formula_fonts.push(fonts);
            to_u32(self.block.formula_fonts.len() - 1)
        });
        self.formula_fonts.push((font, fonts));
        fonts
    }

    /// Returns the text of the segments of a formula.
    fn formula_text(&self, index: usize) -> Vec<u16> {
        let records = &self.element.records;
        segment_text(self.element, &records[descendants(records, index)])
    }
}

impl Formula {
    /// Returns the TeX of the formula without its delimiters, with a line feed at each of its line
    /// breaks.
    ///
    /// `text` is the text of the element that holds the formula.
    pub fn content<'a>(&self, text: &'a [u16]) -> impl Iterator<Item = u16> + use<'a> {
        let range = self.range.start as usize..self.range.end as usize;
        let mut content = text.get(range).unwrap_or_default();
        if self.kind != FormulaKind::Display {
            content = content
                .strip_prefix(&[LEFT_TO_RIGHT_ISOLATE])
                .unwrap_or(content);
            if self.is_closed {
                content = content
                    .strip_suffix(&[POP_DIRECTIONAL_ISOLATE])
                    .unwrap_or(content);
            }
        }
        content.iter().map(|&unit| match unit {
            LINE_SEPARATOR => LINE_FEED,
            unit => unit,
        })
    }
}

/// Returns the source before and after the text of a formula, as [`Formula::opening`] and
/// [`Formula::closing`] hold it.
///
/// The text of a display formula leaves out the blank lines at its start, so they belong to the
/// opening.
///
/// `formula` is the record of the formula with the records under it, and `content` is the text of
/// its segments. The element holds their source.
pub(crate) fn delimiters(
    element: &TextElement,
    formula: &[Record],
    content: &[u16],
) -> (Vec<u16>, Vec<u16>) {
    let Some((record, segments)) = formula.split_first() else {
        return (Vec::new(), Vec::new());
    };
    let ends_line = content.last().is_some_and(|last| is_newline(*last));
    let (opening, closing) = match record.values[0] {
        1 => ("$", "$"),
        2 => ("$$", "$$"),
        3 => ("\\(", "\\)"),
        4 => ("\\[", "\\]"),
        _ => ("", ""),
    };
    let is_fenced = opening.is_empty();
    let mut opening: Vec<u16> = opening.encode_utf16().collect();
    let mut closing: Vec<u16> = closing.encode_utf16().collect();
    if is_fenced {
        closing = fence(content);
        opening.clone_from(&closing);
        opening.extend("math".encode_utf16());
    }
    let is_open = record.flags & IS_OPEN != 0;
    if is_open {
        let end = segments.last().map_or(record.end, |last| last.end);
        closing = without_container_markers(source(element, end..record.end), ends_line);
    }
    if record.kind == RecordKind::Math {
        let gap = segments
            .first()
            .map_or(&[][..], |first| source(element, record.start..first.start));
        if gap.iter().any(|unit| is_newline(*unit)) {
            opening.push(LINE_FEED);
        }
        for line in lines(content).take_while(|line| is_blank(line)) {
            opening.extend_from_slice(line);
            opening.push(LINE_FEED);
        }
        if (ends_line || is_fenced && !is_open) && !closing.is_empty() {
            closing.insert(0, LINE_FEED);
        }
    }
    (opening, closing)
}

/// Returns the lines of a display formula without the blank ones at its start.
pub(crate) fn visible_lines(content: &[u16]) -> impl Iterator<Item = &[u16]> {
    lines(content).skip_while(|line| is_blank(line))
}

/// Returns the source that the parser holds back at the end of an open formula without the indents
/// and the `>` markers of its lines.
///
/// The parser holds back only an incomplete command, which starts with a backslash.
fn without_container_markers(source: &[u16], starts_line: bool) -> Vec<u16> {
    let mut text = Vec::with_capacity(source.len());
    let mut is_marker = starts_line;
    let mut before = 0;
    for &unit in source {
        let is_pair = (before, unit) == (CARRIAGE_RETURN, LINE_FEED);
        before = unit;
        if is_pair {
            continue;
        }
        if is_newline(unit) {
            text.push(LINE_FEED);
            is_marker = true;
            continue;
        }
        is_marker = is_marker && matches!(unit, 0x20 | 0x09 | 0x3E);
        if !is_marker {
            text.push(unit);
        }
    }
    text
}

/// Returns a run of backticks that no line of a text can end, because it is longer than every run
/// in the text.
fn fence(text: &[u16]) -> Vec<u16> {
    let runs = text.split(|unit| *unit != GRAVE_ACCENT);
    let longest = runs.map(<[u16]>::len).max().unwrap_or(0).max(2);
    vec![GRAVE_ACCENT; longest + 1]
}

fn is_blank(line: &[u16]) -> bool {
    let is_space = |unit: &u16| char::from_u32((*unit).into()).is_some_and(char::is_whitespace);
    line.iter().all(is_space)
}

const fn is_newline(unit: u16) -> bool {
    matches!(unit, 0x0A..=0x0D | 0x85 | 0x2028 | 0x2029)
}
