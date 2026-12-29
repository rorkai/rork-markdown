//! The text of an element, and its layout with the fonts of a font state.

mod paragraph;

use std::mem;
use std::ops::Range;
use std::sync::Arc;

pub(super) use self::paragraph::{part, take_before};

use super::display_list::{CheckedLineGroups, DisplayList};
use super::formulas::names_fonts_among;
use super::{Error, FontState, Host, lock};
use crate::attributed_text::{StyledParagraphs, TextShape, is_boundary, text_runs};
use crate::block_text::{Attachment, CellText};
use crate::fragment::{
    self, LayoutFragment, LayoutInput, Paragraph, TextExtent, TextRun, TextWidths,
};
use crate::math::TextFonts;
use crate::table::MeasuredWords;

/// The fonts that formulas typeset with, by their indices in the font state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FormulaFonts {
    /// The math font, a font with a `MATH` table, at the point size of display and text style.
    pub math: u16,
    /// The fonts of text inside the formulas.
    pub text: TextFonts,
}

/// A formula in the text of an element, which lies there as
/// [`ParagraphFormula`](super::ParagraphFormula) describes.
///
/// A line break inside a formula is U+2028, which the layout reads as a line feed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextFormula {
    /// The offsets of the formula in UTF-16 code units.
    pub range: Range<u32>,
    /// The formula's identity, as [`ParagraphFormula::identity`](super::ParagraphFormula::identity)
    /// gives it.
    pub identity: u32,
    /// The index of the formula's fonts in [`ElementText::formula_fonts`], or `None` to lay out its
    /// source as text that wraps.
    ///
    /// The formulas of a paragraph take the fonts of its first one.
    pub fonts: Option<u32>,
    /// The index of the font that the formula's source takes when it shows, in place of the font of
    /// its runs. A display formula at the start of a paragraph gives it to the whole paragraph.
    pub source_font: u16,
    /// Whether the formula's closing delimiter has arrived.
    pub is_closed: bool,
    /// Whether the formula is a display formula rather than an inline one.
    pub is_display: bool,
    /// Whether the formula lays out as its source without the layout reading it.
    pub shows_source: bool,
}

/// The text of an element with everything that decides its layout.
///
/// The paragraphs share one text, in which each of them holds the separator that ends it, a line
/// feed or U+2029. Offsets count UTF-16 code units from the start of that text.
#[derive(Clone, Copy, Debug, Default)]
pub struct ElementText<'a> {
    /// The text.
    pub text: &'a [u16],
    /// The runs, which cover the text in order.
    ///
    /// The layout finds the formula and the shape of a run in [`Self::formulas`] and
    /// [`Self::shapes`], and does not read those that the run itself names.
    pub runs: &'a [TextRun],
    /// The styles of the paragraphs, which cover the text in order. A paragraph takes the style of
    /// its first character.
    pub styles: &'a [StyledParagraphs<'a>],
    /// The formulas in the order of the text, each inside one paragraph.
    pub formulas: &'a [TextFormula],
    /// The fonts that the formulas name.
    pub formula_fonts: &'a [FormulaFonts],
    /// The attachments in the order of the text.
    pub attachments: &'a [Attachment],
    /// The shapes in the order of the text, which can lie over one another. Each one covers some
    /// text, and its ascent and its height are finite.
    pub shapes: &'a [TextShape],
    /// The cells of a table row in the order of the text, or nothing for any other text.
    ///
    /// A character between two cells, such as a tab, lays out in neither. A row has no attachments
    /// and no shapes.
    pub cells: &'a [CellText],
    /// The space in points left of the text that the indents of the styles hold.
    pub left_padding: f64,
    /// The space in points right of the text that the tail indents of the styles hold.
    pub right_padding: f64,
    /// Whether a part of a formula that is wider than its line scrolls on a card of its own, so
    /// that the ink of the element leaves that line out. In a table row none does.
    pub scrolls_formulas: bool,
    /// Whether each character that starts outside ASCII lays out as a question mark and each
    /// formula as its source, which a host asks for when the text cannot be laid out itself.
    pub is_plain_text: bool,
}

