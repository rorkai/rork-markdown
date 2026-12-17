//! Shaping with HarfRust, which turns a range of a paragraph's text into positioned glyphs of one
//! font instance.
//!
//! Shaping looks up each character's glyph the way [`Font::glyph`] and [`Font::variation_glyph`]
//! do, and the font's substitutions can then replace that glyph with others. HarfRust can split
//! a character before that lookup, as it splits the Thai vowel U+0E33 into U+0E4D and U+0E32, so
//! a character that the font maps can still shape to glyph 0, the missing glyph.
//!
//! Every behavior of HarfRust, HarfBuzz, Core Text and TextKit 2 that this module describes is
//! that of HarfRust 0.16.2, the HarfBuzz code that it ports, and Core Text and TextKit 2 on macOS
//! 27.0.1, observed from 2026-12-16 to 2026-12-17, apart from the placement under a font matrix,
//! which [`FontMatrix`] dates.

use std::fmt;
use std::ops::Range;
use std::str::FromStr;

use harfrust::{
    Buffer, BufferFlags, Direction, Feature, FontFuncs, GlyphId, GlyphInfo, GlyphPosition,
    Language, Script, ShapeOptions, ShaperFont, Tag,
};
use icu_normalizer::properties::{CanonicalDecompositionBorrowed, Decomposed};
use icu_properties::props::{
    DefaultIgnorableCodePoint, GeneralCategory, GeneralCategoryGroup, WhiteSpace,
};
use icu_properties::{CodePointMapData, CodePointSetData};
use read_fonts::TableProvider;

use crate::analysis::ends_line;
use crate::display_list::WritingDirection;
use crate::font::Font;

/// A font at one point size, with the feature settings and the matrix that shaping applies.
///
/// The font carries its point on the variation axes, which [`Font::with_variation`] sets. On iOS
/// that is the variation that Core Text applies, the optical size of the system font included.
#[derive(Clone, Debug)]
pub struct FontInstance {
    /// The font, at its point on the variation axes.
    pub font: Font,
    /// The size in points, which scales the glyphs and picks the tracking of the font's `trak`
    /// table. HarfRust applies that table only when the font also has a `STAT` table, as Apple's
    /// system fonts do.
    pub point_size: f32,
    /// The OpenType features that shaping sets apart from its defaults, such as `tnum` for
    /// tabular digits, as `kCTFontFeatureSettingsAttribute` holds them in their OpenType form. A
    /// later setting of a tag replaces an earlier one. As Core Text does in horizontal text,
    /// shaping ignores `falt` and most features for vertical text only, such as `vert` or `vkna`.
    pub features: Vec<FeatureSetting>,
    /// The matrix that transforms the font's glyphs, as `CTFontGetMatrix` gives it.
    pub matrix: FontMatrix,
}

impl FontInstance {
    /// Returns the font at `point_size` points, with no feature settings and the identity matrix.
    #[must_use]
    pub const fn with_point_size(font: Font, point_size: f32) -> Self {
        Self {
            font,
            point_size,
            features: Vec::new(),
            matrix: FontMatrix::IDENTITY,
        }
    }
}

/// The setting of one OpenType feature, such as `tnum` at 1 for tabular digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FeatureSetting {
    /// The feature's tag, such as `*b"tnum"`.
    pub tag: [u8; 4],
    /// The feature's value, which is 0 for off and 1 for on. For a feature with alternates, such
    /// as `salt`, it is the number of the alternate, from 1. HarfRust keeps eight bits of a
    /// feature's value, so the alternates past the 255th cannot be chosen.
    pub value: u8,
}

/// The matrix that transforms a font's glyphs, which maps a point (x, y) of a glyph to
/// (a × x + c × y, b × x + d × y), as `CGAffineTransform` does.
///
/// Shaping places glyphs with it as Core Text does, as the checks in
/// `docs/TextEngineMeasurements.md` record for the iOS 27.2 simulator on 2026-12-17. Advances and
/// offsets along the baseline scale by a, and what positioning features such as `kern`, `palt`
/// and `mark` add to them scales by a + c. A mark that they attach to a base keeps its distance
/// from the base's origin scaled by a + c, and an offset across the baseline scales by d. The
/// typesetter transforms each glyph's ink as `CTFontDrawGlyphs` draws the glyph, and it scales
/// the font's ascent, descent and line gap by the magnitude of d. A mark that starts a line moves
/// until the box that the matrix makes of its bounding box starts at the pen, as Core Text
/// measures it, so a slanted mark can move further than its outline needs.
///
/// Shaping cannot see which glyphs the font's `GPOS` or `kerx` table attaches, so it takes a
/// mark that one of them moves to be attached, and a mark attached exactly where it would sit
/// unattached keeps its place scaled by a. It also measures each attached mark from its base,
/// where Core Text measures a mark attached to an unattached mark from that mark. In two more
/// cases Core Text places slanted glyphs where shaping does not, as the checks record. In a font
/// with neither table, such as Bodoni 72 or Helvetica Neue, it keeps the center of each mark's
/// ink where it is in upright text. In a font that joins letters through cursive attachment, such
/// as Noto Nastaliq Urdu, it scales every distance within a joined word by a + c, where shaping
/// scales only what `GPOS` changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMatrix {
    /// The factor that x contributes to the new x.
    pub a: f32,
    /// The factor that x contributes to the new y.
    pub b: f32,
    /// The factor that y contributes to the new x, which slants the glyphs.
    pub c: f32,
    /// The factor that y contributes to the new y.
    pub d: f32,
}

