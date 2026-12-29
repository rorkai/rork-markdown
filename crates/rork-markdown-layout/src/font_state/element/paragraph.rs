//! The paragraphs of an element, one after another.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use super::{ElementText, FormulaFonts, ParagraphLayout, TextFormula};
use crate::analysis::Analysis;
use crate::attributed_text::{
    self, Paragraph, SplitGlyph, TextFont, Utf8Offsets, attribute_changes, divide, right_to_left,
    split_glyphs, typesetter_text, word_around,
};
use crate::block_text::Attachment;
use crate::display_list::{LineGroupContents, WritingDirection};
use crate::font_state::display_list::DisplayList;
use crate::font_state::fonts::LayoutFonts;
use crate::font_state::formulas::{Formulas, ParagraphFormula, TypesetFormula};
use crate::font_state::paragraph::ParagraphText;
use crate::font_state::{Error, FontState, Host};
use crate::table::MeasuredWords;
use crate::typesetter::{InlineAttachment, ParagraphStyle, StyleRun};

/// The most times that a paragraph looks for glyphs to divide, which bounds the work for a
/// paragraph where each one divided joins letters in another.
const MAX_DIVISION_PASSES: usize = 4;

/// The formulas and the attachments of one paragraph, and the offsets inside it where the
/// attributes of the text change.
#[derive(Clone, Copy)]
struct Contents<'a> {
    formulas: &'a [TextFormula],
    attachments: &'a [Attachment],
    changes: &'a [u32],
}

/// The paragraphs of an element after the typesetter, with the fonts that their text took.
#[derive(Default)]
pub(super) struct TypesetParagraphs {
    pub(super) paragraphs: Vec<ParagraphLayout>,
    pub(super) fonts: Vec<TextFont>,
    pub(super) split_glyphs: Vec<SplitGlyph>,
    pub(super) formulas_shown_as_source: Vec<u32>,
    /// The identities of the formulas with a
    /// [lower row](crate::math::FormulaLayout::has_lower_row), in the order of the text.
    pub(super) formulas_with_lower_row: Vec<u32>,
    /// The offsets of the words that the element measures.
    pub(super) words: Vec<Range<u32>>,
}

/// The layout of the paragraphs of one element.
struct Paragraphs<'a> {
    state: &'a FontState,
    element: &'a ElementText<'a>,
    measured_words: Option<MeasuredWords>,
    host: &'a dyn Host,
}

impl FontState {
    /// Lays out the paragraphs of an element one by one. `formulas` hold the offsets of its
    /// formulas.
    pub(super) fn layout_paragraphs(
        &self,
        element: &ElementText<'_>,
        formulas: &[Range<u32>],
        measured_words: Option<MeasuredWords>,
        host: &dyn Host,
    ) -> Result<TypesetParagraphs, Error> {
        let fallback = self.fallback();
        let mut fonts = self.layout_fonts(fallback.as_deref());
        let paragraphs = attributed_text::paragraphs(element.text, element.styles, formulas)
            .ok_or(Error::InvalidText)?;
        let changes = attribute_changes(element.runs);
        let mut typeset = TypesetParagraphs::default();
        let (mut formulas, mut attachments) = (element.formulas, element.attachments);
        let mut changes = changes.as_slice();
        let layout = Paragraphs {
            state: self,
            element,
            measured_words,
            host,
        };
        for paragraph in &paragraphs {
            let end = paragraph.range.end;
            let contents = Contents {
                formulas: take_before(&mut formulas, |formula| formula.range.start < end),
                attachments: take_before(&mut attachments, |attachment| attachment.offset < end),
                changes: take_before(&mut changes, |&change| change < end),
            };
            if contents
                .formulas
                .last()
                .is_some_and(|formula| formula.range.end > end)
            {
                return Err(Error::InvalidText);
            }
            layout.add(paragraph, contents, &mut fonts, &mut typeset)?;
        }
        if formulas.is_empty() {
            Ok(typeset)
        } else {
            Err(Error::InvalidText)
        }
    }
}

