//! The text of `\text` and its relatives, and the characters that the math font lacks, which the
//! fonts of the paragraph around the formula set as a line of text.

use std::mem;
use std::ops::Range;

use rork_markdown_math::{Mode, Style, Tag, Text, TextRun, Variant};

use super::{MathStyle, Typesetter};
use crate::display_list::LineGroupContents;
use crate::fallback::{BaseCoverage, Fallback, FallbackProvider};
use crate::math::boxes::{MathBox, PlacedGlyph};
use crate::math::{Error, GlyphFont, MathGlyph, MathSize, TextFonts, narrow};
use crate::shape::FontInstance;
use crate::typesetter::{ParagraphStyle, StyleRun, ends_line};

impl Typesetter<'_> {
    /// Typesets the text of `\text` or one of its relatives, whose source is `source`, in
    /// `style`, as a row of the stretches of characters and the formulas inside it.
    pub(super) fn text_atom(
        &mut self,
        text: &Text,
        source: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let mut row = MathBox::default();
        let mut characters = String::new();
        let mut runs = Vec::new();
        for run in &text.runs {
            let inner = match run {
                TextRun::Characters {
                    text: stretch,
                    variant,
                } => {
                    let start = offset(&characters)?;
                    characters.push_str(stretch);
                    runs.push(StyleRun {
                        range: start..offset(&characters)?,
                        font: self.text_fonts.font(*variant),
                        style: 0,
                    });
                    continue;
                }
                TextRun::Math(list) => {
                    let inner = MathStyle {
                        style: style.style.max(Style::Text),
                        cramped: false,
                    };
                    self.items(&list.items, inner)?
                }
                TextRun::Undefined(range) => self.error(range.clone(), style)?,
            };
            let scale = self.text_scale(style.size());
            row.append(self.paragraph(&characters, &mut runs, source, scale)?);
            row.append(inner);
            characters.clear();
            runs.clear();
        }
        let scale = self.text_scale(style.size());
        row.append(self.paragraph(&characters, &mut runs, source, scale)?);
        Ok(row)
    }

    /// Typesets the tag of a display formula as text in text style, in parentheses unless it comes
    /// from `\tag*`, as amsmath sets `\tag` in `\normalfont`. Spaces at the edges of a tag in
    /// parentheses drop out, as amsmath's `\tagform@` ignores them, and `\tag*` keeps its text as
    /// it is.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::text_atom`].
    pub(super) fn tag(&mut self, tag: &Tag) -> Result<MathBox, Error> {
        let parenthesis = |character: &str| TextRun::Characters {
            text: character.to_owned(),
            variant: Variant::Normal,
        };
        let mut runs = Vec::with_capacity(tag.text.runs.len() + 2);
        runs.extend(tag.text.runs.iter().cloned());
        if tag.parenthesized {
            if let Some(TextRun::Characters { text, .. }) = runs.first_mut() {
                *text = text.trim_start_matches(' ').to_owned();
            }
            if let Some(TextRun::Characters { text, .. }) = runs.last_mut() {
                *text = text.trim_end_matches(' ').to_owned();
            }
            runs.retain(|run| !matches!(run, TextRun::Characters { text, .. } if text.is_empty()));
            runs.insert(0, parenthesis("("));
            runs.push(parenthesis(")"));
        }
        let style = MathStyle {
            style: Style::Text,
            cramped: false,
        };
        self.text_atom(&Text { runs }, &tag.range, style)
    }

    /// Typesets `text`, whose characters the math font has no glyphs for, in the regular text
    /// font at the math font's point size in `size`, as a browser falls back from the math font
    /// for the characters of a token element. A cluster that the text font cannot show either
    /// takes the font that fallback gives it. The glyphs show `source`, in the error style when
    /// `error` is set.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::paragraph`].
    pub(super) fn fallback_text(
        &mut self,
        text: &str,
        source: &Range<usize>,
        size: MathSize,
        error: bool,
    ) -> Result<MathBox, Error> {
        let font = self.text_fonts.regular;
        let points = narrow(self.points(size));
        let scale = self
            .fallback
            .provider
            .fonts()
            .get(usize::from(font))
            .map(|instance| points / instance.point_size);
        let mut runs = vec![StyleRun {
            range: 0..offset(text)?,
            font,
            style: 0,
        }];
        let mut characters = self.paragraph(text, &mut runs, source, scale)?;
        for placed in &mut characters.glyphs {
            placed.glyph.error = error;
        }
        Ok(characters)
    }

    /// Returns the share of the text fonts' point sizes that text in `size` sets at, the share
    /// that the math font scales a script by, or `None` for text style.
    fn text_scale(&self, size: MathSize) -> Option<f32> {
        (size != MathSize::Text).then(|| narrow(self.font.scale_down(size)))
    }

    /// Lays out `text`, whose style runs are `runs`, as a paragraph on one line with the
    /// provider's fonts at `scale` of their point sizes, or at their own sizes for `None`, in a
    /// box whose glyphs show `source`.
    ///
    /// A grapheme cluster that two runs share takes the font of its first character, as a mark
    /// at the start of `\textbf` after a letter does.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] with `source` when the text holds a character that ends a
    /// line, and [`Error::Text`] when the text fonts cannot lay it out.
    fn paragraph(
        &mut self,
        text: &str,
        runs: &mut Vec<StyleRun>,
        source: &Range<usize>,
        scale: Option<f32>,
    ) -> Result<MathBox, Error> {
        if text.is_empty() {
            return Ok(MathBox::default());
        }
        if text.chars().any(ends_line) {
            return Err(Error::Unsupported(source.clone()));
        }
        self.paragraphs
            .align_runs_to_clusters(text, runs)
            .map_err(Error::Text)?;
        let style = ParagraphStyle {
            language: self.fallback.language,
            ..ParagraphStyle::default()
        };
        let mut line_groups = mem::take(&mut self.line_groups);
        let (result, scaled_fonts) = if let Some(scale) = scale {
            let mut scaled = Scaled {
                provider: &mut *self.fallback.provider,
                scale,
                fonts: Vec::new(),
            };
            scaled.update();
            let mut fallback = Fallback {
                provider: &mut scaled,
                cache: self.fallback.cache,
                language: self.fallback.language,
            };
            let result = self.paragraphs.layout_runs(
                text,
                runs,
                (&[], Mode::Inline),
                &mut fallback,
                &style,
                &mut line_groups,
            );
            (result, Some(scaled.fonts))
        } else {
            let result = self.paragraphs.layout_runs(
                text,
                runs,
                (&[], Mode::Inline),
                &mut self.fallback,
                &style,
                &mut line_groups,
            );
            (result, None)
        };
        let paragraph = result.map_err(Error::Text).and_then(|()| {
            self.produce(line_groups.iter().map(|group| group.glyphs.len()).sum())?;
            let fonts = scaled_fonts
                .as_deref()
                .unwrap_or_else(|| self.fallback.provider.fonts());
            Ok(paragraph_box(text, runs, &line_groups, fonts, source))
        });
        self.line_groups = line_groups;
        paragraph
    }
}

