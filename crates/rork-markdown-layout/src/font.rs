//! Fonts as the layout reads them, through the tables that the platform gives by tag.
//!
//! The platform keeps its own handle for each font, such as a `CTFont` on iOS, and rasterizes
//! glyphs with it. The layout reads the same font's tables, so a glyph id that it finds is the id
//! that the platform draws. It needs no font file and no face index, which a font that an app
//! registered from data or a face inside a collection does not have.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

use read_fonts::model::glyph::{GlyphSource, GlyphSourceOrder};
use read_fonts::model::metrics::GlyphExtents;
use read_fonts::model::{self, Blob, Source};
use read_fonts::tables::bitmap::{BitmapContent, BitmapData};
use read_fonts::tables::cbdt::Cbdt;
use read_fonts::tables::cblc::Cblc;
use read_fonts::tables::cmap::{
    Cmap, Cmap2, CmapSubtable, MapVariant, PlatformId, SequentialMapGroup,
};
use read_fonts::tables::colr::{Colr, Paint};
use read_fonts::tables::gdef::ClassDef;
use read_fonts::tables::glyf::Glyph;
use read_fonts::tables::gpos::Gpos;
use read_fonts::tables::gsub::Gsub;
use read_fonts::tables::head::Flags;
use read_fonts::tables::kern::{self, Kern};
use read_fonts::tables::kerx::{self, Kerx};
use read_fonts::tables::layout::ScriptList;
use read_fonts::tables::name::MacRomanMapping;
use read_fonts::tables::sbix::{Sbix, Strike};
use read_fonts::tables::trak::Trak;
use read_fonts::types::{F48Dot16, GlyphId, Offset32, Tag};
use read_fonts::{FontData, FontRead, ReadError, TableProvider};

use crate::shape::ShapePlans;

mod encodings;
mod images;
mod recent;

use recent::RecentValues;

/// The bytes of one font table, which the platform can share without copying them.
///
/// Cloning table data is cheap, and clones share the bytes. Two values are equal when their bytes
/// are equal.
///
/// # Examples
///
/// ```
/// use rork_markdown_layout::font::TableData;
///
/// let cmap = TableData::from_owner(vec![0_u8, 0, 0, 0]);
/// assert_eq!(cmap.as_ref(), [0, 0, 0, 0]);
/// ```
#[derive(Clone)]
pub struct TableData(Arc<dyn AsRef<[u8]> + Send + Sync>);

impl TableData {
    /// Creates table data that reads its bytes from `owner` and keeps `owner` until the last clone
    /// is dropped.
    ///
    /// `owner` gives the same bytes every time it is read, because a font reads its tables again
    /// whenever it needs them, and equality and hashing read the bytes too.
    #[must_use]
    pub fn from_owner(owner: impl AsRef<[u8]> + Send + Sync + 'static) -> Self {
        Self(Arc::new(owner))
    }
}

impl AsRef<[u8]> for TableData {
    fn as_ref(&self) -> &[u8] {
        (*self.0).as_ref()
    }
}

impl PartialEq for TableData {
    fn eq(&self, other: &Self) -> bool {
        self.as_ref() == other.as_ref()
    }
}

impl Eq for TableData {}

impl Hash for TableData {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_ref().hash(state);
    }
}

impl fmt::Debug for TableData {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TableData")
            .field("len", &self.as_ref().len())
            .finish()
    }
}

/// A font that the layout reads through tables that the platform gives by tag.
///
/// Cloning a font is cheap, and clones share its tables. A font can be used from any thread.
///
/// # Examples
///
/// The platform answers with each table's bytes, as Core Text's `CTFontCopyTable` does. This font
/// has only a character map, and that map has no subtables.
///
/// ```
/// use rork_markdown_layout::font::{Font, TableData};
///
/// let cmap = TableData::from_owner(vec![0_u8, 0, 0, 0]);
/// let font = Font::from_tables(move |tag| (&tag == b"cmap").then(|| cmap.clone()))?;
/// assert_eq!(font.glyph('A'), None);
/// assert!(!font.is_color_glyph(1));
/// # Ok::<(), rork_markdown_layout::font::Error>(())
/// ```
#[derive(Clone)]
pub struct Font {
    model: model::Font,
    subtable: Subtable,
    tables: Arc<TableCache>,
    /// The font at its default point on the variation axes with no `GPOS` lookups, which its
    /// variations share so that HarfRust prepares that font's tables once.
    unpositioned_default: Arc<OnceLock<Option<model::Font>>>,
    /// The font at its own point on the variation axes with no `GPOS` lookups.
    unpositioned: Arc<OnceLock<Option<model::Font>>>,
    /// What [`Self::has_bitmap`] has found for each glyph so far, which its variations share, or
    /// `None` for a font without an `sbix` or `CBLC` table.
    bitmaps: Arc<OnceLock<Option<Box<[AtomicU8]>>>>,
    /// What the font has read of the header of each `sbix` image that [`Self::has_bitmap`] has
    /// checked, by the offset of the image in the table, which its variations share. Any number of
    /// glyphs and strikes can lead to one offset, through `dupe` and `flip` entries or offsets that
    /// repeat, with entries of any length.
    images: Arc<Mutex<ImageHeaders>>,
    /// The ASCII characters that [`Self::shows`] holds, one bit each, read once because fallback
    /// asks about every character of a paragraph.
    ascii: u128,
    /// The ranges of code points that [`Self::with_character_set`] limits the font to, sorted,
    /// apart and not touching, or `None` when the character map alone decides.
    character_set: Option<Arc<[(u32, u32)]>>,
    /// Whether the font has a table that [`Self::is_color_glyph`] reads, which its variations
    /// share.
    color_tables: Arc<OnceLock<bool>>,
    /// Whether [`Self::offsets_only_from_kern_table`] holds, which its variations share.
    kern_table_offsets: Arc<OnceLock<bool>>,
    /// Whether [`Self::shapes_hebrew_as_old_italic`] holds, which its variations share.
    hebrew_as_old_italic: Arc<OnceLock<bool>>,
    /// Whether the `head` table marks the font as a last-resort font.
    last_resort: bool,
    /// The shape plans that HarfRust compiled for the font's face, which its clones and
    /// variations share, because each plan records the variations that it was compiled for.
    plans: Arc<ShapePlans>,
    /// The shape plans compiled for the face of [`Self::unpositioned`], which the font's clones
    /// and variations share.
    unpositioned_plans: Arc<ShapePlans>,
    /// The extents of each glyph that [`Self::extents`] has measured, which the font's clones
    /// share and its variations do not, because a variation moves the outlines.
    measured_extents: Arc<RwLock<HashMap<u16, Option<GlyphExtents<f32>>>>>,
    /// What [`Self::with_platform_outlines`] gave the font, which its variations share.
    platform_outlines: Option<Arc<PlatformOutlines>>,
    /// Whether the font has a table of outlines that this crate reads, found when a glyph first
    /// needs its outline, because a font that the layout only considers never does.
    reads_outlines: Arc<OnceLock<bool>>,
    /// The latest glyphs that [`Self::glyph`] found, by their characters, which the font's clones
    /// and variations share.
    glyphs: Arc<RecentValues>,
    /// The latest advances that shaping read, by their glyphs, which the font's clones share and
    /// its variations do not.
    advances: Arc<RecentValues>,
}

type PlatformOutlines = dyn Fn(u16) -> Option<Vec<PathElement>> + Send + Sync;

/// A step along the outline of a glyph, from where the step before it ended. Positions are in font
/// units from the origin of the glyph, with y growing up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathElement {
    /// Starts another contour at a point.
    MoveTo(f32, f32),
    /// Draws a line to a point.
    LineTo(f32, f32),
    /// Draws a quadratic curve with a control point to a point.
    QuadTo((f32, f32), (f32, f32)),
    /// Draws a cubic curve with two control points to a point.
    CurveTo((f32, f32), (f32, f32), (f32, f32)),
    /// Draws a line back to the start of the contour.
    Close,
}

/// The tables that the platform gives a font. Each read-fonts model of the font reads them here,
/// including the models of its variations and of its copy without `GPOS` lookups, so that the
/// platform is asked for each table once.
struct TableCache {
    table: Box<dyn Fn([u8; 4]) -> Option<TableData> + Send + Sync>,
    loaded: Mutex<HashMap<[u8; 4], TableSlot>>,
}

/// The table with one tag, or `None` once the platform has answered that the font has none.
type TableSlot = Arc<OnceLock<Option<TableData>>>;

impl TableCache {
    /// Returns the table with `tag`, asking the platform for it the first time.
    fn get(&self, tag: [u8; 4]) -> Option<TableData> {
        let slot = Arc::clone(
            self.loaded
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(tag)
                .or_default(),
        );
        slot.get_or_init(|| (self.table)(tag)).clone()
    }

    /// Returns the table with `tag` for a read-fonts model, sharing the platform's bytes.
    ///
    /// A model never sees the `trak` table, so HarfRust tracks no font, because the platform tells
    /// the tracking that it applies to each instance of a font.
    fn blob(&self, tag: Tag) -> Option<Blob> {
        if tag == Tag::new(b"trak") {
            return None;
        }
        self.get(tag.to_be_bytes()).map(|data| Blob::Shared(data.0))
    }
}

/// The `cmap` subtable that maps characters, which is the one that Core Text reads.
#[derive(Clone)]
enum Subtable {
    /// The subtable that read-fonts chooses, read the way read-fonts reads it.
    Chosen {
        /// The characters and glyph ids that the subtable's format can give.
        codes: Codes,
    },
    /// The subtable at this index, read directly, where read-fonts chooses another subtable or
    /// would read a symbol subtable in a way that Core Text does not.
    Direct {
        /// The index of the subtable's encoding record.
        index: usize,
        /// The characters and glyph ids that the subtable's format can give.
        codes: Codes,
    },
    /// A format 2 subtable at this index, which read-fonts does not map.
    HighByte(usize),
    /// A subtable in format 6, 12 or 13 at this index whose entries reach past the end of the
    /// character map, which read-fonts does not read.
    Truncated(usize),
    /// A Windows symbol subtable in format 4 at this index, which also lists the characters from
    /// U+0000 to U+00FF 0xF000 higher.
    Symbol(usize),
    /// The glyphs of the font's Macintosh subtables, which Core Text reads when the font has no
    /// subtable of a better encoding.
    Macintosh(Arc<MacintoshGlyphs>),
    /// A subtable that Core Text does not read, such as one in format 8 or 10, so that no
    /// character has a glyph.
    Unread,
}

/// The glyphs that a font's Macintosh subtables give, as [`macintosh_subtable`] reads them.
struct MacintoshGlyphs {
    /// The glyph that the subtables give each character, in the order of the characters.
    characters: Box<[(char, u16)]>,
    /// The glyph of the colon where it stands in for U+A789, which can lie at another byte than
    /// the colon itself, as [`holds_stand_in_colon`] says.
    stand_in_colon: Option<u16>,
}

/// The characters and glyph ids that a subtable's format can give, as Core Text reads them.
#[derive(Clone, Copy)]
enum Codes {
    /// Formats 4 and 6, whose character codes and glyph ids have 16 bits.
    Narrow,
    /// Formats 12 and 13, whose character codes and glyph ids have 32 bits, where Core Text takes
    /// glyph 65,535 as no glyph.
    Wide,
}

impl Codes {
    /// Returns the glyph that a subtable of these codes gives `character` when it lists `glyph`
    /// for it, or `None` when Core Text gives it none, as for glyph 0.
    fn glyph(self, character: char, glyph: GlyphId) -> Option<u16> {
        let (last_character, last_glyph) = match self {
            Self::Narrow => ('\u{FFFF}', u16::MAX),
            Self::Wide => (char::MAX, 0xFFFE),
        };
        glyph_id(glyph)
            .filter(|glyph| *glyph != 0 && *glyph <= last_glyph && character <= last_character)
    }
}

