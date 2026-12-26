//! The text that a unit shows, with the look that a style gives it.
//!
//! [`BlockText::new`] reads the records of a unit and gives the text that
//! [`unit_text`](crate::unit_text) cuts into paragraphs. The host builds the text of lists and
//! quotes.
//!
//! Offsets count UTF-16 code units from the start of the text.

mod formula;
mod inline;

use std::ops::Range;

use rork_markdown_core::RecordKind;

use crate::analysis::grapheme_cluster_ends;
use crate::display_list::WritingDirection;
use crate::reply::LayoutUnit;
use crate::style::{FontTraits, LayoutStyle, Padding, StyleFont, TextStyle};
use crate::typesetter::{DEFAULT_TAB_STOPS, ParagraphStyle, TabAlignment, TabStop};
use crate::unit::TextRun;
use crate::unit_text::StyledParagraphs;

use inline::{Inline, ParagraphLooks, Place};

/// The most tab stops that a block with space to the left of its text sets.
///
/// A tab past the last of them moves to the next stop of the default interval, which counts from
/// the left edge.
const MAX_TAB_STOPS: u8 = 64;

/// U+200B ZERO WIDTH SPACE, which a paragraph without text holds.
const ZERO_WIDTH_SPACE: u16 = 0x200B;

/// U+2028 LINE SEPARATOR, which breaks a line inside a paragraph.
const LINE_SEPARATOR: u16 = 0x2028;

/// The index of the row in a unit that is a table row, after the record of its table.
const ROW: usize = 1;

const LINE_FEED: u16 = 0x0A;
const CARRIAGE_RETURN: u16 = 0x0D;

/// What the text of a unit asks the host while it is built.
pub trait Host {
    /// Finds a face of a font of the style in the font state, by the host's number of the font.
    ///
    /// Returns `None` when the state does not take the font.
    fn font(&mut self, font: u32, traits: FontTraits) -> Option<StyleFont>;

    /// Returns the host's number of the fonts that formulas take beside text in a font, or `None`
    /// to show their source.
    fn formula_fonts(&mut self, font: u32) -> Option<u32>;

    /// Returns the width and the height of the box of an image, or `None` to show its alternative
    /// text.
    fn image_size(&mut self, image: &ImageRequest) -> Option<(f64, f64)>;
}

/// An image whose size the text asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageRequest {
    /// The index of the image's record in the unit.
    pub record: usize,
    /// The width of the lines of the image's paragraph.
    pub maximum_width: f64,
    /// The height of a line of letters around the image, in whole points.
    pub line_height: f64,
}

/// What a unit's text depends on besides its records and the style.
#[derive(Clone, Copy, Debug)]
pub struct BlockTextOptions<'a> {
    /// The index of the record of a table cell, whose text is built in place of that of the unit.
    pub cell: Option<usize>,
    /// The width of the block in points.
    pub width: f64,
    /// The width that lines break to fit, or infinity for none.
    pub wrapping_width: f64,
    /// The space between the left edge of the reply and the padding of the block.
    pub inset: f64,
    /// The colors of parts of a code block, in the order of its text.
    pub code_colors: &'a [CodeColor],
    /// The formulas that show their source, by their [identities](Formula::identity) in ascending
    /// order.
    pub source_formulas: &'a [u32],
    /// Whether the host shows images. Their alternative texts show otherwise, as in table cells.
    pub shows_images: bool,
    /// Whether the paragraphs take the default style in place of that of the block, for text that
    /// the typesetter refuses in the style. Images then show their alternative texts.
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

/// A link with an address in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The offsets of the link's text.
    pub range: Range<u32>,
    /// The index of the address among the [strings](LayoutUnit::string) of the unit.
    pub destination: u32,
}

/// A heading in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// The offsets of the heading's text.
    pub range: Range<u32>,
    /// The level of the heading, from 1 to 6.
    pub level: u32,
}

/// A formula in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formula {
    /// The offsets of the formula's text, which leaves out its delimiters.
    pub range: Range<u32>,
    /// The offset of the formula's opening delimiter in the source of the reply.
    pub identity: u32,
    /// The host's number of the formula's fonts, or `None` to show its source.
    pub fonts: Option<u32>,
    /// The index of the font that the formula's source takes when it shows.
    pub source_font: u16,
    /// The source before the formula's text, such as `$`.
    pub opening: Vec<u16>,
    /// The source after the formula's text. After an open formula, it is what the parser holds
    /// back, such as the start of a command or of the closing delimiter.
    pub closing: Vec<u16>,
    /// What kind of formula it is.
    pub kind: FormulaKind,
    /// Whether the formula's closing delimiter has arrived.
    pub is_closed: bool,
    /// Whether the formula shows its source without the typesetter reading it.
    pub shows_source: bool,
}

