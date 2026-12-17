//! Fonts as the layout reads them, through the tables that the platform gives by tag.
//!
//! The platform keeps its own handle for each font, such as a `CTFont` on iOS, and rasterizes
//! glyphs with it. The layout reads the same font's tables, so a glyph id that it finds is the id
//! that the platform draws. It needs no font file and no face index, which a font that an app
//! registered from data or a face inside a collection does not have.

use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use read_fonts::model::{self, Blob, Source};
use read_fonts::tables::bitmap::{BitmapContent, BitmapData};
use read_fonts::tables::cbdt::Cbdt;
use read_fonts::tables::cblc::Cblc;
use read_fonts::tables::cmap::{Cmap, CmapSubtable, MapVariant, PlatformId};
use read_fonts::tables::colr::{Colr, Paint};
use read_fonts::tables::gpos::Gpos;
use read_fonts::tables::sbix::{Sbix, Strike};
use read_fonts::types::{GlyphId, Tag};
use read_fonts::{FontData, FontRead, ReadError, TableProvider};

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

    fn blob(&self, tag: Tag) -> Option<Blob> {
        self.get(tag.to_be_bytes()).map(|data| Blob::Shared(data.0))
    }
}

/// The `cmap` subtable that maps characters, which is the one that Core Text reads.
#[derive(Clone, Copy)]
enum Subtable {
    /// The subtable that read-fonts chooses, read the way read-fonts reads it.
    Chosen,
    /// The subtable at this index, read directly, where read-fonts would read a symbol
    /// subtable in a way that Core Text does not.
    Direct(usize),
    /// A format 10 subtable, which Core Text does not read, so that no character has a glyph.
    Unread,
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
            .map_or(Subtable::Chosen, |cmap| subtable(&cmap));
        Ok(Self {
            model: font,
            subtable,
            tables,
            unpositioned_default: Arc::default(),
            unpositioned: Arc::default(),
        })
    }

    /// Returns the glyph that the font's character map gives `character`, read the way Core Text
    /// reads it, or `None` when it gives none and Core Text would take the character from
    /// another font.
    ///
    /// The glyph comes from one subtable of the character map. When the character map has a
    /// Unicode subtable, only that subtable answers, even when a Windows symbol subtable also
    /// lists the character. A font whose only map is a symbol subtable in format 4 also gives a
    /// character from U+0000 to U+00FF the glyph that the subtable lists from U+F000 to U+F0FF.
    /// When the subtable that answers is in format 10, no character has a glyph, even one that
    /// another subtable lists. A Macintosh subtable, or one in format 0, is read the way
    /// read-fonts reads it, which can differ from Core Text. Glyph ids are 16 bits, as in the
    /// display list and in Core Text, so a glyph above 65,535 counts as none.
    ///
    /// When the subtable gives a character no glyph, Core Text draws the glyph of a stand-in
    /// character, and so does this method. It tries the stand-ins in order.
    ///
    /// | Character | Stand-ins |
    /// |---|---|
    /// | U+0009, U+000A, U+000D, U+00A0, U+2028, U+2029 | U+0020 |
    /// | U+2010 | U+002D |
    /// | U+2011 | U+2010, U+002D |
    /// | U+202F | U+2009, U+2005 |
    /// | U+A789 | U+003A |
    /// | U+2060 | U+200B, U+FEFF |
    /// | U+FEFF | U+200B |
    ///
    /// Every rule here follows Core Text on macOS 27.0.1, observed on 2026-12-15 and
    /// 2026-12-16.
    #[must_use]
    pub fn glyph(&self, character: char) -> Option<u16> {
        self.mapped_glyph(character).or_else(|| {
            stand_ins(character)
                .iter()
                .find_map(|stand_in| self.mapped_glyph(*stand_in))
        })
    }

    /// Returns the glyph that the character map's subtable lists for `character`.
    fn mapped_glyph(&self, character: char) -> Option<u16> {
        let glyph = match self.subtable {
            Subtable::Chosen => self.model.charmap().map_unicode(character),
            Subtable::Direct(index) => {
                let cmap = self.model.tables().cmap().ok()?;
                let record = cmap.encoding_records().get(index)?;
                record
                    .subtable(cmap.offset_data())
                    .ok()?
                    .map_codepoint(character)
            }
            Subtable::Unread => None,
        };
        glyph_id(glyph.filter(|glyph| *glyph != GlyphId::NOTDEF)?)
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
            subtable: self.subtable,
            tables: Arc::clone(&self.tables),
            unpositioned_default: Arc::clone(&self.unpositioned_default),
            unpositioned: Arc::default(),
        }
    }

    pub(crate) fn model(&self) -> &model::Font {
        &self.model
    }

    /// Returns this font with a `GPOS` table whose features look nothing up and a `kerx` table
    /// without subtables, or `None` when the font has neither table or one that cannot be read.
    ///
    /// HarfRust picks how it normalizes text, whether it zeroes the advances of marks and which
    /// table positions glyphs by whether a font has these tables and a `mark` feature, not by
    /// what the lookups and subtables do. Shaping with the returned font therefore gives the same
    /// glyphs and advances as shaping with this one, apart from what the two tables add.
    pub(crate) fn unpositioned(&self) -> Option<&model::Font> {
        self.unpositioned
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
            .as_ref()
    }

    /// Returns the glyph that the font gives the variation sequence of `character` followed by
    /// `selector`, or `None` when the font does not list the sequence.
    ///
    /// A font lists its variation sequences in a format 14 or format 15 subtable of its
    /// character map. When it has both, the format 15 subtable answers. A sequence listed as the
    /// default form gets the glyph that [`Font::glyph`] gives `character`. As there, a glyph
    /// above 65,535 counts as none.
    #[must_use]
    pub fn variation_glyph(&self, character: char, selector: char) -> Option<u16> {
        let (_, sequences) = self.model.tables().cmap().ok()?.uvs_subtable()?;
        match sequences.map_variant(character, selector)? {
            MapVariant::UseDefault => self.glyph(character),
            MapVariant::Variant(glyph) => glyph_id(glyph).filter(|glyph| *glyph != 0),
        }
    }

    /// Returns whether `glyph` is a color glyph, which a renderer draws in its own colors.
    ///
    /// A glyph is a color glyph when the font has an image for it in its `sbix` or `CBDT` table,
    /// color layers for it in its `COLR` table, or a document for it in its `SVG ` table, as
    /// [`Run::has_color_glyphs`](crate::display_list::Run::has_color_glyphs) defines. An entry
    /// whose image, layers or document is empty or missing does not count. Artwork that uses other
    /// glyphs' artwork counts when that artwork is there, such as an `sbix` entry that names
    /// another glyph's image, a `CBDT` image built from other glyphs' images, or `COLR` layers
    /// that paint another color glyph. Only the first 64 images and paints that such references
    /// reach count, so references that form a cycle add no artwork. A color font such as Apple
    /// Color Emoji also holds glyphs that are not color glyphs.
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

    /// Returns whether the font has an image for `glyph` in its `sbix` or `CBDT` table, as
    /// [`Self::is_color_glyph`] counts one.
    pub(crate) fn has_bitmap(&self, glyph: u16) -> bool {
        let id = GlyphId::from(glyph);
        let tables = self.model.tables();
        tables.sbix().is_ok_and(|sbix| has_sbix_image(&sbix, id))
            || tables.cblc().is_ok_and(|cblc| {
                tables
                    .cbdt()
                    .is_ok_and(|cbdt| has_cbdt_image(&cblc, &cbdt, id))
            })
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

/// The Unicode subtables in the order that read-fonts prefers them after a symbol subtable, as
/// pairs of platform and encoding ids.
const UNICODE_SUBTABLES: [(PlatformId, u16); 8] = [
    (PlatformId::Windows, 10),
    (PlatformId::Unicode, 6),
    (PlatformId::Unicode, 4),
    (PlatformId::Windows, 1),
    (PlatformId::Unicode, 3),
    (PlatformId::Unicode, 2),
    (PlatformId::Unicode, 1),
    (PlatformId::Unicode, 0),
];

fn subtable(cmap: &Cmap<'_>) -> Subtable {
    let Some((index, record, chosen)) = cmap.best_subtable() else {
        return Subtable::Chosen;
    };
    let (read, subtable) = if !record.is_symbol() {
        (chosen, Subtable::Chosen)
    } else if let Some((unicode_index, unicode)) = unicode_subtable(cmap) {
        (unicode, Subtable::Direct(unicode_index))
    } else if matches!(chosen, CmapSubtable::Format4(_)) {
        (chosen, Subtable::Chosen)
    } else {
        (chosen, Subtable::Direct(usize::from(index)))
    };
    if matches!(read, CmapSubtable::Format10(_)) {
        Subtable::Unread
    } else {
        subtable
    }
}

fn unicode_subtable<'a>(cmap: &Cmap<'a>) -> Option<(usize, CmapSubtable<'a>)> {
    let records = cmap.encoding_records();
    UNICODE_SUBTABLES.iter().find_map(|(platform, encoding)| {
        records.iter().enumerate().find_map(|(index, record)| {
            if record.platform_id() != *platform || record.encoding_id() != *encoding {
                return None;
            }
            let subtable = record.subtable(cmap.offset_data()).ok()?;
            matches!(
                subtable,
                CmapSubtable::Format0(_)
                    | CmapSubtable::Format4(_)
                    | CmapSubtable::Format6(_)
                    | CmapSubtable::Format10(_)
                    | CmapSubtable::Format12(_)
                    | CmapSubtable::Format13(_)
            )
            .then_some((index, subtable))
        })
    })
}