impl Font {
    /// Creates a font that reads each of its tables through `table`.
    ///
    /// `table` takes a table's tag, such as `*b"cmap"`, and returns the table's bytes, or `None`
    /// when the font has no such table. The font calls it at most once for each tag, the first
    /// time it needs that table, on whichever thread needs it. It never asks for a `DMAP` table,
    /// because Core Text maps characters without one (macOS 27.0.1, 2026-12-16). The font keeps
    /// the bytes for as long as the font or one of its clones lives.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingCharacterMap`] when `table` gives no `cmap` table, or one whose
    /// list of subtables is cut short.
    pub fn from_tables<F>(table: F) -> Result<Self, Error>
    where
        F: Fn([u8; 4]) -> Option<TableData> + Send + Sync + 'static,
    {
        let tables = Arc::new(TableCache {
            table: Box::new(move |tag| if &tag == b"DMAP" { None } else { table(tag) }),
            loaded: Mutex::default(),
        });
        let source = Arc::clone(&tables);
        let table: Arc<dyn Fn(Tag) -> Option<Blob> + Send + Sync> =
            Arc::new(move |tag| source.blob(tag));
        let font = model::Font::new(Source::from(table), 0)
            .filter(|font| {
                font.tables().cmap().is_ok_and(|cmap| {
                    cmap.encoding_records().len() == usize::from(cmap.num_tables())
                })
            })
            .ok_or(Error::MissingCharacterMap)?;
        let subtable = font
            .tables()
            .cmap()
            .map_or(Subtable::Unread, |cmap| subtable(&cmap));
        let last_resort = font
            .tables()
            .head()
            .is_ok_and(|head| head.flags().contains(Flags::LAST_RESORT_FONT));
        let mut font = Self {
            model: font,
            subtable,
            tables,
            unpositioned_default: Arc::default(),
            unpositioned: Arc::default(),
            bitmaps: Arc::default(),
            images: Arc::default(),
            ascii: 0,
            character_set: None,
            color_tables: Arc::default(),
            kern_table_offsets: Arc::default(),
            hebrew_as_old_italic: Arc::default(),
            last_resort,
            plans: Arc::default(),
            unpositioned_plans: Arc::default(),
            measured_extents: Arc::default(),
            platform_outlines: None,
            reads_outlines: Arc::default(),
            glyphs: Arc::default(),
            advances: Arc::default(),
        };
        font.ascii = font.read_ascii();
        Ok(font)
    }

    /// Returns this font with the outlines that the platform gives, for a font whose tables hold
    /// them in a format that this crate does not read.
    ///
    /// The font asks `outline` for the outline of a glyph only when it has no `glyf`, `CFF ` or
    /// `CFF2` table, and `outline` returns `None` for a glyph without one. The PingFang faces hold
    /// their outlines in an `hvgl` table alone (iOS 27.2 simulator, 2026-12-25).
    ///
    /// Only the layout of an element reads these outlines. The heights of a line leave out the ink
    /// of such glyphs, and a mark goes on such a base as it goes on one without ink.
    #[must_use]
    pub fn with_platform_outlines<F>(self, outline: F) -> Self
    where
        F: Fn(u16) -> Option<Vec<PathElement>> + Send + Sync + 'static,
    {
        Self {
            platform_outlines: Some(Arc::new(outline)),
            ..self
        }
    }

    /// Returns what gives the outlines of the font's glyphs when its tables do not.
    pub(crate) fn platform_outlines(&self) -> Option<&PlatformOutlines> {
        let outlines = self.platform_outlines.as_deref()?;
        let reads_outlines = *self.reads_outlines.get_or_init(|| {
            let tables = self.model.tables();
            tables.glyf().is_ok() || tables.cff().is_ok() || tables.cff2().is_ok()
        });
        (!reads_outlines).then_some(outlines)
    }

    /// Returns this font limited to the characters that `ranges` hold, as Core Text limits a font
    /// whose descriptor holds a character set to the characters of that set.
    ///
    /// Each range holds the code points from its start to its end, both included, and the ranges
    /// can come in any order and overlap. With no ranges, the font shows no character. A
    /// character outside them takes its glyph from another font when the layout falls back,
    /// although the character map gives it one. Shaping still reads the character map. The new
    /// font shares this font's tables.
    ///
    /// On iOS, Core Text gives such sets to fonts that it picks for fallback, and a set can leave
    /// out a character that the font's character map gives a glyph, such as ㊗ in the font that
    /// it picks for 漢 (iOS 27.2 simulator, 2026-12-17).
    #[must_use]
    pub fn with_character_set(&self, ranges: &[RangeInclusive<u32>]) -> Self {
        let mut sorted: Vec<(u32, u32)> = ranges
            .iter()
            .filter(|range| range.start() <= range.end())
            .map(|range| (*range.start(), *range.end()))
            .collect();
        sorted.sort_unstable();
        let mut merged: Vec<(u32, u32)> = Vec::with_capacity(sorted.len());
        for (start, end) in sorted {
            match merged.last_mut() {
                Some(last) if start <= last.1.saturating_add(1) => last.1 = last.1.max(end),
                _ => merged.push((start, end)),
            }
        }
        let mut font = self.clone();
        font.character_set = Some(merged.into());
        font.ascii = font.read_ascii();
        font
    }

    /// Returns the ASCII characters that [`Self::shows`] holds, one bit each.
    fn read_ascii(&self) -> u128 {
        (0..128_u8)
            .map(char::from)
            .filter(|&character| {
                self.in_character_set(character) && self.glyph(character).is_some()
            })
            .fold(0, |ascii, character| ascii | 1 << u32::from(character))
    }

    /// Returns whether Core Text shows `character` with this font, which needs a glyph from
    /// [`Self::glyph`] and, in a font that [`Self::with_character_set`] limits, a character of
    /// that set.
    pub(crate) fn shows(&self, character: char) -> bool {
        match u8::try_from(character) {
            Ok(byte) if byte < 128 => self.ascii & 1 << byte != 0,
            _ => self.in_character_set(character) && self.glyph(character).is_some(),
        }
    }

    /// Returns whether [`Self::with_character_set`] limits this font to a set of characters.
    pub(crate) fn has_character_set(&self) -> bool {
        self.character_set.is_some()
    }

    /// Returns whether `character` lies in the set that [`Self::with_character_set`] limits this
    /// font to, which is true of every character when it limits the font to none.
    pub(crate) fn in_character_set(&self, character: char) -> bool {
        self.character_set.as_ref().is_none_or(|ranges| {
            let code_point = u32::from(character);
            let index = ranges.partition_point(|&(_, end)| end < code_point);
            ranges
                .get(index)
                .is_some_and(|&(start, _)| start <= code_point)
        })
    }

    /// Returns the glyph that the font's character map gives `character`, read the way Core Text
    /// reads it, or `None` when it gives none and Core Text would take the character from
    /// another font.
    ///
    /// The glyph comes from one subtable of the character map, or from its Macintosh subtables
    /// when it has nothing better. Core Text reads the subtable of the first record
    /// whose platform and encoding ids come earliest in this order, whatever its format.
    ///
    /// 1. Windows full repertoire, (3, 10).
    /// 2. Unicode full repertoire, (0, 6) and then (0, 4).
    /// 3. Windows Basic Multilingual Plane, (3, 1).
    /// 4. The other Unicode encodings, (0, 3), (0, 2), (0, 1) and then (0, 0).
    /// 5. Windows symbol, (3, 0).
    /// 6. Macintosh, (1, 0) or any other encoding id of platform 1.
    ///
    /// The order ignores the format, so a Unicode subtable answers even when a symbol subtable also
    /// lists the character, and a subtable in format 8 or 10, or in a format that the specification
    /// does not define, gives no character a glyph, even one that a later subtable lists. So does a
    /// subtable in format 0 under one of the first five records of the order. Only a record whose
    /// format number lies past the end of the table is passed over. A subtable in format 2, 6, 12
    /// or 13 whose entries reach past the end of the character map is read as far as its bytes go,
    /// as Core Text reads it, even where those bytes belong to the subtable after it, and so is the
    /// glyph array at the end of a format 4 subtable. Of the Macintosh subtables below, such a
    /// subtable in format 6 gives no glyph, as in Core Text. When the groups of such a subtable in
    /// format 12 or 13 are out of order, this method gives the glyph that
    /// `CTFontGetGlyphsForCharacters` gives, where a Core Text line can give none. A subtable in
    /// another format whose entries reach past the end gives no glyph here, although Core Text
    /// reads the entries that are there. A format 2 subtable is read the way Core Text reads it,
    /// through the subheader that the key of the character's high byte selects, with the
    /// subheader's delta added even to an entry of 0. A symbol subtable in format 4 gives a
    /// character from U+0000 to U+00FF the glyph that it lists 0xF000 higher and not the one it
    /// lists for the character itself, as a Core Text line draws it, though
    /// `CTFontGetGlyphsForCharacters` reads the character's own entry first. A stand-in from the
    /// table below reads its own entry first. After a variation selector, a Core Text line reads
    /// the character's own entry when the subtable lists none 0xF000 higher, until a character
    /// found 0xF000 higher, the end of the paragraph or a change of font, which this method leaves
    /// out. No font on macOS 27.0.1 lists such entries apart from the space and control characters
    /// in Hoefler Text Ornaments.
    ///
    /// Core Text reads all Macintosh subtables together. It first tries the first of the Chinese,
    /// Japanese or Korean ones, or else the last Roman one, or else the first of the others, and
    /// gives no character a glyph when that one is in an encoding it does not read. It then tries
    /// the other Macintosh subtables and every subtable of another platform that the order above
    /// does not rank, in the order of their records, until one gives the character a glyph. Each
    /// lists the character under its byte in the subtable's encoding, which can depend on its
    /// language, as ğ is 0xDB in a Roman subtable in Turkish and U+06F0 is 0x30 in an Arabic
    /// subtable in Farsi. Core Text takes the encoding id of a subtable on another platform as the
    /// Macintosh encoding with that number, so a Big5 subtable, (3, 4), lists the space at 0xA0, as
    /// Arabic does. Every single-byte encoding is read in full, such as А at 0x80 in Cyrillic, and
    /// a byte can encode more than one character, such as 0x0D for the carriage return and both
    /// separators in Keyboard Glyphs, or an Arabic letter and its presentation forms.
    ///
    /// U+0E33 in Thai takes the glyph of its byte, 0xD3, as `CTFontGetGlyphsForCharacters` gives
    /// it. A Core Text line draws that glyph too, unless the font's `GSUB` table lists a script
    /// such as Arabic, Devanagari or Thai, and then it first splits the character into U+0E4D and
    /// U+0E32, as shaping does. A `GSUB` table that lists only Latin, Greek, Cyrillic or Hebrew
    /// leaves the character whole. Shaping puts a presentation form in place of other characters,
    /// such as a Hebrew letter with a point, lam with alef, or an Arabic letter where it joins.
    /// Such a form takes the glyph that a line draws for those characters, such as that of 0xC8 for
    /// U+FB35, vav with dagesh, and no glyph when that line draws two, as for U+FB31, bet with
    /// dagesh, and for U+FB1F, which shaping also puts in place of yod with patah. A line that
    /// holds such a form itself draws it with the glyph of some byte instead, such as the patah at
    /// 0xCC for U+FB31. Shin with the shin dot or the sin dot takes its own byte, because the
    /// encoding has no byte for either dot.
    ///
    /// Of a Chinese, Japanese or Korean subtable, this method reads only the ASCII characters, the
    /// yen sign that Japanese puts at 0x5C and the backslash that it puts at 0x80, while Core Text
    /// also reads the characters of two bytes. This method reads nothing from a subtable with an
    /// encoding id above 255, which Core Text reads as another text encoding, such as ISO Latin 1
    /// at 0x0201. A control byte has no glyph in plain Macintosh Roman, and a subtable in format 12
    /// or 13 gives none. A format 2 subtable there gives a glyph only to a byte whose key is 0 and
    /// takes an entry of 0 as no glyph, before the delta. A subtable in format 0 is read the way
    /// read-fonts reads it, which can differ from Core Text.
    ///
    /// A subtable that lists glyph 0 for a character gives it no glyph, as a Core Text line draws
    /// it, although `CTFontGetGlyphsForCharacters` reports glyph 0 for that character when the
    /// subtable is in format 6, 12 or 13. Glyph ids are 16 bits, as in the display list and in Core
    /// Text, so a glyph above 65,535 counts as none, and so does glyph 65,535 in a format 12 or 13
    /// subtable. Character codes in a format 4 or 6 subtable have 16 bits too, so a format 6
    /// subtable whose entries reach past U+FFFF gives the characters there no glyph.
    ///
    /// When the subtable gives a character no glyph, Core Text draws the glyph of a stand-in
    /// character, and so does this method. It tries the stand-ins in order and reads each the way
    /// `CTFontGetGlyphsForCharacters` reads it, which in a Macintosh subtable in Arabic, Farsi or
    /// Hebrew finds the colon at 0xBA, while a line finds it at 0x3A.
    ///
    /// | Character | Stand-ins |
    /// |---|---|
    /// | U+0009, U+000A, U+000B, U+000C, U+000D, U+0085, U+00A0, U+2028, U+2029 | U+0020 |
    /// | U+2010 | U+002D |
    /// | U+2011 | U+2010, U+002D |
    /// | U+202F | U+2009, U+2005 |
    /// | U+A789 | U+003A |
    /// | U+2060 | U+200B, U+FEFF |
    /// | U+FEFF | U+200B |
    ///
    /// Every rule here follows Core Text on macOS 27.0.1, observed from 2026-12-15 to
    /// 2026-12-17.
    #[must_use]
    pub fn glyph(&self, character: char) -> Option<u16> {
        let glyph = self.glyphs.get(u32::from(character), || {
            let glyph = self.own_glyph(character).or_else(|| {
                stand_ins(character)
                    .iter()
                    .find_map(|stand_in| self.stand_in_glyph(*stand_in))
            });
            glyph.map_or(NO_GLYPH, u32::from)
        });
        u16::try_from(glyph).ok()
    }