impl ElementText<'_> {
    /// Returns whether everything that names an offset or a font names one that exists, in the
    /// order of the text. `font_count` is the number of fonts in the state.
    ///
    /// The formulas of a paragraph are checked against its text when it lays out.
    pub(super) fn is_valid(&self, font_count: usize) -> bool {
        let is_font = |font: u16| usize::from(font) < font_count;
        let is_boundary = |offset: u32| is_boundary(self.text, offset);
        let length = u32::try_from(self.text.len()).ok();
        let mut formula_end = 0;
        let mut next_attachment = 0;
        let mut shape_start = 0;
        Some(self.runs.last().map_or(0, |run| run.end)) == length
            && self.runs.windows(2).all(|pair| pair[0].end <= pair[1].end)
            && self
                .runs
                .iter()
                .all(|run| is_font(run.font) && is_boundary(run.end))
            && self.cells.iter().all(|cell| is_font(cell.run.font))
            && self
                .formula_fonts
                .iter()
                .all(|fonts| names_fonts_among(fonts.math, fonts.text, font_count))
            && self.formulas.iter().all(|formula| {
                let Range { start, end } = formula.range;
                let follows = formula_end <= start && start <= end;
                formula_end = end;
                follows
                    && is_boundary(start)
                    && is_boundary(end)
                    && is_font(formula.source_font)
                    && (formula.fonts.is_none() || self.fonts_of(formula).is_some())
            })
            && self.attachments.iter().all(|attachment| {
                let follows = next_attachment <= attachment.offset;
                next_attachment = attachment.offset.saturating_add(1);
                follows && Some(attachment.offset) < length
            })
            && self.shapes.iter().all(|shape| {
                let follows = shape_start <= shape.range.start;
                shape_start = shape.range.start;
                follows
                    && !shape.range.is_empty()
                    && Some(shape.range.end) <= length
                    && is_boundary(shape.range.start)
                    && is_boundary(shape.range.end)
                    && shape.shape.ascent.is_finite()
                    && shape.shape.height.is_finite()
            })
    }

    fn fonts_of(&self, formula: &TextFormula) -> Option<&FormulaFonts> {
        self.formula_fonts.get(formula.fonts? as usize)
    }
}

/// A paragraph of an element, with the offsets of its text.
#[derive(Clone, Debug)]
pub struct ParagraphLayout {
    /// The lines of the paragraph.
    pub display_list: Arc<DisplayList>,
    /// The offsets of its text in that of the element.
    pub range: Range<u32>,
}

/// The layout of the text of an element or of a table cell.
#[derive(Debug, Default)]
pub struct ElementLayout {
    /// The paragraphs in the order of the text.
    pub paragraphs: Vec<ParagraphLayout>,
    /// The identities of the formulas that show their source, in the order of the text.
    pub formulas_shown_as_source: Vec<u32>,
    /// Where the lines lie and what they draw.
    pub fragment: LayoutFragment,
    /// The widths of the text for the column of a table, or zeros when the text measures no words.
    pub(super) widths: TextWidths,
    /// The indices of the runs under each shape.
    pub(super) shape_runs: Vec<Range<u32>>,
}

impl ElementLayout {
    /// Returns where each shape of the text lies on the first line that it is on.
    ///
    /// Each one names its shape by its index in [`ElementText::shapes`]. A shape over nothing that
    /// takes a place on a line, such as only the end of a line, is left out.
    #[must_use]
    pub fn shapes(&self) -> Vec<TextExtent> {
        let extents = &self.fragment.shapes;
        (0..)
            .zip(&self.shape_runs)
            .filter_map(|(source, runs)| {
                let first = extents.partition_point(|extent| extent.source < runs.start);
                let mut parts = extents[first..]
                    .iter()
                    .take_while(|extent| extent.source < runs.end);
                let first = TextExtent {
                    source,
                    ..*parts.next()?
                };
                let on_its_line = parts.filter(|part| part.line == first.line);
                Some(on_its_line.fold(first, |whole, part| TextExtent {
                    left: whole.left.min(part.left),
                    right: whole.right.max(part.right),
                    ..whole
                }))
            })
            .collect()
    }
}

/// Returns the line groups of some paragraphs.
pub(super) fn line_groups(paragraphs: &[ParagraphLayout]) -> Vec<CheckedLineGroups<'_>> {
    paragraphs
        .iter()
        .map(|paragraph| CheckedLineGroups::new(&paragraph.display_list))
        .collect()
}

