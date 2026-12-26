//! The text that a unit shows, with the look that a style gives it.
//!
//! [`BlockText::new`] reads the records of a unit and gives the text that
//! [`unit_text`](crate::unit_text) cuts into paragraphs. It builds the text of code blocks, raw
//! HTML and thematic breaks, and the source of a display formula that is too long to typeset. The
//! host builds that of other blocks.
//!
//! Offsets count UTF-16 code units from the start of the text.

use std::ops::Range;

use rork_markdown_core::{Record, RecordKind};

use crate::analysis::grapheme_cluster_ends;
use crate::display_list::WritingDirection;
use crate::reply::LayoutUnit;
use crate::style::{LayoutStyle, Padding, StyleFont, TextStyle};
use crate::typesetter::{DEFAULT_TAB_STOPS, ParagraphStyle, TabAlignment, TabStop};
use crate::unit::TextRun;
use crate::unit_text::StyledParagraphs;

/// The most tab stops that a block with space to the left of its text sets.
///
/// A tab past the last of them moves to the next stop of the default interval, which counts from
/// the left edge.
const MAX_TAB_STOPS: u8 = 64;

/// U+200B ZERO WIDTH SPACE, which a paragraph without text holds.
const ZERO_WIDTH_SPACE: u16 = 0x200B;

const LINE_FEED: u16 = 0x0A;
const CARRIAGE_RETURN: u16 = 0x0D;

/// What a unit's text depends on besides its records and the style.
#[derive(Clone, Copy, Debug)]
pub struct BlockTextOptions<'a> {
    /// The width of the block in points.
    pub width: f64,
    /// The width that lines break to fit, or infinity for none.
    pub wrapping_width: f64,
    /// The space between the left edge of the reply and the padding of the block.
    pub inset: f64,
    /// The colors of parts of a code block, in the order of its text.
    pub code_colors: &'a [CodeColor],
    /// Whether the paragraphs take the default style in place of that of the block, for text that
    /// the typesetter refuses in the style.
    pub is_plain_text: bool,
}

/// The color of a part of a line of code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeColor {
    /// The index of the line in the unit.
    pub line: u32,
    /// The offsets of the part from the start of the line, which can end past it.
    pub range: Range<u32>,
    /// The host's number of the color.
    pub color: u32,
}

/// The rule of a thematic break and the character that it lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThematicBreak {
    /// The offset of the character.
    pub offset: u32,
    /// The space between the edge of the block where text starts and the rule.
    pub inset: f64,
    /// The space between the rule and the other edge.
    pub trailing_inset: f64,
    /// The distance from the baseline up to the top of the rule.
    pub ascent: f64,
}

/// The text of a unit, with its fonts, its colors and the styles of its paragraphs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockText {
    /// The text in UTF-16.
    pub text: Vec<u16>,
    /// The runs, which cover the text in order.
    pub runs: Vec<TextRun>,
    /// The thematic breaks in the order of the text.
    pub thematic_breaks: Vec<ThematicBreak>,
    /// The space around the text, which the indents of the paragraphs hold.
    pub padding: Padding,
    paragraphs: Vec<Paragraphs>,
}

/// A stretch of text whose paragraphs have one style.
#[derive(Clone, Debug, PartialEq)]
struct Paragraphs {
    end: u32,
    /// The style without its tab stops.
    style: ParagraphStyle<'static>,
    tab_stops: Vec<TabStop>,
}

/// Finds a font of the style in the font state by the host's number.
type FindFont<'a> = &'a mut dyn FnMut(u32) -> Option<StyleFont>;

impl BlockText {
    /// Returns whether [`BlockText::new`] builds the text of a unit.
    #[must_use]
    pub fn is_built(unit: &LayoutUnit) -> bool {
        unit.records.first().is_some_and(|root| match root.kind {
            RecordKind::Code | RecordKind::Html | RecordKind::ThematicBreak => true,
            RecordKind::Math => unit.children.is_some(),
            _ => false,
        })
    }