    /// Returns the advance of a glyph at this font's point on the variation axes, from `read` if
    /// shaping did not read it lately.
    ///
    /// Every call has to read the advances at the same scale.
    pub(crate) fn advance(&self, glyph: u32, read: impl FnOnce() -> i32) -> i32 {
        let advance = self.advances.get(glyph, || read().cast_unsigned());
        advance.cast_signed()
    }

    /// Returns the glyph that [`Self::glyph`] gives `character` without a stand-in.
    pub(crate) fn own_glyph(&self, character: char) -> Option<u16> {
        let listed = match self.subtable {
            Subtable::Symbol(_) if u32::from(character) <= 0xFF => {
                char::from_u32(u32::from(character) | 0xF000)
            }
            _ => Some(character),
        };
        listed.and_then(|listed| self.mapped_glyph(listed))
    }

    /// Returns whether a format 4 symbol subtable gives `character` the glyph of a stand-in that it
    /// does not list under the code that Core Text reads for `character`, which lies 0xF000 higher
    /// for a character up to U+00FF and is the stand-in's own code otherwise.
    ///
    /// The empty line after a paragraph takes the line end's font when the paragraph holds such a
    /// character. Wingdings draws U+2010 with the glyph that its symbol subtable lists at 0xF02D
    /// for U+002D, and the empty line after U+2010 takes the line end's font, while it keeps
    /// Wingdings after U+002D itself. U+00A0 keeps the font when the subtable lists the space at
    /// 0xF020 and loses it when the subtable lists the space only at 0x0020. A stand-in that an
    /// ordinary subtable lists, such as U+002D for U+2010 in Athelas, keeps the font. All of this
    /// was observed on macOS 27.0.1 (2026-12-17).
    pub(crate) fn stands_in_unlisted(&self, character: char) -> bool {
        let Subtable::Symbol(index) = self.subtable else {
            return false;
        };
        let code = u32::from(character);
        let listed = if code <= 0xFF {
            char::from_u32(code | 0xF000)
        } else {
            Some(character)
        };
        if listed
            .and_then(|listed| self.mapped_glyph(listed))
            .is_some()
        {
            return false;
        }
        let shift = if code <= 0xFF { 0xF000 } else { 0 };
        stand_ins(character)
            .iter()
            .find(|stand_in| self.stand_in_glyph(**stand_in).is_some())
            .is_some_and(|stand_in| {
                self.symbol_entry(index, u32::from(*stand_in) | shift)
                    .is_none()
            })
    }

    /// Returns the glyph that the symbol subtable of record `index` lists at `code` itself.
    fn symbol_entry(&self, index: usize, code: u32) -> Option<GlyphId> {
        let cmap = self.model.tables().cmap().ok()?;
        let record = cmap.encoding_records().get(index)?;
        let subtable = record.subtable(cmap.offset_data()).ok()?;
        subtable
            .map_codepoint(code)
            .filter(|glyph| *glyph != GlyphId::NOTDEF)
    }

    /// Returns the glyph that the character map gives `stand_in` when Core Text draws it in
    /// place of another character, which it reads the way `CTFontGetGlyphsForCharacters` does.
    fn stand_in_glyph(&self, stand_in: char) -> Option<u16> {
        match &self.subtable {
            Subtable::Macintosh(macintosh) if stand_in == ':' => macintosh.stand_in_colon,
            _ => self.mapped_glyph(stand_in),
        }
    }

    /// Returns the glyph that the character map's subtable lists for `character`.
    fn mapped_glyph(&self, character: char) -> Option<u16> {
        let (glyph, codes) = match &self.subtable {
            Subtable::Chosen { codes } => (self.model.charmap().map_unicode(character)?, *codes),
            Subtable::Direct { index, codes } => {
                let cmap = self.model.tables().cmap().ok()?;
                let record = cmap.encoding_records().get(*index)?;
                let subtable = record.subtable(cmap.offset_data()).ok()?;
                (subtable.map_codepoint(character)?, *codes)
            }
            Subtable::HighByte(index) => {
                let cmap = self.model.tables().cmap().ok()?;
                let record = cmap.encoding_records().get(*index)?;
                let CmapSubtable::Format2(subtable) = record.subtable(cmap.offset_data()).ok()?
                else {
                    return None;
                };
                return high_byte_glyph(&subtable, u32::from(character));
            }
            Subtable::Truncated(index) => {
                let cmap = self.model.tables().cmap().ok()?;
                let record = cmap.encoding_records().get(*index)?;
                truncated_glyph(cmap.offset_data(), record.subtable_offset(), character)?
            }
            Subtable::Symbol(index) => {
                let code = u32::from(character);
                let glyph = self.symbol_entry(*index, code).or_else(|| {
                    (code <= 0xFF).then(|| self.symbol_entry(*index, code | 0xF000))?
                })?;
                (glyph, Codes::Narrow)
            }
            Subtable::Macintosh(macintosh) => {
                return listed_glyph(&macintosh.characters, character);
            }
            Subtable::Unread => return None,
        };
        codes.glyph(character, glyph)
    }

    /// Returns this font at the point on its variation axes that `variation` gives.
    ///
    /// Each pair is an axis tag and its value in the axis's own units, as Core Text's
    /// `CTFontCopyVariation` reports them, such as `(*b"opsz", 17.0)`. An axis that the font
    /// does not have is ignored, an axis that `variation` leaves out keeps its default value,
    /// and a value outside an axis's range is clamped to it. The new font shares this font's
    /// tables.
    #[must_use]
    pub fn with_variation(&self, variation: &[([u8; 4], f32)]) -> Self {
        let model = self
            .model
            .instance_builder()
            .variations(variation.iter().map(|(tag, value)| (Tag::new(tag), *value)))
            .build();
        Self {
            model,
            subtable: self.subtable.clone(),
            tables: Arc::clone(&self.tables),
            unpositioned_default: Arc::clone(&self.unpositioned_default),
            unpositioned: Arc::default(),
            bitmaps: Arc::clone(&self.bitmaps),
            images: Arc::clone(&self.images),
            ascii: self.ascii,
            character_set: self.character_set.clone(),
            color_tables: Arc::clone(&self.color_tables),
            kern_table_offsets: Arc::clone(&self.kern_table_offsets),
            hebrew_as_old_italic: Arc::clone(&self.hebrew_as_old_italic),
            last_resort: self.last_resort,
            plans: Arc::clone(&self.plans),
            unpositioned_plans: Arc::clone(&self.unpositioned_plans),
            measured_extents: Arc::default(),
            platform_outlines: self.platform_outlines.clone(),
            reads_outlines: Arc::clone(&self.reads_outlines),
            glyphs: Arc::clone(&self.glyphs),
            advances: Arc::default(),
        }
    }

    pub(crate) fn model(&self) -> &model::Font {
        &self.model
    }

    /// Returns the tracking in whole font units that the font's `trak` table gives at `size`
    /// points, or 0 when the font has no such table.
    ///
    /// The tracking comes from the table's horizontal data, from the track whose value is 0, or
    /// the track nearest to 0 when the table has none, as Apple Color Emoji has only a track of
    /// -1 and the PingFang faces only one of 1. Its values are interpolated between the two sizes
    /// of the table around `size`, from the larger size down, hold beyond the first and the last
    /// size, and lose their fraction. The advances of Apple Color Emoji at 55, 66.5 and 78.5
    /// points in Core Text tell that (macOS 27.0.1, 2026-12-18), and so do those of
    /// `.SFUI-Regular` at 25 and 53 points (iOS 27.2 simulator, 2026-12-20).
    ///
    /// Interpolating from the larger size gives the tracking that Core Text adds to
    /// `.SFNS-Regular`, `.SFDevanagari-Regular` and nine other tracked system fonts at every tenth
    /// of a point from 6 to 80 points, and the advance of 😀 in Apple Color Emoji at every
    /// twentieth of a point from 3 to 80 (macOS 27.0.1, 2026-12-20). From the smaller size it
    /// gives `.SFDevanagari-Regular` 17 units at 18.1 points, where Core Text adds 18.
    pub(crate) fn table_tracking(&self, size: f64) -> i32 {
        let Some(table) = self.tables.get(*b"trak") else {
            return 0;
        };
        let Ok(trak) = Trak::read(FontData::new(table.as_ref())) else {
            return 0;
        };
        let Some(Ok(data)) = trak.horiz() else {
            return 0;
        };
        let offsets = trak.offset_data();
        let values = data
            .track_table()
            .iter()
            .min_by_key(|track| track.track().to_bits().unsigned_abs())
            .and_then(|track| track.per_size_values(offsets, data.n_sizes()));
        let (Some(sizes), Some(values)) = (data.size_table(offsets), values) else {
            return 0;
        };
        let at = |index: usize| (sizes[index].get().to_f64(), f64::from(values[index].get()));
        let tracking = match sizes.iter().position(|edge| edge.get().to_f64() >= size) {
            None if sizes.is_empty() => 0.0,
            None => at(sizes.len() - 1).1,
            Some(0) => at(0).1,
            Some(index) => {
                let ((below, from), (above, to)) = (at(index - 1), at(index));
                if above > below {
                    to - (above - size) / (above - below) * (to - from)
                } else {
                    to
                }
            }
        };
        whole_units(tracking)
    }