impl FontMatrix {
    /// The matrix that leaves glyphs as they are.
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
    };

    /// Returns the point that the matrix maps (x, y) to.
    #[must_use]
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a.mul_add(x, self.c * y), self.b.mul_add(x, self.d * y))
    }

    /// Returns whether shaping supports the matrix, which needs every value to be finite, a to be
    /// positive and b to be 0.
    ///
    /// A matrix whose a is not positive would run text backward or stack its glyphs. One whose b
    /// is not 0 tilts each glyph while Core Text keeps the baseline level, and Core Text then
    /// moves a mark by where it sits along its base, which shaping does not report.
    #[must_use]
    pub fn is_supported(&self) -> bool {
        [self.a, self.c, self.d]
            .iter()
            .all(|value| value.is_finite())
            && self.a > 0.0
            && self.b == 0.0
    }
}

impl Default for FontMatrix {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// The direction, script and language of the text that one call shapes, which HarfRust calls the
/// segment properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SegmentProperties<'a> {
    /// The direction of the text, which is the direction of its bidi level.
    pub direction: WritingDirection,
    /// The script's ISO 15924 code, such as `*b"Latn"` or `*b"Arab"`. A code that HarfRust does
    /// not know, `*b"Zyyy"` for common characters included, shapes with only the features that
    /// every script gets.
    pub script: [u8; 4],
    /// The language as a BCP 47 tag, such as `"en"` or `"zh-Hans"`, or `None` when it is not
    /// known.
    pub language: Option<&'a str>,
}

/// A glyph that shaping placed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShapedGlyph {
    /// The glyph id in the font.
    pub id: u16,
    /// The start of the glyph's cluster, as a byte offset in the paragraph's text.
    pub cluster: u32,
    /// How far the glyph moves the pen, in points.
    pub x_advance: f32,
    /// How far the glyph is drawn to the right of the pen, in points.
    pub x_offset: f32,
    /// How far the glyph is drawn above the baseline, in points.
    pub y_offset: f32,
    /// Whether a line break at the start of this glyph's cluster, which is a position in the
    /// text's logical order, can shape the text on either side of it differently, so that the text
    /// must be shaped again to break there. A set flag means that the glyphs can change, not that
    /// they do.
    pub unsafe_to_break: bool,
    /// Whether a change to the text on one side of the start of this glyph's cluster can change
    /// the glyphs on the other side, which HarfRust calls unsafe to concatenate. A clear flag
    /// alone does not make it safe to join glyphs from two shapings there. As in HarfBuzz, they
    /// join safely only where the glyph at the join has a clear flag in both shapings.
    pub unsafe_to_concat: bool,
}

/// Why text cannot be shaped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The range does not lie inside the text on character boundaries, or the text is longer
    /// than a 32-bit byte offset can reach.
    InvalidRange,
    /// The point size is negative or not finite, or it scales a glyph's position past the
    /// largest `f32`.
    InvalidPointSize,
    /// The matrix is one that [`FontMatrix::is_supported`] rejects.
    InvalidMatrix,
    /// HarfRust could not shape the text with this font, such as when the font's lookups nest
    /// deeper or run longer than HarfRust allows, or give a glyph an id above 65,535, which the
    /// display list cannot hold.
    Shaping,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidRange => {
                "the range does not lie inside the text on character boundaries, or the text is \
                 4 GiB or longer"
            }
            Self::InvalidPointSize => {
                "the point size is negative or not finite, or too large for finite glyph positions"
            }
            Self::InvalidMatrix => "shaping does not support the font's matrix",
            Self::Shaping => "the text could not be shaped with this font",
        })
    }
}

impl std::error::Error for Error {}