impl Paragraphs<'_> {
    /// Lays out a paragraph and adds it to `typeset`.
    ///
    /// Each run of the typesetter's text has one font, whatever the other attributes of the text,
    /// so that a change of color alone keeps the kerning and the ligatures across it.
    fn add(
        &self,
        paragraph: &Paragraph,
        contents: Contents<'_>,
        fonts: &mut LayoutFonts<'_>,
        typeset: &mut TypesetParagraphs,
    ) -> Result<(), Error> {
        let element = self.element;
        let start = paragraph.range.start;
        let styled = element.styles[paragraph.style].style;
        let typeset_text = self.typeset_formulas(paragraph, contents, fonts)?;
        let text = &typeset_text.text;
        let fills = |formula: &TextFormula| formula.is_display && formula.range.start == start;
        let shown_as_source = || {
            let formulas = contents.formulas.iter().enumerate();
            formulas
                .filter_map(|(index, formula)| typeset_text.shows_source(index).then_some(formula))
        };
        let source_fonts: Vec<(Range<u32>, u16)> = shown_as_source()
            .map(|formula| {
                let range = if fills(formula) {
                    paragraph.range.clone()
                } else {
                    formula.range.clone()
                };
                (range, formula.source_font)
            })
            .collect();
        let text_fonts = attributed_text::fonts(element.runs, &source_fonts, &paragraph.range);
        let prepared = PreparedParagraph {
            state: self.state,
            start,
            text,
            runs: text.runs(&text_fonts, start),
            formulas: typeset_text.formulas(),
            boxes: &typeset_text.boxes,
            attachments: text.attachments(contents.attachments, start),
        };
        if let Some(formulas) = &prepared.formulas
            && !(formulas.lie_in(&text.utf8) && formulas.lie_inside_runs(&prepared.runs))
        {
            return Err(Error::InvalidText);
        }
        let mut style = styled;
        let measured = self
            .measured_words
            .filter(|&words| words == MeasuredWords::Every || typeset.words.is_empty());
        let (mut line_groups, words) =
            prepared.line_groups_reading(&[], &style, fonts, |analysis| {
                measured.map(|words| words.ranges(&text.utf8, analysis))
            })?;
        let words = words.into_iter().flatten();
        typeset
            .words
            .extend(words.map(|word| start + word.start..start + word.end));
        let mut tab_stops = Vec::new();
        let is_indented = styled.first_line_head_indent != 0.0
            || styled.head_indent != 0.0
            || styled.tail_indent != 0.0;
        if is_indented && styled.direction.is_none() && runs_right_to_left(&line_groups) {
            let padding = (element.left_padding, element.right_padding);
            style = right_to_left(&styled, padding, &mut tab_stops);
            line_groups = prepared.line_groups(&[], &style, fonts)?;
        }
        if !contents.changes.is_empty() {
            let split_glyphs = self.divide_ligatures(
                &prepared,
                contents.changes,
                &style,
                fonts,
                &mut line_groups,
            )?;
            typeset.split_glyphs.extend(split_glyphs);
        }
        let shown_as_source: Box<[u32]> =
            shown_as_source().map(|formula| formula.identity).collect();
        typeset
            .formulas_shown_as_source
            .extend_from_slice(&shown_as_source);
        let formulas = contents.formulas.iter().zip(&typeset_text.boxes);
        typeset
            .formulas_with_lower_row
            .extend(formulas.filter_map(|(formula, typeset)| {
                let has_lower_row = typeset.as_ref()?.layout.has_lower_row;
                has_lower_row.then_some(formula.identity)
            }));
        typeset.fonts.extend(text_fonts);
        let text = text.utf16.as_ref().into();
        typeset.paragraphs.push(ParagraphLayout {
            display_list: Arc::new(DisplayList::new(
                &line_groups,
                text,
                &style,
                shown_as_source,
            )?),
            range: paragraph.range.clone(),
        });
        Ok(())
    }

    /// Typesets the formulas of a paragraph.
    ///
    /// A display formula beside a marker that shows its source gets its U+2028 back, so that the
    /// lines after the first start where the item's text does.
    fn typeset_formulas(
        &self,
        paragraph: &Paragraph,
        contents: Contents<'_>,
        fonts: &mut LayoutFonts<'_>,
    ) -> Result<TypesetText<'_>, Error> {
        let element = self.element;
        let style = &element.styles[paragraph.style].style;
        let start = paragraph.range.start;
        let source = part(element.text, &paragraph.range);
        let ranges: Vec<Range<u32>> = contents
            .formulas
            .iter()
            .map(|formula| formula.range.start - start..formula.range.end - start)
            .collect();
        let mut typeset = TypesetText {
            text: Text::new(source, &ranges, element.is_plain_text)?,
            list: Vec::new(),
            formula_fonts: contents
                .formulas
                .first()
                .filter(|_| !element.is_plain_text)
                .and_then(|first| element.fonts_of(first))
                .copied(),
            boxes: Vec::new(),
        };
        let Some(first) = contents.formulas.first() else {
            return Ok(typeset);
        };
        typeset.list = typeset.formulas_of(contents, start);
        if let Some(formulas) = typeset.formulas() {
            let text = &typeset.text.utf8;
            if !formulas.lie_in(text) {
                return Err(Error::InvalidText);
            }
            let math = &self.state.math;
            typeset.boxes = math.typeset(text, &formulas, fonts, style, self.host)?;
        }
        if first.is_display && first.range.start > start && typeset.shows_source(0) {
            typeset.text = Text::new(source, &ranges[1..], element.is_plain_text)?;
            typeset.list = typeset.formulas_of(contents, start);
        }
        Ok(typeset)
    }

    /// Lays out a paragraph again without the ligatures that the host's text engine splits at one
    /// of `changes`, and returns the glyphs that a change still lies inside.
    ///
    /// Dividing one ligature can join letters in another, as in
    /// `Schif[f](https://example.com)fahrt` or where the line breaks move. A paragraph with a
    /// ligature to divide therefore also lays out without wrapping, which shows most of them at
    /// once, and the layout looks again until it finds no other or has looked
    /// [`MAX_DIVISION_PASSES`] times.
    fn divide_ligatures(
        &self,
        paragraph: &PreparedParagraph<'_>,
        changes: &[u32],
        style: &ParagraphStyle<'_>,
        fonts: &mut LayoutFonts<'_>,
        line_groups: &mut Vec<LineGroupContents>,
    ) -> Result<Vec<SplitGlyph>, Error> {
        let endless = ParagraphStyle {
            width: f64::INFINITY,
            ..*style
        };
        let start = paragraph.start;
        let mut divided = Vec::new();
        let mut glyphs = split_glyphs(line_groups, start, changes);
        for _ in 0..MAX_DIVISION_PASSES {
            let found = self.divisions(&glyphs, &divided);
            if found.is_empty() {
                break;
            }
            merge(&mut divided, found);
            let long_lines = paragraph.line_groups(&divided, &endless, fonts)?;
            let split_in_long_lines = split_glyphs(&long_lines, start, changes);
            let found = self.divisions(&split_in_long_lines, &divided);
            merge(&mut divided, found);
            *line_groups = paragraph.line_groups(&divided, style, fonts)?;
            glyphs = split_glyphs(line_groups, start, changes);
        }
        Ok(glyphs)
    }

    /// Returns the changes of attributes where the host divides the glyphs of `glyphs`, apart from
    /// those in `known`.
    fn divisions(&self, glyphs: &[SplitGlyph], known: &[u32]) -> Vec<u32> {
        let is_divided = |glyph: &&SplitGlyph| {
            let word = word_around(self.element.text, &glyph.range);
            let text = part(self.element.text, &word);
            let change = (glyph.change - word.start) as usize;
            self.host.splits_ligature(glyph.font, text, change)
        };
        glyphs
            .iter()
            .filter(|glyph| known.binary_search(&glyph.change).is_err())
            .filter(is_divided)
            .map(|glyph| glyph.change)
            .collect()
    }
}