    /// Returns this font with a `GPOS` table whose features look nothing up and a `kerx` table
    /// without subtables, with the shape plans that HarfRust compiled for it, or `None` when the
    /// font has neither table or one that cannot be read.
    ///
    /// HarfRust picks how it normalizes text, whether it zeroes the advances of marks and which
    /// table positions glyphs by whether a font has these tables and a `mark` feature, not by
    /// what the lookups and subtables do. Shaping with the returned font therefore gives the same
    /// glyphs and advances as shaping with this one, apart from what the two tables add.
    pub(crate) fn unpositioned(&self) -> Option<(&model::Font, &ShapePlans)> {
        let font = self
            .unpositioned
            .get_or_init(|| {
                let default = self
                    .unpositioned_default
                    .get_or_init(|| {
                        let gpos = match self.tables.get(*b"GPOS") {
                            Some(data) => Some(Blob::from(without_lookups(data.as_ref())?)),
                            None => None,
                        };
                        let kerx = match self.tables.get(*b"kerx") {
                            Some(data) => Some(Blob::from(without_subtables(data.as_ref())?)),
                            None => None,
                        };
                        if gpos.is_none() && kerx.is_none() {
                            return None;
                        }
                        let tables = Arc::clone(&self.tables);
                        let table: Arc<dyn Fn(Tag) -> Option<Blob> + Send + Sync> =
                            Arc::new(move |tag| {
                                if tag == Tag::new(b"GPOS") {
                                    gpos.clone()
                                } else if tag == Tag::new(b"kerx") {
                                    kerx.clone()
                                } else {
                                    tables.blob(tag)
                                }
                            });
                        model::Font::new(Source::from(table), 0)
                    })
                    .as_ref()?;
                Some(
                    default
                        .instance_builder()
                        .normalized_coords(self.model.normalized_coords().iter().copied())
                        .build(),
                )
            })
            .as_ref()?;
        Some((font, &self.unpositioned_plans))
    }