/// Shapes the text in `range` of a paragraph's `text` with one font instance, and appends its
/// glyphs to `glyphs` in visual order.
///
/// `range` counts bytes of `text`, and it should start and end on grapheme cluster boundaries,
/// as every range in the layout does. A range that splits a cluster shapes each part on its own.
///
/// The text before and after the range is context, the way a line is shaped within its
/// paragraph, so an Arabic letter at the start of the range joins the letter before it. HarfRust
/// reads at most five characters of context on each side, as HarfBuzz does. A letter at the start
/// of the range therefore stays unjoined when five or more marks come before it, even though the
/// letter before those marks, shaped in its own range, still takes its joining form. A font with
/// an AAT `morx` table is shaped without context, as HarfBuzz shapes it, so in such a font that
/// letter stays unjoined.
///
/// The range's glyphs match the whole text's glyphs when each end of the range is an end of
/// `text` or the start of a cluster in the whole text's glyphs that is not
/// [unsafe to break](ShapedGlyph::unsafe_to_break), except where HarfRust leaves unmarked a
/// boundary that a rule of the font crosses. As in HarfBuzz, that happens to a rule that looks
/// past the five characters of context, such as the form of a Syriac alaph after a dalath and five
/// marks, and to a rule that spans more than 255 glyphs, such as Arabic joining across hundreds of
/// marks. It also happens to the dotted circle that HarfRust adds inside a sequence that Unicode
/// forbids, such as र् before इ with a zero-width space between them. HarfBuzz marks that circle
/// and the इ unsafe to break, but HarfRust does not, and Core Text adds no circle. HarfRust
/// reverses a run whose direction is not its script's own, such as Arabic under a left-to-right
/// override, but not the run's context, so the text before the run acts as the text after it.
///
/// Shaping leaves out two things that HarfBuzz does and Core Text does not. It adds no dotted
/// circle before a mark just because the mark starts the paragraph, and it leaves the digits
/// around a fraction slash, U+2044, as they are. A script's own rules can still add a dotted
/// circle, as they do before a Devanagari vowel sign that follows no consonant, where Core Text
/// adds one too.
///
/// Instead, as Core Text and TextKit 2 do, a nonspacing or enclosing mark that starts a line
/// moves right with its cluster until its ink starts at the pen, and the cluster's advance grows
/// by how far the mark's ink reaches left of the cluster's start, less the advances of the
/// cluster's glyphs after it. A spacing mark, such as the Tibetan visarga in Kokonor, keeps its
/// advance after the moved mark instead, so a cluster that holds one grows by the whole reach. A mark starts a line when it starts `range` and comes at the start of
/// `text` or right after a character that ends a line, such as a line feed or U+2028. An acute
/// accent before `a` in Arial at 17 points thus takes 3.15 points, and the line is 12.61 points
/// wide. The ink that counts is that of the first mark in the text, even when shaping puts another
/// mark of the cluster first or attaches this mark to another, which moves the cluster but does
/// not widen it. When shaping decomposes the mark, as it does U+0340 before another mark, the
/// cluster moves until the decomposed glyph's ink starts at the pen, and the advance grows by the
/// ink of the glyph that the font maps the mark to, which Core Text draws. A mark whose ink starts
/// at or right of its origin does not move.
///
/// In a range of Thai, Lao, Khmer or one of the nine Indic scripts from Devanagari to Malayalam,
/// no mark moves whatever its own script, as in Core Text. In a right-to-left range, a mark moves
/// only when a character other than whitespace, an invisible character or another mark follows it
/// within 255 characters and before the next character that ends a line, as TextKit 2 leaves a
/// right-to-left line that holds only a mark zero points wide. TextKit 2 also ends that search at
/// a soft line break, so a mark whose line wraps before the text after it keeps its overhang in
/// the layout only. A mark that the font's substitutions replace or that the script's rules give
/// a dotted circle as a base does not move either, and neither does a mark whose cluster holds
/// visible text or the font's missing glyph, which would move into the text after it.
///
/// Core Text decides some cases by the fonts around the mark, which `shape` does not see. It moves
/// a mark before Thai text in another font and keeps a mark in place right after U+2028 when the
/// font changes there, and the layout does the opposite in both cases. After U+2028 and text in
/// another script, Core Text keeps some marks in place in Tahoma, such as U+0488 after Latin text
/// or U+0591 after Arabic text, and moves them in Arial, while the layout moves them in both. The
/// font's tables do not decide it, as Core Text keeps those marks in place in Arial too when the
/// font is created from the file's data rather than by name.
///
/// Core Text keeps marks without a base in the order of the text, while shaping sorts them by
/// combining class. Al Bayan thus forms no ligature of kasratan and shadda when sorting puts
/// fathatan between them, and the kasratan moves where Core Text's ligature stays. Shaping also
/// keeps an advance that Core Text drops for some marks, such as the cedilla in Cochin, so such a
/// mark that starts a line takes its overhang on top of that advance, and such a mark after it in
/// the cluster, such as U+0301 after U+0323, moves into the text after the cluster. Core Text also
/// places each later mark of the cluster by rules of its own, centering U+0323 under U+0301 but
/// putting U+0301 after U+0323, while the layout moves those marks with the first. Unlike in Core
/// Text, a mark after an invisible character such as a zero-width space at the start of a line does
/// not move.
///
/// The glyphs of a cluster that starts the range with a nonspacing or enclosing mark are always
/// [unsafe to concatenate](ShapedGlyph::unsafe_to_concat), because the text before the range
/// decides where they go. When such a mark starts a right-to-left line, so are the glyphs of
/// `range` after it up to and including the character that decides whether it moves.
///
/// Each glyph's cluster counts bytes from the start of `text`, not of `range`. An empty range
/// appends nothing, and so can a range of characters that HarfRust hides, such as a zero-width
/// non-joiner in a font without a space glyph.
///
/// # Errors
///
/// Returns [`Error::InvalidRange`] when `range` does not lie inside `text` on character
/// boundaries or `text` is 4 GiB or longer, and [`Error::InvalidPointSize`] when the point size is
/// negative or not finite, or so large that a glyph's position is not finite. Returns
/// [`Error::InvalidMatrix`] when shaping does not support the font's matrix, and
/// [`Error::Shaping`] when HarfRust cannot shape the text with the font, such as when the font's
/// lookups go past HarfRust's limits. `glyphs` is unchanged after an error.
///
/// # Examples
///
/// A font with only a character map shapes each character to its glyph and gives it half an
/// em, because the font has no widths.
///
/// ```
/// use rork_markdown_layout::display_list::WritingDirection;
/// use rork_markdown_layout::font::{Font, TableData};
/// use rork_markdown_layout::shape::{FontInstance, SegmentProperties, shape};
///
/// let cmap = TableData::from_owner(vec![0_u8, 0, 0, 0]);
/// let font = Font::from_tables(move |tag| (&tag == b"cmap").then(|| cmap.clone()))?;
/// let instance = FontInstance::with_point_size(font, 20.0);
/// let properties = SegmentProperties {
///     direction: WritingDirection::LeftToRight,
///     script: *b"Latn",
///     language: Some("en"),
/// };
/// let mut glyphs = Vec::new();
/// shape(&instance, "an apple", 3..8, &properties, &mut glyphs)?;
/// assert_eq!(glyphs.len(), 5);
/// assert_eq!(glyphs[0].cluster, 3);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn shape(
    instance: &FontInstance,
    text: &str,
    range: Range<usize>,
    properties: &SegmentProperties<'_>,
    glyphs: &mut Vec<ShapedGlyph>,
) -> Result<(), Error> {
    let shaped = text.get(range.clone()).ok_or(Error::InvalidRange)?;
    u32::try_from(text.len()).map_err(|_| Error::InvalidRange)?;
    if !instance.point_size.is_finite() || instance.point_size < 0.0 {
        return Err(Error::InvalidPointSize);
    }
    let matrix = instance.matrix;
    if !matrix.is_supported() {
        return Err(Error::InvalidMatrix);
    }
    let script = Script::from_iso15924_tag(Tag::new(&properties.script)).unwrap_or(Script::UNKNOWN);
    if shaped.is_empty() {
        return Ok(());
    }

    let character_map = CharacterMap(&instance.font);
    let units_per_em = instance.font.model().units_per_em().max(1);
    let font = ShaperFont::new(instance.font.model())
        .with_font_funcs(Some(&character_map))
        .with_scale(i32::from(units_per_em) * SUBUNITS);
    let mut features: Vec<Feature> = [b"frac", b"numr", b"dnom"]
        .map(|tag| Feature::new(Tag::new(tag), 0, ..))
        .into_iter()
        .chain(
            instance
                .features
                .iter()
                .filter(|setting| !IGNORED_FEATURES.contains(&setting.tag))
                .map(|setting| Feature::new(Tag::new(&setting.tag), u32::from(setting.value), ..)),
        )
        .collect();
    let input = Input {
        text,
        range,
        properties,
        script,
    };
    let shaped = shape_buffer(&font, &input, instance.point_size, &features)?;
    let unpositioned = if matrix.c == 0.0 {
        None
    } else {
        let font = ShaperFont::new(
            instance
                .font
                .unpositioned()
                .unwrap_or_else(|| instance.font.model()),
        )
        .with_font_funcs(Some(&character_map))
        .with_scale(i32::from(units_per_em) * SUBUNITS);
        features.push(Feature::new(Tag::new(b"kern"), 0, ..));
        Some(shape_buffer(&font, &input, instance.point_size, &features)?).filter(|unpositioned| {
            unpositioned.glyph_infos().len() == shaped.glyph_infos().len()
                && unpositioned
                    .glyph_infos()
                    .iter()
                    .zip(shaped.glyph_infos())
                    .all(|(plain, shaped)| plain.glyph_id == shaped.glyph_id)
        })
    };
    let start = glyphs.len();
    let placement = Placement {
        matrix,
        scale: instance.point_size / f32::from(units_per_em),
        direction: properties.direction,
    };
    let appended = placement.place(&shaped, unpositioned.as_ref(), glyphs);
    if appended.is_err() {
        glyphs.truncate(start);
        return appended;
    }
    mark_leading_cluster(
        instance,
        text,
        input.range,
        properties.direction,
        keeps_leading_marks(script),
        glyphs,
        start,
    )
}

