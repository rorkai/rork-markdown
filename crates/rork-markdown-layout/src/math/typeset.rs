//! The rules of Appendix G of The `TeXbook` that turn a math list into a box.

mod accents;
mod alignments;
mod delimiters;
mod fractions;
mod frames;
mod limits;
mod radicals;
mod stretch;
mod text;

use std::collections::HashMap;
use std::ops::Range;

use read_fonts::tables::math::{MathConstant, StretchAxis};
use rork_markdown_math::{
    Accent, Alignment, Atom, Class, Dimension, Formula, Item, ItemKind, Limits, MathList, Mode,
    Nucleus, Phantom, PhantomDimensions, Style, Symbol, Unit,
};

use self::alignments::{TaggedRow, shifted_baseline};
use self::stretch::Fit;
use super::boxes::{MathBox, PlacedGlyph};
use super::{
    Error, FormulaLayout, FormulaPiece, FormulaRow, FormulaSize, FormulaTag, GlyphFont, MathFont,
    MathGlyph, MathRule, MathSize, TextFonts, narrow,
};
use crate::analysis::{Analysis, Analyzer};
use crate::display_list::{LineGroupContents, WritingDirection};
use crate::fallback::Fallback;
use crate::language::Languages;
use crate::shape::{
    self, FeatureSetting, FontInstance, FontMatrix, SegmentProperties, ShapedGlyph,
};

/// The length of a TeX point in the points of the display list, which are big points.
const TEX_POINT: f64 = 72.0 / 72.27;

/// The length of a didot point in TeX points.
const DIDOT_POINT: f64 = 1238.0 / 1157.0;

/// How much taller than its glyph in text style `XeTeX` makes an operator in display style at
/// least, when the font's `DisplayOperatorMinHeight` asks for less.
const DISPLAY_OPERATOR_GROWTH: f64 = 1.25;

/// The most boxes, glyphs and rules that the layout of one formula produces, the bound on the
/// work of one formula that `docs/Math.md` sets for layout.
const MAX_ITEMS: usize = 65_536;

/// The separation between a display formula and its tag in ems, which is amsmath's `\mintagsep`,
/// half the quad of TeX's math symbol font.
const TAG_SEPARATION: f64 = 0.5;

/// The `\baselineskip` of LaTeX's `\normalbaselines` in ems, 12 points at the size of 10 points,
/// which sets the line that TeX moves an `\eqno` to.
const BASELINE_SKIP: f64 = 1.2;

/// The `\lineskip` of LaTeX's `\normalbaselines` in ems, 1 point at the size of 10 points, which
/// separates a tag below a formula from it when the formula's depth and the tag's height pass the
/// `\baselineskip`.
const LINE_SKIP: f64 = 0.1;

/// The ISO 15924 code of mathematical notation, which HarfRust shapes with the font's `math`
/// script.
const MATH_SCRIPT: [u8; 4] = *b"Zmth";

/// Typesets a formula at a size with the text fonts that `text` names among those of `fallback`.
pub(super) fn typeset<'a>(
    font: &'a MathFont,
    formula: &'a Formula,
    size: FormulaSize,
    fallback: Fallback<'a>,
    text: TextFonts,
) -> Result<FormulaLayout, Error> {
    let mut paragraphs = crate::typesetter::Typesetter::new();
    paragraphs.table_metrics = true;
    let mut typesetter = Typesetter {
        font,
        source: formula.source(),
        point_size: f64::from(size.point_size),
        point_length: size.point_length,
        shaped: Vec::new(),
        texts: HashMap::new(),
        items_left: MAX_ITEMS,
        fallback,
        text_fonts: text,
        paragraphs,
        line_groups: Vec::new(),
        source_analysis: None,
    };
    let (formula_box, parts, rows) = typesetter.formula(formula)?;
    let tag_items: usize = rows
        .iter()
        .filter_map(|row| row.tag.as_ref())
        .map(|tag| tag.glyphs.len() + tag.rules.len())
        .sum();
    if formula_box.glyphs.len() + formula_box.rules.len() + tag_items > MAX_ITEMS {
        return Err(Error::TooLarge);
    }
    let parts = typesetter.checked_parts(parts, &formula_box)?;
    let width = narrow(formula_box.width);
    let height = narrow(formula_box.height);
    let depth = narrow(formula_box.depth);
    let has_lower_row = formula_box.lower_row.is_some_and(|top| top >= 0.0);
    let em = typesetter.points(MathSize::Text);
    let pieces = parts.into_iter().map(BrokenPart::into_piece).collect();
    let (mut glyphs, mut rules) = formula_box.into_parts();
    let rows = rows
        .into_iter()
        .map(|row| append_tag(row, (&mut glyphs, &mut rules), em))
        .collect();
    let layout = FormulaLayout {
        width,
        height,
        depth,
        glyphs,
        rules,
        pieces,
        rows,
        has_lower_row,
    };
    if is_finite(&layout) {
        Ok(layout)
    } else {
        Err(Error::InvalidPointSize)
    }
}

/// Returns whether every position and size of `layout` is finite.
fn is_finite(layout: &FormulaLayout) -> bool {
    let rows = layout.rows.iter();
    let tags = rows.clone().filter_map(|row| row.tag.as_ref());
    [layout.width, layout.height, layout.depth]
        .into_iter()
        .chain(rows.flat_map(|row| [row.left, row.right, row.baseline]))
        .chain(tags.flat_map(|tag| {
            [
                tag.width,
                tag.height,
                tag.depth,
                tag.separation,
                tag.shifted_baseline,
                tag.shift,
            ]
        }))
        .chain(
            layout
                .glyphs
                .iter()
                .flat_map(|glyph| [glyph.point_size, glyph.x, glyph.y, glyph.advance]),
        )
        .chain(
            layout
                .rules
                .iter()
                .flat_map(|rule| [rule.x, rule.y, rule.width, rule.height]),
        )
        .chain(
            layout
                .pieces
                .iter()
                .flat_map(|piece| [piece.left, piece.right, piece.height, piece.depth]),
        )
        .all(f32::is_finite)
}