impl TextFonts {
    /// Returns the index of the font of text in `variant`.
    fn font(self, variant: Variant) -> u16 {
        match variant {
            Variant::Normal | Variant::DoubleStruck | Variant::Script | Variant::Fraktur => {
                self.regular
            }
            Variant::Bold | Variant::BoldFraktur | Variant::BoldScript => self.bold,
            Variant::Italic => self.italic,
            Variant::BoldItalic => self.bold_italic,
            Variant::SansSerif
            | Variant::BoldSansSerif
            | Variant::SansSerifItalic
            | Variant::SansSerifBoldItalic => self.sans_serif,
            Variant::Monospace => self.monospace,
        }
    }
}

/// The font instances of a provider at a share of their point sizes, for the text of a script,
/// with the provider's choices of fallback fonts.
struct Scaled<'p> {
    provider: &'p mut dyn FallbackProvider,
    scale: f32,
    fonts: Vec<FontInstance>,
}

impl Scaled<'_> {
    /// Adds a scaled copy of each instance that the provider added since the last call, because a
    /// provider only ever adds instances.
    fn update(&mut self) {
        let scale = self.scale;
        let added = self
            .provider
            .fonts()
            .get(self.fonts.len()..)
            .unwrap_or_default();
        self.fonts.extend(
            added
                .iter()
                .map(|instance| instance.at_point_size(instance.point_size * scale)),
        );
    }
}