/// How a formula lies in its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormulaKind {
    /// Between U+2066 and U+2069 among other text.
    Inline,
    /// In a paragraph of its own.
    Display,
}

/// The box that takes the place of an image, which the text holds as a U+FFFC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attachment {
    /// The offset of the U+FFFC.
    pub offset: u32,
    /// The offset of the image's `!` in the source of the reply.
    pub identity: u32,
    /// The width of the box.
    pub width: f32,
    /// The height of the box above the baseline.
    pub height: f32,
    /// The depth of the box below the baseline, which is negative for a box that lies above it.
    pub depth: f32,
}

/// The text of a unit, with its fonts, its colors and the styles of its paragraphs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockText {
    /// The text in UTF-16.
    pub text: Vec<u16>,
    /// The runs, which cover the text in order.
    pub runs: Vec<TextRun>,
    /// The links in the order of the text, which the runs name by their indices.
    pub links: Vec<Link>,
    /// The formulas in the order of the text.
    pub formulas: Vec<Formula>,
    /// The attachments in the order of the text.
    pub attachments: Vec<Attachment>,
    /// The headings in the order of the text.
    pub headings: Vec<Heading>,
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

/// How the paragraphs of a block sit and what text they hold.
struct Context {
    text: TextStyle,
    padding: Padding,
    /// The direction of the paragraphs, or `None` for that of their first letter.
    direction: Option<WritingDirection>,
    is_code: bool,
}

/// Builds the text of a unit.
struct Builder<'a> {
    unit: &'a LayoutUnit,
    style: &'a LayoutStyle,
    options: &'a BlockTextOptions<'a>,
    host: &'a mut dyn Host,
    /// The fonts that the host has found, by its numbers.
    fonts: Vec<(u32, FontTraits, StyleFont)>,
    formula_fonts: Vec<(u32, Option<u32>)>,
    /// The width of the lines of the paragraph that grows.
    line_width: f64,
    block: BlockText,
}

impl BlockText {
    /// Returns whether [`BlockText::new`] builds the text of a unit, or of a cell in a unit that is a
    /// table row.
    #[must_use]
    pub fn is_built(unit: &LayoutUnit, cell: Option<usize>) -> bool {
        match cell {
            Some(cell) => {
                let kind_of = |index: usize| unit.records.get(index).map(|record| record.kind);
                kind_of(ROW) == Some(RecordKind::Row) && kind_of(cell) == Some(RecordKind::Cell)
            }
            None => unit.records.first().is_some_and(|root| {
                matches!(
                    root.kind,
                    RecordKind::Paragraph
                        | RecordKind::Heading
                        | RecordKind::Code
                        | RecordKind::Math
                        | RecordKind::Html
                        | RecordKind::ThematicBreak
                )
            }),
        }
    }

    /// Builds the text of a unit or of a cell in it.
    ///
    /// Returns `None` when the host finds no font for some text, and for a unit whose text the host
    /// builds, as [`BlockText::is_built`] tells.
    #[must_use]
    pub fn new(
        unit: &LayoutUnit,
        style: &LayoutStyle,
        options: &BlockTextOptions<'_>,
        host: &mut dyn Host,
    ) -> Option<Self> {
        if !Self::is_built(unit, options.cell) {
            return None;
        }
        let mut builder = Builder {
            unit,
            style,
            options,
            host,
            fonts: Vec::new(),
            formula_fonts: Vec::new(),
            line_width: 0.0,
            block: Self::default(),
        };
        match options.cell {
            Some(cell) => builder.add_cell(cell)?,
            None => builder.add_root()?,
        }
        Some(builder.block)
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
        to_u32(self.text.len())
    }
}