/// Returns the alignment that is the whole of a display formula and has a tagged row, with its
/// source, unless the formula has a tag of its own.
fn tagged_alignment(formula: &Formula) -> Option<(&Alignment, &Range<usize>)> {
    let [
        Item {
            kind: ItemKind::Atom(atom),
            range,
        },
    ] = formula.list().items.as_slice()
    else {
        return None;
    };
    match &atom.nucleus {
        Nucleus::Alignment(alignment)
            if formula.mode() == Mode::Display
                && formula.tag().is_none()
                && atom.superscript.is_none()
                && atom.subscript.is_none()
                && alignment.rows.iter().any(|row| row.tag.is_some()) =>
        {
            Some((alignment, range))
        }
        _ => None,
    }
}

/// Appends the glyphs and rules of the tag of `row`, if it has one, after the formula's `glyphs`
/// and `rules`, and returns the row, in points of `em`.
fn append_tag(
    row: TaggedRow,
    (glyphs, rules): (&mut Vec<MathGlyph>, &mut Vec<MathRule>),
    em: f64,
) -> FormulaRow {
    let depth = row.depth;
    let shift = row.shift;
    let tag = row.tag.map(|tag| {
        let shifted_baseline = shifted_baseline(depth, tag.height, em);
        let (width, height, depth) = (tag.width, tag.height, tag.depth);
        let (tag_glyphs, tag_rules) = tag.into_parts();
        let first = (glyphs.len(), rules.len());
        glyphs.extend(tag_glyphs);
        rules.extend(tag_rules);
        FormulaTag {
            glyphs: first.0..glyphs.len(),
            rules: first.1..rules.len(),
            width: narrow(width),
            height: narrow(height),
            depth: narrow(depth),
            separation: narrow(TAG_SEPARATION * em),
            shifted_baseline: narrow(shifted_baseline),
            shift: narrow(shift),
        }
    });
    FormulaRow {
        glyphs: row.glyphs,
        rules: row.rules,
        left: narrow(row.left),
        right: narrow(row.right),
        baseline: narrow(row.baseline),
        centers: row.centers,
        tag,
    }
}

/// A part of a formula's row between two places where a line can break, which
/// [`Typesetter::join_breaking`] finds, with its positions in `f64`.
#[derive(Clone, Debug, Default)]
struct BrokenPart {
    source_start: usize,
    glyphs: Range<usize>,
    rules: Range<usize>,
    /// Whether the part starts the formula, whose origin is then its left edge.
    first: bool,
    /// The x of the part's first box, or `None` before one is placed.
    left: Option<f64>,
    right: f64,
    /// The furthest x that the part's boxes, the glyphs and rules inside them, and its end
    /// reach, which can lie right of its end when a negative kern follows a box.
    reach: f64,
    /// The leftmost x of the part's boxes and the glyphs and rules inside them, or its end when
    /// it holds none, which can lie left of its first box when a negative kern moves something
    /// back, even inside a group.
    low: f64,
    height: f64,
    depth: f64,
}

impl BrokenPart {
    /// Ends the part at the end of `row`, which holds it, and starts it there when it holds no box.
    fn end(&mut self, row: &MathBox) {
        self.glyphs.end = row.glyphs.len();
        self.rules.end = row.rules.len();
        self.right = row.width;
        self.reach = self.reach.max(row.width);
        self.low = self.low.min(self.left.unwrap_or(row.width));
        self.left.get_or_insert(row.width);
    }

    /// Returns whether `next`, the part after this one, can follow it on another line.
    ///
    /// It can when it ends no further left than all it holds and nothing in it lies left of
    /// where this part's boxes, glyphs, rules and end reach, so that a break between them moves
    /// nothing across the other part. A glyph's end carries its advance narrowed to `f32`, so the
    /// comparison with glyph ends allows the error of that narrowing, while the edges that pieces
    /// keep compare exactly.
    fn can_precede(&self, next: &Self) -> bool {
        let edge = self.left.map_or(self.right, |left| self.right.max(left));
        let narrowing = (self.reach.abs() + next.low.abs()) * f64::from(f32::EPSILON);
        next.right >= next.low && next.low >= edge && next.low + narrowing >= self.reach
    }

    /// Adds the part that comes right after this one, when no line can break between them.
    fn join(&mut self, next: &Self) {
        self.glyphs.end = next.glyphs.end;
        self.rules.end = next.rules.end;
        self.right = next.right;
        self.reach = self.reach.max(next.reach);
        self.low = self.low.min(next.low);
        self.height = self.height.max(next.height);
        self.depth = self.depth.max(next.depth);
    }

    /// Returns the part as a piece, whose right edge lies no further left than its left edge even
    /// where negative space such as `\!` ends the part. A piece after the first starts at the
    /// leftmost of its boxes, glyphs and rules, so a line that starts with it drops only the space
    /// before all of them.
    fn into_piece(self) -> FormulaPiece {
        let left = self.left.unwrap_or(self.right);
        let left = if self.first { left } else { left.min(self.low) };
        FormulaPiece {
            source_start: self.source_start,
            glyphs: self.glyphs,
            rules: self.rules,
            left: narrow(left),
            right: narrow(self.right.max(left)),
            height: narrow(self.height),
            depth: narrow(self.depth),
        }
    }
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

    /// Returns the cramped form of this style.
    fn cramped(self) -> Self {
        Self {
            cramped: true,
            ..self
        }
    }
}

/// The state of typesetting one formula.
struct Typesetter<'a> {
    font: &'a MathFont,
    source: &'a str,
    point_size: f64,
    /// The length of a point in the units of the point size.
    point_length: f64,
    shaped: Vec<ShapedGlyph>,
    /// The texts that the formula shaped, for each size and feature, so a symbol that repeats
    /// shapes once.
    texts: HashMap<(MathSize, Option<Feature>), HashMap<String, ShapedText>>,
    /// How many more boxes, glyphs and rules the formula may produce before its layout passes
    /// [`MAX_ITEMS`].
    items_left: usize,
    /// The provider whose fonts set the formula's text, with the paragraph's language.
    fallback: Fallback<'a>,
    /// The indices of the text fonts among the provider's fonts.
    text_fonts: TextFonts,
    /// The typesetter that lays out each stretch of text as a paragraph, which keeps its buffers
    /// from one stretch to the next.
    paragraphs: crate::typesetter::Typesetter,
    /// The display list of the last stretch of text.
    line_groups: Vec<LineGroupContents>,
    /// The grapheme clusters of the formula's source, which the first character that the math
    /// font lacks analyzes.
    source_analysis: Option<Analysis>,
}

