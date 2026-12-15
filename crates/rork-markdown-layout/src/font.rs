//! Fonts as the layout reads them, through the tables that the platform gives by tag.
//!
//! The platform keeps its own handle for each font, such as a `CTFont` on iOS, and rasterizes
//! glyphs with it. The layout reads the same font's tables, so a glyph id that it finds is the id
//! that the platform draws. It needs no font file and no face index, which a font that an app
//! registered from data or a face inside a collection does not have.

use std::fmt;
use std::sync::Arc;

use read_fonts::TableProvider;
use read_fonts::model::{self, Blob, Source};
use read_fonts::tables::bitmap::BitmapContent;
use read_fonts::tables::cbdt::Cbdt;
use read_fonts::tables::cblc::Cblc;
use read_fonts::tables::cmap::{Cmap, CmapSubtable, MapVariant, PlatformId};
use read_fonts::tables::colr::{Colr, Paint};
use read_fonts::tables::sbix::{Sbix, Strike};
use read_fonts::types::{GlyphId, Tag};

/// The bytes of one font table, which the platform can share without copying them.
pub type TableData = Arc<dyn AsRef<[u8]> + Send + Sync>;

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
/// use std::sync::Arc;
///
/// use rork_markdown_layout::font::{Font, TableData};
///
/// let cmap: TableData = Arc::new(vec![0_u8, 0, 0, 0]);
/// let font = Font::from_tables(move |tag| (&tag == b"cmap").then(|| Arc::clone(&cmap)))?;
/// assert_eq!(font.glyph('A'), None);
/// assert!(!font.is_color_glyph(1));
/// # Ok::<(), rork_markdown_layout::font::Error>(())
/// ```
#[derive(Clone)]
pub struct Font {
    font: model::Font,
    /// The index of the `cmap` subtable that maps characters directly, set only when read-fonts
    /// would read a symbol subtable in a way that Core Text does not.
    direct_subtable: Option<usize>,
}

impl Font {
    /// Creates a font that reads each of its tables through `table`.
    ///
    /// `table` takes a table's tag, such as `*b"cmap"`, and returns the table's bytes, or `None`
    /// when the font has no such table. The font calls it at most once for each tag, the first
    /// time it needs that table, on whichever thread needs it. It never asks for a `DMAP` table,
    /// because Core Text maps characters without one. The font keeps the bytes for as long as the
    /// font or one of its clones lives.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingCharacterMap`] when `table` gives no `cmap` table, or one whose
    /// list of subtables is cut short.
    pub fn from_tables<F>(table: F) -> Result<Self, Error>
    where
        F: Fn([u8; 4]) -> Option<TableData> + Send + Sync + 'static,
    {
        let table = move |tag: Tag| {
            if tag == Tag::new(b"DMAP") {
                None
            } else {
                table(tag.to_be_bytes()).map(Blob::Shared)
            }
        };
        let table: Arc<dyn Fn(Tag) -> Option<Blob> + Send + Sync> = Arc::new(table);
        let font = model::Font::new(Source::from(table), 0)
            .filter(|font| {
                font.tables().cmap().is_ok_and(|cmap| {
                    cmap.encoding_records().len() == usize::from(cmap.num_tables())
                })
            })
            .ok_or(Error::MissingCharacterMap)?;
        let direct_subtable = font
            .tables()
            .cmap()
            .ok()
            .and_then(|cmap| direct_subtable(&cmap));
        Ok(Self {
            font,
            direct_subtable,
        })
    }