impl Builder<'_> {
    /// Adds the block at the root of the unit.
    fn add_root(&mut self) -> Option<()> {
        let (unit, style) = (self.unit, self.style);
        let root = unit.records.first()?;
        let body = Context {
            text: style.body,
            padding: Padding::default(),
            direction: None,
            is_code: false,
        };
        match root.kind {
            RecordKind::Heading => {
                let level = root.values[0].clamp(1, 6);
                let index = level as usize - 1;
                self.add_paragraph(
                    &Context {
                        text: style.headings[index],
                        padding: style.heading_padding[index],
                        ..body
                    },
                    |builder, looks, text| builder.add_inlines(0, Inline::default(), text, looks),
                )?;
                let range = 0..self.block.len();
                self.block.headings.push(Heading { range, level });
            }
            RecordKind::Math if unit.children.is_none() => self.add_display_formula()?,
            RecordKind::Code => {
                let context = Context {
                    text: style.code,
                    padding: style.code_padding,
                    direction: Some(WritingDirection::LeftToRight),
                    is_code: true,
                };
                self.add_lines(&context, self.options.code_colors)?;
            }
            RecordKind::Math => {
                let context = Context {
                    text: TextStyle {
                        color: style.formula_color.unwrap_or(style.body.color),
                        ..style.code
                    },
                    padding: style.formula_padding,
                    direction: Some(WritingDirection::LeftToRight),
                    is_code: false,
                };
                self.add_lines(&context, &[])?;
            }
            RecordKind::Html => self.add_lines(&body, &[])?,
            RecordKind::ThematicBreak => self.add_thematic_break()?,
            _ => self.add_paragraph(&body, |builder, looks, text| {
                builder.add_inlines(0, Inline::default(), text, looks)
            })?,
        }
        Some(())
    }

    /// Adds the text of a table cell.
    ///
    /// Line breaks at the end of the cell are left out, as in a browser. They would add an empty
    /// line, on which a tap finds the start of the cell.
    fn add_cell(&mut self, cell: usize) -> Option<()> {
        let (unit, style) = (self.unit, self.style);
        let is_header = unit.records.get(ROW)?.flags & 1 != 0;
        let context = Context {
            text: if is_header {
                style.table_header
            } else {
                style.table
            },
            padding: Padding::default(),
            direction: None,
            is_code: false,
        };
        let inline = Inline {
            traits: FontTraits {
                is_bold: is_header && style.is_table_header_bold,
                is_italic: false,
            },
            place: Place::Cell,
            ..Inline::default()
        };
        self.add_paragraph(&context, |builder, looks, text| {
            builder.add_inlines(cell, inline, text, looks)?;
            let block = &mut builder.block;
            let formulas = block
                .formulas
                .last()
                .map_or(0, |last| last.range.end as usize);
            let breaks = block.text[formulas..].iter().rev();
            let breaks = breaks.take_while(|unit| **unit == LINE_SEPARATOR).count();
            block.text.truncate(block.text.len() - breaks);
            Some(())
        })
    }

    /// Adds the line that holds a thematic break.
    fn add_thematic_break(&mut self) -> Option<()> {
        let style = self.style;
        let padding = style.thematic_break_padding;
        let context = Context {
            text: style.thematic_break,
            padding,
            direction: None,
            is_code: false,
        };
        self.add_paragraph(&context, |_, _, _| Some(()))?;
        let font = self.font(style.thematic_break.font)?;
        self.block.thematic_breaks.push(ThematicBreak {
            offset: 0,
            inset: self.block.padding.left,
            trailing_inset: padding.right,
            ascent: f64::midpoint(font.ascent() - font.descent(), style.thematic_break_height),
        });
        Some(())
    }

    /// Adds a paragraph with what `add` adds to the text and to the looks of its parts.
    ///
    /// A paragraph without text holds a zero-width space in the look of the context.
    fn add_paragraph(
        &mut self,
        context: &Context,
        add: impl FnOnce(&mut Self, &mut ParagraphLooks, &TextStyle) -> Option<()>,
    ) -> Option<()> {
        let start = self.block.text.len();
        let padding = self.padding(context);
        self.line_width = (self.options.width - padding.left - padding.right).max(1.0);
        let mut looks = ParagraphLooks::default();
        add(self, &mut looks, &context.text)?;
        if self.block.text.len() == start {
            let look = self.look(Inline::default(), &context.text)?;
            self.block.text.push(ZERO_WIDTH_SPACE);
            looks = ParagraphLooks::default();
            looks.add(self.block.len(), look, None);
        }
        looks.finish(self.unit, &mut self.block, start);
        self.end_paragraphs(context)
    }

    /// Adds each line of the unit's segments as a paragraph of its own.
    ///
    /// A block that splits into runs of lines then lays out the same unit by unit as it does whole.
    fn add_lines(&mut self, context: &Context, colors: &[CodeColor]) -> Option<()> {
        let look = self.look(Inline::default(), &context.text)?;
        let text = segment_text(self.unit, 1..self.unit.records.len());
        let mut colors = colors;
        for (index, line) in (0..).zip(lines(&text)) {
            let (own, later) = colors.split_at(colors.partition_point(|color| color.line <= index));
            colors = later;
            self.block.add_line(line, &look, own);
        }
        self.end_paragraphs(context)
    }

    /// Gives the paragraphs since the last call the style that a context asks for.
    fn end_paragraphs(&mut self, context: &Context) -> Option<()> {
        let (style, options) = (self.style, self.options);
        let padding = self.padding(context);
        let font = self.font(context.text.font)?;
        let mut paragraph = ParagraphStyle {
            width: options.wrapping_width,
            direction: context.direction,
            first_line_head_indent: padding.left,
            head_indent: padding.left,
            tail_indent: -padding.right,
            tab_stops: &[],
            ..ParagraphStyle::default()
        };
        context.text.set_line_height(&font, &mut paragraph);
        let (interval, reach) = if context.is_code {
            (style.code_tab_interval, f64::INFINITY)
        } else {
            (style.tab_interval, options.width)
        };
        paragraph.default_tab_interval = interval;
        let tab_stops = if context.is_code || (padding.left > 0.0 && interval > 0.0) {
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
        self.block.padding = padding;
        self.block.paragraphs.push(Paragraphs {
            end: self.block.len(),
            style: paragraph,
            tab_stops,
        });
        Some(())
    }

    /// Returns the space around the text of a block, with the inset of the block.
    fn padding(&self, context: &Context) -> Padding {
        Padding {
            left: context.padding.left + self.options.inset,
            ..context.padding
        }
    }

    /// Finds a font of the style by the host's number.
    fn font(&mut self, font: u32) -> Option<StyleFont> {
        self.face(font, FontTraits::default())
    }

    /// Finds a face of a font of the style, and asks the host only once for each.
    fn face(&mut self, font: u32, traits: FontTraits) -> Option<StyleFont> {
        let known = |known: &&(u32, FontTraits, StyleFont)| (known.0, known.1) == (font, traits);
        if let Some(&(_, _, found)) = self.fonts.iter().find(known) {
            return Some(found);
        }
        let found = self.host.font(font, traits)?;
        self.fonts.push((font, traits, found));
        Some(found)
    }
}