/// An OpenType feature that shapes a character of an accent, besides the `ssty` alternate of its
/// size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Feature {
    /// `dtls`, which gives an accented character its form without a dot, such as `i` without
    /// the dot that would sit under the accent.
    DotlessForms,
    /// `flac`, which gives an accent its flatter form over a character taller than the font's
    /// `FlattenedAccentBaseHeight`.
    FlattenedAccentForms,
}

impl Feature {
    fn tag(self) -> [u8; 4] {
        match self {
            Self::DotlessForms => *b"dtls",
            Self::FlattenedAccentForms => *b"flac",
        }
    }
}

/// A text that the math font shaped at one size, without the sources of its glyphs.
struct ShapedText {
    glyphs: Vec<TextGlyph>,
    width: f64,
    height: f64,
    depth: f64,
    /// The italic correction of the last glyph that moves the pen, so a combining mark such as
    /// the slash of `\not` leaves its base's correction.
    italic_correction: f64,
}

/// A glyph of a [`ShapedText`], placed from the text's origin.
struct TextGlyph {
    id: u16,
    cluster: usize,
    x: f64,
    y: f64,
    advance: f32,
}

/// An item of a list that [`Typesetter::pieces`] typeset and [`Typesetter::join`] puts in a row.
enum Piece<'i> {
    Atom(Class, MathBox, MathStyle, &'i Range<usize>),
    Space(f64),
    Delimiter(Delimiter<'i>),
    Error(MathBox),
}

/// A delimiter that grows with the list around it, with the classes it takes for the spacing
/// before and after it.
struct Delimiter<'i> {
    /// The delimiter, or `None` for the null delimiter `.`.
    character: Option<char>,
    before: Class,
    after: Class,
    source: &'i Range<usize>,
    style: MathStyle,
}