    /// Whether HarfRust shapes Hebrew text in the font as Old Italic. That holds for a font that
    /// has a `GPOS` table, gives no glyph to a character of the Hebrew script, which lies in the
    /// Hebrew block or among the presentation forms from U+FB1D to U+FB4F, and has no script for
    /// Hebrew or Old Italic in its `GSUB` or `GPOS` table.
    ///
    /// HarfRust turns the `GPOS` table off for Hebrew unless the table has a script for Hebrew, as
    /// HarfBuzz does (harfrust 0.16.2, read 2026-12-21). Core Text uses the table's default script
    /// instead. The system font has no such script, so Core Text gives a comma before a space in
    /// Hebrew text an advance of 9.11 points at 53 points, and HarfRust gives it 11.70 (iOS 27.2
    /// simulator, 2026-12-21). A font without Hebrew characters draws only the punctuation, spaces
    /// and digits of Hebrew text, and the shaper for Hebrew does nothing to them but turn the table
    /// off. HarfRust shapes Old Italic with its default shaper, in the direction that it is given,
    /// with the tables' default script. A font with Hebrew characters keeps the shaper for Hebrew,
    /// which composes letters with their points and orders the points.
    pub(crate) fn shapes_hebrew_as_old_italic(&self) -> bool {
        *self.hebrew_as_old_italic.get_or_init(|| {
            let Some(gpos) = self.tables.get(*b"GPOS") else {
                return false;
            };
            let Ok(gpos) = Gpos::read(FontData::new(gpos.as_ref())) else {
                return false;
            };
            let has_script = |list: Result<ScriptList<'_>, ReadError>| {
                list.is_ok_and(|list| {
                    list.script_records().iter().any(|record| {
                        [b"hebr", b"ital"]
                            .map(Tag::new)
                            .contains(&record.script_tag())
                    })
                })
            };
            !('\u{591}'..='\u{5F4}')
                .chain('\u{FB1D}'..='\u{FB4F}')
                .any(|character| self.glyph(character).is_some())
                && !has_script(gpos.script_list())
                && self.tables.get(*b"GSUB").is_none_or(|gsub| {
                    !has_script(
                        Gsub::read(FontData::new(gsub.as_ref()))
                            .and_then(|gsub| gsub.script_list()),
                    )
                })
        })
    }

    /// Whether every offset along the baseline that HarfRust gives a glyph with an advance in this
    /// font comes from kerning in its `kern` or `kerx` table, so that the offset can move onto the
    /// glyph before.
    ///
    /// That holds when the font has such a table, neither table has a subtable in format 1, and
    /// the font has either no `GPOS` table or one with no features but those that attach marks,
    /// which are `mark`, `mkmk`, `abvm` and `blwm`. A format 1 subtable runs a state machine that
    /// can move a glyph for the glyphs after it rather than the one before it. A feature such as
    /// `halt` or `dist` can move any glyph, and HarfRust kerns with the `kern` or `kerx` table only
    /// when the `GPOS` table has no `kern` feature (harfrust 0.16.2, read 2026-12-18).
    pub(crate) fn offsets_only_from_kern_table(&self) -> bool {
        *self.kern_table_offsets.get_or_init(|| {
            let kern = self.tables.get(*b"kern");
            let extended = self.tables.get(*b"kerx");
            if kern.is_none() && extended.is_none() {
                return false;
            }
            let pairs_only = kern.is_none_or(|data| {
                Kern::read(FontData::new(data.as_ref())).is_ok_and(|table| {
                    table.subtables().all(|subtable| {
                        subtable
                            .and_then(|subtable| subtable.kind())
                            .is_ok_and(|kind| !matches!(kind, kern::SubtableKind::Format1(_)))
                    })
                })
            }) && extended.is_none_or(|data| {
                Kerx::read(FontData::new(data.as_ref())).is_ok_and(|table| {
                    table.subtables().iter().all(|subtable| {
                        subtable
                            .and_then(|subtable| subtable.kind())
                            .is_ok_and(|kind| !matches!(kind, kerx::SubtableKind::Format1(_)))
                    })
                })
            });
            if !pairs_only {
                return false;
            }
            let Some(gpos) = self.tables.get(*b"GPOS") else {
                return true;
            };
            Gpos::read(FontData::new(gpos.as_ref()))
                .and_then(|gpos| gpos.feature_list())
                .is_ok_and(|list| {
                    list.feature_records().iter().all(|record| {
                        [b"mark", b"mkmk", b"abvm", b"blwm"]
                            .map(Tag::new)
                            .contains(&record.feature_tag())
                    })
                })
        })
    }

    /// Returns the glyph classes of the font's `GDEF` table, which put the glyphs of marks in class
    /// 3, or `None` when the font classes no glyphs.
    pub(crate) fn glyph_classes(&self) -> Option<ClassDef<'_>> {
        self.model.tables().gdef().ok()?.glyph_class_def()?.ok()
    }

    /// Returns the glyph that the font gives the variation sequence of `character` followed by
    /// `selector`, or `None` when shaping should draw `character` as it draws it alone.
    ///
    /// A font lists its variation sequences in a format 14 or format 15 subtable of its
    /// character map. When it has both, the format 15 subtable answers. A sequence listed as the
    /// default form gets the glyph that [`Font::glyph`] gives `character`, apart from the symbol
    /// subtable case below. As there, a glyph above 65,535 counts as none.
    ///
    /// Before a selector from U+FE00 to U+FE0F or from U+E0100 to U+E01EF, a character up to U+00FF
    /// can take the entry under its own code in a symbol subtable in format 4. A sequence listed as
    /// the default form takes that entry before the one 0xF000 higher, as
    /// `CTFontGetGlyphsForCharacters` does on macOS 27.0.1 (2026-12-17), while a Core Text line
    /// there draws the entry 0xF000 higher in a font without color glyphs. A sequence that the font
    /// does not list takes the entry under its own code only when the subtable lists nothing 0xF000
    /// higher, as a Core Text line does. Core Text draws some sequences with U+FE0F in Apple Color
    /// Emoji and some in a color glyph of the symbol font, which this method leaves out. None of
    /// the five fonts with a symbol subtable that macOS 27.0.1 installs lists variation sequences
    /// or has color glyphs.
    #[must_use]
    pub fn variation_glyph(&self, character: char, selector: char) -> Option<u16> {
        let cmap = self.model.tables().cmap().ok()?;
        let listed = cmap
            .uvs_subtable()
            .and_then(|(_, sequences)| sequences.map_variant(character, selector));
        let code = u32::from(character);
        let reads_own_code = matches!(self.subtable, Subtable::Symbol(_))
            && code <= 0xFF
            && matches!(selector, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}');
        let own_entry = || {
            reads_own_code
                .then(|| self.mapped_glyph(character))
                .flatten()
        };
        match listed {
            Some(MapVariant::Variant(glyph)) => glyph_id(glyph).filter(|glyph| *glyph != 0),
            Some(MapVariant::UseDefault) => own_entry().or_else(|| self.glyph(character)),
            None => own_entry().filter(|_| {
                char::from_u32(code | 0xF000)
                    .and_then(|shifted| self.mapped_glyph(shifted))
                    .is_none()
            }),
        }
    }

    /// Returns whether the font's character map has a record for `selector` among its variation
    /// sequences, whatever characters that record lists. The record sits in the format 14 or
    /// format 15 subtable that [`Self::variation_glyph`] reads.
    pub(crate) fn has_selector_record(&self, selector: char) -> bool {
        self.model
            .tables()
            .cmap()
            .ok()
            .and_then(|cmap| cmap.uvs_subtable())
            .is_some_and(|(_, sequences)| {
                sequences
                    .var_selector()
                    .binary_search_by_key(&u32::from(selector), |record| {
                        record.var_selector().to_u32()
                    })
                    .is_ok()
            })
    }

    /// Returns whether `glyph` is a color glyph, which a renderer draws in its own colors.
    ///
    /// A glyph is a color glyph when the font has an image for it in its `sbix` or `CBDT` table,
    /// color layers for it in its `COLR` table, or a document for it in its `SVG ` table, as
    /// [`Run::has_color_glyphs`](crate::display_list::Run::has_color_glyphs) defines. An entry
    /// whose image, layers or document is empty or missing does not count. Artwork that uses other
    /// glyphs' artwork counts when that artwork is there, such as an `sbix` entry that names
    /// another glyph's image, a `CBDT` image built from other glyphs' images, or `COLR` layers
    /// that paint another color glyph. For one glyph, the layout follows at most 64 references
    /// from `CBDT` images to other glyphs' images across all strikes and reads at most 64 `COLR`
    /// paints, so references that form a cycle add no artwork. A color font such as Apple Color
    /// Emoji also holds glyphs that are not color glyphs.
    ///
    /// Core Text draws the outline instead of some artwork, so that artwork does not count here
    /// either.
    ///
    /// - An `sbix` image counts only in the PNG, JPEG or TIFF format, tagged `png `, `jpg ` or
    ///   `tiff`, or in the format tagged `emjc`, and only when its header is whole. Core Text
    ///   draws the outline whenever it cannot create an image from the data, which it decides
    ///   from the header without decoding the image. The layout checks these parts of the
    ///   header.
    ///   - A PNG image starts with an `IHDR` chunk, which only Apple's `CgBI` and `iDOT` chunks
    ///     and a `cICP` chunk of 4 bytes may come before. The `IHDR` chunk has a correct CRC, a
    ///     size that is not 0 and values that the PNG specification allows. Every chunk before
    ///     the first `IDAT` chunk, which the image needs, is whole. A critical chunk among them
    ///     is a `CgBI` chunk of 4 bytes or a single `PLTE` chunk, with a correct CRC, and an
    ///     image in indexed color needs the `PLTE` chunk.
    ///   - A JPEG image holds whole marker segments up to the header of its first scan. Every
    ///     marker there has a length that covers its own two bytes, and only fill bytes lie
    ///     between segments. Every frame header for Huffman coding, marked `SOF0` to `SOF3`,
    ///     gives a width, a height and at least one component. A frame header for arithmetic
    ///     coding, marked `SOF9` or `SOF10`, may lack them, and Core Text then reads past it.
    ///     The first scan comes after at least one frame header of either kind that gives
    ///     them. A restart interval segment, marked `DRI`, holds 2 bytes. JPEG images from most
    ///     encoders start with a JFIF segment, marked `APP0`, and Core Text reads them more
    ///     loosely from that marker on. It skips other bytes between segments, reads a shorter
    ///     length as an empty segment and reads a repeated start of image marker without a
    ///     length. When the bytes after the length of the first `APP0` segment start with
    ///     `JFIF`, that length covers the 14 bytes of a JFIF header.
    ///   - A TIFF image holds its whole first image file directory, up to the offset of the
    ///     next one, and that directory gives a width and a height as single integers above 0.
    ///     A 64-bit integer that does not fit in the directory lies within the data. When the
    ///     directory repeats a tag, its first entry gives the value.
    ///   - An `emjc` image starts with `emj1`. Apple Color Emoji on iOS stores its images in
    ///     this format, although Core Text on macOS drew the outline for such an image in
    ///     another font.
    ///
    ///   So an image whose data is damaged after its header still counts, and Core Text draws
    ///   what it can decode of it. Core Text also refuses some headers that pass here, such as a
    ///   JPEG image without a table that its scan uses, a TIFF image that repeats its width with
    ///   another value, or an image whose size is far larger than its data. It draws a few that
    ///   fail here, such as a PNG image with an `fdAT` chunk of an animation before its `IHDR`
    ///   chunk.
    ///
    ///   The header checks of a font share a budget of four times the length of its `sbix` table.
    ///   Each check charges what it reads even where the header ends sooner, which is the whole
    ///   data of the entry or, when more, twice an earlier read at the same offset that fell short
    ///   of it, up to the end of the table. Only entries that overlap entries at other offsets can
    ///   use up the budget. An image whose read would go past it counts when it starts with its
    ///   format's signature, a later image whose read still fits is checked in full, and an answer
    ///   once found stays. In such a table the answer for a glyph can so depend on the glyphs that
    ///   were asked about before it.
    /// - A `COLR` gradient counts only when the header of its color line can be read. A color line
    ///   without stops still counts, and Core Text draws nothing for it.
    /// - A `COLR` transform counts only when its whole matrix can be read.
    ///
    /// Core Text draws no `CBDT` image at all, so a `CBDT` color glyph matters only to a platform
    /// that draws them, such as Android. Every behavior of Core Text here is that of macOS
    /// 27.0.1, and the emoji font is that of iOS 26.5, both observed on 2026-12-17.
    #[must_use]
    pub fn is_color_glyph(&self, glyph: u16) -> bool {
        self.has_bitmap(glyph)
            || self
                .model
                .tables()
                .colr()
                .is_ok_and(|colr| has_colr_layers(&colr, GlyphId::from(glyph)))
            || self.has_svg_document(glyph)
    }

    /// Returns whether the `head` table marks the font as a last-resort font, whose glyphs stand
    /// for whole ranges of characters instead of showing any one of them, as Apple's `LastResort`
    /// font marks itself.
    pub(crate) fn is_last_resort(&self) -> bool {
        self.last_resort
    }

    /// Returns whether the font has a table that can make a glyph a color glyph, so that
    /// [`Self::is_color_glyph`] is false for every glyph when it has none.
    pub(crate) fn has_color_tables(&self) -> bool {
        *self.color_tables.get_or_init(|| {
            let tables = self.model.tables();
            tables.sbix().is_ok()
                || tables.cbdt().is_ok()
                || tables.colr().is_ok()
                || tables.svg().is_ok()
        })
    }

    /// Returns whether the font has an image for `glyph` in its `sbix` or `CBDT` table, as
    /// [`Self::is_color_glyph`] counts one.
    ///
    /// The font keeps the answer for each glyph once it has read the glyph's image, because
    /// checking the header of an image costs time in proportion to the header, and the layout
    /// asks about a glyph many times.
    pub(crate) fn has_bitmap(&self, glyph: u16) -> bool {
        let found = self.bitmaps.get_or_init(|| {
            let tables = self.model.tables();
            (tables.sbix().is_ok() || tables.cblc().is_ok()).then(|| {
                (0..=u16::MAX)
                    .take(usize::try_from(self.model.num_glyphs()).unwrap_or(usize::MAX))
                    .map(|_| AtomicU8::new(UNREAD))
                    .collect()
            })
        });
        let Some(found) = found else {
            return false;
        };
        let Some(state) = found.get(usize::from(glyph)) else {
            return self.reads_bitmap(glyph);
        };
        match state.load(Ordering::Relaxed) {
            UNREAD => {
                let has_bitmap = self.reads_bitmap(glyph);
                let read = if has_bitmap {
                    WITH_BITMAP
                } else {
                    WITHOUT_BITMAP
                };
                state.store(read, Ordering::Relaxed);
                has_bitmap
            }
            read => read == WITH_BITMAP,
        }
    }

    fn reads_bitmap(&self, glyph: u16) -> bool {
        let id = GlyphId::from(glyph);
        let tables = self.model.tables();
        tables
            .sbix()
            .is_ok_and(|sbix| has_sbix_image(&sbix, id, &self.images))
            || tables.cblc().is_ok_and(|cblc| {
                tables
                    .cbdt()
                    .is_ok_and(|cbdt| has_cbdt_image(&cblc, &cbdt, id))
            })
    }

    /// Returns the sources that measure `glyph`, which leave out its image unless
    /// [`Self::has_bitmap`] counts it, because Core Text draws the outline of a glyph whose image
    /// it cannot create.
    ///
    /// An image in any `sbix` strike counts the glyph, but read-fonts measures only a PNG image,
    /// also one a `dupe` entry names, and only in the largest strike, at every size, while Core
    /// Text draws the strike that suits the size. A glyph whose strikes do not all hold a PNG
    /// image that counts can so measure an image that Core Text does not draw at that size, or
    /// fall back to its outline where Core Text draws an image.
    pub(crate) fn extents_sources(&self, glyph: u16) -> GlyphSourceOrder {
        if self.has_bitmap(glyph) {
            GlyphSourceOrder::DEFAULT
        } else {
            SOURCES_WITHOUT_BITMAPS
        }
    }

    /// Returns the extents of `glyph` in font units, from the sources that
    /// [`Self::extents_sources`] gives, which the font measures only the first time.
    pub(crate) fn extents(&self, glyph: u16) -> Option<GlyphExtents<f32>> {
        let measured = &self.measured_extents;
        if let Some(&extents) = measured
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&glyph)
        {
            return extents;
        }
        let extents = self
            .model
            .glyph_metrics()
            .with_extents_source_order(self.extents_sources(glyph))
            .extents(GlyphId::from(glyph));
        measured
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(glyph, extents);
        extents
    }

    /// Returns how far right in font units Core Text draws the outline of `glyph` from where
    /// read-fonts does.
    ///
    /// Core Text moves a TrueType outline so that it starts at the side bearing in `hmtx`, as
    /// read-fonts and HarfBuzz do, but it draws the points of a composite glyph in a font with a
    /// `gvar` table where they are. In Skia on macOS 27.0.1 (2026-12-17), the side bearing of the
    /// acute accent is 901 units left of its origin, and its outline starts 241 units right of it.
    /// Of 883 glyphs in 26 system fonts whose outline starts 2 or more units from their side
    /// bearing, Core Text drew the 14 composite glyphs of Skia where their points are and the other
    /// 869 from their side bearing, among them the glyph of U+0338 in Hoefler Text (macOS 27.0.1,
    /// 2026-12-19).
    pub(crate) fn outline_shift(&self, glyph: u16) -> f32 {
        let id = GlyphId::from(glyph);
        let tables = self.model.tables();
        if tables.gvar().is_err() {
            return 0.0;
        }
        tables
            .glyf()
            .ok()
            .zip(tables.loca(None).ok())
            .zip(tables.hmtx().ok())
            .and_then(|((glyf, loca), hmtx)| {
                let Glyph::Composite(outline) = loca.get_glyf(id, &glyf).ok().flatten()? else {
                    return None;
                };
                Some(f32::from(outline.x_min()) - f32::from(hmtx.side_bearing(id)?))
            })
            .unwrap_or(0.0)
    }

    /// Returns the shape plans that HarfRust compiled for the font.
    pub(crate) fn plans(&self) -> &ShapePlans {
        &self.plans
    }

    /// Returns the height of the font's lowercase letters in font units, as Core Text's
    /// `CTFontGetXHeight` gives it.
    ///
    /// That is the `sxHeight` of the `OS/2` table when the table has one that is not 0. Without it,
    /// Core Text takes the mean of the tops of the glyphs of `x` and `o`, or of `H` and `O` when
    /// the font lacks a lowercase one, and else two thirds of the ascender of the `hhea` table.
    /// [`Self::cap_height`] reads the same places. Of the 674 fonts that macOS 27.0.1 installs and
    /// that Core Text creates by name, 670 have both heights as these rules give them
    /// (2026-12-19). The other four are Webdings and the three Wingdings fonts, which lack those
    /// glyphs.
    pub(crate) fn x_height(&self) -> f64 {
        nonzero(self.model.metrics().x_height)
            .or_else(|| self.mean_top('x', 'o'))
            .or_else(|| self.mean_top('H', 'O'))
            .unwrap_or_else(|| self.ascender() * 2.0 / 3.0)
    }

    /// Returns the height of the font's capital letters in font units, as Core Text's
    /// `CTFontGetCapHeight` gives it.
    ///
    /// That is the `sCapHeight` of the `OS/2` table when the table has one that is not 0, and else
    /// the mean of the tops of the glyphs of `H` and `O`, or eight ninths of the ascender of the
    /// `hhea` table when the font lacks one of them, as [`Self::x_height`] describes.
    pub(crate) fn cap_height(&self) -> f64 {
        nonzero(self.model.metrics().cap_height)
            .or_else(|| self.mean_top('H', 'O'))
            .unwrap_or_else(|| self.ascender() * 8.0 / 9.0)
    }

    /// Returns the mean of the tops of the ink of the glyphs of `first` and `second` in font
    /// units, or `None` when the font draws no ink for one of them.
    fn mean_top(&self, first: char, second: char) -> Option<f64> {
        let top = |character| {
            let extents = self.extents(self.glyph(character)?)?;
            (extents.width > 0.0 || extents.height > 0.0).then_some(f64::from(extents.y_bearing))
        };
        Some(f64::midpoint(top(first)?, top(second)?))
    }

    /// Returns the ascender of the `hhea` table in font units, or one em without the table.
    fn ascender(&self) -> f64 {
        self.model.metrics().hhea_line.map_or_else(
            || f64::from(self.model.units_per_em().max(1)),
            |line| line.ascender.to_f64(),
        )
    }

    /// Returns whether the font has a document for `glyph` in its `SVG ` table that is not
    /// empty.
    pub(crate) fn has_svg_document(&self, glyph: u16) -> bool {
        self.model.tables().svg().is_ok_and(|svg| {
            svg.glyph_data(GlyphId::from(glyph))
                .is_some_and(|document| !document.is_empty())
        })
    }
}

/// Why the layout cannot read a font.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The font has no `cmap` table that can be read, so no character has a glyph.
    MissingCharacterMap,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingCharacterMap => {
                formatter.write_str("the font has no character map that can be read")
            }
        }
    }
}

impl std::error::Error for Error {}

impl fmt::Debug for Font {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Font").finish_non_exhaustive()
    }
}

/// Returns `height`, a height that the `OS/2` table gives, in font units, or `None` when the table
/// gives none or gives 0.
fn nonzero(height: Option<F48Dot16>) -> Option<f64> {
    height.map(F48Dot16::to_f64).filter(|&height| height != 0.0)
}

