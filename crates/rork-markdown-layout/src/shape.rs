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
    /// later setting of a tag replaces an earlier one.
    pub features: Vec<FeatureSetting>,
    /// The matrix that transforms the font's glyphs, as `CTFontGetMatrix` gives it.
    pub matrix: FontMatrix,
}

impl FontInstance {
    /// Returns the font at `point_size` points, with no feature settings and the identity matrix.
    #[must_use]
    pub const fn new(font: Font, point_size: f32) -> Self {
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
    /// as `salt`, it is the number of the alternate, from 1.
    pub value: u32,
}

/// The matrix that transforms a font's glyphs, which maps a point (x, y) of a glyph to
/// (a × x + c × y, b × x + d × y), as `CGAffineTransform` does.
///
/// Shaping places glyphs with it as Core Text does, as the checks in
/// `docs/TextEngineMeasurements.md` record for macOS 27.0.1 and the iOS 27.2 simulator on
/// 2026-12-17. The
/// advance that a glyph has in its font, with the font's tracking, scales by a. What kerning and
/// other positioning features add to an advance scales by a + c, and so does the distance that
/// they move a glyph along the baseline. The baseline stays level whatever b is. A glyph's ink is
/// the box around its transformed bounds, and the ascent, descent and line gap of the font scale
/// by the magnitude of d.
///
/// Core Text moves a mark of a slanted font, whose c is not 0, differently from font to font.
/// Shaping maps a mark's offset (x, y) to (a × x + c × y, b × x + d × y), so in such a font a mark
/// can sit apart from where Core Text puts it.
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
    /// A value of the matrix is not finite, or its a is not positive, which would run the text
    /// backward or stack its glyphs.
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
            Self::InvalidMatrix => "a value of the matrix is not finite, or its a is not positive",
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
/// [`Error::InvalidMatrix`] when a value of the matrix is not finite or its a is not positive, and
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
/// let instance = FontInstance::new(font, 20.0);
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
    let base = u32::try_from(range.start).map_err(|_| Error::InvalidRange)?;
    u32::try_from(text.len()).map_err(|_| Error::InvalidRange)?;
    if !instance.point_size.is_finite() || instance.point_size < 0.0 {
        return Err(Error::InvalidPointSize);
    }
    let matrix = instance.matrix;
    let is_finite = [matrix.a, matrix.b, matrix.c, matrix.d]
        .iter()
        .all(|value| value.is_finite());
    if !is_finite || matrix.a <= 0.0 {
        return Err(Error::InvalidMatrix);
    }
    let script = Script::from_iso15924_tag(Tag::new(&properties.script)).unwrap_or(Script::UNKNOWN);
    if shaped.is_empty() {
        return Ok(());
    }

    let mut buffer = Buffer::new();
    for (offset, character) in shaped.char_indices() {
        let offset = u32::try_from(offset).map_err(|_| Error::InvalidRange)?;
        buffer.push(u32::from(character), base + offset);
    }
    buffer.set_pre_context(&text[..range.start]);
    buffer.set_post_context(&text[range.end..]);
    buffer.set_direction(match properties.direction {
        WritingDirection::LeftToRight => Direction::LeftToRight,
        WritingDirection::RightToLeft => Direction::RightToLeft,
    });
    buffer.set_script(Some(script));
    buffer.set_language(
        properties
            .language
            .and_then(|tag| Language::from_str(tag).ok()),
    );
    buffer.set_flags(BufferFlags::PRODUCE_UNSAFE_TO_CONCAT);

    let character_map = CharacterMap(&instance.font);
    let units_per_em = instance.font.model().units_per_em().max(1);
    let font = ShaperFont::new(instance.font.model())
        .with_font_funcs(Some(&character_map))
        .with_scale(i32::from(units_per_em) * SUBUNITS);
    let defaults = [b"frac", b"numr", b"dnom"].map(|tag| Feature::new(Tag::new(tag), 0, ..));
    let combined: Vec<Feature>;
    let features: &[Feature] = if instance.features.is_empty() {
        &defaults
    } else {
        combined = defaults
            .into_iter()
            .chain(
                instance
                    .features
                    .iter()
                    .map(|setting| Feature::new(Tag::new(&setting.tag), setting.value, ..)),
            )
            .collect();
        &combined
    };
    let options = ShapeOptions::new()
        .point_size(Some(instance.point_size))
        .features(features);
    harfrust::shape(&font, &mut buffer, options).map_err(|_| Error::Shaping)?;
    if !buffer.allocation_successful() {
        return Err(Error::Shaping);
    }