    /// Builds the text of a unit.
    ///
    /// `find_font` finds the fonts of the style in the font state by the host's numbers.
    ///
    /// Returns `None` when `find_font` finds no font for some text, and for a unit whose text the
    /// host builds, as [`BlockText::is_built`] tells.
    #[must_use]
    pub fn new(
        unit: &LayoutUnit,
        style: &LayoutStyle,
        options: &BlockTextOptions<'_>,
        find_font: FindFont<'_>,
    ) -> Option<Self> {
        let root = unit.records.first().filter(|_| Self::is_built(unit))?;
        let (text, mut padding) = match root.kind {
            RecordKind::Code => (style.code, style.code_padding),
            RecordKind::Math => {
                let color = style.formula_color.unwrap_or(style.body.color);
                (
                    TextStyle {
                        color,
                        ..style.code
                    },
                    style.formula_padding,
                )
            }
            RecordKind::ThematicBreak => (style.thematic_break, style.thematic_break_padding),
            _ => (style.body, Padding::default()),
        };
        padding.left += options.inset;
        let font = find_font(text.font)?;
        let mut paragraph = ParagraphStyle {
            width: options.wrapping_width,
            direction: matches!(root.kind, RecordKind::Code | RecordKind::Math)
                .then_some(WritingDirection::LeftToRight),
            first_line_head_indent: padding.left,
            head_indent: padding.left,
            tail_indent: -padding.right,
            tab_stops: &[],
            ..ParagraphStyle::default()
        };
        text.set_line_height(&font, &mut paragraph);
        let is_code = root.kind == RecordKind::Code;
        let (interval, reach) = if is_code {
            (style.code_tab_interval, f64::INFINITY)
        } else {
            (style.tab_interval, options.width)
        };
        paragraph.default_tab_interval = interval;
        let tab_stops = if is_code || (padding.left > 0.0 && interval > 0.0) {
            tab_stops(padding.left, interval, reach)
        } else {
            vec![tab_stop(padding.left)]
        };
        let (paragraph, tab_stops) = if options.is_plain_text {
            let plain = ParagraphStyle {
                width: options.wrapping_width,
                tab_stops: &[],
                ..ParagraphStyle::default()
            };
            (plain, DEFAULT_TAB_STOPS.to_vec())
        } else {
            (paragraph, tab_stops)
        };
        let mut block = Self {
            padding,
            ..Self::default()
        };
        let look = TextRun {
            font: font.index(),
            color: text.color,
            ..TextRun::default()
        };
        if root.kind == RecordKind::ThematicBreak {
            block.add_line(&[], &look, &[]);
            block.thematic_breaks.push(ThematicBreak {
                offset: 0,
                inset: padding.left,
                trailing_inset: padding.right,
                ascent: f64::midpoint(font.ascent() - font.descent(), style.thematic_break_height),
            });
        } else {
            let colors = if is_code { options.code_colors } else { &[] };
            block.add_lines(&segment_text(unit), &look, colors);
        }
        block.paragraphs.push(Paragraphs {
            end: block.len(),
            style: paragraph,
            tab_stops,
        });
        Some(block)
    }

    /// Returns the styles of the paragraphs, which cover the text in order.
    pub fn paragraphs(&self) -> impl ExactSizeIterator<Item = StyledParagraphs<'_>> {
        self.paragraphs.iter().map(|paragraphs| StyledParagraphs {
            end: paragraphs.end,
            style: ParagraphStyle {
                tab_stops: &paragraphs.tab_stops,
                ..paragraphs.style
            },
        })
    }

    fn len(&self) -> u32 {
        narrow(self.text.len())
    }

    /// Adds each line of a text as a paragraph of its own.
    fn add_lines(&mut self, text: &[u16], look: &TextRun, colors: &[CodeColor]) {
        let mut colors = colors;
        for (index, line) in (0..).zip(lines(text)) {
            let (own, later) = colors.split_at(colors.partition_point(|color| color.line <= index));
            colors = later;
            self.add_line(line, look, own);
        }
    }

    /// Adds a paragraph, whose separator belongs to the last run before it.
    ///
    /// A part of a color that starts or ends inside a grapheme cluster gives or takes the whole
    /// cluster, which gets the color of its first character.
    fn add_line(&mut self, line: &[u16], look: &TextRun, colors: &[CodeColor]) {
        if let Some(last) = self.runs.last_mut() {
            self.text.push(LINE_FEED);
            last.end += 1;
        }
        if line.is_empty() {
            self.text.push(ZERO_WIDTH_SPACE);
            self.add_run(self.len(), look, look.color);
            return;
        }
        let start = self.len();
        let length = narrow(line.len());
        self.text.extend_from_slice(line);
        let mut boundaries = Boundaries::new(line);
        for color in colors {
            let range = color.range.start.min(length)..color.range.end.min(length);
            if range.is_empty() {
                continue;
            }
            self.add_run(
                start + boundaries.at_or_after(range.start),
                look,
                look.color,
            );
            self.add_run(start + boundaries.at_or_after(range.end), look, color.color);
        }
        self.add_run(start + length, look, look.color);
    }

    /// Goes on with a look and a color up to an offset, unless the text there has a run already.
    fn add_run(&mut self, end: u32, look: &TextRun, color: u32) {
        let run = TextRun {
            end,
            color,
            ..*look
        };
        let start = self.runs.last().map_or(0, |last| last.end);
        if end <= start {
            return;
        }
        match self.runs.last_mut() {
            Some(last) if (TextRun { end, ..*last }) == run => last.end = end,
            _ => self.runs.push(run),
        }
    }
}

