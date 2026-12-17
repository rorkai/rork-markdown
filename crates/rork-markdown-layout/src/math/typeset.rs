//! The rules of Appendix G of The `TeXbook` that turn a math list into a box.

use std::ops::Range;

use read_fonts::tables::math::MathConstant;
use rork_markdown_math::{
    Atom, Class, Dimension, Formula, Item, ItemKind, Limits, Mode, Nucleus, Phantom,
    PhantomDimensions, Style, Symbol, Unit,
};

use super::boxes::{MathBox, PlacedGlyph};
use super::{Error, FormulaLayout, MathFont, MathGlyph, MathSize, narrow};
use crate::display_list::WritingDirection;
use crate::shape::{self, FontInstance, SegmentProperties, ShapedGlyph};

/// The length of a TeX point in the points of the display list, which are big points.
const TEX_POINT: f64 = 72.0 / 72.27;

/// The length of a didot point in TeX points.
const DIDOT_POINT: f64 = 1238.0 / 1157.0;

/// The ISO 15924 code of mathematical notation, which HarfRust shapes with the font's `math`
/// script.
const MATH_SCRIPT: [u8; 4] = *b"Zmth";

/// Typesets a formula at `point_size`, the size of display and text style.
pub(super) fn typeset(
    font: &MathFont,
    formula: &Formula,
    point_size: f64,
) -> Result<FormulaLayout, Error> {
    if formula.tag().is_some() {
        return Err(Error::Unsupported(0..formula.source().len()));
    }
    let style = MathStyle {
        style: match formula.mode() {
            Mode::Display => Style::Display,
            Mode::Inline => Style::Text,
        },
        cramped: false,
    };
    let mut typesetter = Typesetter {
        font,
        source: formula.source(),
        point_size,
        shaped: Vec::new(),
    };
    let formula_box = typesetter.items(&formula.list().items, style)?;
    Ok(FormulaLayout {
        width: narrow(formula_box.width),
        height: narrow(formula_box.height),
        depth: narrow(formula_box.depth),
        glyphs: formula_box.into_glyphs(),
    })
}

/// One of TeX's eight styles, which is one of its four styles, cramped or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MathStyle {
    style: Style,
    cramped: bool,
}

impl MathStyle {
    /// Returns the size of the glyphs in this style.
    fn size(self) -> MathSize {
        match self.style {
            Style::Display | Style::Text => MathSize::Text,
            Style::Script => MathSize::Script,
            Style::ScriptScript => MathSize::ScriptScript,
        }
    }

    /// Returns the style of a superscript of an atom in this style, which stays cramped when this
    /// style is.
    fn superscript(self) -> Self {
        Self {
            style: script_style(self.style),
            cramped: self.cramped,
        }
    }

    /// Returns the style of a subscript of an atom in this style, which is always cramped.
    fn subscript(self) -> Self {
        Self {
            style: script_style(self.style),
            cramped: true,
        }
    }
}

/// The state of typesetting one formula.
struct Typesetter<'a> {
    font: &'a MathFont,
    source: &'a str,
    point_size: f64,
    shaped: Vec<ShapedGlyph>,
}