/// The features that Core Text ignores in horizontal text even when a setting turns them on, which
/// are `falt` and the features for vertical text only apart from `vchw` and `vrtr`, as the checks
/// in `docs/TextEngineMeasurements.md` record for the iOS 27.2 simulator on 2026-12-17.
const IGNORED_FEATURES: [[u8; 4]; 8] = [
    *b"falt", *b"valt", *b"vert", *b"vhal", *b"vkna", *b"vkrn", *b"vpal", *b"vrt2",
];

/// The text that one call to [`shape`] shapes, with what HarfRust needs to know about it.
struct Input<'a> {
    text: &'a str,
    range: Range<usize>,
    properties: &'a SegmentProperties<'a>,
    script: Script,
}

/// Shapes `input` with `font` at `point_size` points and with `features`, and returns the buffer
/// that holds the glyphs.
///
/// # Errors
///
/// [`Error::InvalidRange`] when an offset in the text does not fit in 32 bits, and
/// [`Error::Shaping`] when HarfRust cannot shape the text.
fn shape_buffer(
    font: &ShaperFont<'_, '_>,
    input: &Input<'_>,
    point_size: f32,
    features: &[Feature],
) -> Result<Buffer, Error> {
    let Input {
        text,
        range,
        properties,
        script,
    } = input;
    let base = u32::try_from(range.start).map_err(|_| Error::InvalidRange)?;
    let mut buffer = Buffer::new();
    for (offset, character) in text[range.clone()].char_indices() {
        let offset = u32::try_from(offset).map_err(|_| Error::InvalidRange)?;
        buffer.push(u32::from(character), base + offset);
    }
    buffer.set_pre_context(&text[..range.start]);
    buffer.set_post_context(&text[range.end..]);
    buffer.set_direction(match properties.direction {
        WritingDirection::LeftToRight => Direction::LeftToRight,
        WritingDirection::RightToLeft => Direction::RightToLeft,
    });
    buffer.set_script(Some(*script));
    buffer.set_language(
        properties
            .language
            .and_then(|tag| Language::from_str(tag).ok()),
    );
    buffer.set_flags(BufferFlags::PRODUCE_UNSAFE_TO_CONCAT);
    let options = ShapeOptions::new()
        .point_size(Some(point_size))
        .features(features);
    harfrust::shape(font, &mut buffer, options).map_err(|_| Error::Shaping)?;
    if !buffer.allocation_successful() {
        return Err(Error::Shaping);
    }
    Ok(buffer)
}