/// The ends of the grapheme clusters of a line, which a line of ASCII never looks for.
struct Boundaries<'a> {
    line: &'a [u16],
    /// The offsets where the clusters end, once an offset lies beside a character outside ASCII.
    ends: Option<Vec<u32>>,
}

impl<'a> Boundaries<'a> {
    const fn new(line: &'a [u16]) -> Self {
        Self { line, ends: None }
    }

    /// Returns an offset, or the end of the grapheme cluster that it lies inside.
    fn at_or_after(&mut self, offset: u32) -> u32 {
        let index = offset as usize;
        let is_ascii = |index: usize| self.line.get(index).is_none_or(|unit| *unit < 0x80);
        if index == 0 || (is_ascii(index - 1) && is_ascii(index)) {
            return offset;
        }
        let line = self.line;
        let ends = self.ends.get_or_insert_with(|| cluster_ends(line));
        let next = ends.partition_point(|end| *end < offset);
        ends.get(next).copied().unwrap_or(offset)
    }
}

/// Returns the offsets where the grapheme clusters of a text end.
fn cluster_ends(text: &[u16]) -> Vec<u32> {
    let text = String::from_utf16_lossy(text);
    let mut start = 0;
    let mut length = 0;
    grapheme_cluster_ends(&text)
        .map(|end| {
            length += narrow(text[start..end].encode_utf16().count());
            start = end;
            length
        })
        .collect()
}

/// Returns the text that the segments of a unit show, one after the other.
fn segment_text(unit: &LayoutUnit) -> Vec<u16> {
    let mut text = Vec::new();
    for record in unit.records.iter().skip(1) {
        match record.kind {
            RecordKind::Text => text.extend_from_slice(source(unit, record)),
            RecordKind::Replaced => {
                text.extend(unit.string(record.values[0]).unwrap_or("").encode_utf16());
            }
            _ => {}
        }
    }
    text
}

/// Returns the part of the reply's source that a record covers and the unit holds.
fn source<'a>(unit: &'a LayoutUnit, record: &Record) -> &'a [u16] {
    let offset =
        |offset: u32| (offset.saturating_sub(unit.text_start) as usize).min(unit.text.len());
    unit.text
        .get(offset(record.start)..offset(record.end))
        .unwrap_or(&[])
}

/// Splits a text at each CRLF, LF or lone CR.
///
/// A line ending at the very end starts no new line, and a text without any is one line.
fn lines(text: &[u16]) -> impl Iterator<Item = &[u16]> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let Some(end) = text
            .iter()
            .position(|unit| matches!(*unit, LINE_FEED | CARRIAGE_RETURN))
        else {
            rest = None;
            return Some(text);
        };
        let is_pair = text[end..].starts_with(&[CARRIAGE_RETURN, LINE_FEED]);
        let next = &text[end + 1 + usize::from(is_pair)..];
        rest = (!next.is_empty()).then_some(next);
        Some(&text[..end])
    })
}

/// Returns tab stops that lie an interval apart, from one interval past `start` up to `reach`.
///
/// The first of them is there however close `reach` is.
fn tab_stops(start: f64, interval: f64, reach: f64) -> Vec<TabStop> {
    let count = ((reach - start) / interval).max(1.0);
    (1..=MAX_TAB_STOPS)
        .map(f64::from)
        .take_while(|&index| index <= count)
        .map(|index| tab_stop(start + index * interval))
        .collect()
}

const fn tab_stop(location: f64) -> TabStop {
    TabStop {
        location,
        alignment: TabAlignment::Natural,
    }
}

fn narrow(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