impl Typesetter<'_> {
    /// Returns the font size in points of glyphs of `size`.
    fn points(&self, size: MathSize) -> f64 {
        self.point_size * self.font.scale_down(size)
    }

    /// Returns a constant of the `MATH` table in points at the size of `style`.
    fn length(&self, constant: MathConstant, style: MathStyle) -> f64 {
        self.font.length(constant, self.points(style.size()))
    }

    /// Typesets the items of a list in `style` as one box, with TeX's spacing between its atoms.
    ///
    /// Explicit space and changes of style between two atoms do not separate them, and an item
    /// that shows its source as an error neither takes nor causes space, as rule 20 reads.
    fn items(&mut self, items: &[Item], style: MathStyle) -> Result<MathBox, Error> {
        let mut style = style;
        let mut row = MathBox::default();
        let mut previous: Option<Class> = None;
        for item in items {
            match &item.kind {
                ItemKind::Style(new) => {
                    style = MathStyle {
                        style: *new,
                        cramped: false,
                    };
                }
                ItemKind::Space(width) => row.width += self.space(*width, style),
                ItemKind::Atom(atom) => {
                    if let Some(before) = previous {
                        row.width += self.mu(before.spacing(atom.class, style.style).mu(), style);
                    }
                    let atom_box = self.atom(atom, item, style)?;
                    let x = row.width;
                    row.width += atom_box.width;
                    row.place(atom_box, x, 0.0);
                    previous = Some(atom.class);
                }
                ItemKind::Middle(_) => return Err(Error::Unsupported(item.range.clone())),
                ItemKind::Misplaced => {
                    let error = self.error(item.range.clone(), style)?;
                    let x = row.width;
                    row.width += error.width;
                    row.place(error, x, 0.0);
                }
            }
        }
        Ok(row)
    }

    /// Typesets an atom with its scripts.
    fn atom(&mut self, atom: &Atom, item: &Item, style: MathStyle) -> Result<MathBox, Error> {
        let has_scripts = atom.superscript.is_some() || atom.subscript.is_some();
        let above = match atom.limits {
            Limits::Limits => true,
            Limits::NoLimits => false,
            Limits::Display => atom.class == Class::Op && style.style == Style::Display,
        };
        if above && has_scripts {
            return Err(Error::Unsupported(item.range.clone()));
        }
        let mut nucleus = self.nucleus(atom, item, style)?;
        let superscript = atom.superscript.as_ref().map(|list| list.items.as_slice());
        let primes = superscript.map_or(0, |items| {
            items.iter().take_while(|item| is_prime(item)).count()
        });
        let rest = superscript
            .and_then(|items| items.get(primes..))
            .filter(|items| !items.is_empty());
        if atom.subscript.is_none() || primes > 0 {
            nucleus.width += nucleus.italic_correction;
            nucleus.italic_correction = 0.0;
        }
        let base = if primes == 0 {
            nucleus
        } else {
            let mut base = MathBox::kern(nucleus.width);
            base.place(nucleus, 0.0, 0.0);
            for prime in superscript.unwrap_or_default().iter().take(primes) {
                if let ItemKind::Atom(prime_atom) = &prime.kind {
                    let prime_box = self.atom(prime_atom, prime, style)?;
                    let x = base.width;
                    base.width += prime_box.width;
                    base.place(prime_box, x, 0.0);
                }
            }
            base
        };
        let subscript = atom.subscript.as_ref().map(|list| list.items.as_slice());
        if subscript.is_none() && rest.is_none() {
            return Ok(base);
        }
        self.scripts(base, subscript, rest, style)
    }

    /// Places a subscript and a superscript beside a base, as rule 18 of Appendix G does with the
    /// parameters of the `MATH` table.
    ///
    /// The baseline drops apply only when the base is not a single character, whose own height
    /// and depth TeX leaves out. A superscript moves right by the italic correction of a
    /// character base, which then has a subscript.
    fn scripts(
        &mut self,
        base: MathBox,
        subscript: Option<&[Item]>,
        superscript: Option<&[Item]>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let script = style.superscript();
        let (mut up, mut down) = if base.is_character {
            (0.0, 0.0)
        } else {
            (
                base.height - self.length(MathConstant::SuperscriptBaselineDropMax, script),
                base.depth + self.length(MathConstant::SubscriptBaselineDropMin, script),
            )
        };
        let subscript = subscript
            .map(|items| self.items(items, style.subscript()))
            .transpose()?;
        let superscript = superscript
            .map(|items| self.items(items, style.superscript()))
            .transpose()?;
        match (&subscript, &superscript) {
            (Some(subscript), None) => {
                down = down
                    .max(self.length(MathConstant::SubscriptShiftDown, style))
                    .max(subscript.height - self.length(MathConstant::SubscriptTopMax, style));
            }
            (subscript, Some(superscript)) => {
                let shift = if style.cramped {
                    MathConstant::SuperscriptShiftUpCramped
                } else {
                    MathConstant::SuperscriptShiftUp
                };
                up = up.max(self.length(shift, style)).max(
                    superscript.depth + self.length(MathConstant::SuperscriptBottomMin, style),
                );
                if let Some(subscript) = subscript {
                    down = down.max(self.length(MathConstant::SubscriptShiftDown, style));
                    let gap = (up - superscript.depth) - (subscript.height - down);
                    let minimum = self.length(MathConstant::SubSuperscriptGapMin, style);
                    if gap < minimum {
                        down += minimum - gap;
                        let room = self
                            .length(MathConstant::SuperscriptBottomMaxWithSubscript, style)
                            - (up - superscript.depth);
                        if room > 0.0 {
                            up += room;
                            down -= room;
                        }
                    }
                }
            }
            (None, None) => {}
        }
        let base_width = base.width;
        let italic_correction = base.italic_correction;
        let mut scripted = MathBox::default();
        scripted.place(base, 0.0, 0.0);
        let mut width = base_width;
        if let Some(subscript) = subscript {
            width = width.max(base_width + subscript.width);
            scripted.place(subscript, base_width, down);
        }
        if let Some(superscript) = superscript {
            width = width.max(base_width + italic_correction + superscript.width);
            scripted.place(superscript, base_width + italic_correction, -up);
        }
        scripted.width = width + self.length(MathConstant::SpaceAfterScript, style);
        Ok(scripted)
    }

    /// Typesets the nucleus of an atom, whose width leaves out its italic correction.
    fn nucleus(&mut self, atom: &Atom, item: &Item, style: MathStyle) -> Result<MathBox, Error> {
        match &atom.nucleus {
            Nucleus::Symbol(symbol) => self.symbol(*symbol, atom.class, item.range.clone(), style),
            Nucleus::List(list) => self.items(&list.items, style),
            Nucleus::Operator(list) => self.operator_name(&list.items, style),
            Nucleus::Phantom(phantom) => self.phantom(phantom, style),
            Nucleus::Undefined(range) => self.error(range.clone(), style),
            Nucleus::Fraction(_)
            | Nucleus::Radical(_)
            | Nucleus::Accent(_)
            | Nucleus::Overline(_)
            | Nucleus::Underline(_)
            | Nucleus::Delimited(_)
            | Nucleus::BigDelimiter(_)
            | Nucleus::Text(_)
            | Nucleus::Boxed(_)
            | Nucleus::Alignment(_) => Err(Error::Unsupported(item.range.clone())),
        }
    }

    /// Typesets a symbol as a character box.
    ///
    /// The symbol of an op atom takes its larger variant in display style and is centered on the
    /// math axis, as rule 13 of Appendix G asks. Rule 13 turns it into a box that is no longer a
    /// character, so its scripts shift by the baseline drops.
    fn symbol(
        &mut self,
        symbol: Symbol,
        class: Class,
        source: Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let mut text = String::new();
        text.push(symbol.styled_character());
        if symbol.negated {
            text.push('\u{338}');
        }
        let mut character = self.text(&text, &[(0, source)], style.size(), false)?;
        character.is_character = class != Class::Op;
        if class == Class::Op {
            if style.style == Style::Display {
                self.enlarge(&mut character, style);
            }
            let shift = (character.height - character.depth) / 2.0
                - self.length(MathConstant::AxisHeight, style);
            for placed in &mut character.glyphs {
                placed.y += shift;
            }
            character.height -= shift;
            character.depth += shift;
        }
        Ok(character)
    }

    /// Replaces the one glyph of an operator's character box with its first variant at least as
    /// tall as `DisplayOperatorMinHeight`.
    fn enlarge(&self, character: &mut MathBox, style: MathStyle) {
        let [placed] = character.glyphs.as_mut_slice() else {
            return;
        };
        let minimum = f64::from(self.font.constant(MathConstant::DisplayOperatorMinHeight));
        let Some(variant) = self.font.vertical_variant(placed.glyph.id, minimum) else {
            return;
        };
        let points = self.points(style.size());
        let ink = self.font.ink(variant);
        let advance = self.font.points(self.font.advance(variant), points);
        placed.glyph.id = variant;
        placed.glyph.advance = narrow(advance);
        placed.x = 0.0;
        placed.y = 0.0;
        character.width = advance;
        character.height = self.font.points(ink.height, points);
        character.depth = self.font.points(ink.depth, points);
        character.italic_correction = self
            .font
            .points(self.font.italic_correction(variant), points);
    }

    /// Typesets the name of an operator, whose runs of letters shape as one text each, as TeX's
    /// ligatures and kerns join adjacent characters of one font.
    fn operator_name(&mut self, items: &[Item], style: MathStyle) -> Result<MathBox, Error> {
        if !items
            .iter()
            .all(|item| matches!(item.kind, ItemKind::Space(_)) || bare_symbol(item).is_some())
        {
            return self.items(items, style);
        }
        let mut row = MathBox::default();
        let mut text = String::new();
        let mut sources = Vec::new();
        for item in items {
            if let Some(symbol) = bare_symbol(item) {
                sources.push((text.len(), item.range.clone()));
                text.push(symbol.styled_character());
                continue;
            }
            self.append_text(&mut row, &text, &sources, style)?;
            text.clear();
            sources.clear();
            if let ItemKind::Space(width) = item.kind {
                row.width += self.space(width, style);
            }
        }
        self.append_text(&mut row, &text, &sources, style)?;
        Ok(row)
    }

    /// Appends a run of text to a row, unless the run is empty.
    fn append_text(
        &mut self,
        row: &mut MathBox,
        text: &str,
        sources: &[(usize, Range<usize>)],
        style: MathStyle,
    ) -> Result<(), Error> {
        if text.is_empty() {
            return Ok(());
        }
        let run = self.text(text, sources, style.size(), false)?;
        let x = row.width;
        row.width += run.width;
        row.place(run, x, 0.0);
        Ok(())
    }

    /// Typesets a phantom, which keeps some dimensions of its subformula and shows none of it.
    fn phantom(&mut self, phantom: &Phantom, style: MathStyle) -> Result<MathBox, Error> {
        let hidden = self.items(&phantom.list.items, style)?;
        Ok(match phantom.dimensions {
            PhantomDimensions::All => MathBox {
                width: hidden.width,
                height: hidden.height,
                depth: hidden.depth,
                ..MathBox::default()
            },
            PhantomDimensions::Width => MathBox::kern(hidden.width),
            PhantomDimensions::HeightAndDepth => MathBox {
                height: hidden.height,
                depth: hidden.depth,
                ..MathBox::default()
            },
        })
    }

    /// Typesets the source of a range in upright letters of the math font, for a renderer to
    /// draw in the error style.
    fn error(&mut self, range: Range<usize>, style: MathStyle) -> Result<MathBox, Error> {
        let source = self.source;
        let text = source.get(range.clone()).unwrap_or_default();
        if text.is_empty() {
            return Ok(MathBox::default());
        }
        self.text(text, &[(0, range)], style.size(), true)
    }

    /// Shapes `text` with the math font at `size` into a box whose height and depth are its ink.
    ///
    /// `sources` pairs the byte offset in `text` where each item's characters start with the
    /// item's range of the formula's source, in increasing order. The box's italic correction is
    /// that of its last glyph.
    fn text(
        &mut self,
        text: &str,
        sources: &[(usize, Range<usize>)],
        size: MathSize,
        error: bool,
    ) -> Result<MathBox, Error> {
        let points = self.points(size);
        let instance = FontInstance {
            font: self.font.font().clone(),
            point_size: narrow(points),
        };
        let properties = SegmentProperties {
            direction: WritingDirection::LeftToRight,
            script: MATH_SCRIPT,
            language: None,
        };
        self.shaped.clear();
        shape::shape(
            &instance,
            text,
            0..text.len(),
            &properties,
            &mut self.shaped,
        )?;
        let mut run = MathBox::default();
        let mut height = f64::NEG_INFINITY;
        let mut depth = f64::NEG_INFINITY;
        let mut pen = 0.0;
        for shaped in &self.shaped {
            let ink = self.font.ink(shaped.id);
            let y = -f64::from(shaped.y_offset);
            height = height.max(self.font.points(ink.height, points) - y);
            depth = depth.max(self.font.points(ink.depth, points) + y);
            let cluster = usize::try_from(shaped.cluster).unwrap_or(usize::MAX);
            let source = sources
                .iter()
                .rev()
                .find(|(start, _)| *start <= cluster)
                .or(sources.first())
                .map_or_default(|(_, range)| range.clone());
            run.glyphs.push(PlacedGlyph {
                glyph: MathGlyph {
                    id: shaped.id,
                    size,
                    x: 0.0,
                    y: 0.0,
                    advance: shaped.x_advance,
                    error,
                    source,
                },
                x: pen + f64::from(shaped.x_offset),
                y,
            });
            pen += f64::from(shaped.x_advance);
        }
        run.width = pen;
        if height.is_finite() {
            run.height = height;
            run.depth = depth;
        }
        run.italic_correction = self.shaped.last().map_or(0.0, |shaped| {
            self.font
                .points(self.font.italic_correction(shaped.id), points)
        });
        Ok(run)
    }

    /// Returns the width of an explicit space in `style`.
    fn space(&self, width: Dimension, style: MathStyle) -> f64 {
        let em = self.points(style.size());
        let unit = match width.unit {
            Unit::Em => em,
            Unit::Ex => self.font.x_height(em),
            Unit::Mu => em / 18.0,
            Unit::Pt => TEX_POINT,
            Unit::Pc => 12.0 * TEX_POINT,
            Unit::In => 72.0,
            Unit::Bp => 1.0,
            Unit::Cm => 72.0 / 2.54,
            Unit::Mm => 72.0 / 25.4,
            Unit::Dd => DIDOT_POINT * TEX_POINT,
            Unit::Cc => 12.0 * DIDOT_POINT * TEX_POINT,
        };
        f64::from(width.scaled) / 65_536.0 * unit
    }

    /// Returns the width of `mu` math units in `style`, 18 of which make one em of its size.
    fn mu(&self, mu: u8, style: MathStyle) -> f64 {
        f64::from(mu) * self.points(style.size()) / 18.0
    }
}

/// Returns the style of the scripts of an atom in `style`.
fn script_style(style: Style) -> Style {
    match style {
        Style::Display | Style::Text => Style::Script,
        Style::Script | Style::ScriptScript => Style::ScriptScript,
    }
}

/// Returns whether an item is a prime without scripts, as `'` makes.
fn is_prime(item: &Item) -> bool {
    bare_symbol(item).is_some_and(|symbol| matches!(symbol.character, '′' | '″' | '‴' | '⁗'))
}

/// Returns the symbol of an atom that is one symbol without scripts and not crossed out.
fn bare_symbol(item: &Item) -> Option<Symbol> {
    match &item.kind {
        ItemKind::Atom(Atom {
            nucleus: Nucleus::Symbol(symbol),
            superscript: None,
            subscript: None,
            ..
        }) if !symbol.negated => Some(*symbol),
        _ => None,
    }
}