/// Returns a copy of the `GPOS` table `data` in which no feature lists a lookup and no feature
/// variation applies, or `None` when the table cannot be read.
///
/// The feature list is the one that read-fonts reads, which in version 1.2 is the one that the
/// 32-bit offset names when that offset is not 0. A list that read-fonts reads runs to the end of
/// the table, so its length gives where it starts.
fn without_lookups(data: &[u8]) -> Option<Vec<u8>> {
    let gpos = Gpos::read(FontData::new(data)).ok()?;
    let mut copy = data.to_vec();
    copy.get_mut(gpos.feature_variations_offset_byte_range())?
        .fill(0);
    let extended = gpos
        .feature_list2_offset()
        .is_some_and(|offset| !offset.is_null());
    if !extended && gpos.feature_list_offset().is_null() {
        return Some(copy);
    }
    let list = gpos.feature_list().ok()?;
    let list_start = data.len().checked_sub(list.offset_data().len())?;
    for record in list.feature_records() {
        let feature =
            list_start.checked_add(usize::try_from(record.feature_offset().to_u32()).ok()?)?;
        copy.get_mut(feature.checked_add(2)?..feature.checked_add(4)?)?
            .fill(0);
    }
    Some(copy)
}

/// Returns `value` without its fraction, held to the range of an `i16`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the value lies between two values of a font's `trak` table, which are 16-bit"
)]
fn whole_units(value: f64) -> i32 {
    value
        .trunc()
        .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i32
}

/// Returns the header of the `kerx` table `data` with a subtable count of 0, or `None` when the
/// table is too short to hold a header.
fn without_subtables(data: &[u8]) -> Option<Vec<u8>> {
    let mut header = data.get(..8)?.to_vec();
    header.get_mut(4..8)?.fill(0);
    Some(header)
}

fn glyph_id(glyph: GlyphId) -> Option<u16> {
    u16::try_from(glyph.to_u32()).ok()
}

/// Returns the glyph that `glyphs`, in the order of their characters, gives `character`.
fn listed_glyph(glyphs: &[(char, u16)], character: char) -> Option<u16> {
    let index = glyphs
        .binary_search_by_key(&character, |&(listed, _)| listed)
        .ok()?;
    glyphs.get(index).map(|&(_, glyph)| glyph)
}

/// The encodings whose subtables Core Text reads, best first, as pairs of platform and encoding
/// ids.
const RANKED_ENCODINGS: [(PlatformId, u16); 9] = [
    (PlatformId::Windows, 10),
    (PlatformId::Unicode, 6),
    (PlatformId::Unicode, 4),
    (PlatformId::Windows, 1),
    (PlatformId::Unicode, 3),
    (PlatformId::Unicode, 2),
    (PlatformId::Unicode, 1),
    (PlatformId::Unicode, 0),
    (PlatformId::Windows, 0),
];

/// The bytes that a Macintosh Roman subtable reads differently from Macintosh Roman when its
/// language is Icelandic, Turkish, Croatian or Romanian, because Core Text then reads it in that
/// language's encoding. Each entry gives the subtable's language field, the byte and the
/// character that the byte encodes there.
const ROMAN_LANGUAGE_BYTES: [(u16, u8, char); 39] = [
    (16, 0xA0, '\u{00DD}'),
    (16, 0xDC, '\u{00D0}'),
    (16, 0xDD, '\u{00F0}'),
    (16, 0xDE, '\u{00DE}'),
    (16, 0xDF, '\u{00FE}'),
    (16, 0xE0, '\u{00FD}'),
    (18, 0xDA, '\u{011E}'),
    (18, 0xDB, '\u{011F}'),
    (18, 0xDC, '\u{0130}'),
    (18, 0xDD, '\u{0131}'),
    (18, 0xDE, '\u{015E}'),
    (18, 0xDF, '\u{015F}'),
    (18, 0xF5, '\u{F8A0}'),
    (19, 0xA9, '\u{0160}'),
    (19, 0xAE, '\u{017D}'),
    (19, 0xB4, '\u{2206}'),
    (19, 0xB9, '\u{0161}'),
    (19, 0xBE, '\u{017E}'),
    (19, 0xC6, '\u{0106}'),
    (19, 0xC8, '\u{010C}'),
    (19, 0xD0, '\u{0110}'),
    (19, 0xD8, '\u{F8FF}'),
    (19, 0xD9, '\u{00A9}'),
    (19, 0xDE, '\u{00C6}'),
    (19, 0xDF, '\u{00BB}'),
    (19, 0xE0, '\u{2013}'),
    (19, 0xE6, '\u{0107}'),
    (19, 0xE8, '\u{010D}'),
    (19, 0xF0, '\u{0111}'),
    (19, 0xF9, '\u{03C0}'),
    (19, 0xFA, '\u{00CB}'),
    (19, 0xFD, '\u{00CA}'),
    (19, 0xFE, '\u{00E6}'),
    (38, 0xAE, '\u{0102}'),
    (38, 0xAF, '\u{0218}'),
    (38, 0xBE, '\u{0103}'),
    (38, 0xBF, '\u{0219}'),
    (38, 0xDE, '\u{021A}'),
    (38, 0xDF, '\u{021B}'),
];

/// Whether the subtable at `offset` of the character map's `data` has a format number, which is
/// what Core Text asks of a record before it ranks it.
fn has_format_number(data: FontData<'_>, offset: Offset32) -> bool {
    format_number(data, offset).is_some()
}

/// Returns the format number of the subtable at `offset` of the character map's `data`.
fn format_number(data: FontData<'_>, offset: Offset32) -> Option<u16> {
    data.read_at::<u16>(usize::try_from(offset.to_u32()).ok()?)
        .ok()
}

/// Whether the subtable at `offset` of the character map's `data` is in format 6, 12 or 13 and
/// counts more entries than the character map's bytes hold.
fn reaches_past_end(data: FontData<'_>, offset: Offset32) -> bool {
    let Ok(offset) = usize::try_from(offset.to_u32()) else {
        return false;
    };
    let (count, header, entry) = match data.read_at::<u16>(offset) {
        Ok(6) => (data.read_at::<u16>(offset + 8).map(u32::from), 10, 2),
        Ok(12 | 13) => (data.read_at::<u32>(offset + 12), 16, 12),
        _ => return false,
    };
    count.is_ok_and(|count| {
        usize::try_from(count)
            .ok()
            .and_then(|count| count.checked_mul(entry)?.checked_add(offset + header))
            .is_none_or(|end| end > data.len())
    })
}