    /// Returns the glyph that the font's character map gives `character`, or `None` when it
    /// gives none.
    ///
    /// When the character map has a Unicode subtable, only that subtable answers, as in Core
    /// Text, even when a Windows symbol subtable also lists the character. As in Core Text too, a
    /// font whose only map is a symbol subtable in format 4 also gives a character from U+0000
    /// to U+00FF the glyph that the subtable lists from U+F000 to U+F0FF. Glyph ids are 16 bits,
    /// as in the display list and in Core Text, so a glyph above 65,535 counts as none.
    #[must_use]
    pub fn glyph(&self, character: char) -> Option<u16> {
        let glyph = match self.direct_subtable {
            Some(index) => {
                let cmap = self.font.tables().cmap().ok()?;
                let record = cmap.encoding_records().get(index)?;
                record
                    .subtable(cmap.offset_data())
                    .ok()?
                    .map_codepoint(character)
            }
            None => self.font.charmap().map_unicode(character),
        };
        glyph_id(glyph.filter(|glyph| *glyph != GlyphId::NOTDEF)?)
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
        let (_, sequences) = self.font.tables().cmap().ok()?.uvs_subtable()?;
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
    /// whose image, layers or document is empty or missing does not count. An `sbix` entry that
    /// names another glyph's image, or a `CBDT` image built from other glyphs' images, counts
    /// when one of those images is there. A color font such as Apple Color Emoji also holds
    /// glyphs that are not color glyphs.
    #[must_use]
    pub fn is_color_glyph(&self, glyph: u16) -> bool {
        let glyph = GlyphId::from(glyph);
        let tables = self.font.tables();
        tables.sbix().is_ok_and(|sbix| has_sbix_image(&sbix, glyph))
            || tables.cblc().is_ok_and(|cblc| {
                tables
                    .cbdt()
                    .is_ok_and(|cbdt| has_cbdt_image(&cblc, &cbdt, glyph))
            })
            || tables
                .colr()
                .is_ok_and(|colr| has_colr_layers(&colr, glyph))
            || tables.svg().is_ok_and(|svg| {
                svg.glyph_data(glyph)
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

fn direct_subtable(cmap: &Cmap<'_>) -> Option<usize> {
    let (index, record, subtable) = cmap.best_subtable()?;
    if !record.is_symbol() {
        return None;
    }
    unicode_subtable(cmap)
        .or_else(|| (!matches!(subtable, CmapSubtable::Format4(_))).then_some(usize::from(index)))
}

fn unicode_subtable(cmap: &Cmap<'_>) -> Option<usize> {
    let records = cmap.encoding_records();
    UNICODE_SUBTABLES.iter().find_map(|(platform, encoding)| {
        records.iter().position(|record| {
            record.platform_id() == *platform
                && record.encoding_id() == *encoding
                && record.subtable(cmap.offset_data()).is_ok_and(|subtable| {
                    matches!(
                        subtable,
                        CmapSubtable::Format0(_)
                            | CmapSubtable::Format4(_)
                            | CmapSubtable::Format6(_)
                            | CmapSubtable::Format10(_)
                            | CmapSubtable::Format12(_)
                            | CmapSubtable::Format13(_)
                    )
                })
        })
    })
}

fn has_sbix_image(sbix: &Sbix<'_>, glyph: GlyphId) -> bool {
    let dupe = Tag::new(b"dupe");
    sbix.strikes().iter().any(|strike| {
        strike.is_ok_and(|strike| match sbix_entry(&strike, glyph) {
            Some((kind, data)) if kind == dupe => data
                .get(..2)
                .and_then(|id| <[u8; 2]>::try_from(id).ok())
                .and_then(|id| sbix_entry(&strike, GlyphId::from(u16::from_be_bytes(id))))
                .is_some_and(|(kind, _)| kind != dupe),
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
        let has_pixels = |glyph: GlyphId| {
            bitmap(glyph).is_some_and(
                |bitmap| matches!(bitmap.content, BitmapContent::Data(_, data) if !data.is_empty()),
            )
        };
        bitmap(glyph).is_some_and(|bitmap| match bitmap.content {
            BitmapContent::Data(_, data) => !data.is_empty(),
            BitmapContent::Composite(components) => components
                .iter()
                .any(|component| has_pixels(GlyphId::from(component.glyph_id()))),
        })
    })
}

fn has_colr_layers(colr: &Colr<'_>, glyph: GlyphId) -> bool {
    let has_v1_paint = colr
        .v1_base_glyph(glyph)
        .is_some_and(|(paint, _)| match paint {
            Paint::ColrLayers(layers) => {
                let end = u64::from(layers.first_layer_index()) + u64::from(layers.num_layers());
                layers.num_layers() > 0
                    && colr
                        .layer_list()
                        .and_then(Result::ok)
                        .is_some_and(|list| end <= u64::from(list.num_layers()))
            }
            _ => true,
        });
    has_v1_paint
        || colr.v0_base_glyph(glyph).is_some_and(|layers| {
            !layers.is_empty()
                && colr
                    .layer_records()
                    .and_then(Result::ok)
                    .is_some_and(|records| layers.end <= records.len())
        })
}
