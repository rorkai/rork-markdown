//! Accents and the rules over and under a subformula, which rules 9, 10 and 12 of Appendix G
//! typeset.

use std::ops::Range;

use read_fonts::tables::math::MathConstant;
use rork_markdown_math::{Accent, Atom, Class, MathList, Position, Symbol};

use super::{Feature, MathStyle, Typesetter, lone_character};
use crate::math::Error;
use crate::math::boxes::MathBox;

/// Where an accent attaches to what it accents.
struct Accentee {
    /// The height that rule 12 measures, which is the height of the accented character when
    /// the accent's scripts moved into the accentee.
    height: f64,
    /// The x of the point that the accent's own attachment point sits above.
    attachment: f64,
}

impl Typesetter<'_> {
    /// Typesets an accent over a subformula, whose source `range` gives, as rule 12 of
    /// Appendix G does with the font's `AccentBaseHeight` in place of the x-height.
    ///
    /// The accent's attachment point sits above the attachment point of an accented character,
    /// or above the middle of a subformula, and a point that the `MATH` table does not give is
    /// the middle of the glyph. An accented character takes its `dtls` form, so `\dot{i}` has one
    /// dot. Accents that stretch and accents under a subformula are not typeset yet.
    pub(super) fn accent(
        &mut self,
        accent: &Accent,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        if accent.stretchy || accent.position == Position::Under {
            return Err(Error::Unsupported(range.clone()));
        }
        let accentee = match lone_character(&accent.base) {
            Some((symbol, source)) => self.symbol(
                symbol,
                Class::Ord,
                source.clone(),
                style.cramped(),
                Some(Feature::DotlessForms),
            )?,
            None => self.items(&accent.base.items, style.cramped())?,
        };
        let mut accentee = accentee;
        accentee.width += accentee.italic_correction;
        accentee.italic_correction = 0.0;
        let attachment = self.attachment(&accentee);
        let height = accentee.height;
        let glyphs = accentee.glyphs.len();
        self.put_accent(
            accent.character,
            accentee,
            &Accentee { height, attachment },
            glyphs,
            range,
            style,
        )
    }

    /// Typesets an accent over a character that has scripts, as TeX does by attaching the
    /// scripts to the character first and then putting the accent over the result at the
    /// height that the character alone gives it.
    pub(super) fn accent_with_scripts(
        &mut self,
        atom: &Atom,
        accent: &Accent,
        accentee: (Symbol, &Range<usize>),
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        if accent.stretchy || accent.position == Position::Under {
            return Err(Error::Unsupported(range.clone()));
        }
        let (symbol, source) = accentee;
        let character = self.symbol(
            symbol,
            Class::Ord,
            source.clone(),
            style.cramped(),
            Some(Feature::DotlessForms),
        )?;
        let mut accentee = character.clone();
        accentee.width += accentee.italic_correction;
        accentee.italic_correction = 0.0;
        let attachment = self.attachment(&accentee);
        let height = accentee.height;
        let glyphs = accentee.glyphs.len();
        let scripted = self.attach_scripts(character, atom, false, style)?;
        self.put_accent(
            accent.character,
            scripted,
            &Accentee { height, attachment },
            glyphs,
            range,
            style,
        )
    }

    /// Returns the x of the top accent attachment of a box, which is that of its glyph for a
    /// character and the middle of the box otherwise.
    fn attachment(&self, accentee: &MathBox) -> f64 {
        if accentee.is_character
            && let [placed] = accentee.glyphs.as_slice()
            && let Some(attachment) = self.font.top_accent_attachment(placed.glyph.id)
        {
            let points = self.points(placed.glyph.size);
            return placed.x + self.font.points(attachment, points);
        }
        accentee.width / 2.0
    }

    /// Puts the accent `character` over `base`, with its glyph after the first `glyphs` glyphs
    /// of the base, so the glyphs keep the order of the MathML's elements.
    ///
    /// A spacing accent is drawn as its combining equivalent, as unicode-math draws `\hat` with
    /// U+0302, because a math font designs its combining marks to sit at rule 12's height and
    /// gives them attachment points, where a spacing mark such as U+005E sits at its height in
    /// text. The accent is the glyph that shaping gives that mark, so a script takes its `ssty`
    /// alternate, and an accent over a base taller than the font's `FlattenedAccentBaseHeight`
    /// takes its `flac` form.
    fn put_accent(
        &mut self,
        character: char,
        base: MathBox,
        attach: &Accentee,
        glyphs: usize,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let mut text = String::new();
        text.push(combining_equivalent(character));
        let flattened = attach.height > self.length(MathConstant::FlattenedAccentBaseHeight, style);
        let feature = flattened.then_some(Feature::FlattenedAccentForms);
        let accent = self.character(&text, range.clone(), style.size(), feature)?;
        let accent_attachment = self.mark_attachment(&accent, style);
        let base_height = self.length(MathConstant::AccentBaseHeight, style);
        let lift = attach.height - attach.height.min(base_height) + accent.depth.max(0.0);
        let x = attach.attachment - accent_attachment;
        let mut accented = MathBox::kern(base.width);
        let mut before = base;
        let after = before.glyphs.split_off(glyphs.min(before.glyphs.len()));
        let rules = std::mem::take(&mut before.rules);
        let height = before.height;
        let depth = before.depth;
        accented.place(before, 0.0, 0.0);
        accented.place(accent, x, -lift);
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
        underlined.add_rule(0.0, top, base.width, thickness);
        underlined.place(base, 0.0, 0.0);
        underlined.depth = underlined
            .depth
            .max(top + thickness + self.length(MathConstant::UnderbarExtraDescender, style));
        Ok(underlined)
    }
}

/// Returns the combining mark that MathML Core's table of combining character equivalences pairs
/// with a spacing accent over a base, or the accent itself when it has no such mark. The ring
/// above, which the table leaves out, takes the combining mark that Unicode decomposes it into.
fn combining_equivalent(accent: char) -> char {
    match accent {
        '^' | '\u{2C6}' => '\u{302}',
        '`' => '\u{300}',
        '~' | '\u{2DC}' => '\u{303}',
        '\u{A8}' => '\u{308}',
        '\u{AF}' => '\u{304}',
        '\u{B4}' => '\u{301}',
        '\u{2C7}' => '\u{30C}',
        '\u{2D8}' => '\u{306}',
        '\u{2D9}' => '\u{307}',
        '\u{2DA}' => '\u{30A}',
        other => other,
    }
}