/// Returns the glyph that a subtable in format 6, 12 or 13 at `offset` of the character map's
/// `data` lists for `character`, with the codes of its format, reading the entries that the
/// character map's bytes hold when the subtable's count reaches past them, as Core Text does.
/// Those entries can lie in the subtable after it.
///
/// Of a format 12 or 13 subtable, the lookup searches the whole groups the way
/// `CTFontGetGlyphsForCharacters` does on macOS 27.0.1 (2026-12-17). It splits the groups at the
/// middle one, rounded down, goes on with the groups after it when it starts at or below
/// `character` and with those before it otherwise, and takes the group before the place where the
/// search ends. That is the last group that starts at or below `character` when the groups are in
/// order, and the one that `CTFontGetGlyphsForCharacters` finds when they are not, where a Core
/// Text line can give no glyph. A format 13 group has the same layout as a format 12 group, with
/// the glyph of every character in place of the glyph of the first. The glyph of a format 12 group
/// wraps to 0 after 0xFFFFFFFF, as read-fonts and Core Text read it.
fn truncated_glyph(
    data: FontData<'_>,
    offset: Offset32,
    character: char,
) -> Option<(GlyphId, Codes)> {
    let offset = usize::try_from(offset.to_u32()).ok()?;
    let code = u32::from(character);
    match data.read_at::<u16>(offset).ok()? {
        6 => {
            let first = u32::from(data.read_at::<u16>(offset + 6).ok()?);
            let count = u32::from(data.read_at::<u16>(offset + 8).ok()?);
            let entry = code.checked_sub(first).filter(|&entry| entry < count)?;
            let glyph = data
                .read_at::<u16>(offset + 10 + 2 * usize::try_from(entry).ok()?)
                .ok()?;
            Some((GlyphId::from(glyph), Codes::Narrow))
        }
        format @ (12 | 13) => {
            let start = offset + 16;
            let size = size_of::<SequentialMapGroup>();
            let whole = data.len().saturating_sub(start) / size;
            let count = usize::try_from(data.read_at::<u32>(offset + 12).ok()?)
                .map_or(whole, |count| count.min(whole));
            let groups: &[SequentialMapGroup] =
                data.read_array(start..start + size * count).ok()?;
            let (mut low, mut high) = (0, groups.len());
            while low < high {
                let middle = low + (high - low) / 2;
                if groups.get(middle)?.start_char_code() <= code {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            let group = groups
                .get(low.checked_sub(1)?)
                .filter(|group| code <= group.end_char_code())?;
            let glyph = if format == 12 {
                group
                    .start_glyph_id()
                    .wrapping_add(code - group.start_char_code())
            } else {
                group.start_glyph_id()
            };
            Some((GlyphId::new(glyph), Codes::Wide))
        }
        _ => None,
    }
}

fn subtable(cmap: &Cmap<'_>) -> Subtable {
    let records = cmap.encoding_records();
    let data = cmap.offset_data();
    let readable = |offset: Offset32| has_format_number(data, offset);
    let Some(index) = RANKED_ENCODINGS.iter().find_map(|(platform, encoding)| {
        records.iter().position(|record| {
            record.platform_id() == *platform
                && record.encoding_id() == *encoding
                && readable(record.subtable_offset())
        })
    }) else {
        let macintosh = records.iter().any(|record| {
            record.platform_id() == PlatformId::Macintosh && readable(record.subtable_offset())
        });
        return if macintosh {
            macintosh_subtable(cmap)
        } else {
            Subtable::Unread
        };
    };
    let Some(record) = records.get(index) else {
        return Subtable::Unread;
    };
    let read = record.subtable(data);
    let codes = match read {
        Ok(CmapSubtable::Format2(_)) => return Subtable::HighByte(index),
        _ if reaches_past_end(data, record.subtable_offset()) => return Subtable::Truncated(index),
        Ok(CmapSubtable::Format12(_) | CmapSubtable::Format13(_)) => Codes::Wide,
        Ok(CmapSubtable::Format4(_) | CmapSubtable::Format6(_)) => Codes::Narrow,
        _ => return Subtable::Unread,
    };
    let chosen = cmap
        .best_subtable()
        .is_some_and(|(best, _, _)| usize::from(best) == index);
    if record.is_symbol() && matches!(read, Ok(CmapSubtable::Format4(_))) {
        Subtable::Symbol(index)
    } else if chosen && !record.is_symbol() {
        Subtable::Chosen { codes }
    } else {
        Subtable::Direct { index, codes }
    }
}

/// Returns the Macintosh subtables of `cmap` with the glyph that they give each character, and
/// the glyph of the colon where it stands in for U+A789.
///
/// Core Text first tries one Macintosh subtable, the first of the Chinese, Japanese or Korean ones,
/// or else the last Roman one, or else the first of the others, passing over a record whose
/// subtable has no format number but not one whose subtable has a format it cannot parse. When that
/// subtable's encoding is one that Core Text does not read, no character has a glyph. Otherwise
/// Core Text then tries every subtable with a format number in the order of their records, until
/// one gives the character a glyph. Each lists the character under a byte that
/// [`macintosh_characters`] reads for its encoding id, whatever its platform. A subtable in a
/// format other than 0, 2, 4 or 6 gives no glyph. The colon that stands in for U+A789 tries the
/// subtables in the same order, at a byte that [`holds_stand_in_colon`] finds.
fn macintosh_subtable(cmap: &Cmap<'_>) -> Subtable {
    let data = cmap.offset_data();
    let subtables: Vec<_> = cmap
        .encoding_records()
        .iter()
        .filter(|record| has_format_number(data, record.subtable_offset()))
        .map(|record| {
            let subtable = record.subtable(data).ok();
            (record.platform_id(), record.encoding_id(), subtable)
        })
        .collect();
    let first = subtables
        .iter()
        .enumerate()
        .filter(|&(_, &(platform, _, _))| platform == PlatformId::Macintosh)
        .max_by_key(|&(index, &(_, encoding, _))| match encoding {
            1 | 2 | 3 | 25 => (2, subtables.len() - index),
            0 => (1, index),
            _ => (0, subtables.len() - index),
        })
        .map(|(index, _)| index);
    let read = first
        .and_then(|first| subtables.get(first))
        .is_some_and(|(_, encoding, _)| MACINTOSH_ENCODINGS.contains(encoding));
    let mut glyphs = BTreeMap::new();
    let mut stand_in_colon = None;
    for (encoding, subtable) in first
        .into_iter()
        .chain(0..subtables.len())
        .filter(|_| read)
        .filter_map(|index| {
            let (_, encoding, subtable) = subtables.get(index)?;
            Some((encoding, subtable.as_ref()?))
        })
    {
        let language = match subtable {
            CmapSubtable::Format0(subtable) => subtable.language(),
            CmapSubtable::Format2(subtable) => subtable.language(),
            CmapSubtable::Format4(subtable) => subtable.language(),
            CmapSubtable::Format6(subtable) => subtable.language(),
            _ => continue,
        };
        for byte in 0..=u8::MAX {
            let glyph = match subtable {
                CmapSubtable::Format2(subtable) => single_byte_glyph(subtable, byte),
                _ => subtable
                    .map_codepoint(byte)
                    .and_then(glyph_id)
                    .filter(|glyph| *glyph != 0),
            };
            let Some(glyph) = glyph else {
                continue;
            };
            for character in macintosh_characters(*encoding, language, byte) {
                glyphs.entry(character).or_insert(glyph);
            }
            if stand_in_colon.is_none() && holds_stand_in_colon(*encoding, language, byte) {
                stand_in_colon = Some(glyph);
            }
        }
    }
    Subtable::Macintosh(Arc::new(MacintoshGlyphs {
        characters: glyphs.into_iter().collect(),
        stand_in_colon,
    }))
}

/// The encoding ids up to 255 whose subtables Core Text reads, which it takes as text encodings.
///
/// Beyond the script codes of the specification, from Roman, 0, to Central European, 29, they
/// include these encodings.
///
/// | Id | Encoding |
/// | --- | --- |
/// | 33 | Symbol |
/// | 34 | Dingbats |
/// | 35 | Turkish |
/// | 36 | Croatian |
/// | 37 | Icelandic |
/// | 38 | Romanian |
/// | 39 | Celtic |
/// | 40 | Gaelic |
/// | 41 | Keyboard Glyphs |
/// | 140 | Farsi |
/// | 152 | Ukrainian |
/// | 236 | Inuit |
/// | 255 | HFS |
const MACINTOSH_ENCODINGS: [u16; 28] = [
    0, 1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 21, 25, 26, 29, 33, 34, 35, 36, 37, 38, 39, 40, 41, 140,
    152, 236, 255,
];

/// Returns the characters that `byte` encodes in a Macintosh subtable of `encoding` and
/// `language`, as Core Text reads them.
///
/// Symbol, Dingbats and Keyboard Glyphs come from [`encodings`], where a byte can encode more
/// than one character, such as 0x0D for the carriage return and both separators in Keyboard
/// Glyphs. So do the bytes from 0x80 of the other single-byte encodings apart from Roman and its
/// variants, in [`encodings::UPPER_HALVES`], and the other characters of their bytes, in
/// [`encodings::OTHER_CHARACTERS`]. Every other byte encodes at most the one character of
/// [`macintosh_character`]. An Arabic subtable whose language field is 32, Farsi, reads its bytes
/// in Farsi, which puts the Persian digits where Arabic puts the Arabic-Indic ones.
fn macintosh_characters(encoding: u16, language: u16, byte: u8) -> impl Iterator<Item = char> {
    let encoding = match (encoding, language) {
        (4, 32) => 140,
        _ => encoding,
    };
    let listed: &'static [(u8, char)] = match encoding {
        33 => &encodings::SYMBOL,
        34 => &encodings::DINGBATS,
        41 => &encodings::KEYBOARD_GLYPHS,
        _ => &[],
    };
    let upper = byte.checked_sub(0x80).and_then(|index| {
        let (_, half) = encodings::UPPER_HALVES
            .iter()
            .find(|(listed, _)| *listed == encoding)?;
        half.get(usize::from(index))
            .copied()
            .filter(|&unit| unit != 0)
            .and_then(|unit| char::from_u32(u32::from(unit)))
    });
    let others = &encodings::OTHER_CHARACTERS;
    let first = others
        .partition_point(|&(listed, listed_byte, _)| (listed, listed_byte) < (encoding, byte));
    macintosh_character(encoding, language, byte)
        .into_iter()
        .chain(upper)
        .chain(
            listed
                .iter()
                .filter(move |&&(listed, _)| listed == byte)
                .map(|&(_, character)| character),
        )
        .chain(
            others[first..]
                .iter()
                .take_while(move |&&(listed, listed_byte, _)| {
                    (listed, listed_byte) == (encoding, byte)
                })
                .map(|&(_, _, character)| character),
        )
}

/// Whether Core Text finds the colon that stands in for U+A789 at `byte` of a Macintosh subtable
/// of `encoding` and `language`.
///
/// Core Text reads a stand-in the way `CTFontGetGlyphsForCharacters` reads a character, which
/// finds every other stand-in where [`macintosh_characters`] finds it. It finds the colon there
/// too, apart from Arabic, Farsi and Hebrew, where it finds the colon at 0xBA, the colon of
/// right-to-left text, and not at 0x3A, where a line finds it (macOS 27.0.1, 2026-12-17).
fn holds_stand_in_colon(encoding: u16, language: u16, byte: u8) -> bool {
    if matches!(encoding, 4 | 5 | 140) {
        byte == 0xBA
    } else {
        macintosh_characters(encoding, language, byte).any(|character| character == ':')
    }
}

/// Returns the character that `byte` encodes in a Macintosh subtable of `encoding` and
/// `language`, as Core Text reads it, or `None` for a byte that this layout reads no character
/// from or that [`macintosh_characters`] reads from a table.
///
/// Roman, encoding 0, reads the bytes from 0x80 in Macintosh Roman, or in one of four variants
/// when the subtable's language field names it. The variant's own encoding reads them the same
/// way whatever the language.
///
/// | Variant | Language field | Encoding |
/// | --- | --- | --- |
/// | Icelandic | 16 | 37 |
/// | Turkish | 18 | 35 |
/// | Croatian | 19 | 36 |
/// | Romanian | 38 | 38 |
///
/// In plain Macintosh Roman, a control byte, from 0x00 to 0x1F or 0x7F, encodes no character.
///
/// Every other byte below 0x80 encodes the ASCII character of that code in the encodings of
/// [`MACINTOSH_ENCODINGS`], with these exceptions. Japanese puts ¥ at 0x5C and the backslash at
/// 0x80. In Arabic and Farsi, the bytes from the space to the slash encode no ASCII character, and
/// in Hebrew neither do they apart from the ampersand, because those characters lie 0x80 higher
/// there. [`macintosh_characters`] reads the other characters of those bytes, such as U+066B at
/// 0x2E in Arabic, from a table. This function reads nothing from Symbol, Dingbats and Keyboard
/// Glyphs, and no byte from 0x80 of the other single-byte encodings apart from Roman and its
/// variants, because [`macintosh_characters`] reads those from tables. Apart from the backslash in
/// Japanese, it reads no byte from 0x80 of Chinese, Japanese and Korean either, which Core Text
/// reads as the first byte of a character of two.
fn macintosh_character(encoding: u16, language: u16, byte: u8) -> Option<char> {
    let language = match encoding {
        35 => 18,
        36 => 19,
        37 => 16,
        38 => 38,
        _ => language,
    };
    let plain_roman = encoding == 0
        && !ROMAN_LANGUAGE_BYTES
            .iter()
            .any(|&(listed, _, _)| listed == language);
    match (encoding, byte) {
        _ if !MACINTOSH_ENCODINGS.contains(&encoding) => None,
        (0, ..0x20 | 0x7F) if plain_roman => None,
        (0 | 35..=38, 0x80..) => Some(
            ROMAN_LANGUAGE_BYTES
                .iter()
                .find(|&&(listed, listed_byte, _)| listed == language && listed_byte == byte)
                .map_or_else(
                    || MacRomanMapping.decode(byte),
                    |&(_, _, character)| character,
                ),
        ),
        (1, 0x5C) => Some('\u{A5}'),
        (1, 0x80) => Some('\\'),
        (5, 0x26) => Some('&'),
        (4 | 5 | 140, 0x20..=0x2F) | (33 | 34 | 41, _) => None,
        (_, ..0x80) => Some(char::from(byte)),
        _ => None,
    }
}

/// Returns the glyph that a format 2 subtable gives `code`, the way Core Text reads a Unicode
/// subtable.
///
/// The key of the code's high byte gives the byte offset of its subheader, rounded down to an
/// even number, so a key of 0 selects the first subheader for a code below 256. For a code of 256
/// or more, a key below 8 selects no subheader. The subheader's delta is added to the entry that
/// the low byte picks even when the entry is 0, and a result of 0 is no glyph.
fn high_byte_glyph(subtable: &Cmap2<'_>, code: u32) -> Option<u16> {
    let [high, low] = u16::try_from(code).ok()?.to_be_bytes();
    let key = subtable.sub_header_keys().get(usize::from(high))?.get();
    if high != 0 && key < 8 {
        return None;
    }
    let (entry, delta) = subheader_entry(subtable, usize::from(key & !1), low)?;
    let glyph = entry.wrapping_add_signed(delta);
    (glyph != 0).then_some(glyph)
}

/// Returns the glyph that a format 2 subtable gives the single byte `byte`, the way Core Text
/// reads a Macintosh Roman subtable.
///
/// A byte whose key is not 0 starts a two-byte code and has no glyph of its own. Any other byte
/// takes its entry in the first subheader, where an entry of 0 is no glyph whatever the delta.
fn single_byte_glyph(subtable: &Cmap2<'_>, byte: u8) -> Option<u16> {
    if subtable.sub_header_keys().get(usize::from(byte))?.get() != 0 {
        return None;
    }
    let (entry, delta) = subheader_entry(subtable, 0, byte)?;
    (entry != 0)
        .then(|| entry.wrapping_add_signed(delta))
        .filter(|glyph| *glyph != 0)
}

/// Returns the entry that `low` picks in the format 2 subheader at byte `offset` among the
/// subheaders, with the subheader's delta, reading the range offset in whole words.
fn subheader_entry(subtable: &Cmap2<'_>, offset: usize, low: u8) -> Option<(u16, i16)> {
    let data = subtable.offset_data();
    let header = subtable
        .sub_header_keys_byte_range()
        .end
        .checked_add(offset)?;
    let first_code = data.read_at::<u16>(header).ok()?;
    let entry_count = data.read_at::<u16>(header.checked_add(2)?).ok()?;
    let delta = data.read_at::<i16>(header.checked_add(4)?).ok()?;
    let range_offset = data.read_at::<u16>(header.checked_add(6)?).ok()?;
    let entry = u16::from(low).checked_sub(first_code)?;
    if entry >= entry_count {
        return None;
    }
    let position = header
        .checked_add(6)?
        .checked_add(usize::from(range_offset & !1))?
        .checked_add(usize::from(entry) * 2)?;
    Some((data.read_at::<u16>(position).ok()?, delta))
}

/// Returns the characters whose glyphs Core Text draws for `character` when the font has no
/// glyph for it, in the order that Core Text tries them.
fn stand_ins(character: char) -> &'static [char] {
    match character {
        '\t' | '\n' | '\u{B}' | '\u{C}' | '\r' | '\u{85}' | '\u{A0}' | '\u{2028}' | '\u{2029}' => {
            &[' ']
        }
        '\u{2010}' => &['-'],
        '\u{2011}' => &['\u{2010}', '-'],
        '\u{202F}' => &['\u{2009}', '\u{2005}'],
        '\u{A789}' => &[':'],
        '\u{2060}' => &['\u{200B}', '\u{FEFF}'],
        '\u{FEFF}' => &['\u{200B}'],
        _ => &[],
    }
}

