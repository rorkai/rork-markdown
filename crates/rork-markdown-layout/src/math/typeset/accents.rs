//! Accents and the rules over and under a subformula, which rules 9, 10 and 12 of Appendix G
//! typeset.

use std::ops::Range;

use read_fonts::tables::math::{MathConstant, StretchAxis};
use rork_markdown_math::{Accent, Atom, Class, MathList, Position, Symbol};

use super::stretch::Fit;
use super::{Feature, MathStyle, Typesetter, lone_character};
use crate::math::Error;
use crate::math::boxes::MathBox;

/// The glyph that draws an accent.
struct Mark {
    glyph: MathBox,
    /// Whether the font designs the glyph to sit over or under a base, as it designs a combining
    /// mark or a horizontal bracket, rather than on the baseline as a spacing arrow sits.
    sits_as_accent: bool,
}

/// Where an accent attaches to what it accents.
struct Accentee {
    /// The width that an accent that stretches grows to.
    width: f64,
    /// The height that rule 12 measures, which is the height of the accented character when
    /// the accent's scripts moved into the accentee.
    height: f64,
    /// The x of the point that the accent's own attachment point sits above or below.
    attachment: f64,
}

impl Typesetter<'_> {
    /// Typesets an accent over or under a subformula, whose source `range` gives, as rule 12 of
    /// Appendix G does with the font's `AccentBaseHeight` in place of the x-height.
    ///
    /// The accent's attachment point sits above the attachment point of an accented character, or
    /// above the middle of a subformula, and a point that the `MATH` table does not give is the
    /// middle of the glyph. A character with an accent over it takes its `dtls` form, so `\dot{i}`
    /// has one dot. An accent that stretches takes its widest variant that is no wider than the
    /// subformula, or its glyph assembly when every variant is narrower, as `XeTeX` grows an
    /// accent. An accent under a subformula sits right below it, centered, as `XeTeX` sets a bottom
    /// accent.
    ///
    /// A glyph that the font does not design to sit over or under a base, such as the double
    /// arrow of `\Overrightarrow`, which unicode-math has no accent for, has no place under rule
    /// 12. Its box sits right on its base's box, as amsmath's `\overarrow@` stacks an arrow.
    pub(super) fn accent(
        &mut self,
        accent: &Accent,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let accentee = match lone_character(&accent.base) {
            Some((symbol, source)) => self.symbol(
                symbol,
                Class::Ord,
                source.clone(),
                style.cramped(),
                dotless_forms(accent.position),
            )?,
            None => self.items(&accent.base.items, style.cramped())?,
        };
        let mut accentee = accentee;
        accentee.width += accentee.italic_correction;
        accentee.italic_correction = 0.0;
        let attachment = self.attachment(&accentee, accent.position);
        let width = accentee.width;
        let height = accentee.height;
        let glyphs = accentee.glyphs.len();
        self.put_accent(
            accent,
            accentee,
            &Accentee {
                width,
                height,
                attachment,
            },
            glyphs,
            range,
            style,
        )
    }

    /// Typesets an accent over or under a character that has scripts, as `XeTeX` does by
    /// attaching the scripts to the character first and then putting the accent over the result
    /// at the height that the character alone gives it, or right below the result.
    pub(super) fn accent_with_scripts(
        &mut self,
        atom: &Atom,
        accent: &Accent,
        accentee: (Symbol, &Range<usize>),
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let (symbol, source) = accentee;
        let character = self.symbol(
            symbol,
            Class::Ord,
            source.clone(),
            style.cramped(),
            dotless_forms(accent.position),
        )?;
        let mut accentee = character.clone();
        accentee.width += accentee.italic_correction;
        accentee.italic_correction = 0.0;
        let attachment = self.attachment(&accentee, accent.position);
        let width = accentee.width;
        let height = accentee.height;
        let glyphs = accentee.glyphs.len();
        let scripted = self.attach_scripts(character, atom, false, style)?;
        self.put_accent(
            accent,
            scripted,
            &Accentee {
                width,
                height,
                attachment,
            },
            glyphs,
            range,
            style,
        )
    }

    /// Returns the x of the point of a box that an accent at `position` attaches to, which is the
    /// top accent attachment of its glyph for an accent over a character and the middle of the
    /// box otherwise, as `XeTeX` centers a bottom accent.
    fn attachment(&self, accentee: &MathBox, position: Position) -> f64 {
        if position == Position::Over
            && accentee.is_character
            && let Some(placed) = accentee.math_glyph()
            && let Some(attachment) = self.font.top_accent_attachment(placed.glyph.id)
        {
            let points = f64::from(placed.glyph.point_size);
            return placed.x + self.font.points(attachment, points);
        }
        accentee.width / 2.0
    }

    /// Puts an accent over or under `base`, with its glyph after the first `glyphs` glyphs of the
    /// base, so the glyphs keep the order of the MathML's elements. An accent under its base sits
    /// right below it, as `XeTeX` sets a bottom accent.
    ///
    /// A spacing accent is drawn as its combining equivalent, as unicode-math draws `\hat` with
    /// U+0302, because a math font designs its combining marks to sit at rule 12's height and
    /// gives them attachment points, where a spacing mark such as U+005E sits at its height in
    /// text.
    fn put_accent(
        &mut self,
        accent: &Accent,
        base: MathBox,
        attach: &Accentee,
        glyphs: usize,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let flattened = !accent.stretchy
            && accent.position == Position::Over
            && attach.height > self.length(MathConstant::FlattenedAccentBaseHeight, style);
        let feature = flattened.then_some(Feature::FlattenedAccentForms);
        let mark = self.accent_mark(accent, attach.width, feature, range, style)?;
        let x = attach.attachment - self.mark_attachment(&mark.glyph, style);
        let position = accent.position;
        let y = match (position, mark.sits_as_accent) {
            (Position::Over, true) => {
                let base_height = self.length(MathConstant::AccentBaseHeight, style);
                attach.height.min(base_height) - attach.height - mark.glyph.depth.max(0.0)
            }
            (Position::Over, false) => -(attach.height + mark.glyph.depth),
            (Position::Under, true) => base.depth + mark.glyph.height.max(0.0),
            (Position::Under, false) => base.depth + mark.glyph.height,
        };
        let accent = mark.glyph;
        let accent_top = y - accent.height;
        let mut accented = MathBox::kern(base.width);
        let mut before = base;
        let after = before.glyphs.split_off(glyphs.min(before.glyphs.len()));
        let rules = std::mem::take(&mut before.rules);
        let height = before.height;
        let depth = before.depth;
        accented.place(before, 0.0, 0.0);
        accented.place(accent, x, y);
        if position == Position::Under {
            accented.add_lower_row(accent_top);
        }
        accented.place(
            MathBox {
                glyphs: after,
                rules,
                height,
                depth,
                ..MathBox::default()
            },
            0.0,
            0.0,
        );
        Ok(accented)
    }

    /// Typesets the mark of an accent, shaped with `feature`, and grown toward `width` when the
    /// accent stretches.
    ///
    /// An accent keeps its own character when the font lacks the combining equivalent, and an
    /// accent that stretches keeps it too when the font can grow it and not the combining
    /// equivalent, as STIX Two Math grows U+2194 and not U+034D.
    fn accent_mark(
        &mut self,
        accent: &Accent,
        width: f64,
        feature: Option<Feature>,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<Mark, Error> {
        let combining = combining_equivalent(accent.character, accent.position);
        let own = accent.character;
        let stretchy = accent.stretchy;
        let (character, mark) = match self.mark_glyph(combining, feature, stretchy, range, style) {
            Err(Error::Unsupported(_)) if combining != own => {
                (own, self.mark_glyph(own, feature, stretchy, range, style)?)
            }
            Err(error) => return Err(error),
            Ok(mark) if stretchy && combining != own && !self.grows(&mark) => {
                match self.mark_glyph(own, feature, stretchy, range, style) {
                    Ok(spacing) if self.grows(&spacing) => (own, spacing),
                    Ok(_) | Err(Error::Unsupported(_)) => (combining, mark),
                    Err(error) => return Err(error),
                }
            }
            Ok(mark) => (combining, mark),
        };
        let glyph = if accent.stretchy {
            self.grow(mark, width, StretchAxis::Horizontal, Fit::Within, style)?
        } else {
            mark
        };
        Ok(Mark {
            glyph,
            sits_as_accent: sits_as_accent(character),
        })
    }

    /// Typesets one character of an accent as the glyph that shaping gives it with `feature`, so a
    /// script takes its `ssty` alternate and an accent over a base taller than the font's
    /// `FlattenedAccentBaseHeight` takes its `flac` form.
    ///
    /// A `stretchy` character whose shaped glyph does not grow takes the glyph of the font's
    /// character map when that one grows, because an `ssty` alternate can lack the construction
    /// of its character, as that of U+20D7 does in STIX Two Math. An arrow over a script then
    /// still covers its base, as amsmath's arrow fill does in every style.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] with `range` when the math font lacks `character`, which
    /// then does not fall back to the text font as other characters do, because the accent
    /// needs the `MATH` table's attachment point and construction of its glyph.
    pub(super) fn mark_glyph(
        &mut self,
        character: char,
        feature: Option<Feature>,
        stretchy: bool,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        if self.font.font().glyph(character).is_none() {
            return Err(Error::Unsupported(range.clone()));
        }
        let mut text = String::new();
        text.push(character);
        let shaped = self.character(&text, range.clone(), style.size(), feature)?;
        if !stretchy || self.grows(&shaped) {
            return Ok(shaped);
        }
        let mapped = self.mapped_character(character, range.clone(), style.size())?;
        Ok(if self.grows(&mapped) { mapped } else { shaped })
    }

    /// Returns whether a box is one glyph that the `MATH` table grows horizontally.
    pub(super) fn grows(&self, mark: &MathBox) -> bool {
        matches!(mark.glyphs.as_slice(), [placed]
            if self.font.construction(placed.glyph.id, StretchAxis::Horizontal).is_some())
    }

    /// Returns the x of the top accent attachment of an accent's mark.
    ///
    /// A mark that the `MATH` table gives no attachment, or that is a glyph assembly, attaches at
    /// the middle of its box. A mark without an advance attaches at the middle of its ink,
    /// because its box has no width to take the middle of.
    fn mark_attachment(&self, mark: &MathBox, style: MathStyle) -> f64 {
        let points = self.points(style.size());
        match mark.glyphs.as_slice() {
            [placed] => {
                if let Some(attachment) = self.font.top_accent_attachment(placed.glyph.id) {
                    placed.x + self.font.points(attachment, points)
                } else if mark.width > 0.0 {
                    mark.width / 2.0
                } else {
                    let ink = self.font.ink(placed.glyph.id);
                    placed.x + self.font.points(f64::midpoint(ink.left, ink.right), points)
                }
            }
            _ => mark.width / 2.0,
        }
    }

    /// Typesets a subformula with a rule over it, as rule 9 of Appendix G does with the
    /// `MATH` table's overbar parameters.
    pub(super) fn overline(&mut self, list: &MathList, style: MathStyle) -> Result<MathBox, Error> {
        let base = self.items(&list.items, style.cramped())?;
        let thickness = self.length(MathConstant::OverbarRuleThickness, style);
        let top = base.height + self.length(MathConstant::OverbarVerticalGap, style) + thickness;
        let mut overlined = MathBox::kern(base.width);
        self.produce(1)?;
        overlined.add_rule(0.0, -top, base.width, thickness);
        overlined.place(base, 0.0, 0.0);
        overlined.height = overlined
            .height
            .max(top + self.length(MathConstant::OverbarExtraAscender, style));
        Ok(overlined)
    }

    /// Typesets a subformula with a rule under it, as rule 10 of Appendix G does with the
    /// `MATH` table's underbar parameters.
    pub(super) fn underline(
        &mut self,
        list: &MathList,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let base = self.items(&list.items, style)?;
        let thickness = self.length(MathConstant::UnderbarRuleThickness, style);
        let top = base.depth + self.length(MathConstant::UnderbarVerticalGap, style);
        let mut underlined = MathBox::kern(base.width);
        self.produce(1)?;
        underlined.add_rule(0.0, top, base.width, thickness);
        underlined.add_lower_row(top);
        underlined.place(base, 0.0, 0.0);
        underlined.depth = underlined
            .depth
            .max(top + thickness + self.length(MathConstant::UnderbarExtraDescender, style));
        Ok(underlined)
    }
}

