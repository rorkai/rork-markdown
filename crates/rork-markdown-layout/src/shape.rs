//! Shaping with HarfRust, which turns a range of a paragraph's text into positioned glyphs of one
//! font instance.
//!
//! Shaping looks up each character's glyph the way [`Font::glyph`] and [`Font::variation_glyph`]
//! do, and the font's substitutions can then replace that glyph with others. HarfRust can split
//! a character before that lookup, as it splits the Thai vowel U+0E33 into U+0E4D and U+0E32, so
//! a character that the font maps can still shape to glyph 0, the missing glyph.
//!
//! Every behavior of HarfRust, HarfBuzz and Core Text that this module describes is that of
//! HarfRust 0.16.2, the HarfBuzz code that it ports and Core Text on macOS 27.0.1, observed on
//! 2026-12-16, apart from the placement under a font matrix, which [`FontMatrix`] dates.

use std::fmt;
use std::ops::Range;
use std::str::FromStr;

use harfrust::{
    Buffer, BufferFlags, Direction, Feature, FontFuncs, GlyphId, GlyphInfo, GlyphPosition,
    Language, Script, ShapeOptions, ShaperFont, Tag,
};
use read_fonts::TableProvider;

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
    /// later setting of a tag replaces an earlier one. Shaping lays text out horizontally, so as
    /// Core Text does, it ignores a feature for vertical text only, such as `vert` or `vkna`.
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
/// the font's ascent, descent and line gap by the magnitude of d.
///
/// Core Text moves the marks of a slanted font differently in fonts with a `morx` table, such as
/// Helvetica Neue and Arial Hebrew, as the checks record, so in such a font a mark can sit apart
/// from where Core Text puts it.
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
/// marks. It also happens to a glyph that a `morx` table adds because of the text before it, such
/// as the dotted circle that Kohinoor Devanagari adds after a virama and a zero-width space, where
/// Core Text adds none. HarfRust reverses a run whose direction is not its script's own, such as
/// Arabic under a left-to-right override, but not the run's context, so the text before the run
/// acts as the text after it.
///
/// Shaping leaves out two things that HarfBuzz does and Core Text does not. It adds no dotted
/// circle before a mark just because the mark starts the paragraph, and it leaves the digits
/// around a fraction slash, U+2044, as they are. A script's own rules can still add a dotted
/// circle, as they do before a Devanagari vowel sign that follows no consonant, where Core Text
/// adds one too.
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
                .filter(|setting| !VERTICAL_FEATURES.contains(&setting.tag))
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
        features.extend(
            positioning_features(&instance.font)
                .into_iter()
                .map(|tag| Feature::new(tag, 0, ..)),
        );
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
    }
    appended
}

/// The features that the OpenType registry defines for vertical text only, which shaping leaves
/// out because it lays text out horizontally.
const VERTICAL_FEATURES: [[u8; 4]; 8] = [
    *b"valt", *b"vert", *b"vhal", *b"vkna", *b"vkrn", *b"vpal", *b"vrt2", *b"vrtr",
];

/// Returns the tags of the features that only position glyphs, which are `kern` and each feature
/// of the font's `GPOS` table that its `GSUB` table does not also hold.
///
/// Turning off a feature that also substitutes glyphs could change the glyphs of the whole run,
/// and then no position would be measured without positioning.
fn positioning_features(font: &Font) -> Vec<Tag> {
    let tables = font.model().tables();
    let substituting: Vec<Tag> = tables
        .gsub()
        .and_then(|gsub| gsub.feature_list())
        .map_or_default(|list| {
            list.feature_records()
                .iter()
                .map(|record| Tag::from_be_bytes(record.feature_tag().to_be_bytes()))
                .collect()
        });
    let mut tags = vec![Tag::new(b"kern")];
    if let Ok(list) = tables.gpos().and_then(|gpos| gpos.feature_list()) {
        tags.extend(
            list.feature_records()
                .iter()
                .map(|record| Tag::from_be_bytes(record.feature_tag().to_be_bytes()))
                .filter(|tag| !substituting.contains(tag)),
        );
    }
    tags.sort_unstable();
    tags.dedup();
    tags
}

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
    /// in `unpositioned`, with the positioning features off.
    ///
    /// As Core Text places glyphs, an advance and an offset along the baseline scale by a, and
    /// what positioning features add to them scales by a + c. A mark that they attach to a base
    /// in its cluster keeps its distance from the base's origin scaled by a + c. An offset across
    /// the baseline scales by d. `unpositioned` is `None` when the matrix does not slant, or when
    /// its glyphs differ, and then every position scales by a.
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
