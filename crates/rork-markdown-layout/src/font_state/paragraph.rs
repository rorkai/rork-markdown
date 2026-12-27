//! The layout of one paragraph with the fonts of a font state.

use std::sync::Arc;

use super::display_list::DisplayList;
use super::fonts::LayoutFonts;
use super::formulas::{Formulas, TypesetFormula};
use super::{Error, FontState, Host};
use crate::analysis::Analysis;
use crate::display_list::LineGroupContents;
use crate::typesetter::{
    self, DisplayFormula, InlineAttachment, InlineFormula, InlineObject, ParagraphStyle, StyleRun,
    Typesetter,
};

/// The text of a paragraph with what lies in it.
///
/// Offsets count bytes of UTF-8 from the start of the text.
#[derive(Clone, Copy, Debug, Default)]
pub struct ParagraphText<'a> {
    /// The text, which holds the separator that ends it if there is one.
    pub text: &'a str,
    /// The runs, which cover the text in order.
    pub runs: &'a [StyleRun],
    /// The formulas, or `None` for a text without any.
    pub formulas: Option<Formulas<'a>>,
    /// The attachments in the order of the text.
    pub attachments: &'a [InlineAttachment],
}

impl FontState {
    /// Lays out a paragraph.
    ///
    /// It can run on several threads at the same time.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidText`] when a run or a formula names a font that the state does not
    /// hold, when the math font has no `MATH` table, when a formula lies across two runs, and when
    /// the formulas do not lie in the text as [`ParagraphFormula`](super::ParagraphFormula)
    /// describes. Returns [`Error::Typesetter`] when the typesetter refuses the text or a position
    /// in its lines, and [`Error::DisplayList`] when the finished lines do not fit the format of a
    /// display list.
    pub fn layout_paragraph(
        &self,
        paragraph: &ParagraphText<'_>,
        style: &ParagraphStyle<'_>,
        host: &dyn Host,
    ) -> Result<DisplayList, Error> {
        let ParagraphText { text, runs, .. } = *paragraph;
        let fallback = self.fallback();
        let mut fonts = self.layout_fonts(fallback.as_deref());
        let count = fonts.fonts().len();
        let is_valid = |formulas: &Formulas<'_>| {
            formulas.lie_inside_runs(runs)
                && formulas.lie_in(text)
                && formulas.name_fonts_among(count)
        };
        if !paragraph.formulas.as_ref().is_none_or(is_valid)
            || runs.iter().any(|run| usize::from(run.font) >= count)
        {
            return Err(Error::InvalidText);
        }
        let typeset = match &paragraph.formulas {
            Some(formulas) => {
                self.math
                    .typeset(text, formulas, &mut fonts, style.language, host)?
            }
            None => Vec::new(),
        };
        let line_groups = self.line_groups(&mut fonts, paragraph, &typeset, style)?;
        let formulas = paragraph.formulas.map_or(&[][..], |formulas| formulas.list);
        let shown_as_source = formulas
            .iter()
            .zip(&typeset)
            .filter(|(_, typeset)| typeset.is_none())
            .map(|(formula, _)| formula.identity)
            .collect();
        let text = text.encode_utf16().collect();
        Ok(DisplayList::new(
            &line_groups,
            text,
            style,
            shown_as_source,
        )?)
    }

    /// Lays out the lines of a paragraph with a typesetter from the pool, which goes back to the
    /// pool when the layout ends without a panic and [`Self::give_back`] keeps it.
    ///
    /// `typeset` holds the box of each formula. A formula without a box lays out as its text.
    pub(super) fn line_groups(
        &self,
        fonts: &mut LayoutFonts<'_>,
        paragraph: &ParagraphText<'_>,
        typeset: &[Option<Arc<TypesetFormula>>],
        style: &ParagraphStyle<'_>,
    ) -> Result<Vec<LineGroupContents>, Error> {
        let (line_groups, ()) =
            self.line_groups_reading(fonts, paragraph, typeset, style, |_| ())?;
        Ok(line_groups)
    }

    /// Lays out a paragraph as [`Self::line_groups`] does, and also returns what `read` finds in
    /// the analysis of its text.
    pub(super) fn line_groups_reading<T>(
        &self,
        fonts: &mut LayoutFonts<'_>,
        paragraph: &ParagraphText<'_>,
        typeset: &[Option<Arc<TypesetFormula>>],
        style: &ParagraphStyle<'_>,
        read: impl FnOnce(&Analysis) -> T,
    ) -> Result<(Vec<LineGroupContents>, T), Error> {
        let mut typesetter = self.typesetter();
        let mut contents = Vec::new();
        let result = fonts
            .layout(&mut typesetter, paragraph, typeset, style, &mut contents)
            .map(|()| read(typesetter.analysis()));
        let math_items: usize = typeset
            .iter()
            .flatten()
            .map(|typeset| typeset.layout.glyphs.len() + typeset.layout.rules.len())
            .sum();
        self.give_back(typesetter, paragraph.text.len() + math_items);
        Ok((contents, result?))
    }
}

impl LayoutFonts<'_> {
    /// Lays out a paragraph into `contents`.
    fn layout(
        &mut self,
        typesetter: &mut Typesetter,
        paragraph: &ParagraphText<'_>,
        typeset: &[Option<Arc<TypesetFormula>>],
        style: &ParagraphStyle<'_>,
        contents: &mut Vec<LineGroupContents>,
    ) -> Result<(), typesetter::Error> {
        let ParagraphText { text, runs, .. } = *paragraph;
        let fonts = self.refreshed();
        let mut objects = Vec::with_capacity(paragraph.attachments.len());
        let mut attachments = paragraph.attachments.iter().copied().peekable();
        if let Some(formulas) = &paragraph.formulas {
            for (formula, typeset) in formulas.list.iter().zip(typeset) {
                while let Some(attachment) =
                    attachments.next_if(|attachment| attachment.offset < formula.range.start)
                {
                    objects.push(InlineObject::Attachment(attachment));
                }
                let fills_paragraph = formula.fills_paragraph();
                if attachments.peek().is_some_and(|attachment| {
                    fills_paragraph || attachment.offset < formula.range.end
                }) {
                    return Err(typesetter::Error::InvalidAttachments);
                }
                let Some(typeset) = typeset else {
                    continue;
                };
                if fills_paragraph {
                    let display = DisplayFormula {
                        range: formula.range.clone(),
                        closed: formula.is_closed,
                        identity: formula.identity,
                        layout: &typeset.layout,
                        glyph_fonts: &typeset.glyph_fonts,
                        style: formulas.style,
                        error_style: formulas.error_style,
                        rule_color: formulas.rule_color,
                    };
                    return typesetter
                        .layout_display(text, runs, &display, &fonts, style, contents);
                }
                objects.push(InlineObject::Formula(InlineFormula {
                    range: formula.range.clone(),
                    closed: formula.is_closed,
                    identity: formula.identity,
                    layout: &typeset.layout,
                    glyph_fonts: &typeset.glyph_fonts,
                    style: formulas.style,
                    error_style: formulas.error_style,
                    rule_color: formulas.rule_color,
                }));
            }
        }
        objects.extend(attachments.map(InlineObject::Attachment));
        match self {
            Self::Fixed { .. } => typesetter.layout(text, runs, &objects, &fonts, style, contents),
            Self::Fallback(fallback) => {
                let answers = fallback.answers();
                typesetter
                    .layout_with_fallback(text, runs, &objects, fallback, answers, style, contents)
            }
        }
    }
}