/// What stands for no glyph among the [latest glyphs](Font::glyphs), whose ids have 16 bits.
const NO_GLYPH: u32 = u32::MAX;

/// The most references to other glyphs' bitmaps, or the most paints, that the layout follows for
/// one color glyph, which stops it on a font whose references to other glyphs' artwork form a
/// cycle.
const REFERENCE_LIMIT: u8 = 64;

/// A glyph in [`Font::bitmaps`] whose image the font has not read yet.
const UNREAD: u8 = 0;

/// A glyph in [`Font::bitmaps`] without an image that [`Font::has_bitmap`] counts.
const WITHOUT_BITMAP: u8 = 1;

/// A glyph in [`Font::bitmaps`] with an image that [`Font::has_bitmap`] counts.
const WITH_BITMAP: u8 = 2;

/// The sources of [`GlyphSourceOrder::DEFAULT`] other than the `sbix` and `CBDT` images.
const SOURCES_WITHOUT_BITMAPS: GlyphSourceOrder = GlyphSourceOrder::new(&[
    GlyphSource::Colr,
    GlyphSource::Varc,
    GlyphSource::Glyf,
    GlyphSource::Cff2,
    GlyphSource::Cff,
    GlyphSource::Type1,
]);

fn has_sbix_image(sbix: &Sbix<'_>, glyph: GlyphId, images: &Mutex<ImageHeaders>) -> bool {
    let names_glyph = |kind: Tag| kind == Tag::new(b"dupe") || kind == Tag::new(b"flip");
    let table = sbix.offset_data().as_bytes();
    let is_image = |(kind, data): (Tag, &[u8])| is_sbix_image(table, kind, data, images);
    sbix.strikes().iter().any(|strike| {
        strike.is_ok_and(|strike| {
            let image = match sbix_entry(&strike, glyph) {
                Some((kind, data)) if names_glyph(kind) => data
                    .get(..2)
                    .and_then(|id| <[u8; 2]>::try_from(id).ok())
                    .and_then(|id| sbix_entry(&strike, GlyphId::from(u16::from_be_bytes(id)))),
                entry => entry,
            };
            image.is_some_and(is_image)
        })
    })
}

fn sbix_entry<'a>(strike: &Strike<'a>, glyph: GlyphId) -> Option<(Tag, &'a [u8])> {
    let entry = strike.glyph_data(glyph).ok()??;
    let data = entry.data();
    (!data.is_empty()).then(|| (entry.graphic_type(), data))
}

/// What a font has read of the headers of the images in its `sbix` table.
#[derive(Debug, Default)]
struct ImageHeaders {
    /// What the font has read at each offset in the table.
    at: HashMap<usize, ImageHeader>,
    /// How many bytes the font has read at all the offsets together, counted in 64 bits so that
    /// four times the length of the table fits on every target.
    read: u64,
}

/// What a font has read of the header of an `sbix` image at one offset in the table.
#[derive(Clone, Copy, Debug, Default)]
struct ImageHeader {
    /// How many bytes from the offset the font has read.
    read: usize,
    /// The length of the header that those bytes start with, or `None` when they do not start
    /// with a header that Core Text accepts.
    length: Option<usize>,
}

/// Returns whether `data`, the data of an entry of the graphic type `kind` in the `sbix` table
/// whose bytes are `table`, holds an image that Core Text draws, judged by its header.
///
/// An entry counts when it holds the whole header that starts at its offset. Once `images` holds
/// a header for an offset, it answers every entry there without reading. Until then, an entry no
/// longer than the bytes already read there does not count either, and a longer one has the bytes
/// read again, at least twice as many as the last time. The reads at one offset so take fewer than
/// four times as many bytes as its longest entry holds, and the reads in a table where no entry
/// overlaps an entry at another offset fewer than four times as many as the table holds. Entries
/// at different offsets that overlap can make the reads take more, so an entry whose read would
/// take the bytes read past that bound is judged by the signature at its start alone, and a later
/// entry whose read still fits is read.
fn is_sbix_image(table: &[u8], kind: Tag, data: &[u8], images: &Mutex<ImageHeaders>) -> bool {
    let offset = data.as_ptr().addr().wrapping_sub(table.as_ptr().addr());
    let Some(rest) = table.get(offset..).filter(|rest| data.len() <= rest.len()) else {
        return sbix_header_length(kind, data).is_some();
    };
    let mut images = images.lock().unwrap_or_else(PoisonError::into_inner);
    let ImageHeaders { at, read: total } = &mut *images;
    let header = at.entry(offset).or_default();
    if header.length.is_none() && header.read < data.len() {
        let read = data
            .len()
            .max(header.read.saturating_mul(2))
            .min(rest.len());
        let wide = |length: usize| u64::try_from(length).unwrap_or(u64::MAX);
        let after = total.saturating_add(wide(read));
        if after > wide(table.len()).saturating_mul(4) {
            return has_sbix_signature(kind, data);
        }
        *total = after;
        *header = ImageHeader {
            read,
            length: rest
                .get(..read)
                .and_then(|bytes| sbix_header_length(kind, bytes)),
        };
    }
    header.length.is_some_and(|length| length <= data.len())
}

/// Returns whether `data` starts with the signature of the image format of the `sbix` graphic
/// type `kind`.
fn has_sbix_signature(kind: Tag, data: &[u8]) -> bool {
    match &kind.to_be_bytes() {
        b"png " => data.starts_with(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n']),
        b"jpg " => data.starts_with(&[0xFF, 0xD8, 0xFF]),
        b"tiff" => [b"II*\0", b"MM\0*", b"II+\0", b"MM\0+"]
            .iter()
            .any(|signature| data.starts_with(*signature)),
        b"emjc" => data.starts_with(b"emj1"),
        _ => false,
    }
}

/// Returns the length of the header of the image at the start of `data` in the format of the
/// `sbix` graphic type `kind`, or `None` when Core Text does not draw it. The answer depends on no
/// byte past that length, so data shorter than the header gives `None`.
fn sbix_header_length(kind: Tag, data: &[u8]) -> Option<usize> {
    match &kind.to_be_bytes() {
        b"png " => images::png_header_length(data),
        b"jpg " => images::jpeg_header_length(data),
        b"tiff" => images::tiff_header_length(data),
        b"emjc" => data.starts_with(b"emj1").then_some(4),
        _ => None,
    }
}

fn has_cbdt_image(cblc: &Cblc<'_>, cbdt: &Cbdt<'_>, glyph: GlyphId) -> bool {
    let mut budget = REFERENCE_LIMIT;
    cblc.bitmap_sizes().iter().any(|size| {
        let bitmap = |glyph: GlyphId| {
            size.location(cblc.offset_data(), glyph)
                .and_then(|location| cbdt.data(&location))
                .ok()
        };
        bitmap(glyph).is_some_and(|image| has_pixels(&bitmap, &image.content, &mut budget))
    })
}

fn has_pixels<'a>(
    bitmap: &impl Fn(GlyphId) -> Option<BitmapData<'a>>,
    content: &BitmapContent<'a>,
    budget: &mut u8,
) -> bool {
    match content {
        BitmapContent::Data(_, data) => !data.is_empty(),
        BitmapContent::Composite(components) => {
            for component in *components {
                let Some(rest) = budget.checked_sub(1) else {
                    return false;
                };
                *budget = rest;
                if bitmap(GlyphId::from(component.glyph_id()))
                    .is_some_and(|image| has_pixels(bitmap, &image.content, budget))
                {
                    return true;
                }
            }
            false
        }
    }
}

fn has_colr_layers(colr: &Colr<'_>, glyph: GlyphId) -> bool {
    let mut budget = REFERENCE_LIMIT;
    colr.v1_base_glyph(glyph)
        .is_some_and(|(paint, _)| has_paint(colr, &paint, &mut budget))
        || colr.v0_base_glyph(glyph).is_some_and(|layers| {
            !layers.is_empty()
                && colr
                    .layer_records()
                    .and_then(Result::ok)
                    .is_some_and(|records| layers.end <= records.len())
        })
}

/// Returns whether `paint` draws something, after following the paints, layers and color glyphs
/// that it draws through.
fn has_paint(colr: &Colr<'_>, paint: &Paint<'_>, budget: &mut u8) -> bool {
    let Some(rest) = budget.checked_sub(1) else {
        return false;
    };
    *budget = rest;
    match paint {
        Paint::ColrLayers(layers) => {
            let first = usize::try_from(layers.first_layer_index()).unwrap_or(usize::MAX);
            for offset in 0..usize::from(layers.num_layers()) {
                if *budget == 0 {
                    return false;
                }
                let layer = first
                    .checked_add(offset)
                    .and_then(|index| colr.v1_layer(index));
                if layer.is_some_and(|(layer, _)| has_paint(colr, &layer, budget)) {
                    return true;
                }
            }
            false
        }
        Paint::ColrGlyph(reference) => colr
            .v1_base_glyph(reference.glyph_id().into())
            .is_some_and(|(base, _)| has_paint(colr, &base, budget)),
        Paint::Glyph(paint) => has_child(colr, paint.paint(), budget),
        Paint::Glyph2(paint) => has_child(colr, paint.paint(), budget),
        Paint::Transform(paint) => {
            paint.transform().is_ok() && has_child(colr, paint.paint(), budget)
        }
        Paint::VarTransform(paint) => {
            paint.transform().is_ok() && has_child(colr, paint.paint(), budget)
        }
        Paint::Translate(paint) => has_child(colr, paint.paint(), budget),
        Paint::VarTranslate(paint) => has_child(colr, paint.paint(), budget),
        Paint::Scale(paint) => has_child(colr, paint.paint(), budget),
        Paint::VarScale(paint) => has_child(colr, paint.paint(), budget),
        Paint::ScaleAroundCenter(paint) => has_child(colr, paint.paint(), budget),
        Paint::VarScaleAroundCenter(paint) => has_child(colr, paint.paint(), budget),
        Paint::ScaleUniform(paint) => has_child(colr, paint.paint(), budget),
        Paint::VarScaleUniform(paint) => has_child(colr, paint.paint(), budget),
        Paint::ScaleUniformAroundCenter(paint) => has_child(colr, paint.paint(), budget),
        Paint::VarScaleUniformAroundCenter(paint) => has_child(colr, paint.paint(), budget),
        Paint::Rotate(paint) => has_child(colr, paint.paint(), budget),
        Paint::VarRotate(paint) => has_child(colr, paint.paint(), budget),
        Paint::RotateAroundCenter(paint) => has_child(colr, paint.paint(), budget),
        Paint::VarRotateAroundCenter(paint) => has_child(colr, paint.paint(), budget),
        Paint::Skew(paint) => has_child(colr, paint.paint(), budget),
        Paint::VarSkew(paint) => has_child(colr, paint.paint(), budget),
        Paint::SkewAroundCenter(paint) => has_child(colr, paint.paint(), budget),
        Paint::VarSkewAroundCenter(paint) => has_child(colr, paint.paint(), budget),
        Paint::Composite(composite) => {
            has_child(colr, composite.source_paint(), budget)
                || has_child(colr, composite.backdrop_paint(), budget)
        }
        Paint::LinearGradient(paint) => paint.color_line().is_ok(),
        Paint::VarLinearGradient(paint) => paint.color_line().is_ok(),
        Paint::RadialGradient(paint) => paint.color_line().is_ok(),
        Paint::VarRadialGradient(paint) => paint.color_line().is_ok(),
        Paint::SweepGradient(paint) => paint.color_line().is_ok(),
        Paint::VarSweepGradient(paint) => paint.color_line().is_ok(),
        Paint::Solid(_) | Paint::VarSolid(_) => true,
    }
}

fn has_child(colr: &Colr<'_>, child: Result<Paint<'_>, ReadError>, budget: &mut u8) -> bool {
    child.is_ok_and(|child| has_paint(colr, &child, budget))
}