/// How [`shape`] turns HarfRust's positions into points after the font's matrix.
struct Placement {
    matrix: FontMatrix,
    /// Points to a font unit.
    scale: f32,
    direction: WritingDirection,
}

impl Placement {
    /// Appends the glyphs of `shaped` to `glyphs`, from their positions with every feature and,
    /// in `unpositioned`, without what the font's `GPOS` and `kerx` tables add and with kerning
    /// off.
    ///
    /// As Core Text places glyphs, an advance and an offset along the baseline scale by a, and
    /// what those tables and kerning add to them scales by a + c. A mark that one of the tables
    /// attaches to a base in its cluster keeps its distance from the base's origin scaled by
    /// a + c. An offset
    /// across the baseline scales by d. `unpositioned` is `None` when the matrix does not slant,
    /// or when its glyphs differ, and then every position scales by a.
    ///
    /// # Errors
    ///
    /// [`Error::Shaping`] when a glyph's id does not fit in 16 bits, and
    /// [`Error::InvalidPointSize`] when an advance or an offset is not finite. `glyphs` can hold
    /// some of the glyphs after an error.
    fn place(
        &self,
        shaped: &Buffer,
        unpositioned: Option<&Buffer>,
        glyphs: &mut Vec<ShapedGlyph>,
    ) -> Result<(), Error> {
        let FontMatrix { a, c, d, .. } = self.matrix;
        let infos = shaped.glyph_infos();
        let positions = shaped.glyph_positions();
        let plain = unpositioned.map_or(positions, Buffer::glyph_positions);
        let start = glyphs.len();
        for ((info, position), plain) in infos.iter().zip(positions).zip(plain) {
            let advance = self.points(position.x_advance);
            let plain_advance = self.points(plain.x_advance);
            let x = self.points(position.x_offset);
            let plain_x = self.points(plain.x_offset);
            glyphs.push(ShapedGlyph {
                id: u16::try_from(info.glyph_id).map_err(|_| Error::Shaping)?,
                cluster: info.cluster,
                x_advance: a.mul_add(plain_advance, (a + c) * (advance - plain_advance)),
                x_offset: a.mul_add(plain_x, (a + c) * (x - plain_x)),
                y_offset: d * self.points(position.y_offset),
                unsafe_to_break: info.unsafe_to_break(),
                unsafe_to_concat: info.unsafe_to_concat(),
            });
        }
        let placed = &mut glyphs[start..];
        if unpositioned.is_some() && self.direction == WritingDirection::LeftToRight {
            self.attach_marks(infos, positions, plain, placed);
        }
        let finite = placed.iter().all(|glyph| {
            glyph.x_advance.is_finite() && glyph.x_offset.is_finite() && glyph.y_offset.is_finite()
        });
        if finite {
            Ok(())
        } else {
            Err(Error::InvalidPointSize)
        }
    }