    let scale = instance.point_size / f32::from(units_per_em);
    let tracking = if matrix.c == 0.0 {
        0.0
    } else {
        instance.font.tracking(instance.point_size) * scale
    };
    let infos = buffer.glyph_infos();
    let backward = properties.direction == WritingDirection::RightToLeft;
    let start = glyphs.len();
    let appended = infos
        .iter()
        .zip(buffer.glyph_positions())
        .enumerate()
        .try_for_each(|(index, (info, position))| {
            let neighbor = if backward {
                infos.get(index + 1)
            } else {
                index
                    .checked_sub(1)
                    .and_then(|previous| infos.get(previous))
            };
            let starts_cluster = neighbor.is_none_or(|other| other.cluster != info.cluster);
            let tracking = if starts_cluster { tracking } else { 0.0 };
            glyphs.push(shaped_glyph(
                &font, matrix, scale, tracking, info, position,
            )?);
            Ok(())
        });
    if appended.is_err() {
        glyphs.truncate(start);
    }
    appended
}

/// Returns a glyph that shaping placed, in points after the font's matrix, at `scale` points to a
/// font unit and with `tracking` points of the font's tracking in its advance.
///
/// The glyph's advance in its font matters only to a slanted matrix, whose c is not 0, so
/// shaping looks that advance up only then.
///
/// # Errors
///
/// [`Error::Shaping`] when the glyph's id does not fit in 16 bits, and
/// [`Error::InvalidPointSize`] when its advance or an offset is not finite.
fn shaped_glyph(
    font: &ShaperFont<'_, '_>,
    matrix: FontMatrix,
    scale: f32,
    tracking: f32,
    info: &GlyphInfo,
    position: &GlyphPosition,
) -> Result<ShapedGlyph, Error> {
    let advance = points(position.x_advance, scale);
    let nominal = if matrix.c == 0.0 {
        advance
    } else {
        points(font.glyph_h_advance(GlyphId::new(info.glyph_id)), scale) + tracking
    };
    let (x_advance, x_offset, y_offset) = place(
        matrix,
        nominal,
        advance,
        points(position.x_offset, scale),
        points(position.y_offset, scale),
    );
    if !(x_advance.is_finite() && x_offset.is_finite() && y_offset.is_finite()) {
        return Err(Error::InvalidPointSize);
    }
    Ok(ShapedGlyph {
        id: u16::try_from(info.glyph_id).map_err(|_| Error::Shaping)?,
        cluster: info.cluster,
        x_advance,
        x_offset,
        y_offset,
        unsafe_to_break: info.unsafe_to_break(),
        unsafe_to_concat: info.unsafe_to_concat(),
    })
}

/// Returns the advance and the offsets in points that `matrix` gives a glyph, as Core Text places
/// it, from the glyph's advance in its font with the font's tracking, `nominal`, and the advance
/// and offsets that shaping gave it.
///
/// The nominal advance scales by a, and what kerning and other positioning features add to it
/// scales by a + c. A glyph with an advance moves (a + c) × x + c × y right and d × y up from
/// its pen position. HarfRust splits the kerning of a pair from a `kern` table between the
/// advances of both glyphs and the offset of the second, so these rules move the second glyph by
/// a + c times the whole kerning, as Core Text does. A glyph that shaping leaves without an
/// advance, such as a mark, keeps none, and its offset maps through the matrix.
fn place(matrix: FontMatrix, nominal: f32, advance: f32, x: f32, y: f32) -> (f32, f32, f32) {
    if advance == 0.0 {
        let (x, y) = matrix.apply(x, y);
        return (0.0, x, y);
    }
    (
        matrix.a.mul_add(advance, matrix.c * (advance - nominal)),
        matrix.a.mul_add(x, matrix.c * (x + y)),
        matrix.d * y,
    )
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