impl BlockText {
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
            let end = self.len();
            add_run(&mut self.runs, end, look);
            return;
        }
        let start = self.len();
        let length = to_u32(line.len());
        self.text.extend_from_slice(line);
        let mut boundaries = Boundaries::new(line);
        for color in colors {
            let range = color.range.start.min(length)..color.range.end.min(length);
            if range.is_empty() {
                continue;
            }
            let part = TextRun {
                color: color.color,
                ..*look
            };
            let end = start + boundaries.at_or_after(range.start);
            add_run(&mut self.runs, end, look);
            let end = start + boundaries.at_or_after(range.end);
            add_run(&mut self.runs, end, &part);
        }
        add_run(&mut self.runs, start + length, look);
    }
}

/// Goes on with a look up to an offset, unless the text there has a run already.
fn add_run(runs: &mut Vec<TextRun>, end: u32, look: &TextRun) {
    let start = runs.last().map_or(0, |last| last.end);
    if end <= start {
        return;
    }
    match runs.last_mut() {
        Some(last)
            if (TextRun {
                end: look.end,
                ..*last
            }) == *look =>
        {
            last.end = end;
        }
        _ => runs.push(TextRun { end, ..*look }),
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
            length += to_u32(text[start..end].encode_utf16().count());
            start = end;
            length
        })
        .collect()
}

/// Returns the text that the segments in a range of a unit's records show, one after the other.
fn segment_text(unit: &LayoutUnit, records: Range<usize>) -> Vec<u16> {
    let mut text = Vec::new();
    for record in unit.records.get(records).unwrap_or(&[]) {
        match record.kind {
            RecordKind::Text => text.extend_from_slice(source(unit, record.start..record.end)),
            RecordKind::Replaced => {
                text.extend(unit.string(record.values[0]).unwrap_or("").encode_utf16());
            }
            _ => {}
        }
    }
    text
}

/// Returns the part of the reply's source in a range that the unit holds.
fn source(unit: &LayoutUnit, range: Range<u32>) -> &[u16] {
    let index =
        |offset: u32| (offset.saturating_sub(unit.text_start) as usize).min(unit.text.len());
    unit.text
        .get(index(range.start)..index(range.end))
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

/// Returns a length or an index in the 32 bits that offsets have.
fn to_u32(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