impl Typesetter<'_> {
    /// Typesets `formula`, and returns its box, its parts between the places where a line can
    /// break, as [`Self::join_breaking`] gives them, and its rows when it has a tag.
    fn formula(
        &mut self,
        formula: &Formula,
    ) -> Result<(MathBox, Vec<BrokenPart>, Vec<TaggedRow>), Error> {
        let style = MathStyle {
            style: match formula.mode() {
                Mode::Display => Style::Display,
                Mode::Inline => Style::Text,
            },
            cramped: false,
        };
        if let Some((alignment, source)) = tagged_alignment(formula) {
            self.produce(1)?;
            let (table, rows) = self.tagged_alignment(alignment, style)?;
            let table = Piece::Atom(Class::Ord, table, style, source);
            let (table, parts) = self.join_breaking(vec![table], false)?;
            return Ok((table, parts, rows));
        }
        let pieces = self.pieces(&formula.list().items, style)?;
        let (formula_box, parts) = self.join_breaking(pieces, formula.mode() == Mode::Inline)?;
        let Some(tag) = formula.tag() else {
            return Ok((formula_box, parts, Vec::new()));
        };
        let row = TaggedRow {
            glyphs: 0..formula_box.glyphs.len(),
            rules: 0..formula_box.rules.len(),
            right: formula_box.width.max(0.0),
            depth: formula_box.depth,
            centers: true,
            tag: Some(self.tag(tag)?),
            ..TaggedRow::default()
        };
        Ok((formula_box, parts, vec![row]))
    }

    /// Returns the font size in points of glyphs of `size`.
    fn points(&self, size: MathSize) -> f64 {
        self.point_size * self.font.scale_down(size)
    }

    /// Counts `count` more boxes, glyphs or rules against the formula's bound before they are
    /// placed.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TooLarge`] when they would pass [`MAX_ITEMS`].
    fn produce(&mut self, count: usize) -> Result<(), Error> {
        self.items_left = self.items_left.checked_sub(count).ok_or(Error::TooLarge)?;
        Ok(())
    }

    /// Returns a constant of the `MATH` table in points at the size of `style`.
    fn length(&self, constant: MathConstant, style: MathStyle) -> f64 {
        self.font.length(constant, self.points(style.size()))
    }

    /// Typesets the items of a list in `style` as one box, with TeX's spacing between its atoms.
    fn items(&mut self, items: &[Item], style: MathStyle) -> Result<MathBox, Error> {
        let pieces = self.pieces(items, style)?;
        self.join(pieces)
    }

    /// Typesets each item of a list that starts in `style`, which [`Typesetter::join`] then puts
    /// in a row.
    ///
    /// A `\middle` delimiter takes the style that the list starts in, whatever style changes come
    /// before it, as TeX's `make_left_right` sizes it.
    fn pieces<'i>(&mut self, items: &'i [Item], style: MathStyle) -> Result<Vec<Piece<'i>>, Error> {
        let enclosing = style;
        let mut style = style;
        let mut pieces = Vec::with_capacity(items.len());
        for item in items {
            self.produce(1)?;
            match &item.kind {
                ItemKind::Style(new) => {
                    style = MathStyle {
                        style: *new,
                        cramped: false,
                    };
                }
                ItemKind::Space(width) => pieces.push(Piece::Space(self.space(*width, style))),
                ItemKind::Atom(atom) => {
                    let atom_box = self.atom(atom, &item.range, style)?;
                    pieces.push(Piece::Atom(atom.class, atom_box, style, &item.range));
                }
                ItemKind::Middle(character) => pieces.push(Piece::Delimiter(Delimiter {
                    character: *character,
                    before: Class::Close,
                    after: Class::Open,
                    source: &item.range,
                    style: enclosing,
                })),
                ItemKind::Misplaced => {
                    pieces.push(Piece::Error(self.error(item.range.clone(), style)?));
                }
            }
        }
        Ok(pieces)
    }

    /// Puts typeset pieces in a row with TeX's spacing between its atoms, and grows each
    /// delimiter to the height and depth of the other pieces as rule 19 of Appendix G does.
    ///
    /// Explicit space and changes of style between two atoms do not separate them, and an item
    /// that shows its source as an error neither takes nor causes space, as rule 20 reads.
    fn join(&mut self, pieces: Vec<Piece<'_>>) -> Result<MathBox, Error> {
        Ok(self.join_breaking(pieces, false)?.0)
    }

    /// Puts typeset pieces in a row as [`Self::join`] does, and returns with the row its parts
    /// between the places where a line can break after a bin or rel atom, as
    /// [`FormulaLayout::pieces`] describes them before the checks of their source. The row is one
    /// part unless `breaking` is set.
    ///
    /// A part after a break starts at its first box, so it leaves out the space and the kerns that
    /// TeX discards after a break.
    fn join_breaking(
        &mut self,
        pieces: Vec<Piece<'_>>,
        breaking: bool,
    ) -> Result<(MathBox, Vec<BrokenPart>), Error> {
        let (height, depth) = pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Atom(_, atom_box, _, _) | Piece::Error(atom_box) => Some(atom_box),
                Piece::Space(_) | Piece::Delimiter(_) => None,
            })
            .fold((0.0_f64, 0.0_f64), |(height, depth), atom_box| {
                (height.max(atom_box.height), depth.max(atom_box.depth))
            });
        let breaks: Vec<Option<usize>> = (0..pieces.len())
            .map(|index| {
                let Piece::Atom(Class::Bin | Class::Rel, _, _, range) = &pieces[index] else {
                    return None;
                };
                let rest = &pieces[index + 1..];
                let before_rel = matches!(rest.first(), Some(Piece::Atom(Class::Rel, ..)));
                let before_box = rest.iter().any(|piece| !matches!(piece, Piece::Space(_)));
                (breaking && before_box && !before_rel).then_some(range.end)
            })
            .collect();
        let mut row = MathBox::default();
        let mut previous: Option<Class> = None;
        let mut parts = Vec::new();
        let mut part = BrokenPart {
            first: true,
            left: Some(0.0),
            reach: f64::NEG_INFINITY,
            low: f64::INFINITY,
            ..BrokenPart::default()
        };
        for (piece, after) in pieces.into_iter().zip(breaks) {
            let (piece_box, classes) = match piece {
                Piece::Space(width) => {
                    row.width += width;
                    continue;
                }
                Piece::Error(error) => (error, None),
                Piece::Atom(class, atom_box, style, _) => (atom_box, Some((class, class, style))),
                Piece::Delimiter(delimiter) => {
                    let size = self.delimiter_size(height, depth, delimiter.style);
                    let grown = self.delimiter(
                        delimiter.character,
                        size,
                        delimiter.source,
                        delimiter.style,
                    )?;
                    (
                        grown,
                        Some((delimiter.before, delimiter.after, delimiter.style)),
                    )
                }
            };
            if let Some((before, after, style)) = classes {
                if let Some(last) = previous {
                    row.width += self.mu(last.spacing(before, style.style).mu(), style);
                }
                previous = Some(after);
            }
            let x = row.width;
            part.left.get_or_insert(x);
            part.height = part.height.max(piece_box.height);
            part.depth = part.depth.max(piece_box.depth);
            row.width += piece_box.width;
            let placed = (row.glyphs.len(), row.rules.len());
            row.place(piece_box, x, 0.0);
            let (low, reach) = row.extent(placed, x);
            part.low = part.low.min(low);
            part.reach = part.reach.max(reach);
            if let Some(source_start) = after {
                part.end(&row);
                parts.push(part);
                part = BrokenPart {
                    source_start,
                    glyphs: row.glyphs.len()..row.glyphs.len(),
                    rules: row.rules.len()..row.rules.len(),
                    reach: f64::NEG_INFINITY,
                    low: f64::INFINITY,
                    ..BrokenPart::default()
                };
            }
        }
        part.end(&row);
        parts.push(part);
        Ok((row, parts))
    }

    /// Joins each part of `row` to the part before it where a line cannot break between them,
    /// because a glyph before the break shows source after it, a glyph after the break shows
    /// source before it, the part cannot follow the part before it on another line, as
    /// [`BrokenPart::can_precede`] tells, or the break does not lie between two grapheme clusters
    /// of the source. A part that takes in the part after it joins the part before it in turn
    /// when it then cannot follow that part.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Text`] when the source is too long to analyze.
    fn checked_parts(
        &mut self,
        parts: Vec<BrokenPart>,
        row: &MathBox,
    ) -> Result<Vec<BrokenPart>, Error> {
        if parts.len() < 2 {
            return Ok(parts);
        }
        let sources = || row.glyphs.iter().map(|placed| &placed.glyph.source);
        let mut highest_before = Vec::with_capacity(row.glyphs.len() + 1);
        highest_before.push(0);
        for source in sources() {
            let highest = highest_before.last().copied().unwrap_or(0);
            highest_before.push(highest.max(source.end));
        }
        let mut lowest_after = vec![usize::MAX; row.glyphs.len() + 1];
        for (index, source) in sources().enumerate().rev() {
            lowest_after[index] = lowest_after[index + 1].min(source.start);
        }
        let mut checked: Vec<BrokenPart> = Vec::with_capacity(parts.len());
        for part in parts {
            let Some(last) = checked.last_mut() else {
                checked.push(part);
                continue;
            };
            let at = part.glyphs.start;
            let start = part.source_start;
            let splits = highest_before[at] <= start
                && start <= lowest_after[at]
                && last.can_precede(&part)
                && self.is_between_graphemes(&(start..start))?;
            if splits {
                checked.push(part);
                continue;
            }
            last.join(&part);
            while let [.., before, last] = checked.as_mut_slice() {
                if before.can_precede(last) {
                    break;
                }
                before.join(last);
                checked.pop();
            }
        }
        Ok(checked)
    }

    /// Typesets an atom with its scripts, whose source `range` gives.
    fn atom(
        &mut self,
        atom: &Atom,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let has_scripts = atom.superscript.is_some() || atom.subscript.is_some();
        let above = match atom.limits {
            Limits::Limits => true,
            Limits::NoLimits => false,
            Limits::Display => atom.class == Class::Op && style.style == Style::Display,
        };
        if let Nucleus::Accent(accent) = &atom.nucleus
            && atom.is_extensible_arrow()
        {
            return self.extensible_arrow(atom, accent, range, style);
        }
        if above && has_scripts {
            let nucleus = self.nucleus(atom, range, style)?;
            let subscript = atom
                .subscript
                .as_ref()
                .map(|list| self.items(&list.items, style.subscript()))
                .transpose()?;
            let superscript = atom
                .superscript
                .as_ref()
                .map(|list| self.items(&list.items, style.superscript()))
                .transpose()?;
            return Ok(self.limits(
                nucleus,
                is_operator_character(atom),
                subscript,
                superscript,
                style,
            ));
        }
        if has_scripts
            && let Some((accent, accent_range)) = accent_nucleus(atom, range)
            && let Some(accentee) = lone_character(&accent.base)
        {
            return self.accent_with_scripts(atom, accent, accentee, accent_range, style);
        }
        let nucleus = self.nucleus(atom, range, style)?;
        self.attach_scripts(nucleus, atom, is_operator_character(atom), style)
    }

    /// Attaches the primes and scripts of `atom` to its typeset nucleus, which is an operator
    /// character when `operator` is set.
    fn attach_scripts(
        &mut self,
        nucleus: MathBox,
        atom: &Atom,
        operator: bool,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let mut nucleus = nucleus;
        let superscript = atom.superscript.as_ref().map(|list| list.items.as_slice());
        let primes = superscript.map_or(0, |items| {
            items.iter().take_while(|item| is_prime(item)).count()
        });
        let rest = superscript
            .and_then(|items| items.get(primes..))
            .filter(|items| primes == 0 || !items.is_empty());
        if operator {
            if atom.subscript.is_some() && primes == 0 {
                nucleus.width -= nucleus.italic_correction;
            } else {
                nucleus.italic_correction = 0.0;
            }
        } else if atom.subscript.is_none() || primes > 0 {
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
                    let prime_box = self.atom(prime_atom, &prime.range, style)?;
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
        let space = self.length(MathConstant::SpaceAfterScript, style);
        let scripts_width = match (&subscript, &superscript) {
            (Some(subscript), None) => subscript.width + space,
            (None, Some(superscript)) => italic_correction + superscript.width + space,
            (Some(subscript), Some(superscript)) => (subscript.width + space)
                .max(italic_correction + superscript.width + space)
                .max(0.0),
            (None, None) => 0.0,
        };
        let mut scripted = MathBox::kern(base_width + scripts_width);
        scripted.place(base, 0.0, 0.0);
        if let Some(subscript) = subscript {
            scripted.place(subscript, base_width, down);
        }
        if let Some(superscript) = superscript {
            scripted.place(superscript, base_width + italic_correction, -up);
        }
        Ok(scripted)
    }

    /// Typesets the nucleus of an atom whose source `range` gives, and whose width leaves out
    /// its italic correction.
    ///
    /// A group that holds one ord atom of one symbol without scripts is that symbol, as TeX's
    /// `math_group` makes it, so the symbol keeps its italic correction and its scripts shift as
    /// a character's do.
    fn nucleus(
        &mut self,
        atom: &Atom,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        match &atom.nucleus {
            Nucleus::Symbol(symbol) => self.symbol(*symbol, atom.class, range.clone(), style, None),
            Nucleus::List(list) => match lone_character(list) {
                Some((symbol, inner)) => {
                    self.symbol(symbol, atom.class, inner.clone(), style, None)
                }
                None => self.items(&list.items, style),
            },
            Nucleus::Operator(list) => self.operator_name(&list.items, style),
            Nucleus::Fraction(fraction) => self.fraction(fraction, range, style),
            Nucleus::Radical(radical) => self.radical(radical, range, style),
            Nucleus::Accent(accent) => self.accent(accent, range, style),
            Nucleus::Overline(list) => self.overline(list, style),
            Nucleus::Underline(list) => self.underline(list, style),
            Nucleus::Phantom(phantom) => self.phantom(phantom, style),
            Nucleus::Undefined(range) => self.error(range.clone(), style),
            Nucleus::Delimited(delimited) => self.delimited(delimited, range, style),
            Nucleus::BigDelimiter(big) => self.big_delimiter(*big, range, style),
            Nucleus::Boxed(list) => self.boxed(list),
            Nucleus::Alignment(alignment) => self.alignment(alignment, style),
            Nucleus::Text(text) => self.text_atom(text, range, style),
        }
    }

    /// Typesets a symbol as a character box, shaped with `feature` besides the `ssty` alternate
    /// of its size.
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
        feature: Option<Feature>,
    ) -> Result<MathBox, Error> {
        let mut text = String::new();
        text.push(symbol.styled_character());
        if symbol.negated {
            text.push('\u{338}');
        }
        let character = self.character(&text, source, style.size(), feature)?;
        if class != Class::Op {
            let mut character = character;
            character.is_character = true;
            return Ok(character);
        }
        let character = if style.style == Style::Display {
            let minimum = self
                .length(MathConstant::DisplayOperatorMinHeight, style)
                .max(DISPLAY_OPERATOR_GROWTH * (character.height + character.depth));
            self.grow(character, minimum, StretchAxis::Vertical, Fit::Cover, style)?
        } else {
            character
        };
        Ok(self.center_on_axis(character, style))
    }

    /// Typesets `text`, one character and any marks on it, shaped with `feature` besides the `ssty`
    /// alternate of `size`, in a box as `XeTeX`'s `char_box` makes one for a math character. A
    /// combining mark that starts the text stays where the font puts it, as `XeTeX` leaves it.
    fn character(
        &mut self,
        text: &str,
        source: Range<usize>,
        size: MathSize,
        feature: Option<Feature>,
    ) -> Result<MathBox, Error> {
        self.text(text, &[(0, source)], size, feature, false)
    }

    /// Returns the box of the glyph that the font's character map gives `character`, without
    /// shaping, as `XeTeX` reads a delimiter. A delimiter or radical sign in a script therefore
    /// keeps the glyph whose variants the `MATH` table lists rather than taking an `ssty`
    /// alternate.
    fn mapped_character(
        &mut self,
        character: char,
        source: Range<usize>,
        size: MathSize,
    ) -> Result<MathBox, Error> {
        let id = self
            .font
            .font()
            .glyph(character)
            .ok_or_else(|| Error::Unsupported(source.clone()))?;
        self.produce(1)?;
        let mut mapped = MathBox {
            glyphs: vec![PlacedGlyph {
                glyph: MathGlyph {
                    id,
                    font: GlyphFont::Math,
                    point_size: narrow(self.points(size)),
                    x: 0.0,
                    y: 0.0,
                    advance: 0.0,
                    error: false,
                    source,
                },
                x: 0.0,
                y: 0.0,
            }],
            ..MathBox::default()
        };
        self.set_glyph(&mut mapped, id, size);
        Ok(mapped)
    }

    /// Makes `glyph` at `size` the one glyph of a character box, at its origin, and gives the
    /// box the glyph's advance, ink and italic correction.
    fn set_glyph(&self, character: &mut MathBox, glyph: u16, size: MathSize) {
        let [placed] = character.glyphs.as_mut_slice() else {
            return;
        };
        let points = self.points(size);
        let ink = self.font.ink(glyph);
        let advance = self.font.points(self.font.advance(glyph), points);
        placed.glyph.id = glyph;
        placed.glyph.advance = narrow(advance);
        placed.x = 0.0;
        placed.y = 0.0;
        character.width = advance;
        character.height = self.font.points(ink.height, points);
        character.depth = self.font.points(ink.depth, points);
        character.italic_correction = self.font.points(self.font.italic_correction(glyph), points);
    }

    /// Moves a box so that the middle of its height and depth sits on the math axis.
    fn center_on_axis(&self, centered: MathBox, style: MathStyle) -> MathBox {
        let mut centered = centered;
        let shift =
            (centered.height - centered.depth) / 2.0 - self.length(MathConstant::AxisHeight, style);
        for placed in &mut centered.glyphs {
            placed.y += shift;
        }
        for rule in &mut centered.rules {
            rule.y += shift;
        }
        centered.height -= shift;
        centered.depth += shift;
        centered
    }

    /// Typesets the name of an operator, whose runs of letters shape as one text each, as TeX's
    /// ligatures and kerns join adjacent characters of one font.
    ///
    /// Only a name of symbols and thin spaces shapes this way, which is the name that the math
    /// crate's MathML writes as one `mi`. Any other name keeps the spacing of its atoms.
    fn operator_name(&mut self, items: &[Item], style: MathStyle) -> Result<MathBox, Error> {
        if !items.iter().all(|item| {
            matches!(item.kind, ItemKind::Space(width) if width == Dimension::mu(3))
                || bare_symbol(item).is_some()
        }) {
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
        let run = self.text(text, sources, style.size(), None, false)?;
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
        self.text(text, &[(0, range)], style.size(), None, true)
    }

    /// Shapes `text` with the math font at `size`, with `feature` besides the `ssty` alternate of
    /// the size, into a box whose height and depth are its ink.
    ///
    /// `sources` pairs the byte offset in `text` where each item's characters start with the
    /// item's range of the formula's source, in increasing order. Each glyph takes the ranges of
    /// every item that its cluster covers. The box's italic correction is that of its last glyph.
    ///
    /// Each stretch of clusters that the math font has no glyph for sets in the text font instead,
    /// as [`Self::fallback_text`] describes, and its glyphs take the ranges of every item that
    /// the stretch covers. The math font shapes the text on either side of it on its own.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Text`] when the text fonts cannot lay out such a stretch, and
    /// [`Error::Unsupported`] with the stretch's ranges when it holds a character that ends a
    /// line or when those ranges start or end inside a grapheme cluster of the source, as a
    /// Devanagari consonant does when a vowel sign follows it.
    fn text(
        &mut self,
        text: &str,
        sources: &[(usize, Range<usize>)],
        size: MathSize,
        feature: Option<Feature>,
        error: bool,
    ) -> Result<MathBox, Error> {
        let missing = self.missing_stretches(text, size, feature)?;
        if missing.is_empty() {
            return self.font_text(text, sources, size, feature, error);
        }
        let mut parts = Vec::with_capacity(2 * missing.len() + 1);
        let mut start = 0;
        for stretch in missing {
            if start < stretch.start {
                parts.push((start..stretch.start, false));
            }
            start = stretch.end;
            parts.push((stretch, true));
        }
        if start < text.len() {
            parts.push((start..text.len(), false));
        }
        let mut row = MathBox::default();
        let mut first = 0;
        for (range, missing) in parts {
            let part = text.get(range.clone()).unwrap_or_default();
            let part_sources = stretch_sources(sources, &range, &mut first);
            let part = if missing {
                let source = match part_sources.as_slice() {
                    [(_, first), .., (_, last)] => first.start..last.end,
                    [(_, only)] => only.clone(),
                    [] => Range::default(),
                };
                if !self.is_between_graphemes(&source)? {
                    return Err(Error::Unsupported(source));
                }
                self.fallback_text(part, &source, size, error)?
            } else {
                self.font_text(part, &part_sources, size, feature, error)?
            };
            row.italic_correction = part.italic_correction;
            row.append(part);
        }
        Ok(row)
    }

    /// Returns the stretches of `text`, in increasing order, whose clusters the math font shapes
    /// at `size` and with `feature` to the missing glyph, glyph 0, after charging the glyphs of
    /// those clusters against the formula's bound, because the formula drops them.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TooLarge`] when those glyphs pass the bound.
    fn missing_stretches(
        &mut self,
        text: &str,
        size: MathSize,
        feature: Option<Feature>,
    ) -> Result<Vec<Range<usize>>, Error> {
        let glyphs = &self.shaped_text(text, size, feature)?.glyphs;
        let mut stretches: Vec<Range<usize>> = Vec::new();
        let mut dropped = 0;
        let mut start = 0;
        while let Some(first) = glyphs.get(start) {
            let cluster = first.cluster;
            let end = glyphs[start..]
                .iter()
                .position(|glyph| glyph.cluster != cluster)
                .map_or(glyphs.len(), |offset| start + offset);
            let cluster_end = glyphs.get(end).map_or(text.len(), |glyph| glyph.cluster);
            if glyphs[start..end].iter().any(|glyph| glyph.id == 0) {
                dropped += end - start;
                match stretches.last_mut() {
                    Some(last) if last.end == cluster => last.end = cluster_end,
                    _ => stretches.push(cluster..cluster_end),
                }
            }
            start = end;
        }
        self.produce(dropped)?;
        Ok(stretches)
    }

    /// Whether `range` of the formula's source starts and ends on grapheme cluster boundaries, so
    /// a font that sets it apart from the characters beside it shows whole clusters.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Text`] when the source is too long to analyze.
    fn is_between_graphemes(&mut self, range: &Range<usize>) -> Result<bool, Error> {
        if self.source_analysis.is_none() {
            let mut analysis = Analysis::new();
            Analyzer::new()
                .analyze(self.source, None, &mut analysis)
                .map_err(|_| Error::Text(crate::typesetter::Error::TextTooLong))?;
            self.source_analysis = Some(analysis);
        }
        let Some(analysis) = &self.source_analysis else {
            return Ok(false);
        };
        Ok([range.start, range.end].into_iter().all(|offset| {
            u32::try_from(offset).is_ok_and(|offset| analysis.is_grapheme_boundary(offset))
        }))
    }

    /// Shapes `text` with the math font as [`Self::text`] does, for text whose characters the
    /// math font has glyphs for.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] with the item's range when the math font has no glyph for
    /// one of the item's characters.
    fn font_text(
        &mut self,
        text: &str,
        sources: &[(usize, Range<usize>)],
        size: MathSize,
        feature: Option<Feature>,
        error: bool,
    ) -> Result<MathBox, Error> {
        let count = self.shaped_text(text, size, feature)?.glyphs.len();
        self.produce(count)?;
        let point_size = narrow(self.points(size));
        let shaped = self.shaped_text(text, size, feature)?;
        let mut run = MathBox {
            width: shaped.width,
            height: shaped.height,
            depth: shaped.depth,
            italic_correction: shaped.italic_correction,
            ..MathBox::default()
        };
        let glyphs = &shaped.glyphs;
        let mut start = 0;
        let mut first = 0;
        while start < glyphs.len() {
            let cluster = glyphs[start].cluster;
            let end = glyphs[start..]
                .iter()
                .position(|glyph| glyph.cluster != cluster)
                .map_or(glyphs.len(), |offset| start + offset);
            let cluster_end = glyphs.get(end).map_or(text.len(), |glyph| glyph.cluster);
            while sources
                .get(first + 1)
                .is_some_and(|(offset, _)| *offset <= cluster)
            {
                first += 1;
            }
            let mut last = first;
            while sources
                .get(last + 1)
                .is_some_and(|(offset, _)| *offset < cluster_end)
            {
                last += 1;
            }
            let source = match (sources.get(first), sources.get(last)) {
                (Some((_, first)), Some((_, last))) => first.start..last.end,
                _ => Range::default(),
            };
            for glyph in &glyphs[start..end] {
                if glyph.id == 0 {
                    return Err(Error::Unsupported(source));
                }
                run.glyphs.push(PlacedGlyph {
                    glyph: MathGlyph {
                        id: glyph.id,
                        font: GlyphFont::Math,
                        point_size,
                        x: 0.0,
                        y: 0.0,
                        advance: glyph.advance,
                        error,
                        source: source.clone(),
                    },
                    x: glyph.x,
                    y: glyph.y,
                });
            }
            start = end;
        }
        Ok(run)
    }

    /// Returns `text` shaped with the math font at `size` and with `feature`, which it shapes
    /// only the first time.
    fn shaped_text(
        &mut self,
        text: &str,
        size: MathSize,
        feature: Option<Feature>,
    ) -> Result<&ShapedText, Error> {
        let key = (size, feature);
        if !self
            .texts
            .get(&key)
            .is_some_and(|texts| texts.contains_key(text))
        {
            let shaped = self.shape(text, size, feature)?;
            self.texts
                .entry(key)
                .or_default()
                .insert(text.to_owned(), shaped);
        }
        self.texts
            .get(&key)
            .and_then(|texts| texts.get(text))
            .ok_or(Error::Unsupported(Range::default()))
    }

    /// Shapes `text` with the math font at `size`, with the font's `math` script, the alternate
    /// of `ssty` that the size takes, as `XeTeX` with unicode-math does, and `feature`.
    fn shape(
        &mut self,
        text: &str,
        size: MathSize,
        feature: Option<Feature>,
    ) -> Result<ShapedText, Error> {
        let points = self.points(size);
        let alternate = match size {
            MathSize::Text => None,
            MathSize::Script => Some(1),
            MathSize::ScriptScript => Some(2),
        };
        let instance = FontInstance {
            font: self.font.font().clone(),
            point_size: narrow(points),
            tracking: 0,
            features: alternate
                .map(|value| FeatureSetting {
                    tag: *b"ssty",
                    value,
                })
                .into_iter()
                .chain(feature.map(|feature| FeatureSetting {
                    tag: feature.tag(),
                    value: 1,
                }))
                .collect(),
            matrix: FontMatrix::IDENTITY,
            enlarges_small_emoji: false,
            metrics: None,
            languages: Languages::NONE,
        };
        let properties = SegmentProperties {
            direction: WritingDirection::LeftToRight,
            script: MATH_SCRIPT,
            language: None,
            font_run_start: 0,
            style_run_start: 0,
            font_run_follows_mark: false,
            text_starts_line: false,
        };
        self.shaped.clear();
        shape::shape(
            &instance,
            text,
            0..text.len(),
            &properties,
            &mut self.shaped,
        )?;
        let mut height = f64::NEG_INFINITY;
        let mut depth = f64::NEG_INFINITY;
        let mut pen = 0.0;
        let mut glyphs = Vec::with_capacity(self.shaped.len());
        for shaped in &self.shaped {
            let ink = self.font.ink(shaped.id);
            let y = -f64::from(shaped.y_offset);
            height = height.max(self.font.points(ink.height, points) - y);
            depth = depth.max(self.font.points(ink.depth, points) + y);
            glyphs.push(TextGlyph {
                id: shaped.id,
                cluster: usize::try_from(shaped.cluster).unwrap_or(usize::MAX),
                x: pen + f64::from(shaped.x_offset),
                y,
                advance: narrow(shaped.x_advance),
            });
            pen += shaped.x_advance;
        }
        let advancing = self.shaped.iter().rfind(|shaped| shaped.x_advance != 0.0);
        let italic_correction = advancing.map_or(0.0, |shaped| {
            self.font
                .points(self.font.italic_correction(shaped.id), points)
        });
        Ok(ShapedText {
            glyphs,
            width: pen,
            height: if height.is_finite() { height } else { 0.0 },
            depth: if depth.is_finite() { depth } else { 0.0 },
            italic_correction,
        })
    }

    /// Returns the width of an explicit space in `style`.
    fn space(&self, width: Dimension, style: MathStyle) -> f64 {
        let em = self.points(style.size());
        let unit = match width.unit {
            Unit::Em => em,
            Unit::Ex => self.font.x_height(em),
            Unit::Mu => em / 18.0,
            Unit::Pt => TEX_POINT * self.point_length,
            Unit::Pc => 12.0 * TEX_POINT * self.point_length,
            Unit::In => 72.0 * self.point_length,
            Unit::Bp => self.point_length,
            Unit::Cm => 72.0 / 2.54 * self.point_length,
            Unit::Mm => 72.0 / 25.4 * self.point_length,
            Unit::Dd => DIDOT_POINT * TEX_POINT * self.point_length,
            Unit::Cc => 12.0 * DIDOT_POINT * TEX_POINT * self.point_length,
        };
        f64::from(width.scaled) / 65_536.0 * unit
    }

    /// Returns the width of `mu` math units in `style`, 18 of which make one em of its size.
    fn mu(&self, mu: u8, style: MathStyle) -> f64 {
        f64::from(mu) * self.points(style.size()) / 18.0
    }
}