/// Returns the characters whose glyphs Core Text draws for `character` when the font has no
/// glyph for it, in the order that Core Text tries them.
fn stand_ins(character: char) -> &'static [char] {
    match character {
        '\t' | '\n' | '\r' | '\u{A0}' | '\u{2028}' | '\u{2029}' => &[' '],
        '\u{2010}' => &['-'],
        '\u{2011}' => &['\u{2010}', '-'],
        '\u{202F}' => &['\u{2009}', '\u{2005}'],
        '\u{A789}' => &[':'],
        '\u{2060}' => &['\u{200B}', '\u{FEFF}'],
        '\u{FEFF}' => &['\u{200B}'],
        _ => &[],
    }
}

/// The most images or paints that the layout reads for one color glyph, which stops it on a font
/// whose references to other glyphs' artwork form a cycle.
const REFERENCE_LIMIT: u8 = 64;

fn has_sbix_image(sbix: &Sbix<'_>, glyph: GlyphId) -> bool {
    let names_glyph = |kind: Tag| kind == Tag::new(b"dupe") || kind == Tag::new(b"flip");
    sbix.strikes().iter().any(|strike| {
        strike.is_ok_and(|strike| match sbix_entry(&strike, glyph) {
            Some((kind, data)) if names_glyph(kind) => data
                .get(..2)
                .and_then(|id| <[u8; 2]>::try_from(id).ok())
                .and_then(|id| sbix_entry(&strike, GlyphId::from(u16::from_be_bytes(id))))
                .is_some_and(|(kind, _)| !names_glyph(kind)),
            Some(_) => true,
            None => false,
        })
    })
}