    /// Moves each mark that positioning attached to a base in its cluster to the base's origin
    /// plus the mark's distance from it, scaled by a + c, in left-to-right text.
    ///
    /// A mark's base is the nearest glyph before it in its cluster that has an advance without
    /// positioning. The distances add up only the advances between the base and the mark, so the
    /// text before the cluster does not change them. Right-to-left text needs no move, because a
    /// mark there comes before its base and starts at the base's origin.
    fn attach_marks(
        &self,
        infos: &[GlyphInfo],
        positions: &[GlyphPosition],
        plain: &[GlyphPosition],
        placed: &mut [ShapedGlyph],
    ) {
        let slant = self.matrix.a + self.matrix.c;
        let mut base: Option<(usize, i32, f32)> = None;
        for index in 0..placed.len() {
            let (position, plain) = (&positions[index], &plain[index]);
            if base.is_some_and(|(start, ..)| infos[start].cluster != infos[index].cluster) {
                base = None;
            }
            if plain.x_advance != 0 {
                base = Some((index, position.x_advance, placed[index].x_advance));
                continue;
            }
            let Some((start, pen, placed_pen)) = base.as_mut() else {
                continue;
            };
            if position.x_offset != plain.x_offset || position.y_offset != plain.y_offset {
                let distance = pen
                    .saturating_add(position.x_offset)
                    .saturating_sub(positions[*start].x_offset);
                placed[index].x_offset =
                    slant.mul_add(self.points(distance), placed[*start].x_offset) - *placed_pen;
            }
            *pen = pen.saturating_add(position.x_advance);
            *placed_pen += placed[index].x_advance;
        }
    }

    /// Converts a distance in subunits, [`SUBUNITS`] to a font unit, to points.
    fn points(&self, subunits: i32) -> f32 {
        points(subunits, self.scale)
    }
}

/// Whether Core Text keeps a mark that starts a line in place when the mark is shaped with text
/// of `script` after it.
///
/// These are the scripts where Core Text and TextKit 2 were seen to keep such a mark in place.
fn keeps_leading_marks(script: Script) -> bool {
    matches!(
        script,
        Script::DEVANAGARI
            | Script::BENGALI
            | Script::GURMUKHI
            | Script::GUJARATI
            | Script::ORIYA
            | Script::TAMIL
            | Script::TELUGU
            | Script::KANNADA
            | Script::MALAYALAM
            | Script::THAI
            | Script::LAO
            | Script::KHMER
    )
}

/// Marks the glyphs of the cluster at the start of `range`, which shaping appended to `glyphs`
/// from `start`, as unsafe to concatenate when the range starts with a mark, and moves them as
/// [`place_leading_mark`] describes when that mark starts a line and `keeps` is not set. In a
/// right-to-left range, they move only when [`visible_text_follows`] the mark, and the glyphs up
/// to the character that decides it are unsafe to concatenate too.
fn mark_leading_cluster(
    instance: &FontInstance,
    text: &str,
    range: Range<usize>,
    direction: WritingDirection,
    keeps: bool,
    glyphs: &mut Vec<ShapedGlyph>,
    start: usize,
) -> Result<(), Error> {
    let base = range.start;
    let Some(mark) = text[base..].chars().next().filter(|&first| {
        matches!(
            CodePointMapData::<GeneralCategory>::new().get(first),
            GeneralCategory::NonspacingMark | GeneralCategory::EnclosingMark
        )
    }) else {
        return Ok(());
    };
    let starts_line = text[..base]
        .chars()
        .next_back()
        .is_none_or(|before| ends_line(before, Some(mark)));
    let cluster_start = u32::try_from(base).map_err(|_| Error::InvalidRange)?;
    let leading = &mut glyphs[start..];
    let end = leading
        .iter()
        .map(|glyph| glyph.cluster)
        .filter(|&cluster| cluster > cluster_start)
        .min()
        .map_or(range.end, |next| next as usize);
    let first = leading
        .iter()
        .position(|glyph| glyph.cluster == cluster_start);
    let count = first.map_or(0, |first| {
        leading[first..]
            .iter()
            .take_while(|glyph| glyph.cluster == cluster_start)
            .count()
    });
    let moves = starts_line
        && !keeps
        && match direction {
            WritingDirection::LeftToRight => true,
            WritingDirection::RightToLeft => {
                let (follows, decided_by) = visible_text_follows(text, base + mark.len_utf8());
                let decided_by = u32::try_from(decided_by).unwrap_or(u32::MAX);
                for glyph in leading.iter_mut() {
                    if glyph.cluster <= decided_by {
                        glyph.unsafe_to_concat = true;
                    }
                }
                follows
            }
        };
    let cluster = &mut leading[first.unwrap_or(0)..][..count];
    for glyph in cluster.iter_mut() {
        glyph.unsafe_to_concat = true;
    }
    if moves {
        place_leading_mark(instance, cluster, &text[base..end], direction);
    }
    if cluster
        .iter()
        .any(|glyph| !(glyph.x_advance.is_finite() && glyph.x_offset.is_finite()))
    {
        glyphs.truncate(start);
        return Err(Error::InvalidPointSize);
    }
    Ok(())
}

/// How many characters after a mark that starts a right-to-left line [`visible_text_follows`]
/// reads at most, so that shaping a range costs no more than its own length.
const VISIBLE_TEXT_REACH: usize = 255;