/// Returns the items of `sources`, as [`Typesetter::text`] takes them, whose characters overlap
/// `stretch` of the text, with their offsets from the start of the stretch.
///
/// The search starts at the item at index `first` and moves `first` to the last item that it
/// returns, so stretches that follow each other in the text read each item about once.
fn stretch_sources(
    sources: &[(usize, Range<usize>)],
    stretch: &Range<usize>,
    first: &mut usize,
) -> Vec<(usize, Range<usize>)> {
    let mut overlapping = Vec::new();
    for (index, (offset, range)) in sources.iter().enumerate().skip(*first) {
        if *offset >= stretch.end {
            break;
        }
        let end = sources.get(index + 1).map_or(usize::MAX, |(next, _)| *next);
        if end > stretch.start {
            overlapping.push((offset.saturating_sub(stretch.start), range.clone()));
            *first = index;
        }
    }
    overlapping
}

/// Returns the style of the scripts of an atom in `style`.
fn script_style(style: Style) -> Style {
    match style {
        Style::Display | Style::Text => Style::Script,
        Style::Script | Style::ScriptScript => Style::ScriptScript,
    }
}

/// Returns whether an item is a prime without scripts, as `'` makes, crossed out or not, as the
/// math crate's MathML writer counts primes.
fn is_prime(item: &Item) -> bool {
    matches!(
        &item.kind,
        ItemKind::Atom(Atom {
            nucleus: Nucleus::Symbol(Symbol {
                character: '′' | '″' | '‴' | '⁗',
                ..
            }),
            superscript: None,
            subscript: None,
            ..
        })
    )
}