/// Returns whether a math font designs a character to sit over or under a base at the height
/// that rule 12 gives it, as it designs combining marks and the horizontal brackets such as the
/// U+23DE of `\overbrace`.
fn sits_as_accent(character: char) -> bool {
    matches!(
        character,
        '\u{300}'..='\u{36F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
            | '\u{23B4}'..='\u{23B5}'
            | '\u{23DC}'..='\u{23E1}'
    )
}

/// Returns the feature that shapes the character under an accent at `position`, which is `dtls`
/// for an accent over it, so the dot of `i` gives way to the accent, and none for an accent under
/// it, so `\utilde{i}` keeps its dot.
fn dotless_forms(position: Position) -> Option<Feature> {
    (position == Position::Over).then_some(Feature::DotlessForms)
}

/// Returns the combining mark that MathML Core's table of combining character equivalences pairs
/// with a spacing accent over a base, or the accent itself when it has no such mark. The ring
/// above, which the table leaves out, takes the combining mark that Unicode decomposes it into,
/// and an arrow over or under a base takes the combining arrow that unicode-math gives
/// `\overrightarrow` and its relatives.
fn combining_equivalent(accent: char, position: Position) -> char {
    match (accent, position) {
        ('^' | '\u{2C6}', Position::Over) => '\u{302}',
        ('`', Position::Over) => '\u{300}',
        ('~' | '\u{2DC}', Position::Over) => '\u{303}',
        ('\u{A8}', Position::Over) => '\u{308}',
        ('\u{AF}', Position::Over) => '\u{304}',
        ('\u{B4}', Position::Over) => '\u{301}',
        ('\u{2C7}', Position::Over) => '\u{30C}',
        ('\u{2D8}', Position::Over) => '\u{306}',
        ('\u{2D9}', Position::Over) => '\u{307}',
        ('\u{2DA}', Position::Over) => '\u{30A}',
        ('\u{2192}', Position::Over) => '\u{20D7}',
        ('\u{2190}', Position::Over) => '\u{20D6}',
        ('\u{2194}', Position::Over) => '\u{20E1}',
        ('\u{21C0}', Position::Over) => '\u{20D1}',
        ('\u{21BC}', Position::Over) => '\u{20D0}',
        ('\u{2192}', Position::Under) => '\u{20EF}',
        ('\u{2190}', Position::Under) => '\u{20EE}',
        ('\u{2194}', Position::Under) => '\u{34D}',
        (other, _) => other,
    }
}