/// Returns whether visible text starts at or after byte `offset` of `text`, within
/// [`VISIBLE_TEXT_REACH`] characters and before a mandatory line break, with the offset of the last
/// character read to decide it.
///
/// Visible text is any character that [`is_visible`] accepts.
fn visible_text_follows(text: &str, offset: usize) -> (bool, usize) {
    let mut last = offset;
    let mut characters = text[offset..].char_indices().peekable();
    for _ in 0..VISIBLE_TEXT_REACH {
        let Some((index, character)) = characters.next() else {
            break;
        };
        last = offset + index;
        if ends_line(character, characters.peek().map(|&(_, next)| next)) {
            return (false, last);
        }
        if is_visible(character) {
            return (true, last);
        }
    }
    (false, last)
}

/// Returns whether `character` is anything other than whitespace, a default ignorable character,
/// a control character or a mark.
fn is_visible(character: char) -> bool {
    let category = CodePointMapData::<GeneralCategory>::new().get(character);
    !(CodePointSetData::new::<WhiteSpace>().contains(character)
        || CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
        || category == GeneralCategory::Control
        || GeneralCategoryGroup::Mark.contains(category))
}

/// Moves the glyphs of `cluster`, which are in visual order, right until the ink of the first
/// mark's glyph starts at the pen, and adds to the advance of the cluster's last glyph how far the
/// ink of the glyph that the font maps the mark to would reach left of the cluster's start without
/// the offset that shaping gave the glyph.
///
/// The distance that the glyphs move counts that offset, such as from attaching the glyph to
/// another mark, and the advances of the glyphs before it. The advance grows only by the part of
/// that reach that the advances of the cluster's glyphs after it leave, as Core Text and TextKit 2
/// measure it, unless `source` holds a spacing mark, whose advance Core Text keeps after the moved
/// mark.
///
/// The mark is the first character of `source`, the cluster's text. Shaping can put the cluster's
/// marks in another order than the text's, so the glyph of the mark is looked for in the cluster,
/// and the first one in logical order counts. Shaping can also decompose the mark, so the glyph
/// looked for is the first that [`nominal_glyphs`] gives it. Core Text draws the glyph that the
/// font maps the mark to instead, so the advance follows that glyph's ink. Nothing moves when the
/// cluster holds a different number of such glyphs than [`nominal_glyphs`] gives `source`, as
/// when the font's substitutions replaced the mark and the first such glyph left comes from a
/// later copy.
/// Nothing moves either when the cluster holds a dotted circle that the script's rules added as a
/// base for the mark, the font's missing glyph, or visible text, as when shaping a run of
/// right-to-left script in the other direction put the mark after the next character and merged
/// their clusters.
fn place_leading_mark(
    instance: &FontInstance,
    cluster: &mut [ShapedGlyph],
    source: &str,
    direction: WritingDirection,
) {
    let glyphs = nominal_glyphs(&instance.font, source);
    let (Some(mark), Some(&id)) = (
        source.chars().next(),
        glyphs.first().and_then(|first| first.first()),
    ) else {
        return;
    };
    let ink = instance.font.glyph(mark).unwrap_or(id);
    let dotted_circle = instance.font.glyph('\u{25CC}');
    if cluster
        .iter()
        .any(|glyph| glyph.id == 0 || Some(glyph.id) == dotted_circle)
        || source.chars().any(is_visible)
    {
        return;
    }
    let mapped = glyphs
        .iter()
        .flatten()
        .filter(|&&glyph| glyph == id)
        .count();
    if cluster.iter().filter(|glyph| glyph.id == id).count() != mapped {
        return;
    }
    let found = match direction {
        WritingDirection::LeftToRight => cluster.iter().position(|glyph| glyph.id == id),
        WritingDirection::RightToLeft => cluster.iter().rposition(|glyph| glyph.id == id),
    };
    let Some(index) = found else {
        return;
    };
    let pen: f32 = cluster[..index].iter().map(|glyph| glyph.x_advance).sum();
    if let Some(drawn) = overhang(instance, id) {
        let shift = (drawn - pen - cluster[index].x_offset).max(0.0);
        for glyph in cluster.iter_mut() {
            glyph.x_offset += shift;
        }
    }
    if let Some(measured) = overhang(instance, ink) {
        let spacing = source.chars().any(|character| {
            CodePointMapData::<GeneralCategory>::new().get(character)
                == GeneralCategory::SpacingMark
        });
        let after: f32 = if spacing {
            0.0
        } else {
            cluster[index + 1..]
                .iter()
                .map(|glyph| glyph.x_advance)
                .sum()
        };
        if let Some(last) = cluster.last_mut() {
            last.x_advance += (measured - pen - after).max(0.0);
        }
    }
}