/// Returns the symbol of a list that holds one ord atom whose nucleus is a symbol without scripts,
/// with the symbol's range of the source. The atom may also be a group that holds such a list,
/// because TeX's `math_group` collapses each group as it closes, so `{{f}}` is the character `f`.
fn lone_character(list: &MathList) -> Option<(Symbol, &Range<usize>)> {
    match list.items.as_slice() {
        [
            Item {
                kind:
                    ItemKind::Atom(Atom {
                        class: Class::Ord,
                        nucleus,
                        superscript: None,
                        subscript: None,
                        ..
                    }),
                range,
            },
        ] => match nucleus {
            Nucleus::Symbol(symbol) => Some((*symbol, range)),
            Nucleus::List(list) => lone_character(list),
            _ => None,
        },
        _ => None,
    }
}

/// Returns the accent that the nucleus of an atom is, with the accent's range of the source. The
/// nucleus of an ord atom may also be a group that holds one accent without scripts, because
/// TeX's `math_group` puts such an accent in place of the ord atom as the group closes, so the
/// scripts of `{\vec{a}}^2` attach as those of `\vec{a}^2` do.
fn accent_nucleus<'a>(
    atom: &'a Atom,
    range: &'a Range<usize>,
) -> Option<(&'a Accent, &'a Range<usize>)> {
    match &atom.nucleus {
        Nucleus::Accent(accent) => Some((accent, range)),
        Nucleus::List(list) if atom.class == Class::Ord => match list.items.as_slice() {
            [
                Item {
                    kind:
                        ItemKind::Atom(
                            inner @ Atom {
                                superscript: None,
                                subscript: None,
                                ..
                            },
                        ),
                    range,
                },
            ] => accent_nucleus(inner, range),
            _ => None,
        },
        _ => None,
    }
}

/// Returns whether an atom is an op atom of one character, which `XeTeX`'s `make_op` sets for an
/// OpenType font without its italic correction after it. A subscript beside it moves left by the
/// correction instead, and a superscript over a subscript stays right of it by the correction.
fn is_operator_character(atom: &Atom) -> bool {
    atom.class == Class::Op
        && match &atom.nucleus {
            Nucleus::Symbol(_) => true,
            Nucleus::List(list) => lone_character(list).is_some(),
            _ => false,
        }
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