/// Returns some paragraphs as [`fragment::layout`] takes them, with their line groups.
pub(super) fn paragraphs<'a>(
    paragraphs: &'a [ParagraphLayout],
    line_groups: &'a [CheckedLineGroups<'a>],
) -> Vec<Paragraph<'a, CheckedLineGroups<'a>>> {
    paragraphs
        .iter()
        .zip(line_groups)
        .map(|(paragraph, line_groups)| Paragraph {
            line_groups,
            text: paragraph.display_list.text(),
            style: paragraph.display_list.style(),
        })
        .collect()
}

impl FontState {
    /// Lays out the text of an element, whose [cells](ElementText::cells) it does not place.
    ///
    /// Each paragraph lays out as [`Self::layout_paragraph`] does it, with the fonts of the runs.
    /// Paragraphs of one style whose direction is set and that have no space between them, such as
    /// the lines of code, can share a display list. A paragraph without a direction whose first
    /// line turns out to run from right to left has its indents and tab stops mirrored to the other
    /// side. A font can join letters with different attributes in one glyph, and the host
    /// [says](Host::splits_ligature) whether they lay out apart.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidText`] when the text is not valid UTF-16, when the runs or the
    /// styles do not cover it in order, and when something names an offset or a font that does not
    /// exist. The formulas, the attachments and the shapes also have to lie in the text as the
    /// fields of [`ElementText`] describe. The other errors are those of
    /// [`Self::layout_paragraph`]. When the text is plain or the first formula of a paragraph has
    /// no fonts, the formulas of that paragraph lay out as their source and are not checked
    /// further.
    pub fn layout_element(
        &self,
        text: &ElementText<'_>,
        host: &dyn Host,
    ) -> Result<ElementLayout, Error> {
        self.check(text)?;
        self.layout_text(text, None, host)
    }

    /// Returns an error when a text names an offset or a font that does not exist.
    pub(super) fn check(&self, text: &ElementText<'_>) -> Result<(), Error> {
        let font_count = lock(&self.fonts).len();
        if text.is_valid(font_count) {
            Ok(())
        } else {
            Err(Error::InvalidText)
        }
    }

    /// Lays out the text of an element or of a table cell that [`Self::check`] accepts.
    ///
    /// `measured_words` are the words to measure in the text of a cell on lines that do not wrap.
    ///
    /// The layout takes the bounds of the glyphs that the state keeps and gives them back, so two
    /// layouts at a time do not wait for each other, and the state keeps the larger set.
    pub(super) fn layout_text(
        &self,
        text: &ElementText<'_>,
        measured_words: Option<MeasuredWords>,
        host: &dyn Host,
    ) -> Result<ElementLayout, Error> {
        let formulas: Vec<Range<u32>> = text
            .formulas
            .iter()
            .map(|formula| formula.range.clone())
            .collect();
        let typeset = self.layout_paragraphs(text, &formulas, measured_words, host)?;
        let (runs, shape_runs) = text_runs(
            text.runs,
            &typeset.fonts,
            &formulas,
            text.shapes,
            &typeset.split_glyphs,
        );
        let fonts = self.fonts();
        let line_groups = line_groups(&typeset.paragraphs);
        let paragraphs = paragraphs(&typeset.paragraphs, &line_groups);
        let input = LayoutInput {
            paragraphs: &paragraphs,
            runs: &runs,
            fonts: &fonts,
            scrolls_formulas: text.scrolls_formulas,
            formulas_with_lower_row: &typeset.formulas_with_lower_row,
        };
        let mut cache = mem::take(&mut *lock(&self.glyph_ink));
        let fragment = fragment::layout(&input, &mut cache);
        let widths = measured_words
            .map(|measured| TextWidths::measure(&input, &fragment.lines, &typeset.words, measured));
        let mut kept = lock(&self.glyph_ink);
        if kept.len() < cache.len() {
            *kept = cache;
        }
        drop(kept);
        Ok(ElementLayout {
            paragraphs: typeset.paragraphs,
            formulas_shown_as_source: typeset.formulas_shown_as_source,
            fragment,
            widths: widths.unwrap_or_default(),
            shape_runs,
        })
    }
}
