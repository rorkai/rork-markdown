//! The text of formulas, with the source around it.

use rork_markdown_core::RecordKind;

use crate::display_list::WritingDirection;
use crate::reply::{SHOWS_WAITING_TEXT, WAITS};
use crate::style::{LineHeight, TextStyle};
use crate::unit::TextRun;

use super::inline::{Inline, ParagraphLooks, descendants};
use super::{
    Builder, CARRIAGE_RETURN, Context, Formula, FormulaKind, LINE_FEED, lines, segment_text, source,
};

/// The flag of a formula whose closing delimiter has not arrived.
const IS_OPEN: u16 = 1;

const GRAVE_ACCENT: u16 = 0x60;

impl Builder<'_> {
    /// Adds the display formula at the root of the unit as a paragraph of its own.
    pub(super) fn add_display_formula(&mut self) -> Option<()> {
        let style = self.style;
        let context = Context {
            text: TextStyle {
                font: style.formula_font.unwrap_or(style.body.font),
                color: style.formula_color.unwrap_or(style.body.color),
                line_height: LineHeight::Natural,
                ..style.body
            },
            padding: style.formula_padding,
            direction: Some(WritingDirection::LeftToRight),
            is_code: false,
        };
        self.add_paragraph(&context, |builder, looks, text| {
            let source = segment_text(builder.unit, descendants(builder.unit, 0));
            let mut shown = Vec::with_capacity(source.len());
            for line in lines(&source).skip_while(|line| is_blank(line)) {
                if !shown.is_empty() {
                    shown.push(LINE_FEED);
                }
                shown.extend_from_slice(line);
            }
            if shown.is_empty() {
                return Some(());
            }
            let look = builder.look(Inline::default(), text)?;
            let start = builder.block.len();
            builder.add_text(&shown, look, Inline::default(), looks);
            let source_font = style.code.font;
            builder.end_formula(
                0,
                start,
                &source,
                FormulaKind::Display,
                text.font,
                source_font,
            )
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
        looks: &mut ParagraphLooks,
    ) -> Option<()> {
        let flags = self.unit.records[index].flags;
        let source = segment_text(self.unit, descendants(self.unit, index));
        if flags & WAITS != 0 {
            if flags & SHOWS_WAITING_TEXT != 0 {
                let look = self.look(inline, text)?;
                self.add_text(&source, look, inline, looks);
            }
            return Some(());
        }
        let look = self.colors(inline, text);
        let look = TextRun {
            font: self.font(text.font)?.index(),
            color: self.style.inline_formula_color.unwrap_or(look.color),
            ..look
        };
        let start = self.block.len();
        self.add_text(&source, look, inline, looks);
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
        let record = &self.unit.records[index];
        let fonts = self.fonts_of_formulas(font);
        let source_font = self.font(source_font).or_else(|| self.font(font))?.index();
        let (opening, closing) = self.delimiters(index, content);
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

    /// Returns the host's number of the fonts of formulas beside a font, and asks the host only once
    /// for each font.
    fn fonts_of_formulas(&mut self, font: u32) -> Option<u32> {
        if let Some(&(_, fonts)) = self.formula_fonts.iter().find(|known| known.0 == font) {
            return fonts;
        }
        let fonts = self.host.formula_fonts(font);
        self.formula_fonts.push((font, fonts));
        fonts
    }

    /// Returns the source before and after the text of a formula, as [`Formula::opening`] and
    /// [`Formula::closing`] hold it.
    ///
    /// The text of a display formula leaves out the blank lines at its start, so they belong to the
    /// opening.
    fn delimiters(&self, index: usize, content: &[u16]) -> (Vec<u16>, Vec<u16>) {
        let unit = self.unit;
        let record = &unit.records[index];
        let segments = &unit.records[descendants(unit, index)];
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
            closing = without_container_markers(source(unit, end..record.end), ends_line);
        }
        if record.kind == RecordKind::Math {
            let gap = segments
                .first()
                .map_or(&[][..], |first| source(unit, record.start..first.start));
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
