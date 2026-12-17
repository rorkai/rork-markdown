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
//! 27.0.1, observed from 2026-12-16 to 2026-12-17.

use std::fmt;
use std::ops::Range;
use std::str::FromStr;

use harfrust::{
    Buffer, BufferFlags, Direction, Feature, FontFuncs, GlyphId, Language, Script, ShapeOptions,
    ShaperFont, Tag,
};
use icu_normalizer::properties::{CanonicalDecompositionBorrowed, Decomposed};
use icu_properties::props::{
    DefaultIgnorableCodePoint, GeneralCategory, GeneralCategoryGroup, WhiteSpace,
};
use icu_properties::{CodePointMapData, CodePointSetData};
use read_fonts::TableProvider;

use crate::analysis::ends_line;
use crate::display_list::WritingDirection;
use crate::font::{Font, is_variation_selector};

/// A font at one point size, which shaping uses with the font's default features.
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
}

/// The direction, script and language of the text that one call shapes, which HarfRust calls the
/// segment properties, and whether a variation selector comes before it.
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
    /// Whether a variation selector comes before the text in its TextKit 2 paragraph, in text of
    /// the same font instance, which changes how a symbol subtable reads, as [`shape`] describes.
    pub after_variation_selector: bool,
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
/// A symbol subtable gives a character up to U+00FF only the glyph that it lists 0xF000 higher, as
/// [`Font::glyph`] describes, until a variation selector from U+FE00 to U+FE0F or from U+E0100 to
/// U+E01EF comes in the text. From the character before it on, a character that the subtable does
/// not list there gets the glyph listed under its own code, until the TextKit 2 paragraph or the
/// text of that font instance ends. A paragraph ends after a line feed, a carriage return or
/// U+2029. Shaping reads characters that way when `properties` says that a selector came before
/// `range`, and otherwise from the first selector in `range` on, together with the characters
/// before it back to the last one that this changes, which Core Text draws in another font. The
/// base of the selector takes the glyph that [`Font::variation_glyph`] gives it, and counts as
/// changed only when that is none. Shaping the characters before that point on their own thus
/// keeps every pair of glyphs that Core Text shapes together. Every rule here follows TextKit 2
/// on macOS 27.0.1, observed on 2026-12-17.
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
/// let instance = FontInstance { font, point_size: 20.0 };
/// let properties = SegmentProperties {
///     direction: WritingDirection::LeftToRight,
///     script: *b"Latn",
///     language: Some("en"),
///     after_variation_selector: false,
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
    if shaped.is_empty() {
        return Ok(());
    }
    match own_codes_from(&instance.font, shaped, properties.after_variation_selector) {
        Some(split) if split > 0 && split < shaped.len() => {
            let start = glyphs.len();
            let middle = range.start + split;
            let first = shape_run(
                instance,
                text,
                range.start..middle,
                properties,
                false,
                glyphs,
            );
            let shaped = first.and_then(|()| {
                shape_run(instance, text, middle..range.end, properties, true, glyphs)
            });
            if shaped.is_err() {
                glyphs.truncate(start);
            }
            shaped
        }
        from => shape_run(instance, text, range, properties, from == Some(0), glyphs),
    }
}

/// Returns the byte of `shaped` from which a symbol subtable reads the glyph listed under a
/// character's own code, as [`shape`] describes, or `None` when shaping reads `shaped` as
/// [`Font::glyph`] does. A changed character takes the marks and joiners after it along.
fn own_codes_from(font: &Font, shaped: &str, after_variation_selector: bool) -> Option<usize> {
    if !font.has_symbol_subtable() {
        return None;
    }
    if after_variation_selector {
        return Some(0);
    }
    let (index, selector) = shaped
        .char_indices()
        .find(|&(_, character)| is_variation_selector(character))?;
    let read_alone = match shaped[..index].char_indices().next_back() {
        Some((base, character)) if font.variation_glyph(character, selector).is_some() => base,
        _ => index,
    };
    let differs = |character: char| {
        u32::from(character) <= 0xFF
            && font.glyph(character) != font.glyph_after_variation_selector(character)
    };
    let changed = shaped[..read_alone]
        .char_indices()
        .rfind(|&(_, character)| differs(character));
    Some(changed.map_or(0, |(index, character)| {
        let end = index + character.len_utf8();
        let extending: usize = shaped[end..]
            .chars()
            .take_while(|&next| {
                next == '\u{200D}'
                    || GeneralCategoryGroup::Mark
                        .contains(CodePointMapData::<GeneralCategory>::new().get(next))
            })
            .map(char::len_utf8)
            .sum();
        end + extending
    }))
}