impl FallbackProvider for Scaled<'_> {
    fn fonts(&self) -> &[FontInstance] {
        &self.fonts
    }

    fn refresh_fonts(&mut self) {
        self.provider.refresh_fonts();
        self.update();
    }

    fn fallback_font(&mut self, base: u16, language: Option<&str>, cluster: &str) -> Option<u16> {
        let font = self.provider.fallback_font(base, language, cluster);
        self.update();
        font
    }

    fn cascade_font(&mut self, base: u16, language: Option<&str>, position: usize) -> Option<u16> {
        let font = self.provider.cascade_font(base, language, position);
        self.update();
        font
    }

    fn keeps_fallback_font(&self, cluster: &str, coverage: BaseCoverage) -> bool {
        self.provider.keeps_fallback_font(cluster, coverage)
    }
}

/// Returns the length of `text` as an offset of a style run.
fn offset(text: &str) -> Result<u32, Error> {
    u32::try_from(text.len()).map_err(|_| Error::TooLarge)
}

/// Returns the box of the paragraph of `text` with the style runs `runs` that `line_groups` lay
/// out on one line, whose glyphs show `source` and take their sizes from `fonts`.
///
/// The box starts at the line's left edge and is as wide as the advances of its runs, so it holds
/// any spaces at either end. A glyph without ink whose cluster starts with a space draws nothing
/// and is left out. The glyphs follow the order of their style runs, which is the order of the
/// `mtext` elements that the MathML writes for them, whatever order the line shows them in.
fn paragraph_box(
    text: &str,
    runs: &[StyleRun],
    line_groups: &[LineGroupContents],
    fonts: &[FontInstance],
    source: &Range<usize>,
) -> MathBox {
    let utf16: Vec<(char, usize)> = runs
        .iter()
        .enumerate()
        .flat_map(|(element, run)| {
            text.get(run.range.start as usize..run.range.end as usize)
                .unwrap_or_default()
                .chars()
                .flat_map(move |character| {
                    std::iter::repeat_n((character, element), character.len_utf16())
                })
        })
        .collect();
    let left = line_groups
        .iter()
        .flat_map(|group| &group.runs)
        .map(|run| run.x)
        .reduce(f32::min)
        .unwrap_or_default();
    let mut paragraph = MathBox::default();
    let mut placed = Vec::new();
    for group in line_groups {
        for line in &group.lines {
            if line.ink_bottom > line.ink_top {
                paragraph.height = paragraph
                    .height
                    .max(f64::from(line.baseline - line.ink_top));
                paragraph.depth = paragraph
                    .depth
                    .max(f64::from(line.ink_bottom - line.baseline));
            }
        }
        for run in &group.runs {
            paragraph.width += f64::from(run.advance);
            let instance = fonts.get(usize::from(run.font));
            let first = run.first_glyph as usize;
            let glyphs = group
                .glyphs
                .get(first..first + run.glyph_count as usize)
                .unwrap_or_default();
            for (index, glyph) in glyphs.iter().enumerate() {
                let cluster = run.text_start as usize + usize::from(glyph.cluster);
                let (character, element) = utf16.get(cluster).copied().unzip();
                let blank = character.is_some_and(char::is_whitespace)
                    && instance.is_none_or(|instance| {
                        instance
                            .font
                            .extents(glyph.id)
                            .is_none_or(|extents| extents.width <= 0.0 && extents.height <= 0.0)
                    });
                if blank {
                    continue;
                }
                let y = if run.has_vertical_offsets {
                    group
                        .vertical_offsets
                        .get(run.first_vertical_offset as usize + index)
                        .copied()
                        .unwrap_or_default()
                } else {
                    0.0
                };
                let next = glyphs.get(index + 1).map_or(run.advance, |next| next.x);
                let glyph = PlacedGlyph {
                    glyph: MathGlyph {
                        id: glyph.id,
                        font: GlyphFont::Text(run.font),
                        point_size: instance.map_or(0.0, |instance| instance.point_size),
                        x: 0.0,
                        y: 0.0,
                        advance: next - glyph.x,
                        error: false,
                        source: source.clone(),
                    },
                    x: f64::from(run.x - left + glyph.x),
                    y: f64::from(y),
                };
                placed.push((element, glyph));
            }
        }
    }
    placed.sort_by_key(|(element, _)| *element);
    paragraph
        .glyphs
        .extend(placed.into_iter().map(|(_, glyph)| glyph));
    paragraph
}