/// A paragraph with the fonts of its text, which can lay out more than once.
struct PreparedParagraph<'a> {
    state: &'a FontState,
    start: u32,
    text: &'a Text<'a>,
    runs: Vec<StyleRun>,
    formulas: Option<Formulas<'a>>,
    boxes: &'a [Option<Arc<TypesetFormula>>],
    attachments: Vec<InlineAttachment>,
}

impl PreparedParagraph<'_> {
    /// Lays out the paragraph with no ligature across the offsets in `divided`.
    fn line_groups(
        &self,
        divided: &[u32],
        style: &ParagraphStyle<'_>,
        fonts: &mut LayoutFonts<'_>,
    ) -> Result<Vec<LineGroupContents>, Error> {
        let (line_groups, ()) = self.line_groups_reading(divided, style, fonts, |_| ())?;
        Ok(line_groups)
    }

    /// Lays out the paragraph as [`Self::line_groups`] does, and also returns what `read` finds in
    /// the analysis of its text.
    fn line_groups_reading<T>(
        &self,
        divided: &[u32],
        style: &ParagraphStyle<'_>,
        fonts: &mut LayoutFonts<'_>,
        read: impl FnOnce(&Analysis) -> T,
    ) -> Result<(Vec<LineGroupContents>, T), Error> {
        let mut offsets = Utf8Offsets::new(&self.text.utf16);
        let divided: Vec<u32> = divided
            .iter()
            .map(|&offset| offsets.at(offset - self.start))
            .collect();
        let parts = (!divided.is_empty()).then(|| divide(&self.runs, &divided));
        let paragraph = ParagraphText {
            text: &self.text.utf8,
            runs: parts.as_ref().unwrap_or(&self.runs),
            formulas: self.formulas,
            attachments: &self.attachments,
        };
        self.state
            .line_groups_reading(fonts, &paragraph, self.boxes, style, read)
    }
}