/// Shapes `range` of `text` as [`shape`] does, reading the glyph listed under a character's own
/// code in a symbol subtable when `own_codes` is set.
fn shape_run(
    instance: &FontInstance,
    text: &str,
    range: Range<usize>,
    properties: &SegmentProperties<'_>,
    own_codes: bool,
    glyphs: &mut Vec<ShapedGlyph>,
) -> Result<(), Error> {
    let shaped = &text[range.clone()];
    let base = u32::try_from(range.start).map_err(|_| Error::InvalidRange)?;
    let script = Script::from_iso15924_tag(Tag::new(&properties.script)).unwrap_or(Script::UNKNOWN);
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

    let character_map = CharacterMap {
        font: &instance.font,
        own_codes,
    };
    let units_per_em = instance.font.model().units_per_em().max(1);
    let font = ShaperFont::new(instance.font.model())
        .with_font_funcs(Some(&character_map))
        .with_scale(i32::from(units_per_em) * SUBUNITS);
    let features = [b"frac", b"numr", b"dnom"].map(|tag| Feature::new(Tag::new(tag), 0, ..));
    let options = ShapeOptions::new()
        .point_size(Some(instance.point_size))
        .features(&features);
    harfrust::shape(&font, &mut buffer, options).map_err(|_| Error::Shaping)?;
    if !buffer.allocation_successful() {
        return Err(Error::Shaping);
    }

    let scale = instance.point_size / f32::from(units_per_em);
    let start = glyphs.len();
    let appended = buffer
        .glyph_infos()
        .iter()
        .zip(buffer.glyph_positions())
        .try_for_each(|(info, position)| {
            let glyph = ShapedGlyph {
                id: u16::try_from(info.glyph_id).map_err(|_| Error::Shaping)?,
                cluster: info.cluster,
                x_advance: points(position.x_advance, scale),
                x_offset: points(position.x_offset, scale),
                y_offset: points(position.y_offset, scale),
                unsafe_to_break: info.unsafe_to_break(),
                unsafe_to_concat: info.unsafe_to_concat(),
            };
            if !(glyph.x_advance.is_finite()
                && glyph.x_offset.is_finite()
                && glyph.y_offset.is_finite())
            {
                return Err(Error::InvalidPointSize);
            }
            glyphs.push(glyph);
            Ok(())
        });
    if appended.is_err() {
        glyphs.truncate(start);
        return appended;
    }
    mark_leading_cluster(
        instance,
        text,
        range,
        properties.direction,
        keeps_leading_marks(script),
        glyphs,
        start,
    )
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
    let scale = instance.point_size / f32::from(model.units_per_em().max(1));
    Some(-(extents.x_bearing + moved) * scale).filter(|&overhang| overhang > 0.0)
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

/// The character map that shaping reads, which is the one that [`Font::glyph`] reads, read as
/// after a variation selector when `own_codes` is set.
struct CharacterMap<'a> {
    font: &'a Font,
    own_codes: bool,
}

impl FontFuncs for CharacterMap<'_> {
    fn nominal_glyph(&self, _: &ShaperFont<'_, '_>, character: u32) -> Option<GlyphId> {
        let character = char::from_u32(character)?;
        let glyph = if self.own_codes {
            self.font.glyph_after_variation_selector(character)
        } else {
            self.font.glyph(character)
        }?;
        Some(GlyphId::from(glyph))
    }

    fn variation_glyph(
        &self,
        _: &ShaperFont<'_, '_>,
        character: u32,
        selector: u32,
    ) -> Option<GlyphId> {
        let glyph = self
            .font
            .variation_glyph(char::from_u32(character)?, char::from_u32(selector)?)?;
        Some(GlyphId::from(glyph))
    }
}