fn sbix_entry<'a>(strike: &Strike<'a>, glyph: GlyphId) -> Option<(Tag, &'a [u8])> {
    let entry = strike.glyph_data(glyph).ok()??;
    let data = entry.data();
    (!data.is_empty()).then(|| (entry.graphic_type(), data))
}

fn has_cbdt_image(cblc: &Cblc<'_>, cbdt: &Cbdt<'_>, glyph: GlyphId) -> bool {
    cblc.bitmap_sizes().iter().any(|size| {
        let bitmap = |glyph: GlyphId| {
            size.location(cblc.offset_data(), glyph)
                .and_then(|location| cbdt.data(&location))
                .ok()
        };
        let mut budget = REFERENCE_LIMIT;
        has_pixels(&bitmap, glyph, &mut budget)
    })
}

fn has_pixels<'a>(
    bitmap: &impl Fn(GlyphId) -> Option<BitmapData<'a>>,
    glyph: GlyphId,
    budget: &mut u8,
) -> bool {
    let Some(rest) = budget.checked_sub(1) else {
        return false;
    };
    *budget = rest;
    match bitmap(glyph).map(|image| image.content) {
        Some(BitmapContent::Data(_, data)) => !data.is_empty(),
        Some(BitmapContent::Composite(components)) => {
            for component in components {
                if *budget == 0 {
                    return false;
                }
                if has_pixels(bitmap, GlyphId::from(component.glyph_id()), budget) {
                    return true;
                }
            }
            false
        }
        None => false,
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
        Paint::Transform(paint) => has_child(colr, paint.paint(), budget),
        Paint::VarTransform(paint) => has_child(colr, paint.paint(), budget),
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
        Paint::Solid(_)
        | Paint::VarSolid(_)
        | Paint::LinearGradient(_)
        | Paint::VarLinearGradient(_)
        | Paint::RadialGradient(_)
        | Paint::VarRadialGradient(_)
        | Paint::SweepGradient(_)
        | Paint::VarSweepGradient(_) => true,
    }
}

fn has_child(colr: &Colr<'_>, child: Result<Paint<'_>, ReadError>, budget: &mut u8) -> bool {
    child.is_ok_and(|child| has_paint(colr, &child, budget))
}