/// The text of a paragraph as the typesetter takes it, with the boxes of its formulas.
struct TypesetText<'a> {
    text: Text<'a>,
    /// The formulas, or nothing when the paragraph has no fonts for them.
    list: Vec<ParagraphFormula>,
    formula_fonts: Option<FormulaFonts>,
    /// The box of each formula in `list`, or `None` for one that shows its source.
    boxes: Vec<Option<Arc<TypesetFormula>>>,
}

impl TypesetText<'_> {
    /// Returns whether the formula at an index lays out as its source.
    fn shows_source(&self, formula: usize) -> bool {
        self.boxes.get(formula).is_none_or(Option::is_none)
    }

    /// Returns the formulas with their fonts, or `None` when the paragraph has no fonts for them.
    fn formulas(&self) -> Option<Formulas<'_>> {
        self.formula_fonts.map(|fonts| Formulas {
            list: &self.list,
            math_font: fonts.math,
            text_fonts: fonts.text,
            style: 0,
            error_style: 0,
            rule_color: 0,
        })
    }

    /// Returns the formulas of the paragraph at `start` by their offsets in the text here, or
    /// nothing when the paragraph has no fonts for them.
    fn formulas_of(&self, contents: Contents<'_>, start: u32) -> Vec<ParagraphFormula> {
        if self.formula_fonts.is_none() {
            return Vec::new();
        }
        let mut offsets = Utf8Offsets::new(&self.text.utf16);
        contents
            .formulas
            .iter()
            .map(|formula| ParagraphFormula {
                range: offsets.at(formula.range.start - start)
                    ..offsets.at(formula.range.end - start),
                identity: formula.identity,
                is_closed: formula.is_closed,
                is_display: formula.is_display,
                shows_source: formula.shows_source,
            })
            .collect()
    }
}

/// The text of a paragraph in UTF-16 and in UTF-8.
struct Text<'a> {
    utf16: Cow<'a, [u16]>,
    utf8: String,
}

impl<'a> Text<'a> {
    /// Returns the typesetter's text for `source`, or an error when that is not valid UTF-16.
    fn new(source: &'a [u16], formulas: &[Range<u32>], is_plain_text: bool) -> Result<Self, Error> {
        if is_plain_text && char::decode_utf16(source.iter().copied()).any(|unit| unit.is_err()) {
            return Err(Error::InvalidText);
        }
        let utf16 = typesetter_text(source, formulas, is_plain_text);
        let utf8 = String::from_utf16(&utf16).map_err(|_| Error::InvalidText)?;
        Ok(Self { utf16, utf8 })
    }

    /// Returns the typesetter's runs for the paragraph at `start` in the element.
    fn runs(&self, fonts: &[TextFont], start: u32) -> Vec<StyleRun> {
        let mut offsets = Utf8Offsets::new(&self.utf16);
        let mut run_start = 0;
        fonts
            .iter()
            .map(|font| {
                let range = run_start..offsets.at(font.end - start);
                run_start = range.end;
                StyleRun {
                    range,
                    font: font.font,
                    style: 0,
                }
            })
            .collect()
    }

    fn attachments(&self, attachments: &[Attachment], start: u32) -> Vec<InlineAttachment> {
        let mut offsets = Utf8Offsets::new(&self.utf16);
        attachments
            .iter()
            .map(|attachment| InlineAttachment {
                offset: offsets.at(attachment.offset - start),
                identity: attachment.identity,
                width: attachment.width,
                height: attachment.height,
                depth: attachment.depth,
            })
            .collect()
    }
}

/// Returns whether the first line of a paragraph runs from right to left.
fn runs_right_to_left(line_groups: &[LineGroupContents]) -> bool {
    line_groups
        .first()
        .and_then(|group| group.lines.first())
        .is_some_and(|line| line.direction == WritingDirection::RightToLeft)
}

/// Adds some offsets to others and keeps them all in order.
fn merge(offsets: &mut Vec<u32>, others: Vec<u32>) {
    offsets.extend(others);
    offsets.sort_unstable();
    offsets.dedup();
}

/// Returns the code units of a text in a range that lies inside it.
pub(in crate::font_state) fn part<'a>(text: &'a [u16], range: &Range<u32>) -> &'a [u16] {
    &text[range.start as usize..range.end as usize]
}

/// Returns the values at the start of `values` that `is_before` holds for, and leaves the others.
pub(in crate::font_state) fn take_before<'a, T>(
    values: &mut &'a [T],
    is_before: impl FnMut(&T) -> bool,
) -> &'a [T] {
    let (before, rest) = values.split_at(values.partition_point(is_before));
    *values = rest;
    before
}