/// Returns how far, in points, the ink of `glyph` reaches left of its origin where Core Text draws
/// it, or `None` when it reaches no further left than the origin.
///
/// Under the instance's matrix, the ink is the box around the four corners of the glyph's bounding
/// box after the matrix, as `CTFontGetBoundingRectsForGlyphs` gives it, not the bounds of the
/// transformed outline.
///
/// read-fonts moves a TrueType outline so that it starts at the side bearing in `hmtx`, as
/// HarfBuzz does, while Core Text draws the outline's points where they are. In Skia on macOS
/// 27.0.1 (2026-12-17), the side bearing of the acute accent is 901 units left of its origin, and
/// its outline starts 241 units right of it.
fn overhang(instance: &FontInstance, glyph: u16) -> Option<f32> {
    let model = instance.font.model();
    let id = GlyphId::from(glyph);
    let extents = model
        .glyph_metrics()
        .extents(id)
        .filter(|extents| extents.width > 0.0)?;
    let tables = model.tables();
    let moved = tables
        .glyf()
        .ok()
        .zip(tables.loca(None).ok())
        .zip(tables.hmtx().ok())
        .and_then(|((glyf, loca), hmtx)| {
            let outline = loca.get_glyf(id, &glyf).ok().flatten()?;
            Some(f32::from(outline.x_min()) - f32::from(hmtx.side_bearing(id)?))
        })
        .unwrap_or(0.0);
    let FontMatrix { a, c, .. } = instance.matrix;
    let bottom = extents.y_bearing - extents.height;
    let left = a.mul_add(
        extents.x_bearing + moved,
        (c * bottom).min(c * extents.y_bearing),
    );
    let scale = instance.point_size / f32::from(model.units_per_em().max(1));
    Some(-left * scale).filter(|&overhang| overhang > 0.0)
}

/// Returns the glyphs that shaping starts from for each character of `source`, the text of a
/// cluster at the start of a range.
///
/// HarfRust's normalization keeps a character that the font maps unless a mark follows it or it
/// belongs to the marks that follow such a character. There it takes the canonical decomposition
/// whenever the font maps every part of it, so U+0341 before another mark becomes U+0301 even in a
/// font that maps both. It keeps every character of such a run as it is when the run holds a
/// variation selector.
fn nominal_glyphs(font: &Font, source: &str) -> Vec<Vec<u16>> {
    let is_mark = |character: char| {
        GeneralCategoryGroup::Mark
            .contains(CodePointMapData::<GeneralCategory>::new().get(character))
    };
    let characters: Vec<char> = source.chars().collect();
    let mut glyphs = Vec::with_capacity(characters.len());
    let mut start = 0;
    while let Some(rest) = characters.get(start + 1..) {
        let end = start + 1 + rest.iter().take_while(|&&next| is_mark(next)).count();
        let run = &characters[start..end];
        let selected = run.iter().any(
            |&character| matches!(u32::from(character), 0xFE00..=0xFE0F | 0xE_0100..=0xE_01EF),
        );
        for &character in run {
            glyphs.push(if selected {
                font.glyph(character).into_iter().collect()
            } else {
                character_glyphs(font, character, run.len() > 1)
            });
        }
        start = end;
    }
    glyphs
}

/// Returns the glyphs that shaping starts from for `character`, decomposing it first when
/// `decomposing`, as [`nominal_glyphs`] describes.
fn character_glyphs(font: &Font, character: char, decomposing: bool) -> Vec<u16> {
    if !decomposing && let Some(glyph) = font.glyph(character) {
        return vec![glyph];
    }
    let decomposed = match CanonicalDecompositionBorrowed::new().decompose(character) {
        Decomposed::Default => Vec::new(),
        Decomposed::Singleton(single) => character_glyphs(font, single, decomposing),
        Decomposed::Expansion(first, second) => match font.glyph(second) {
            Some(last) => {
                let mut glyphs = character_glyphs(font, first, decomposing);
                if !glyphs.is_empty() {
                    glyphs.push(last);
                }
                glyphs
            }
            None => Vec::new(),
        },
    };
    if decomposed.is_empty() {
        font.glyph(character).into_iter().collect()
    } else {
        decomposed
    }
}

/// The parts of a font unit that HarfRust's positions count, so that the fractional advances of
/// a variable font are not rounded to whole font units.
const SUBUNITS: i32 = 256;

/// Converts a distance in subunits, [`SUBUNITS`] to a font unit, to points, with `scale` points
/// to a font unit.
#[expect(
    clippy::cast_precision_loss,
    reason = "an advance or offset of up to 65,535 font units stays below 2^24 subunits, where f32 \
              is exact"
)]
fn points(subunits: i32, scale: f32) -> f32 {
    subunits as f32 / SUBUNITS as f32 * scale
}

/// The character map that shaping reads, which is the one that [`Font::glyph`] reads.
struct CharacterMap<'a>(&'a Font);

impl FontFuncs for CharacterMap<'_> {
    fn nominal_glyph(&self, _: &ShaperFont<'_, '_>, character: u32) -> Option<GlyphId> {
        let glyph = self.0.glyph(char::from_u32(character)?)?;
        Some(GlyphId::from(glyph))
    }

    fn variation_glyph(
        &self,
        _: &ShaperFont<'_, '_>,
        character: u32,
        selector: u32,
    ) -> Option<GlyphId> {
        let glyph = self
            .0
            .variation_glyph(char::from_u32(character)?, char::from_u32(selector)?)?;
        Some(GlyphId::from(glyph))
    }
}
