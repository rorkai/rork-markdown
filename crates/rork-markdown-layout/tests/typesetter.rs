//! Lays out paragraphs with fonts whose tables the tests write by hand, as the OpenType
//! specification lays them out, and checks the lines, runs and glyphs of their display lists.
//!
//! The fonts have 1,000 units to the em and are laid out at 10 points, so 100 units are a point.

use std::collections::HashMap;
use std::iter;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use icu_segmenter::LineSegmenter;
use icu_segmenter::options::LineBreakOptions;
use rork_markdown_layout::analysis::BreakIterator;
use rork_markdown_layout::display_list::{
    FormulaPiece, LineGroup, LineGroupContents, MAX_GLYPHS, WritingDirection,
};
use rork_markdown_layout::fallback::{FallbackCache, FallbackProvider};
use rork_markdown_layout::font::{self, Font, TableData};
use rork_markdown_layout::math::{self, FormulaLayout, MathGlyph, MathRule};
use rork_markdown_layout::shape::{
    FeatureSetting, FontInstance, FontMatrix, FontMetrics, SegmentProperties, shape,
};
use rork_markdown_layout::typesetter::{
    DisplayFormula, Error, InlineFormula, ParagraphLayout, ParagraphStyle, StyleRun, TabAlignment,
    TabStop, Typesetter,
};
use thread_time::thread_time;

mod thread_time;

fn bytes(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// A glyph with the reach of its ink across and up from its origin, in font units.
type Outline = (u16, (i16, i16), (i16, i16));

/// A font whose glyph `n` is the `n`th entry of `glyphs`, counting from 1, with the characters
/// that map to it and its advance in font units.
struct TestFont {
    glyphs: Vec<(&'static str, u16)>,
    line: (i16, i16, i16),
    ink: Vec<Outline>,
    side_bearings: Vec<(u16, i16)>,
    components: Vec<(u16, u16)>,
    variable: bool,
    tables: Vec<([u8; 4], Vec<u8>)>,
    flags: u16,
    selectors: Vec<char>,
}

impl TestFont {
    fn new(glyphs: &[(&'static str, u16)]) -> Self {
        Self {
            glyphs: glyphs.to_vec(),
            line: (800, -200, 0),
            ink: Vec::new(),
            side_bearings: Vec::new(),
            components: Vec::new(),
            variable: false,
            tables: Vec::new(),
            flags: 0,
            selectors: Vec::new(),
        }
    }

    /// Adds a format 14 subtable to the character map with a record for each of `selectors` that
    /// lists no variation sequence.
    fn selector_records(mut self, selectors: &[char]) -> Self {
        self.selectors = selectors.to_vec();
        self
    }

    /// Sets the flag of the `head` table that marks a last-resort font.
    fn last_resort(mut self) -> Self {
        self.flags = 0x4000;
        self
    }

    /// Sets the ascender, descender and line gap of the `hhea` table.
    fn line(mut self, ascender: i16, descender: i16, line_gap: i16) -> Self {
        self.line = (ascender, descender, line_gap);
        self
    }

    /// Gives glyph `glyph` an outline whose ink reaches from `lowest` to `highest`, and from its
    /// origin to 100 units right of it.
    fn ink(self, glyph: u16, lowest: i16, highest: i16) -> Self {
        self.outline(glyph, (0, 100), (lowest, highest))
    }

    /// Gives glyph `glyph` an outline whose ink reaches across `left..right` and up across
    /// `lowest..highest`, in font units from its origin.
    fn outline(
        mut self,
        glyph: u16,
        (left, right): (i16, i16),
        (lowest, highest): (i16, i16),
    ) -> Self {
        self.ink.push((glyph, (left, right), (lowest, highest)));
        self
    }

    /// Gives glyph `glyph` a side bearing of `left` font units in `hmtx`, wherever its outline
    /// starts.
    fn side_bearing(mut self, glyph: u16, left: i16) -> Self {
        self.side_bearings.push((glyph, left));
        self
    }

    /// Makes glyph `glyph` a composite glyph whose one component is glyph `component`, which
    /// [`Self::outline`] gives an outline, at the composite glyph's origin.
    fn component(mut self, glyph: u16, component: u16) -> Self {
        self.components.push((glyph, component));
        self
    }

    /// Adds a `gvar` table that varies no glyph.
    fn variable(mut self) -> Self {
        self.variable = true;
        self
    }

    fn table(mut self, tag: [u8; 4], table: Vec<u8>) -> Self {
        self.tables.push((tag, table));
        self
    }

    fn glyph_count(&self) -> u16 {
        u16::try_from(self.glyphs.len() + 1).unwrap_or(u16::MAX)
    }

    /// Returns a character map with a format 12 subtable that maps the characters of each glyph,
    /// and a format 14 subtable when [`Self::selector_records`] asks for one.
    fn character_map(&self) -> Vec<u8> {
        let mut groups: Vec<(u32, u16)> = self
            .glyphs
            .iter()
            .zip(1..)
            .flat_map(|((characters, _), glyph)| {
                characters
                    .chars()
                    .map(move |character| (u32::from(character), glyph))
            })
            .collect();
        groups.sort_unstable();
        let mut selectors: Vec<u32> = self.selectors.iter().map(|&s| u32::from(s)).collect();
        selectors.sort_unstable();
        let sequences = if selectors.is_empty() {
            Vec::new()
        } else {
            let mut subtable = bytes(&[
                &14_u16.to_be_bytes(),
                &u32::try_from(10 + 11 * selectors.len())
                    .unwrap_or(0)
                    .to_be_bytes(),
                &u32::try_from(selectors.len()).unwrap_or(0).to_be_bytes(),
            ]);
            for selector in selectors {
                subtable.extend(bytes(&[&selector.to_be_bytes()[1..], &[0; 8]]));
            }
            subtable
        };
        let records = if sequences.is_empty() { 1_u16 } else { 2 };
        let first = 4 + 8 * u32::from(records);
        let mut cmap = bytes(&[&0_u16.to_be_bytes(), &records.to_be_bytes()]);
        if !sequences.is_empty() {
            cmap.extend(bytes(&[
                &0_u16.to_be_bytes(),
                &5_u16.to_be_bytes(),
                &first.to_be_bytes(),
            ]));
        }
        let mapped = first + u32::try_from(sequences.len()).unwrap_or(0);
        cmap.extend(bytes(&[
            &3_u16.to_be_bytes(),
            &10_u16.to_be_bytes(),
            &mapped.to_be_bytes(),
        ]));
        cmap.extend(sequences);
        cmap.extend(bytes(&[
            &12_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &u32::try_from(16 + 12 * groups.len())
                .unwrap_or(0)
                .to_be_bytes(),
            &0_u32.to_be_bytes(),
            &u32::try_from(groups.len()).unwrap_or(0).to_be_bytes(),
        ]));
        for (character, glyph) in groups {
            cmap.extend(bytes(&[
                &character.to_be_bytes(),
                &character.to_be_bytes(),
                &u32::from(glyph).to_be_bytes(),
            ]));
        }
        cmap
    }

    fn instance(self) -> Result<FontInstance, font::Error> {
        let count = self.glyph_count();
        let cmap = self.character_map();
        let (ascender, descender, line_gap) = self.line;
        let mut head = vec![0_u8; 54];
        head[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
        head[12..16].copy_from_slice(&0x5F0F_3CF5_u32.to_be_bytes());
        head[16..18].copy_from_slice(&self.flags.to_be_bytes());
        head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
        head[38..40].copy_from_slice(&descender.to_be_bytes());
        head[42..44].copy_from_slice(&ascender.to_be_bytes());
        head[50..52].copy_from_slice(&1_i16.to_be_bytes());
        let mut hhea = vec![0_u8; 36];
        hhea[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
        hhea[4..6].copy_from_slice(&ascender.to_be_bytes());
        hhea[6..8].copy_from_slice(&descender.to_be_bytes());
        hhea[8..10].copy_from_slice(&line_gap.to_be_bytes());
        hhea[34..36].copy_from_slice(&count.to_be_bytes());
        let hmtx: Vec<u8> = std::iter::once(0)
            .chain(self.glyphs.iter().map(|(_, advance)| *advance))
            .zip(0..)
            .flat_map(|(advance, glyph)| {
                let left = self
                    .side_bearings
                    .iter()
                    .find(|(id, _)| *id == glyph)
                    .map(|(_, left)| *left)
                    .or_else(|| {
                        self.ink
                            .iter()
                            .find(|(id, ..)| *id == glyph)
                            .map(|(_, (left, _), _)| *left)
                    })
                    .unwrap_or(0);
                bytes(&[&advance.to_be_bytes(), &left.to_be_bytes()])
            })
            .collect();
        let maxp = bytes(&[&0x0000_5000_u32.to_be_bytes(), &count.to_be_bytes()]);
        let offsets = 2 * (u32::from(count) + 1);
        let gvar = bytes(&[
            &1_u16.to_be_bytes(),
            &[0; 6],
            &(20 + offsets).to_be_bytes(),
            &count.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &(20 + offsets).to_be_bytes(),
            &vec![0; usize::try_from(offsets).unwrap_or(0)],
        ]);
        let mut tables: HashMap<[u8; 4], TableData> = [
            (*b"cmap", cmap),
            (*b"head", head),
            (*b"hhea", hhea),
            (*b"hmtx", hmtx),
            (*b"maxp", maxp),
        ]
        .into_iter()
        .chain(self.variable.then_some((*b"gvar", gvar)))
        .chain(self.outlines())
        .chain(self.tables)
        .map(|(tag, data)| (tag, TableData::from_owner(data)))
        .collect();
        tables.shrink_to_fit();
        let font = Font::from_tables(move |tag| tables.get(&tag).cloned())?;
        Ok(FontInstance::with_point_size(font, 10.0))
    }

    /// Returns `glyf` and `loca` tables in which each glyph that [`Self::outline`] names is a line
    /// from its lowest left to its highest right point and each glyph that [`Self::component`]
    /// names is that line of its component, or nothing when [`Self::outline`] names no glyph.
    fn outlines(&self) -> Vec<([u8; 4], Vec<u8>)> {
        if self.ink.is_empty() {
            return Vec::new();
        }
        let mut glyf = Vec::new();
        let mut loca = Vec::new();
        for glyph in 0..self.glyph_count() {
            loca.extend(u32::try_from(glyf.len()).unwrap_or(0).to_be_bytes());
            if let Some(&(_, (left, right), (lowest, highest))) =
                self.ink.iter().find(|(id, ..)| *id == glyph)
            {
                glyf.extend(bytes(&[
                    &1_i16.to_be_bytes(),
                    &left.to_be_bytes(),
                    &lowest.to_be_bytes(),
                    &right.to_be_bytes(),
                    &highest.to_be_bytes(),
                    &1_u16.to_be_bytes(),
                    &0_u16.to_be_bytes(),
                    &[1, 1],
                    &left.to_be_bytes(),
                    &(right - left).to_be_bytes(),
                    &lowest.to_be_bytes(),
                    &(highest - lowest).to_be_bytes(),
                ]));
            } else if let Some((component, &(_, (left, right), (lowest, highest)))) = self
                .components
                .iter()
                .find(|(id, _)| *id == glyph)
                .and_then(|&(_, component)| {
                    Some((
                        component,
                        self.ink.iter().find(|(id, ..)| *id == component)?,
                    ))
                })
            {
                glyf.extend(bytes(&[
                    &(-1_i16).to_be_bytes(),
                    &left.to_be_bytes(),
                    &lowest.to_be_bytes(),
                    &right.to_be_bytes(),
                    &highest.to_be_bytes(),
                    &3_u16.to_be_bytes(),
                    &component.to_be_bytes(),
                    &[0; 4],
                ]));
            }
        }
        loca.extend(u32::try_from(glyf.len()).unwrap_or(0).to_be_bytes());
        vec![(*b"glyf", glyf), (*b"loca", loca)]
    }
}

/// Returns a `GSUB` or `GPOS` table whose `feature`, for every script, has one lookup of
/// `lookup_type` with `subtable` as its only subtable.
fn lookups(feature: [u8; 4], lookup_type: u16, subtable: &[u8]) -> Vec<u8> {
    lookup_list(feature, &[(lookup_type, subtable)])
}

/// Returns a `GSUB` or `GPOS` table whose `feature`, for every script, applies the first of
/// `lookups`, each a lookup type with its only subtable, which can name the others.
fn lookup_list(feature: [u8; 4], lookups: &[(u16, &[u8])]) -> Vec<u8> {
    layout_table(&[(feature, &[0])], lookups)
}

/// Returns a `GSUB` or `GPOS` table in which each of `features`, a tag and the indices of lookups
/// in `lookups`, applies those lookups for every script. Each of `lookups` is a lookup type and its
/// only subtable.
fn layout_table(features: &[([u8; 4], &[u16])], lookups: &[(u16, &[u8])]) -> Vec<u8> {
    let lookups: Vec<(u16, u16, &[u8])> = lookups
        .iter()
        .map(|&(lookup_type, subtable)| (lookup_type, 0, subtable))
        .collect();
    flagged_layout_table(features, &lookups)
}

/// Returns a table as [`layout_table`] does, from `lookups` that each give a lookup type, the
/// lookup's flags and its only subtable.
fn flagged_layout_table(features: &[([u8; 4], &[u16])], lookups: &[(u16, u16, &[u8])]) -> Vec<u8> {
    let feature_count = u16::try_from(features.len()).unwrap_or(0);
    let feature_indices: Vec<u8> = (0..feature_count).flat_map(u16::to_be_bytes).collect();
    let mut feature_records = Vec::new();
    let mut feature_tables = Vec::new();
    let mut feature_end = 2 + 6 * feature_count;
    for &(tag, indices) in features {
        feature_records.extend(tag);
        feature_records.extend(feature_end.to_be_bytes());
        let lookup_count = u16::try_from(indices.len()).unwrap_or(0);
        feature_tables.extend(
            [0, lookup_count]
                .into_iter()
                .chain(indices.iter().copied())
                .flat_map(u16::to_be_bytes),
        );
        feature_end += 4 + 2 * lookup_count;
    }
    let count = u16::try_from(lookups.len()).unwrap_or(0);
    let mut offset = 2 + 2 * count;
    let mut offsets = Vec::new();
    let mut tables = Vec::new();
    for &(lookup_type, flags, subtable) in lookups {
        offsets.extend(offset.to_be_bytes());
        let table = bytes(&[
            &lookup_type.to_be_bytes(),
            &flags.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &8_u16.to_be_bytes(),
            subtable,
        ]);
        offset += u16::try_from(table.len()).unwrap_or(0);
        tables.extend(table);
    }
    bytes(&[
        &0x0001_0000_u32.to_be_bytes(),
        &10_u16.to_be_bytes(),
        &(28 + 2 * feature_count).to_be_bytes(),
        &(28 + 2 * feature_count + feature_end).to_be_bytes(),
        &1_u16.to_be_bytes(),
        b"DFLT",
        &8_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0xFFFF_u16.to_be_bytes(),
        &feature_count.to_be_bytes(),
        &feature_indices,
        &feature_count.to_be_bytes(),
        &feature_records,
        &feature_tables,
        &count.to_be_bytes(),
        &offsets,
        &tables,
    ])
}

/// Returns a subtable of a `GPOS` lookup of type 4 or 6 that attaches `mark` to the glyph `base`
/// before it, `rise` units above it.
fn attachment(mark: u16, base: u16, rise: i16) -> Vec<u8> {
    bytes(&[
        &1_u16.to_be_bytes(),
        &12_u16.to_be_bytes(),
        &18_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &24_u16.to_be_bytes(),
        &36_u16.to_be_bytes(),
        &coverage(mark),
        &coverage(base),
        &[1_u16, 0, 6, 1, 0, 0]
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
        &[1_u16, 4, 1, 0]
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
        &rise.to_be_bytes(),
    ])
}

/// Returns a `GSUB` table whose `calt` feature replaces `first` with `replacement` when two
/// `next` glyphs follow it.
fn contextual(first: u16, next: u16, replacement: u16) -> Vec<u8> {
    lookup_list(
        *b"calt",
        &[
            (6, &before_two(first, next, 1)),
            (1, &single(first, replacement)),
        ],
    )
}

/// Returns a subtable of a `GSUB` lookup of type 6 that applies the lookup at index `nested` to
/// `first` when two `next` glyphs follow it.
fn before_two(first: u16, next: u16, nested: u16) -> Vec<u8> {
    bytes(&[
        &3_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &20_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &26_u16.to_be_bytes(),
        &26_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &nested.to_be_bytes(),
        &coverage(first),
        &coverage(next),
    ])
}

/// Returns a subtable of a `GSUB` lookup of type 6 that applies the lookup at index `nested` to
/// `glyph` when the glyphs right before it, from the nearest one back, are each one of the glyphs
/// of `before`, which are sorted.
fn after(glyph: u16, before: &[&[u16]], nested: u16) -> Vec<u8> {
    between(before, &[glyph], &[], nested)
}

/// Returns a subtable of a `GSUB` lookup of type 6 that applies the lookup at index `nested` to a
/// glyph of `glyphs` when the glyphs right before it, from the nearest one back, are each one of
/// the glyphs of `before`, and those right after it one of `following`. Each list is sorted.
fn between(before: &[&[u16]], glyphs: &[u16], following: &[&[u16]], nested: u16) -> Vec<u8> {
    let length = |count: usize| u16::try_from(count).unwrap_or(0);
    let mut offset = length(16 + 2 * (before.len() + following.len()));
    let mut table = vec![3];
    let mut coverages = Vec::new();
    for sets in [before, &[glyphs], following] {
        table.push(length(sets.len()));
        for set in sets {
            table.push(offset);
            offset += 4 + 2 * length(set.len());
            coverages.extend([1, length(set.len())]);
            coverages.extend(*set);
        }
    }
    table.extend([1, 0, nested]);
    table.extend(coverages);
    table.into_iter().flat_map(u16::to_be_bytes).collect()
}

/// Returns a subtable of a `GSUB` lookup of type 6 that applies the lookup at index 1 to `glyph`
/// when `count` copies of `before` come right before it.
fn after_copies(glyph: u16, before: u16, count: u16) -> Vec<u8> {
    let before_at = 16 + 2 * count;
    bytes(&[
        &3_u16.to_be_bytes(),
        &count.to_be_bytes(),
        &before_at.to_be_bytes().repeat(usize::from(count)),
        &1_u16.to_be_bytes(),
        &(before_at + 6).to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &coverage(before),
        &coverage(glyph),
    ])
}

/// Returns a `GSUB` table whose `ccmp` feature replaces `glyph` with `first` and `second`.
fn multiple(glyph: u16, first: u16, second: u16) -> Vec<u8> {
    let subtable = bytes(&[
        &1_u16.to_be_bytes(),
        &14_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &first.to_be_bytes(),
        &second.to_be_bytes(),
        &coverage(glyph),
    ]);
    lookups(*b"ccmp", 2, &subtable)
}

/// Returns a `GSUB` table whose `calt` feature replaces `first` with `replacement` when `after`
/// or `replacement` comes right before it, where `after` is the lower glyph id of the two.
fn backtracking(first: u16, after: u16, replacement: u16) -> Vec<u8> {
    let chain = bytes(&[
        &3_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &18_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &26_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &after.to_be_bytes(),
        &replacement.to_be_bytes(),
        &coverage(first),
    ]);
    let single = bytes(&[
        &2_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &replacement.to_be_bytes(),
        &coverage(first),
    ]);
    lookup_list(*b"calt", &[(6, &chain), (1, &single)])
}

/// Returns a coverage table in format 1 that holds only `glyph`.
fn coverage(glyph: u16) -> Vec<u8> {
    bytes(&[
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &glyph.to_be_bytes(),
    ])
}

/// Returns a `GSUB` table whose `liga` feature joins `first` and `second` into `ligature`.
fn ligature(first: u16, second: u16, ligature: u16) -> Vec<u8> {
    ligatures(first, &[(second, ligature)])
}

/// Returns a `GSUB` table whose `liga` feature joins `first` and the glyph after it into a
/// ligature, taking the first pair in `ligatures` of the glyph after it and its ligature.
fn ligatures(first: u16, ligatures: &[(u16, u16)]) -> Vec<u8> {
    lookups(*b"liga", 4, &ligature_subtable(first, ligatures))
}

/// Returns a `GSUB` table whose `liga` feature joins `count` copies of `glyph` in a row into
/// `ligature`.
fn ligature_of_copies(glyph: u16, count: u16, ligature: u16) -> Vec<u8> {
    let copies = iter::repeat_n(glyph, usize::from(count) - 1);
    let subtable = [1, 14 + 2 * count, 1, 8, 1, 4, ligature, count]
        .into_iter()
        .chain(copies)
        .flat_map(u16::to_be_bytes);
    let subtable = bytes(&[&subtable.collect::<Vec<_>>(), &coverage(glyph)]);
    lookups(*b"liga", 4, &subtable)
}

/// Returns a subtable of a `GSUB` lookup of type 4 that joins `first` and the glyph after it into
/// a ligature, taking the first pair in `ligatures` of the glyph after it and its ligature.
fn ligature_subtable(first: u16, ligatures: &[(u16, u16)]) -> Vec<u8> {
    let count = u16::try_from(ligatures.len()).unwrap_or(0);
    let offsets = (0..count).flat_map(|index| (2 + 2 * count + 6 * index).to_be_bytes());
    let entries = ligatures.iter().flat_map(|&(second, ligature)| {
        [ligature, 2, second].into_iter().flat_map(u16::to_be_bytes)
    });
    bytes(&[
        &1_u16.to_be_bytes(),
        &(10 + 8 * count).to_be_bytes(),
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &count.to_be_bytes(),
        &offsets.collect::<Vec<_>>(),
        &entries.collect::<Vec<_>>(),
        &coverage(first),
    ])
}

/// Returns a `GPOS` table whose `kern` feature adds `adjustment` to the advance of `first` before
/// `second`.
fn kerning(first: u16, second: u16, adjustment: i16) -> Vec<u8> {
    kernings(first, &[(second, adjustment)])
}

/// Returns a `GPOS` table whose `kern` feature adds to the advance of `first` the adjustment
/// that `pairs` gives the glyph after it, listed in the order of their glyph ids.
fn kernings(first: u16, pairs: &[(u16, i16)]) -> Vec<u8> {
    let count = u16::try_from(pairs.len()).unwrap_or(0);
    let records = pairs.iter().flat_map(|&(second, adjustment)| {
        second
            .to_be_bytes()
            .into_iter()
            .chain(adjustment.to_be_bytes())
    });
    let subtable = bytes(&[
        &1_u16.to_be_bytes(),
        &(14 + 4 * count).to_be_bytes(),
        &4_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &12_u16.to_be_bytes(),
        &count.to_be_bytes(),
        &records.collect::<Vec<_>>(),
        &coverage(first),
    ]);
    lookups(*b"kern", 2, &subtable)
}

/// Returns a `GPOS` table whose `kern` feature adds `adjustment` to the advance of `second` after
/// `first`, as shaping adds part of the kerning of a pair from a `kern` table to its second glyph.
fn kerning_on_second(first: u16, second: u16, adjustment: i16) -> Vec<u8> {
    let subtable = bytes(&[
        &1_u16.to_be_bytes(),
        &18_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &12_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &second.to_be_bytes(),
        &adjustment.to_be_bytes(),
        &coverage(first),
    ]);
    lookups(*b"kern", 2, &subtable)
}

/// Returns a `GPOS` table whose `kern` feature moves `second` right by `placement` after `first`,
/// as a font attaches a mark to the mark before it.
fn placing_second(first: u16, second: u16, placement: i16) -> Vec<u8> {
    let subtable = bytes(&[
        &1_u16.to_be_bytes(),
        &18_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &12_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &second.to_be_bytes(),
        &placement.to_be_bytes(),
        &coverage(first),
    ]);
    lookups(*b"kern", 2, &subtable)
}

/// Returns a `GPOS` table whose `dist` feature moves `glyph` by `adjustment` and adds as much to
/// its advance wherever it stands, as `halt` does to an opening bracket.
fn moving(glyph: u16, adjustment: i16) -> Vec<u8> {
    let subtable = bytes(&[
        &1_u16.to_be_bytes(),
        &10_u16.to_be_bytes(),
        &5_u16.to_be_bytes(),
        &adjustment.to_be_bytes(),
        &adjustment.to_be_bytes(),
        &coverage(glyph),
    ]);
    lookups(*b"dist", 1, &subtable)
}

/// Returns a `kern` table of format 0 that adds `adjustment` between `first` and `second`, which
/// shaping splits between the advance of `first` and the advance and offset of `second`.
fn legacy_kerning(first: u16, second: u16, adjustment: i16) -> Vec<u8> {
    bytes(&[
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &20_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &6_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &first.to_be_bytes(),
        &second.to_be_bytes(),
        &adjustment.to_be_bytes(),
    ])
}

/// Returns a `kern` table with the pair of [`legacy_kerning`] and a second subtable in format 1,
/// whose state machine changes nothing.
fn legacy_kerning_with_state_machine(first: u16, second: u16, adjustment: i16) -> Vec<u8> {
    let mut table = legacy_kerning(first, second, adjustment);
    table[2..4].copy_from_slice(&2_u16.to_be_bytes());
    table.extend(bytes(&[
        &0_u16.to_be_bytes(),
        &36_u16.to_be_bytes(),
        &0x0101_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &10_u16.to_be_bytes(),
        &16_u16.to_be_bytes(),
        &24_u16.to_be_bytes(),
        &28_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &[1, 0],
        &[0; 8],
        &16_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
    ]));
    table
}

/// Returns a `GPOS` table whose `kern` feature moves `glyph` up by `raise`.
fn raising(glyph: u16, raise: i16) -> Vec<u8> {
    let subtable = bytes(&[
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &raise.to_be_bytes(),
        &coverage(glyph),
    ]);
    lookups(*b"kern", 1, &subtable)
}

/// Returns a `GDEF` table that classes `glyph` as a base glyph, so that shaping keeps its advance
/// even when its character is a mark.
fn base_glyph(glyph: u16) -> Vec<u8> {
    glyph_class(glyph, 1)
}

/// Returns a `GDEF` table that classes `glyph` as a mark's glyph.
fn mark_glyph(glyph: u16) -> Vec<u8> {
    glyph_class(glyph, 3)
}

/// Returns a `GDEF` table that gives `glyph` the glyph class `class`.
fn glyph_class(glyph: u16, class: u16) -> Vec<u8> {
    glyph_classes(glyph, &[class])
}

/// Returns a `GDEF` table that gives the glyphs from `first` on the glyph classes `classes`, in
/// order.
fn glyph_classes(first: u16, classes: &[u16]) -> Vec<u8> {
    let mut table = bytes(&[
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &12_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &first.to_be_bytes(),
        &u16::try_from(classes.len()).unwrap_or(0).to_be_bytes(),
    ]);
    for class in classes {
        table.extend(class.to_be_bytes());
    }
    table
}

/// Returns a `morx` table without chains, so that shaping treats the font as one with a `morx`
/// table, as Kokonor and Devanagari MT are, without changing a glyph.
fn empty_morx() -> Vec<u8> {
    bytes(&[
        &2_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u32.to_be_bytes(),
    ])
}

/// Returns an Apple `kern` table whose state table moves 200 units of advance onto glyph 2, as
/// Geeza Pro moves part of the advance of a letter onto a mark after it. A second state table
/// kerns across the line, so that HarfRust leaves the marks where kerning put them.
fn state_kerning() -> Vec<u8> {
    let subtable = |coverage: u16| {
        bytes(&[
            &42_u32.to_be_bytes(),
            &coverage.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &5_u16.to_be_bytes(),
            &8_u16.to_be_bytes(),
            &14_u16.to_be_bytes(),
            &24_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &2_u16.to_be_bytes(),
            &[1, 4],
            &[0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
            &14_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &14_u16.to_be_bytes(),
            &0x8020_u16.to_be_bytes(),
            &201_i16.to_be_bytes(),
        ])
    };
    bytes(&[
        &0x0001_0000_u32.to_be_bytes(),
        &2_u32.to_be_bytes(),
        &subtable(0x0001),
        &subtable(0x4001),
    ])
}

/// Returns a `morx` table whose one noncontextual subtable turns `glyph` into `replacement`, as
/// Times puts the glyph of U+0344 in place of U+0308 and U+0301.
fn substituting(glyph: u16, replacement: u16) -> Vec<u8> {
    bytes(&[
        &2_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &36_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &20_u32.to_be_bytes(),
        &4_u32.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &glyph.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &replacement.to_be_bytes(),
    ])
}

/// Returns a `morx` table whose one rearrangement subtable moves glyph 2 before glyph 1 wherever
/// glyph 1 comes right before it, as Gujarati MT moves a vowel sign that it draws first.
fn rearranging() -> Vec<u8> {
    let classes = bytes(&[
        &8_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &5_u16.to_be_bytes(),
    ]);
    let states: Vec<u8> = [
        [0_u16, 0, 0, 0, 1, 0],
        [0, 0, 0, 0, 1, 0],
        [0, 0, 0, 0, 1, 2],
    ]
    .iter()
    .flatten()
    .flat_map(|entry| entry.to_be_bytes())
    .collect();
    let entries: Vec<u8> = [(0_u16, 0_u16), (2, 0x8000), (0, 0x2001)]
        .iter()
        .flat_map(|&(state, flags)| [state.to_be_bytes(), flags.to_be_bytes()].concat())
        .collect();
    let class_offset = 16_u32;
    let state_offset = class_offset + u32::try_from(classes.len()).unwrap_or(0);
    let entry_offset = state_offset + u32::try_from(states.len()).unwrap_or(0);
    let body = bytes(&[
        &6_u32.to_be_bytes(),
        &class_offset.to_be_bytes(),
        &state_offset.to_be_bytes(),
        &entry_offset.to_be_bytes(),
        &classes,
        &states,
        &entries,
    ]);
    let subtable_length = 12 + u32::try_from(body.len()).unwrap_or(0);
    bytes(&[
        &2_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &(16 + subtable_length).to_be_bytes(),
        &0_u32.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &subtable_length.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &body,
    ])
}

/// Returns a `GPOS` table whose `kern` feature moves `glyph` right by `shift`.
fn shifting(glyph: u16, shift: i16) -> Vec<u8> {
    let subtable = bytes(&[
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &shift.to_be_bytes(),
        &coverage(glyph),
    ]);
    lookups(*b"kern", 1, &subtable)
}

/// Returns a `COLR` table in version 0 that paints `glyph` with one layer.
fn color_layers(glyph: u16) -> Vec<u8> {
    bytes(&[
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &14_u32.to_be_bytes(),
        &20_u32.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &glyph.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
    ])
}

/// Returns an `SVG ` table that holds `document` for `glyph`.
fn svg(glyph: u16, document: &[u8]) -> Vec<u8> {
    bytes(&[
        &0_u16.to_be_bytes(),
        &10_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &glyph.to_be_bytes(),
        &glyph.to_be_bytes(),
        &14_u32.to_be_bytes(),
        &u32::try_from(document.len()).unwrap_or(0).to_be_bytes(),
        document,
    ])
}

/// A PNG image of one green pixel.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\
    \0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90\x77\x53\xde\
    \0\0\0\x0cIDAT\x78\xda\x63\x60\x38\xc1\0\0\x01\x94\0\xc9\x7f\xe5\x4e\x47\
    \0\0\0\0IEND\xae\x42\x60\x82";

/// A PNG image whose header makes it 160 by 160 pixels, one em in a strike of 160 pixels to the
/// em, with the data of [`PNG`].
const PNG_EM: &[u8] = b"\x89PNG\r\n\x1a\n\
    \0\0\0\x0dIHDR\0\0\0\xa0\0\0\0\xa0\x08\x02\0\0\0\x04\xad\xf0\x7a\
    \0\0\0\x0cIDAT\x78\xda\x63\x60\x38\xc1\0\0\x01\x94\0\xc9\x7f\xe5\x4e\x47\
    \0\0\0\0IEND\xae\x42\x60\x82";

/// Returns an `sbix` table with one strike that holds `png` as the PNG image of `glyph`, in a font
/// with `glyph_count` glyphs.
fn sbix(glyph: u16, glyph_count: u16, png: &[u8]) -> Vec<u8> {
    let image = bytes(&[&0_i16.to_be_bytes(), &0_i16.to_be_bytes(), b"png ", png]);
    let data_start = 4 + 4 * (u32::from(glyph_count) + 1);
    let image_length = u32::try_from(image.len()).unwrap_or(0);
    let offsets: Vec<u8> = (0..=glyph_count)
        .flat_map(|id| (data_start + if id > glyph { image_length } else { 0 }).to_be_bytes())
        .collect();
    bytes(&[
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &12_u32.to_be_bytes(),
        &160_u16.to_be_bytes(),
        &72_u16.to_be_bytes(),
        &offsets,
        &image,
    ])
}

/// A font with 5-point letters, digits and spaces, and Hebrew letters.
fn latin_and_hebrew() -> Result<FontInstance, font::Error> {
    TestFont::new(&[
        ("abcdefghijklmnopqrstuvwxyz0123456789", 500),
        (" ", 500),
        ("אבגדהוזחטיכלמנסעפצקרשת", 500),
        ("\u{301}", 0),
    ])
    .instance()
}

fn one_run(text: &str) -> Vec<StyleRun> {
    vec![StyleRun {
        range: 0..u32::try_from(text.len()).unwrap_or(u32::MAX),
        font: 0,
        style: 0,
    }]
}

fn width(width: f64) -> ParagraphStyle<'static> {
    ParagraphStyle {
        width,
        ..ParagraphStyle::default()
    }
}

fn right_to_left(width: f64) -> ParagraphStyle<'static> {
    ParagraphStyle {
        width,
        direction: Some(WritingDirection::RightToLeft),
        ..ParagraphStyle::default()
    }
}

/// Lays out `text` and checks that every line group reads back from its bytes, apart from the
/// pen positions that the bytes leave out, and has a pen position for each glyph or none.
fn laid_out(
    text: &str,
    runs: &[StyleRun],
    fonts: &[FontInstance],
    style: &ParagraphStyle,
) -> Result<Vec<LineGroupContents>, Error> {
    let mut groups = Vec::new();
    Typesetter::new().lay_out(text, runs, &[], fonts, style, &mut groups)?;
    for group in &groups {
        let read = group
            .to_bytes()
            .and_then(|written| LineGroup::new(&written).map(|read| read.to_contents()));
        let without_pen_positions = LineGroupContents {
            pen_positions: Vec::new(),
            ..group.clone()
        };
        assert_eq!(read.as_ref(), Ok(&without_pen_positions));
        assert!(group.pen_positions.is_empty() || group.pen_positions.len() == group.glyphs.len());
    }
    Ok(groups)
}

/// Returns the text range of every line, as its start and length in UTF-16 code units.
fn line_ranges(groups: &[LineGroupContents]) -> Vec<(u32, u32)> {
    groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| (line.text_start, line.text_length))
        .collect()
}

/// Returns the glyph ids of each line.
fn line_glyphs(groups: &[LineGroupContents]) -> Vec<Vec<u16>> {
    groups
        .iter()
        .flat_map(|group| {
            group.lines.iter().map(|line| {
                let runs = &group.runs[line.first_run as usize..][..line.run_count as usize];
                runs.iter()
                    .flat_map(|run| {
                        &group.glyphs[run.first_glyph as usize..][..run.glyph_count as usize]
                    })
                    .map(|glyph| glyph.id)
                    .collect()
            })
        })
        .collect()
}

#[test]
fn lines_end_after_the_last_word_that_fits_and_their_spaces_hang()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "ab cd ef gh";
    let groups = laid_out(text, &one_run(text), &[latin_and_hebrew()?], &width(25.0))?;
    assert_eq!(line_ranges(&groups), [(0, 6), (6, 5)]);
    let first = groups[0].lines[0];
    assert_eq!((first.left, first.right), (0.0, 25.0));
    assert_eq!(
        (groups[0].lines[1].top, groups[0].lines[1].baseline),
        (10.0, 18.0)
    );
    Ok(())
}

#[test]
fn a_first_line_ends_one_break_earlier_when_the_rest_is_a_single_short_word()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let ranges = |text: &str, width: f64| {
        laid_out(text, &one_run(text), &fonts, &self::width(width))
            .map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("ab cd ef", 25.0)?, [(0, 3), (3, 5)]);
    assert_eq!(ranges("ab cde fg", 30.0)?, [(0, 7), (7, 2)]);
    assert_eq!(ranges("abcde fg h i", 40.0)?, [(0, 9), (9, 3)]);
    assert_eq!(ranges("ab cd _e", 25.0)?, [(0, 6), (6, 2)]);
    assert_eq!(ranges("ab cd ef gh ij", 25.0)?, [(0, 6), (6, 6), (12, 2)]);
    assert_eq!(
        ranges("ab cd ef\nab cd ef", 25.0)?,
        [(0, 3), (3, 6), (9, 3), (12, 5)]
    );
    assert_eq!(
        ranges("abcdefghij k lmnopqrstu", 60.0)?,
        [(0, 11), (11, 12)]
    );
    assert_eq!(
        ranges("abcdefghij k lmnopqrstuv", 60.0)?,
        [(0, 13), (13, 11)]
    );
    let ranges = |text: &str, font: TestFont, width: f64| {
        let fonts = [font.instance()?];
        Ok::<_, Box<dyn std::error::Error>>(line_ranges(&laid_out(
            text,
            &one_run(text),
            &fonts,
            &self::width(width),
        )?))
    };
    let within = TestFont::new(&[("a ", 500), ("b", 100), ("c", 1_550)]);
    assert_eq!(ranges("aa b c", within, 22.0)?, [(0, 3), (3, 3)]);
    let beyond = TestFont::new(&[("a ", 500), ("b", 100), ("c", 1_700)]);
    assert_eq!(ranges("aa b c", beyond, 22.0)?, [(0, 5), (5, 1)]);
    let on_the_bound = TestFont::new(&[("ab ", 500)]);
    let text = "aaaaaaaa bbbb bbbbbbbbbb";
    assert_eq!(ranges(text, on_the_bound, 66.0)?, [(0, 14), (14, 10)]);
    let hyphen = TestFont::new(&[("abcdef \u{2010}", 500)]);
    assert_eq!(ranges("ab cd\u{AD}ef", hyphen, 30.0)?, [(0, 6), (6, 2)]);
    let marked = || TestFont::new(&[("abc ", 500), ("\u{301}", 0)]);
    assert_eq!(ranges("ab ab \u{301}", marked(), 25.0)?, [(0, 3), (3, 4)]);
    assert_eq!(ranges("ab ab c \u{301}", marked(), 25.0)?, [(0, 6), (6, 3)]);
    let even = || TestFont::new(&[("abcdefgh ", 600), ("\u{200D}", 0)]);
    let text = "abcdefgh b cccccccc\t";
    assert_eq!(ranges(text, even(), 87.0)?, [(0, 11), (11, 9)]);
    assert_eq!(ranges("aa \u{200D}b c", even(), 25.0)?, [(0, 3), (3, 4)]);
    let narrow = || TestFont::new(&[("ab\u{2010}", 500), ("i", 200), (" ", 250)]);
    assert_eq!(ranges("ab\u{AD}i ab", narrow(), 14.0)?, [(0, 5), (5, 2)]);
    assert_eq!(ranges("ab\u{AD}i ab", narrow(), 15.0)?, [(0, 3), (3, 4)]);
    let kana = TestFont::new(&[("これはペン", 1_000)]);
    assert_eq!(ranges("これはペン", kana, 45.0)?, [(0, 3), (3, 2)]);
    let tab = || TestFont::new(&[("ab ", 500), ("\u{301}", 0)]);
    assert_eq!(ranges("aaaa a\tbb", tab(), 60.0)?, [(0, 6), (6, 3)]);
    assert_eq!(ranges("aaaa a\t\u{301}bb", tab(), 60.0)?, [(0, 5), (5, 5)]);
    Ok(())
}

#[test]
fn content_fits_up_to_a_thousandth_of_a_point_past_the_width()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let ranges = |text: &str, width: f64| {
        laid_out(text, &one_run(text), &fonts, &self::width(width))
            .map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("ab cd", 24.9995)?, [(0, 5)]);
    assert_eq!(ranges("ab cd", 24.998)?, [(0, 3), (3, 2)]);
    assert_eq!(ranges("a\ta", 32.9995)?, [(0, 3)]);
    assert_eq!(ranges("a\ta\t", 33.0)?, [(0, 4)]);
    assert_eq!(ranges("a\ta\t", 32.9995)?, [(0, 3), (3, 1)]);
    Ok(())
}

#[test]
fn a_word_wider_than_the_line_breaks_between_grapheme_clusters()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "a\u{301}a\u{301}a\u{301}";
    let fonts = [latin_and_hebrew()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(12.0))?;
    assert_eq!(line_ranges(&groups), [(0, 4), (4, 2)]);
    let groups = laid_out(text, &one_run(text), &fonts, &width(3.0))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 2), (4, 2)]);
    Ok(())
}

/// A platform that breaks its text at the bars of a marked copy of it.
struct MarkedBreaks(&'static str);

impl BreakIterator for MarkedBreaks {
    fn line_breaks(&self, text: &str, breaks: &mut Vec<usize>) {
        assert_eq!(text, self.0.replace('|', ""));
        let bars = self.0.match_indices('|').enumerate();
        breaks.extend(bars.map(|(earlier, (offset, _))| offset - earlier));
    }
}

/// Returns a font with the characters of the Burmese tests. Its letters are glyph 1 and the vowel
/// sign U+102C is glyph 2, which each advance by 5 points. U+103A is glyph 3 and advances by
/// nothing.
fn burmese_font() -> TestFont {
    TestFont::new(&[
        ("ကခဂင", 500),
        ("\u{102C}", 500),
        ("\u{103A}", 0),
        ("၁၂", 500),
    ])
}

/// Returns the text range of every line of the Burmese text in `marked`, which a platform breaks at
/// its bars, in the font [`burmese_font`].
fn burmese_line_ranges(
    marked: &'static str,
    width: f64,
) -> Result<Vec<(u32, u32)>, Box<dyn std::error::Error>> {
    marked_line_ranges(marked, &burmese_font().instance()?, width)
}

/// Returns the text range of every line of the text in `marked`, which a platform breaks at its
/// bars, in `font`.
fn marked_line_ranges(
    marked: &'static str,
    font: &FontInstance,
    width: f64,
) -> Result<Vec<(u32, u32)>, Box<dyn std::error::Error>> {
    let text = marked.replace('|', "");
    let mut typesetter = Typesetter::new();
    typesetter.set_break_iterator(Some(Arc::new(MarkedBreaks(marked))));
    let mut groups = Vec::new();
    let (runs, fonts, style) = (one_run(&text), [font.clone()], self::width(width));
    typesetter.lay_out(&text, &runs, &[], &fonts, &style, &mut groups)?;
    Ok(line_ranges(&groups))
}

#[test]
fn a_composed_character_sequence_that_a_break_splits_fits_whole_before_the_line_ends_there()
-> Result<(), Box<dyn std::error::Error>> {
    let ranges = burmese_line_ranges;
    let killed = "ကခ|ဂင\u{103A}|က\u{102C}ခ|ဂင|ကခဂင";
    assert_eq!(ranges(killed, 25.0)?[0], (0, 2));
    assert_eq!(ranges(killed, 29.0)?[0], (0, 2));
    assert_eq!(ranges(killed, 30.0)?[0], (0, 5));
    let open = "ကခ|ဂင|က\u{102C}ခ|ဂင|ကခဂင";
    assert_eq!(ranges(open, 20.0)?[0], (0, 4));
    let kerned = burmese_font().table(*b"GPOS", kerning(3, 1, -100));
    let kerned = kerned.instance()?;
    assert_eq!(marked_line_ranges(killed, &kerned, 28.0)?[0], (0, 2));
    assert_eq!(marked_line_ranges(killed, &kerned, 30.0)?[0], (0, 5));
    Ok(())
}

#[test]
fn a_line_that_breaks_inside_a_word_keeps_composed_character_sequences_whole()
-> Result<(), Box<dyn std::error::Error>> {
    let ranges = burmese_line_ranges;
    let vowels = "က\u{102C}ခ\u{102C}ဂ\u{102C}";
    assert_eq!(ranges(vowels, 17.0)?, [(0, 2), (2, 2), (4, 2)]);
    let killed = "ကခ\u{103A}ဂင";
    assert_eq!(ranges(killed, 12.0)?, [(0, 1), (1, 3), (4, 1)]);
    assert_eq!(ranges(killed, 7.0)?, [(0, 1), (1, 3), (4, 1)]);
    let joined = "ကခ\u{103A}\u{200D}ဂင";
    assert_eq!(ranges(joined, 12.0)?, [(0, 1), (1, 4), (5, 1)]);
    let numbers = "၁\u{102C}၂\u{103A}ဂ";
    assert_eq!(ranges(numbers, 7.0)?, [(0, 2), (2, 2), (4, 1)]);
    let separate = "က\u{200D}ခ\u{200D}ဂ";
    assert_eq!(ranges(separate, 7.0)?, [(0, 2), (2, 2), (4, 1)]);
    let split = "ကခ\u{103A}|ဂင";
    assert_eq!(ranges(split, 7.0)?, [(0, 1), (1, 2), (3, 1), (4, 1)]);
    Ok(())
}

#[test]
fn a_line_breaks_between_a_space_and_a_mark_after_it() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("ab ", 500), ("\u{301}\u{200D}", 0)]).instance()?];
    let ranges = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &width(27.0)).map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("ab ab \u{301}ab")?, [(0, 6), (6, 3)]);
    assert_eq!(ranges("ab ab \u{200D}ab")?, [(0, 6), (6, 3)]);
    Ok(())
}

#[test]
fn the_spaces_after_a_word_broken_between_clusters_hang_on_its_last_line()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "ab cd";
    let groups = laid_out(text, &one_run(text), &[latin_and_hebrew()?], &width(3.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 2), (3, 1), (4, 1)]);
    Ok(())
}

#[test]
fn a_break_inside_a_ligature_shapes_each_line_on_its_own() -> Result<(), Box<dyn std::error::Error>>
{
    let text = "中文";
    let fonts = [TestFont::new(&[("中", 1000), ("文", 1000), ("", 1500)])
        .table(*b"GSUB", ligature(1, 2, 3))
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(20.0))?;
    assert_eq!(line_glyphs(&groups), [vec![3]]);
    let groups = laid_out(text, &one_run(text), &fonts, &width(12.0))?;
    assert_eq!(line_glyphs(&groups), [vec![1], vec![2]]);
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 1)]);
    Ok(())
}

#[test]
fn a_line_that_no_longer_fits_once_shaped_again_ends_at_the_opportunity_before()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "字中文";
    let fonts = [TestFont::new(&[("字", 1000), ("中", 1000), ("文", 1000)])
        .table(*b"GPOS", kerning(2, 3, -500))
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(15.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 2)]);
    let kerned = groups[0].runs[1];
    assert_eq!(kerned.advance, 15.0);
    assert_eq!(groups[0].glyphs[2].x, 5.0);
    Ok(())
}

#[test]
fn right_to_left_text_inside_a_line_is_drawn_in_visual_order()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "ab אב 12 גד";
    let groups = laid_out(
        text,
        &one_run(text),
        &[latin_and_hebrew()?],
        &ParagraphStyle::default(),
    )?;
    let group = &groups[0];
    let runs: Vec<_> = group
        .runs
        .iter()
        .map(|run| (run.bidi_level, run.text_start, run.text_length, run.x))
        .collect();
    assert_eq!(
        runs,
        [
            (0, 0, 3, 0.0),
            (1, 8, 3, 15.0),
            (2, 6, 2, 30.0),
            (1, 3, 3, 40.0)
        ]
    );
    let hebrew: Vec<_> = group.glyphs[8..11]
        .iter()
        .map(|glyph| (glyph.cluster, glyph.x))
        .collect();
    assert_eq!(hebrew, [(2, 0.0), (1, 5.0), (0, 10.0)]);
    Ok(())
}

#[test]
fn whitespace_at_the_end_of_a_line_takes_the_paragraph_level()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "אב גד";
    let fonts = [latin_and_hebrew()?];
    let style = ParagraphStyle {
        direction: Some(WritingDirection::LeftToRight),
        ..width(12.0)
    };
    let groups = laid_out(text, &one_run(text), &fonts, &style)?;
    let first = &groups[0];
    let runs: Vec<_> = first.runs[..2]
        .iter()
        .map(|run| (run.bidi_level, run.x, run.advance))
        .collect();
    assert_eq!(runs, [(1, 0.0, 10.0), (0, 10.0, 5.0)]);
    assert_eq!((first.lines[0].left, first.lines[0].right), (0.0, 10.0));

    let groups = laid_out(text, &one_run(text), &fonts, &width(12.0))?;
    let group = &groups[0];
    assert_eq!(group.lines[0].direction, WritingDirection::RightToLeft);
    let runs: Vec<_> = group.runs[..2]
        .iter()
        .map(|run| (run.bidi_level, run.text_start, run.x))
        .collect();
    assert_eq!(runs, [(1, 2, -3.0), (1, 0, 2.0)]);
    let edges: Vec<_> = group
        .lines
        .iter()
        .map(|line| (line.left, line.right))
        .collect();
    assert_eq!(edges, [(2.0, 12.0), (2.0, 12.0)]);
    Ok(())
}

#[test]
fn a_line_box_takes_the_largest_rounded_metrics_of_its_fonts()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "ab\ncd";
    let fonts = [
        latin_and_hebrew()?,
        TestFont::new(&[("abcd", 500), (" ", 500)])
            .line(1230, -230, 300)
            .instance()?,
    ];
    let runs = [
        StyleRun {
            range: 0..1,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 1..3,
            font: 1,
            style: 0,
        },
        StyleRun {
            range: 3..5,
            font: 0,
            style: 0,
        },
    ];
    let style = ParagraphStyle {
        line_spacing: 4.0,
        ..ParagraphStyle::default()
    };
    let boxes = |style: &ParagraphStyle| {
        laid_out(text, &runs, &fonts, style).map(|groups| {
            groups[0]
                .lines
                .iter()
                .map(|line| (line.top, line.height, line.baseline))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(boxes(&style)?, [(0.0, 17.0, 12.0), (21.0, 10.0, 29.0)]);
    let style = ParagraphStyle {
        minimum_line_height: 15.0,
        ..style
    };
    assert_eq!(boxes(&style)?, [(0.0, 18.0, 13.0), (22.0, 15.0, 35.0)]);
    let style = ParagraphStyle {
        minimum_line_height: 30.1,
        ..style
    };
    assert_eq!(boxes(&style)?[1].1, 30.1);
    Ok(())
}

#[test]
fn a_line_box_takes_the_metrics_that_the_host_gives_its_fonts_as_they_are()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "ab\ncd";
    let fonts = [
        FontInstance {
            metrics: Some(FontMetrics {
                ascent: 8.5,
                descent: 1.75,
                leading: -1.5,
            }),
            ..latin_and_hebrew()?
        },
        FontInstance {
            metrics: Some(FontMetrics {
                ascent: 12.25,
                descent: 2.375,
                leading: 3.125,
            }),
            ..TestFont::new(&[("abcd", 500), (" ", 500)])
                .line(1230, -230, 300)
                .instance()?
        },
    ];
    let runs = [
        StyleRun {
            range: 0..1,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 1..3,
            font: 1,
            style: 0,
        },
        StyleRun {
            range: 3..5,
            font: 0,
            style: 0,
        },
    ];
    let style = ParagraphStyle {
        line_spacing: 4.0,
        ..ParagraphStyle::default()
    };
    let boxes: Vec<_> = laid_out(text, &runs, &fonts, &style)?[0]
        .lines
        .iter()
        .map(|line| (line.top, line.height, line.baseline))
        .collect();
    assert_eq!(boxes, [(0.0, 17.75, 12.25), (21.75, 10.25, 30.25)]);
    Ok(())
}

#[test]
fn a_font_whose_metrics_are_not_finite_fails_the_layout() -> Result<(), Box<dyn std::error::Error>>
{
    let text = "ab";
    let metrics = FontMetrics {
        ascent: 8.5,
        descent: 1.75,
        leading: 0.0,
    };
    for invalid in [
        FontMetrics {
            ascent: f64::NAN,
            ..metrics
        },
        FontMetrics {
            descent: f64::INFINITY,
            ..metrics
        },
        FontMetrics {
            leading: f64::NEG_INFINITY,
            ..metrics
        },
    ] {
        let fonts = [FontInstance {
            metrics: Some(invalid),
            ..latin_and_hebrew()?
        }];
        let laid_out = laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default());
        assert_eq!(laid_out.err(), Some(Error::InvalidMetrics));
    }
    Ok(())
}

#[test]
fn a_line_without_host_metrics_keeps_its_minimum_height_at_sizes_past_whole_f32_points()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [FontInstance {
        point_size: 11_184_811.0,
        ..TestFont::new(&[("a", 500)]).line(0, -1500, 0).instance()?
    }];
    let style = ParagraphStyle {
        minimum_line_height: 16_777_218.0,
        ..ParagraphStyle::default()
    };
    let groups = laid_out("a", &one_run("a"), &fonts, &style)?;
    assert_eq!(groups[0].lines[0].height, 16_777_218.0);
    Ok(())
}

#[test]
fn ink_covers_what_the_glyphs_cover_wherever_shaping_moves_them()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("b", 500), ("c", 500)])
        .ink(1, -100, 700)
        .ink(2, -500, 1500)
        .ink(3, 0, 600)
        .table(*b"GPOS", raising(3, 200))
        .instance()?];
    let ink = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default()).map(|groups| {
            let line = groups[0].lines[0];
            (
                line.ink_top,
                line.ink_bottom,
                groups[0].vertical_offsets.clone(),
            )
        })
    };
    assert_eq!(ink("ab")?, (-7.0, 13.0, vec![]));
    assert_eq!(ink("ca")?, (0.0, 9.0, vec![-2.0, -0.0]));
    Ok(())
}

#[test]
fn color_and_outline_glyphs_take_runs_of_their_own() -> Result<(), Box<dyn std::error::Error>> {
    let text = "a😀a";
    let fonts = [TestFont::new(&[("a", 500), ("😀", 1000)])
        .table(*b"COLR", color_layers(2))
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default())?;
    let runs: Vec<_> = groups[0]
        .runs
        .iter()
        .map(|run| (run.has_color_glyphs, run.text_start, run.text_length))
        .collect();
    assert_eq!(runs, [(false, 0, 1), (true, 1, 2), (false, 3, 1)]);
    Ok(())
}

#[test]
fn line_groups_hold_at_most_32_lines_and_4096_glyphs() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let text = "a\n".repeat(40);
    let groups = laid_out(&text, &one_run(&text), &fonts, &ParagraphStyle::default())?;
    let counts: Vec<_> = groups.iter().map(|group| group.lines.len()).collect();
    assert_eq!(counts, [32, 9]);

    let text = "a".repeat(5000);
    let groups = laid_out(&text, &one_run(&text), &fonts, &ParagraphStyle::default())?;
    assert_eq!(line_ranges(&groups), [(0, 4096), (4096, 904)]);
    let flags: Vec<_> = groups
        .iter()
        .map(|group| (group.continues_from_previous, group.continues_into_next))
        .collect();
    assert_eq!(flags, [(false, true), (true, false)]);
    let second = groups[1].lines[0];
    assert_eq!(
        (second.top, second.baseline, second.left),
        (0.0, 8.0, 20480.0)
    );
    Ok(())
}

#[test]
fn glyph_runs_hold_at_most_65535_utf16_code_units() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)]).instance()?];
    let cluster = format!("a{}", "\u{34F}".repeat(20));
    let text = cluster.repeat(4000);
    let groups = laid_out(&text, &one_run(&text), &fonts, &ParagraphStyle::default())?;
    let runs: Vec<_> = groups[0]
        .runs
        .iter()
        .map(|run| (run.text_start, run.text_length, run.glyph_count))
        .collect();
    assert_eq!(runs, [(0, 65_520, 3120), (65_520, 18_480, 880)]);

    let text = format!("a\u{34F}{}", "\u{E0100}".repeat(40_000));
    let groups = laid_out(&text, &one_run(&text), &fonts, &ParagraphStyle::default())?;
    let run = groups[0].runs[0];
    assert_eq!(
        (run.text_start, run.text_length, run.glyph_count),
        (0, 65_534, 1)
    );
    assert_eq!(line_ranges(&groups), [(0, 80_002)]);
    Ok(())
}

/// Checks that laying out `text(10 * count)` at `width` takes less than 30 times as long as
/// `text(count)`, in the time that [`thread_time`] measures.
///
/// The two sizes take turns, so both meet the same load on the machine, and each keeps its least
/// time over three rounds.
fn assert_linear(
    fonts: &[FontInstance],
    width: f64,
    count: usize,
    text: fn(usize) -> String,
) -> Result<(), Error> {
    assert_linear_with_breaks(None, fonts, width, count, text)
}

/// Checks the time that layout takes as [`assert_linear`] does, with the breaks that the platform
/// finds.
fn assert_linear_with_breaks(
    break_iterator: Option<Arc<dyn BreakIterator>>,
    fonts: &[FontInstance],
    width: f64,
    count: usize,
    text: fn(usize) -> String,
) -> Result<(), Error> {
    let style = ParagraphStyle {
        width,
        ..ParagraphStyle::default()
    };
    let lay_out = |typesetter: &mut Typesetter, text: &str| -> Result<Duration, Error> {
        let runs = one_run(text);
        let mut groups = Vec::new();
        let start = thread_time();
        typesetter.lay_out(text, &runs, &[], fonts, &style, &mut groups)?;
        Ok(thread_time().saturating_sub(start))
    };
    let (small_text, large_text) = (text(count), text(10 * count));
    let (mut small_typesetter, mut large_typesetter) = (Typesetter::new(), Typesetter::new());
    small_typesetter.set_break_iterator(break_iterator.clone());
    large_typesetter.set_break_iterator(break_iterator);
    let (mut small, mut large) = (Duration::MAX, Duration::MAX);
    for _ in 0..3 {
        small = small.min(lay_out(&mut small_typesetter, &small_text)?);
        large = large.min(lay_out(&mut large_typesetter, &large_text)?);
    }
    assert!(
        large < small * 30,
        "{count} took {small:?} and {} took {large:?}",
        10 * count
    );
    Ok(())
}

#[test]
fn layout_takes_time_linear_in_the_number_of_lines() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    assert_linear(&fonts, 5.0, 1_000, |count| "a ".repeat(count))?;
    assert_linear(&fonts, 5.0, 1_000, |count| {
        format!("{}{}", "a".repeat(count), " ".repeat(count))
    })?;
    let kerned = [TestFont::new(&[("a", 500)])
        .table(*b"GPOS", kerning(1, 1, -50))
        .instance()?];
    assert_linear(&kerned, 5.0, 1_000, |count| "a".repeat(count))?;
    let ligated = [TestFont::new(&[
        ("x", 500),
        ("f", 500),
        ("i", 500),
        ("aq", 500),
        ("\u{A0}", 500),
        ("", 900),
    ])
    .table(*b"GSUB", ligature(2, 3, 6))
    .instance()?];
    assert_linear(&ligated, 10.0, 1_000, |count| {
        format!("xfia{}q", "\u{A0}".repeat(count))
    })?;
    assert_linear(&ligated, 10.0, 1_000, |count| {
        format!("xfia{}q", "\u{200E}".repeat(count))
    })?;
    let joined = [TestFont::new(&[("a", 500), ("q", 500), ("", 900)])
        .table(*b"GSUB", ligature(1, 2, 3))
        .instance()?];
    assert_linear(&joined, 7.0, 1_000, |count| {
        format!("a{}q", "\u{200E}".repeat(count))
    })?;
    assert_linear(&joined, 3.0, 1_000, |count| {
        format!("a{}q", "\u{200E}".repeat(count))
    })?;
    let unmapped = [TestFont::new(&[("aq", 500)]).instance()?];
    assert_linear(&unmapped, 5.0, 1_000, |count| {
        format!("a{}{}q", "\u{34F}".repeat(count), "\u{2060}".repeat(count))
    })?;
    let canceled = [TestFont::new(&[("a", 500)])
        .table(*b"GPOS", kerning(1, 1, -500))
        .instance()?];
    assert_linear(&canceled, 1.0, 300, |count| "a".repeat(count))?;
    let hyphen = [TestFont::new(&[("a", 500), (" ", 500), ("\u{2010}", 500)]).instance()?];
    assert_linear(&hyphen, 1.0, 1_000, |count| {
        format!("{}a", "\u{2061}\u{AD}".repeat(count))
    })?;
    let unmapped = [TestFont::new(&[("ab", 500)]).instance()?];
    assert_linear(&unmapped, 5.0, 1_000, |count| {
        format!(
            "{}{}{}b",
            "a".repeat(count),
            "\u{2060}".repeat(18),
            "\u{200B}\u{200E}".repeat(count)
        )
    })?;
    let kerned_across_hyphen = [TestFont::new(&[("x", 500), ("T", 500), ("o", 500)])
        .table(*b"GPOS", kerning(2, 3, -50))
        .instance()?];
    assert_linear(&kerned_across_hyphen, 50.0, 1_000, |count| {
        format!("{}T\u{AD}o", "x".repeat(count))
    })?;
    let spaced = [TestFont::new(&[("a\u{A0}b", 500)]).instance()?];
    assert_linear(&spaced, 5.0, 1_000, |count| {
        format!("{}\u{A0}b", "a".repeat(count))
    })?;
    assert_linear(&spaced, 40.0, 1_000, |count| {
        format!("a {}{}b", "\u{200D}".repeat(count), "\u{A0}".repeat(count))
    })?;
    assert_linear(&spaced, 5.0, 1_000, |count| {
        format!("{}{}", "a".repeat(count), "\u{A0}\u{202F}".repeat(count))
    })?;
    assert_linear(&spaced, 5.0, 1_000, |count| {
        format!("{}{}b", "a".repeat(count), "\u{A0}\u{202F}".repeat(count))
    })?;
    let canceled_groups =
        [
            TestFont::new(&[("a", 200), ("b", 200), ("\u{A0}", 5), ("\u{2010}x", 10_000)])
                .table(*b"GPOS", kerning(1, 2, -4_300))
                .instance()?,
        ];
    assert_linear(&canceled_groups, 1.0, 100, |count| {
        let group = format!("{}b{}", "a".repeat(20), "\u{A0}".repeat(20));
        format!("{}\u{AD}\u{A0}x", group.repeat(count))
    })?;
    assert_linear(&canceled_groups, 1.0, 100, |count| {
        let group = format!("{}b{}", "a".repeat(20), "\u{A0}\u{2060}".repeat(20));
        format!("{}\u{AD}\u{A0}x", group.repeat(count))
    })?;
    let joined = [TestFont::new(&[("W", 1_600), ("a b", 500)]).instance()?];
    assert_linear(&joined, 20.0, 1_000, |count| {
        format!("W \u{200C}a{}\tb", "\u{200B}\u{200E}".repeat(count))
    })?;
    Ok(())
}

/// A platform that finds a break before each Burmese letter.
struct SyllableBreaks;

impl BreakIterator for SyllableBreaks {
    fn line_breaks(&self, text: &str, breaks: &mut Vec<usize>) {
        breaks.extend(text.match_indices('က').skip(1).map(|(offset, _)| offset));
    }
}

#[test]
fn layout_takes_time_linear_in_the_length_of_composed_character_sequences()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("က", 500), ("\u{102C}", 500), ("\u{103A}", 0)]).instance()?];
    for text in [
        (|count| "က\u{103A}".repeat(count)) as fn(usize) -> String,
        |count| format!("က\u{102C}\u{103A}{}", "က\u{103A}".repeat(count)),
        |count| format!("က{}", "\u{102C}".repeat(count)),
        |count| {
            let group = format!("က{}\u{103A}", "\u{102C}".repeat(30));
            format!("က\u{103A}{}", group.repeat(count / 10))
        },
    ] {
        for break_iterator in [
            None,
            Some(Arc::new(SyllableBreaks) as Arc<dyn BreakIterator>),
        ] {
            assert_linear_with_breaks(break_iterator, &fonts, 12.0, 1_000, text)?;
        }
    }
    Ok(())
}

#[test]
fn layout_takes_time_linear_in_the_length_of_grapheme_clusters()
-> Result<(), Box<dyn std::error::Error>> {
    let ligated = [TestFont::new(&[
        ("x", 500),
        ("f", 500),
        ("i", 500),
        ("\u{301}", 0),
        ("\u{A0}", 500),
        ("", 900),
    ])
    .table(*b"GSUB", ligature(2, 3, 6))
    .table(*b"GPOS", kerning(4, 5, -100))
    .instance()?];
    assert_linear(&ligated, 10.0, 1_000, |count| {
        format!(
            "xfi{}{}",
            "\u{301}".repeat(count),
            "\u{A0}\u{200B}".repeat(count)
        )
    })?;
    let marked = [
        TestFont::new(&[("x", 500), ("-", 500), ("\u{301}", 0), ("A", 500)])
            .table(*b"GPOS", kerning(3, 4, -100))
            .instance()?,
    ];
    assert_linear(&marked, 10.0, 1_000, |count| {
        format!("{}-{}A", "x".repeat(count), "\u{301}".repeat(count))
    })?;
    let ligated = [TestFont::new(&[
        ("x", 500),
        ("f", 500),
        ("i", 500),
        ("\u{301}", 0),
        ("", 900),
    ])
    .table(*b"GSUB", ligature(2, 3, 5))
    .instance()?];
    assert_linear(&ligated, 10.0, 10_000, |count| {
        format!(
            "{}f{}\u{AD}i\u{200C}{}",
            "x".repeat(count),
            "\u{2060}".repeat(17),
            "\u{301}".repeat(count)
        )
    })?;
    let marked = [TestFont::new(&[("a中\u{301}", 500)])
        .table(*b"GPOS", kerning(1, 1, -500))
        .instance()?];
    assert_linear(&marked, 1.0, 500, |count| {
        format!("{}中{}中", "a".repeat(count), "\u{301}".repeat(count))
    })?;
    let substituted = [TestFont::new(&[("a", 500), ("z", 10_000), ("", 0)])
        .table(*b"GSUB", backtracking(1, 2, 3))
        .instance()?];
    assert_linear(&substituted, 80.0, 4_000, |count| {
        format!("z{}", "a".repeat(count))
    })?;
    let hyphenated = [TestFont::new(&[("a.", 500), ("\u{2010}", 500)]).instance()?];
    assert_linear(&hyphenated, 5.0, 2_000, |count| {
        format!("{}\u{AD}\t.", "a".repeat(count))
    })?;
    let tabbed = [TestFont::new(&[("\u{5D0}\t", 500), ("\u{591}", 0)]).instance()?];
    assert_linear(&tabbed, 1.0e6, 1_000, |count| {
        format!("\u{5D0}{}", "\t\u{591}".repeat(count))
    })?;
    let stacked = [TestFont::new(&[("\u{301}", 0), ("\u{34F}", 0), ("a", 500)])
        .outline(1, (-300, -100), (500, 700))
        .instance()?];
    assert_linear(&stacked, 10.0, 1_000, |count| {
        format!("\u{301}{}a", "\u{34F}\u{301}".repeat(count))
    })?;
    Ok(())
}

#[test]
fn a_line_that_starts_inside_a_ligature_fits_by_its_own_glyphs()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "xfiq";
    let fonts = [
        TestFont::new(&[("x", 500), ("f", 500), ("i", 500), ("q", 500), ("", 900)])
            .table(*b"GSUB", ligature(2, 3, 5))
            .instance()?,
    ];
    let groups = laid_out(text, &one_run(text), &fonts, &width(10.0))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 2)]);
    let text = "xfiqx";
    let groups = laid_out(text, &one_run(text), &fonts, &width(10.0))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 2), (4, 1)]);
    Ok(())
}

#[test]
fn a_joiner_at_the_end_of_a_line_keeps_its_cluster_in_the_width()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "ab c\u{200D}";
    let groups = laid_out(text, &one_run(text), &[latin_and_hebrew()?], &width(17.0))?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 2)]);
    Ok(())
}

#[test]
fn a_style_run_that_ends_inside_a_grapheme_cluster_ends_with_the_cluster()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let styles = |ends: &[(u32, u16)]| {
        let mut start = 0;
        let runs: Vec<StyleRun> = ends
            .iter()
            .map(|&(end, style)| {
                let run = StyleRun {
                    range: start..end,
                    font: 0,
                    style,
                };
                start = end;
                run
            })
            .collect();
        laid_out("a\u{301}b", &runs, &fonts, &ParagraphStyle::default()).map(|groups| {
            groups[0]
                .runs
                .iter()
                .map(|run| (run.style, run.text_start, run.text_length))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(styles(&[(1, 0), (4, 1)]), Ok(vec![(0, 0, 2), (1, 2, 1)]));
    assert_eq!(
        styles(&[(1, 0), (3, 1), (4, 2)]),
        Ok(vec![(0, 0, 2), (2, 2, 1)])
    );
    Ok(())
}

#[test]
fn no_break_spaces_hang_but_tabs_and_narrow_no_break_spaces_inside_a_word_count()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("abc", 500), ("\u{A0}\u{202F}\t", 500)]).instance()?];
    let ranges = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &width(12.0)).map(|groups| line_ranges(&groups))
    };
    let text = "ab\u{A0}\u{A0}c";
    let groups = laid_out(text, &one_run(text), &fonts, &width(12.0))?;
    assert_eq!(line_ranges(&groups), [(0, 4), (4, 1)]);
    let first = groups[0].lines[0];
    assert_eq!((first.left, first.right), (0.0, 10.0));
    assert_eq!(ranges("ab\u{202F}\u{202F}c")?, [(0, 2), (2, 2), (4, 1)]);
    assert_eq!(ranges("ab\t\tc")?, [(0, 2), (2, 1), (3, 1), (4, 1)]);
    Ok(())
}

#[test]
fn figure_and_narrow_no_break_spaces_hang_where_a_line_ends_at_a_break()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("abc", 500), (" \u{2007}\u{202F}", 500)]).instance()?];
    for space in ['\u{2007}', '\u{202F}'] {
        let ranges = |text: &str| {
            laid_out(text, &one_run(text), &fonts, &width(12.0)).map(|groups| line_ranges(&groups))
        };
        let text = format!("ab{space}");
        let groups = laid_out(&text, &one_run(&text), &fonts, &width(12.0))?;
        assert_eq!(line_ranges(&groups), [(0, 3)]);
        let first = groups[0].lines[0];
        assert_eq!((first.left, first.right), (0.0, 10.0));
        assert_eq!(ranges(&format!("ab{space} c"))?, [(0, 4), (4, 1)]);
        assert_eq!(ranges(&format!("ab{space}c"))?, [(0, 2), (2, 2)]);
        assert_eq!(
            ranges(&format!("ab{space}\u{2060} c"))?,
            [(0, 2), (2, 3), (5, 1)]
        );
        assert_eq!(ranges(&format!("ab{space}\u{2060}"))?, [(0, 4)]);
        assert_eq!(ranges(&format!("c\nab{space}\u{2060}"))?, [(0, 2), (2, 4)]);
        assert_eq!(
            ranges(&format!("c ab{space}\u{2060}"))?,
            [(0, 2), (2, 2), (4, 2)]
        );
        assert_eq!(ranges(&format!("c ab{space}"))?, [(0, 2), (2, 3)]);
    }
    Ok(())
}

/// TextKit 2 ends a line that no break opportunity fits right after a no-break space before it
/// ends it between grapheme clusters, and hangs the spaces before that end as at a break. In
/// Arial at 17 points and 60 points wide, `"aaaa\u{A0}bbbbbbbbbbbb"` ends its first line after
/// the no-break space though a `b` still fits, and `"aaaa\u{2007}\u{A0}bbbbbbbbbbbb"` hangs both
/// spaces there, as on macOS 27.0.1 (2026-12-18). When that no-break space comes after a soft
/// hyphen up to which the line fits, but not with the hyphen drawn there, the line breaks between
/// grapheme clusters instead, and no space hangs at its end. At 20 points wide,
/// `"aa\u{AD}\u{2007}\u{A0}b"` ends its first line at the soft hyphen, and at 26 points wide
/// `"a\u{A0}b\u{AD}\u{A0}c"` does too, while at 29 points it ends that line after the second
/// no-break space. At 26 points wide, `"a\u{A0}b\u{AD}a"` ends it after the first one.
#[test]
fn a_line_that_no_break_opportunity_fits_ends_after_a_no_break_space()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("abc\u{2010}", 500), ("\u{A0}\u{2007}", 250)]).instance()?];
    let ranges = |text: &str, line_width: f64| {
        laid_out(text, &one_run(text), &fonts, &width(line_width))
            .map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("aa\u{A0}bbbbbbbb", 30.0)?, [(0, 3), (3, 6), (9, 2)]);
    assert_eq!(
        ranges("aa\u{2007}\u{A0}bbbbb", 10.5)?,
        [(0, 4), (4, 2), (6, 2), (8, 1)]
    );
    assert_eq!(ranges("aa\u{AD}\u{2007}\u{A0}b", 12.0)?, [(0, 3), (3, 3)]);
    assert_eq!(ranges("a\u{A0}b\u{AD}\u{A0}c", 13.0)?, [(0, 4), (4, 2)]);
    assert_eq!(ranges("a\u{A0}b\u{AD}\u{A0}c", 16.0)?, [(0, 5), (5, 1)]);
    assert_eq!(ranges("a\u{A0}b\u{AD}a", 13.0)?, [(0, 2), (2, 3)]);
    Ok(())
}

#[test]
fn a_word_after_a_soft_hyphen_breaks_where_the_whole_texts_glyphs_fit()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("a\u{A0}{}\u{AD}a\u{A0}a", "a".repeat(18));
    for ((first, replacement), line_width, line) in
        [((500, 600), 124.0, (0, 2)), ((600, 500), 106.0, (0, 22))]
    {
        let fonts = [
            TestFont::new(&[("a\u{A0}", first), ("", replacement), ("\u{2010}", 1000)])
                .table(*b"GSUB", backtracking(1, 1, 2))
                .instance()?,
        ];
        let groups = laid_out(&text, &one_run(&text), &fonts, &width(line_width))?;
        assert_eq!(line_ranges(&groups)[0], line);
    }
    Ok(())
}

#[test]
fn a_soft_hyphen_keeps_its_break_when_its_own_glyphs_fit_without_the_hyphen()
-> Result<(), Box<dyn std::error::Error>> {
    let group = "a".repeat(18);
    for ((first, replacement), text, line_width, line) in [
        (
            (600, 500),
            format!("a\u{A0}{group}\u{AD}\u{A0}a"),
            101.0,
            (0, 21),
        ),
        (
            (500, 600),
            format!("a\u{A0}{group}\u{AD}a\u{A0}a"),
            128.0,
            (0, 22),
        ),
    ] {
        let fonts = [
            TestFont::new(&[("a\u{A0}", first), ("", replacement), ("\u{2010}", 1000)])
                .table(*b"GSUB", backtracking(1, 1, 2))
                .instance()?,
        ];
        let groups = laid_out(&text, &one_run(&text), &fonts, &width(line_width))?;
        assert_eq!(line_ranges(&groups)[0], line);
    }
    Ok(())
}

#[test]
fn a_soft_hyphen_whose_line_fits_by_its_own_glyphs_ends_it_once_checks_run_short()
-> Result<(), Box<dyn std::error::Error>> {
    let a = |count| "a".repeat(count);
    for (text, line_width, lengths) in [
        (
            format!("a{}{}\u{AD}{}", "\u{A0}".repeat(1008), a(40), a(19)),
            212.0,
            vec![1009, 41, 19],
        ),
        (
            format!("{}\u{A0}{}\u{AD}{}", a(307), a(30), a(12)),
            171.0,
            vec![34, 34, 34, 34, 34, 34, 34, 34, 34, 33, 12],
        ),
    ] {
        let fonts = [
            TestFont::new(&[("a\u{A0}", 600), ("", 500), ("\u{2010}", 1000)])
                .table(*b"GSUB", backtracking(1, 1, 2))
                .instance()?,
        ];
        let groups = laid_out(&text, &one_run(&text), &fonts, &width(line_width))?;
        let line_lengths: Vec<u32> = line_ranges(&groups)
            .iter()
            .map(|&(_, length)| length)
            .collect();
        assert_eq!(line_lengths, lengths);
    }
    Ok(())
}

#[test]
fn the_lines_of_a_long_word_with_a_soft_hyphen_break_where_the_whole_texts_glyphs_fit()
-> Result<(), Box<dyn std::error::Error>> {
    let a = |count| "a".repeat(count);
    for (text, line_width, lengths) in [
        (
            format!("{}\u{A0}{}\u{AD}a\u{A0}{}", a(316), a(32), a(10)),
            176.0,
            [vec![35; 9], vec![36, 11]].concat(),
        ),
        (
            format!("{}\u{A0}{}\u{AD}{}", a(477), a(30), a(12)),
            171.0,
            [vec![34; 14], vec![33, 12]].concat(),
        ),
    ] {
        let fonts = [
            TestFont::new(&[("a\u{A0}", 600), ("", 500), ("\u{2010}", 1000)])
                .table(*b"GSUB", backtracking(1, 1, 2))
                .instance()?,
        ];
        let groups = laid_out(&text, &one_run(&text), &fonts, &width(line_width))?;
        let line_lengths: Vec<u32> = line_ranges(&groups)
            .iter()
            .map(|&(_, length)| length)
            .collect();
        assert_eq!(line_lengths, lengths);
    }
    Ok(())
}

#[test]
fn a_line_ends_after_the_last_of_many_no_break_spaces_in_a_row()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!(
        "{}{}{}",
        "a".repeat(62),
        "\u{A0}".repeat(2000),
        "a".repeat(40)
    );
    let fonts = [
        TestFont::new(&[("a\u{A0}", 600), ("", 500), ("\u{2010}", 1000)])
            .table(*b"GSUB", backtracking(1, 1, 2))
            .instance()?,
    ];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(176.0))?;
    let line_lengths: Vec<u32> = line_ranges(&groups)
        .iter()
        .map(|&(_, length)| length)
        .collect();
    assert_eq!(line_lengths, [35, 2027, 35, 5]);
    Ok(())
}

#[test]
fn a_no_break_space_that_ends_the_text_after_a_soft_hyphen_hangs_on_its_line()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "aa\u{AD}\u{A0}";
    let fonts = [TestFont::new(&[("a", 500), ("\u{A0}", 200), ("\u{2010}", 500)]).instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(12.0))?;
    assert_eq!(line_ranges(&groups), [(0, 4)]);
    Ok(())
}

#[test]
fn a_break_before_a_tab_right_after_a_no_break_space_ends_the_line_past_a_soft_hyphen()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "aa\u{AD}\u{A0}\tb";
    let fonts = [TestFont::new(&[("ab", 500), ("\u{A0}", 200), ("\u{2010}", 500)]).instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(12.0))?;
    assert_eq!(line_ranges(&groups)[0], (0, 4));
    Ok(())
}

#[test]
fn a_line_that_fits_to_its_mandatory_end_holds_the_no_break_spaces_before_it()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("a{} \u{A0}", "\u{2007}\u{2060}\u{A0}".repeat(17));
    let fonts =
        [TestFont::new(&[("a\u{2007}", 500), ("\u{A0} ", 200), ("\u{2060}", 0)]).instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(6.0))?;
    assert_eq!(line_ranges(&groups), [(0, 54)]);
    Ok(())
}

#[test]
fn no_break_spaces_whose_lines_hold_the_same_content_count_as_one_check()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("a\u{AD}{}b", "\u{2007}\u{A0}".repeat(95));
    let fonts = [TestFont::new(&[("ab\u{2007}\u{2010}", 500), ("\u{A0}", 200)]).instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(6.0))?;
    assert_eq!(line_ranges(&groups)[0], (0, 2));
    Ok(())
}

#[test]
fn a_soft_hyphen_line_that_kerning_narrows_is_checked_after_a_shorter_line_that_does_not_fit()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!(
        "a\u{A0}{}\u{A0}xaa\u{AD}y{}",
        "a".repeat(18),
        "a".repeat(10)
    );
    let fonts = [TestFont::new(&[
        ("a\u{A0}", 600),
        ("", 500),
        ("x", 50),
        ("y", 500),
        ("\u{2010}", 100),
    ])
    .table(*b"GSUB", backtracking(1, 1, 2))
    .table(*b"GPOS", kernings(2, &[(3, -1800), (4, 1000)]))
    .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(100.5))?;
    assert_eq!(line_ranges(&groups)[0], (0, 25));
    Ok(())
}

#[test]
fn a_no_break_space_too_wide_with_its_own_glyphs_leaves_the_check_of_a_later_break()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("a\u{A0}{}\u{A0}xa-y{}", "a".repeat(18), "a".repeat(10));
    let fonts = [TestFont::new(&[
        ("a\u{A0}-", 600),
        ("", 500),
        ("x", 50),
        ("y", 500),
        ("\u{2010}", 100),
    ])
    .table(*b"GSUB", backtracking(1, 1, 2))
    .table(*b"GPOS", kernings(2, &[(3, -1800), (4, 1000)]))
    .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(100.0))?;
    assert_eq!(line_ranges(&groups)[0], (0, 24));
    Ok(())
}

#[test]
fn no_break_spaces_too_wide_in_a_row_leave_the_check_of_the_mandatory_end()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("a{}c", "b\u{A0}".repeat(16));
    let fonts = [TestFont::new(&[("a", 500), ("b\u{A0}", 10), ("c", 10)])
        .table(*b"GPOS", kerning(2, 3, -350))
        .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(4.9))?;
    assert_eq!(line_ranges(&groups), [(0, 34)]);
    Ok(())
}

#[test]
fn no_break_spaces_that_fit_by_estimate_leave_the_check_of_a_soft_hyphen()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!(
        "{}{}aaaaa\u{AD}a\u{A0}{}",
        "a".repeat(20),
        "a\u{A0}".repeat(15),
        "a".repeat(20)
    );
    let fonts = [
        TestFont::new(&[("a\u{A0}", 500), ("", 600), ("\u{2010}", 1000)])
            .table(*b"GSUB", backtracking(1, 1, 2))
            .instance()?,
    ];
    for line_width in [337.0, 338.0] {
        let groups = laid_out(&text, &one_run(&text), &fonts, &width(line_width))?;
        assert_eq!(line_ranges(&groups)[0], (0, 57));
    }
    Ok(())
}

#[test]
fn a_soft_hyphen_line_that_only_its_own_glyphs_fit_leaves_the_checks_of_later_ends()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{}\u{AD}a\u{AD}a aaa", "a".repeat(16));
    let fonts = [
        TestFont::new(&[("a\u{A0} ", 600), ("", 500), ("\u{2010}", 1000)])
            .table(*b"GSUB", backtracking(1, 1, 2))
            .instance()?,
    ];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(91.0))?;
    assert_eq!(line_ranges(&groups), [(0, 21), (21, 3)]);
    Ok(())
}

#[test]
fn a_no_break_space_end_keeps_the_shaping_that_the_text_after_it_gives()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "b\u{A0}a\u{A0} b";
    let fonts = [TestFont::new(&[("ab", 500), ("\u{A0} ", 250), ("x", 900)])
        .table(*b"GSUB", contextual(1, 2, 3))
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(13.0))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 3), (5, 1)]);
    Ok(())
}

#[test]
fn the_tab_after_a_no_break_space_that_ends_a_line_is_checked_once()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{}\u{AD}\u{A0}\t..{}", "a".repeat(2059), "a".repeat(100));
    let fonts = [
        TestFont::new(&[("a\u{A0}", 6), ("", 5), ("\u{2010}", 1000), (".", 500)])
            .table(*b"GSUB", backtracking(1, 1, 2))
            .instance()?,
    ];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(56.0))?;
    assert_eq!(line_ranges(&groups)[1], (1119, 943));
    Ok(())
}

#[test]
fn a_line_ends_after_a_no_break_space_before_a_tab_that_fits()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("i\u{A0}", 200), (".", 300)]).instance()?];
    for text in ["a\u{A0}i\u{A0}\t.a", "a\u{A0}i\u{A0}\u{200E}\t.a"] {
        let groups = laid_out(text, &one_run(text), &fonts, &width(28.0))?;
        assert_eq!(line_ranges(&groups)[0], (0, 4));
    }
    Ok(())
}

#[test]
fn a_no_break_space_whose_line_holds_less_than_the_next_break_is_checked()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "a\u{A0}a\u{AD}\u{2007}\u{A0}\u{2060} b";
    let fonts = [TestFont::new(&[
        ("ab\u{2007}\u{2010}", 500),
        ("\u{A0} ", 200),
        ("\u{2060}", 0),
    ])
    .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(13.0))?;
    assert_eq!(line_ranges(&groups)[0], (0, 4));
    Ok(())
}

#[test]
fn a_soft_hyphen_line_that_kerning_turns_backward_is_checked_with_its_hyphen()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("xy{}\u{AD}{}", "a".repeat(20), "a".repeat(10));
    let fonts = [TestFont::new(&[
        ("a", 50),
        ("", 60),
        ("\u{2010}", 100),
        ("x", 100),
        ("y", 100),
    ])
    .table(*b"GSUB", backtracking(1, 1, 2))
    .table(*b"GPOS", kerning(4, 5, -1700))
    .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(2.1))?;
    let line_lengths: Vec<u32> = line_ranges(&groups)
        .iter()
        .map(|&(_, length)| length)
        .collect();
    assert_eq!(line_lengths, [23, 3, 3, 3, 1]);
    let text = format!("xy{}\u{A0}a\u{AD}{}", "a".repeat(18), "a".repeat(10));
    let fonts = [TestFont::new(&[
        ("a\u{A0}", 50),
        ("", 60),
        ("\u{2010}", 100),
        ("x", 100),
        ("y", 100),
    ])
    .table(*b"GSUB", backtracking(1, 1, 2))
    .table(*b"GPOS", kerning(4, 5, -1700))
    .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(2.1))?;
    assert_eq!(line_ranges(&groups)[0], (0, 23));
    Ok(())
}

#[test]
fn a_soft_hyphen_after_the_word_that_breaks_leaves_its_spaces_hanging()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "a b\u{AD}bbb";
    let fonts = [
        TestFont::new(&[("a", 500), (" ", 200), ("b", 300), ("\u{2010}", 500)])
            .table(*b"GPOS", kerning(2, 3, -700))
            .instance()?,
    ];
    let groups = laid_out(text, &one_run(text), &fonts, &width(4.0))?;
    assert_eq!(line_ranges(&groups)[0], (0, 2));
    Ok(())
}

#[test]
fn characters_that_end_a_line_have_no_glyphs() -> Result<(), Box<dyn std::error::Error>> {
    let text = "a\u{B}b\u{C}c\u{85}d\r\ne";
    let groups = laid_out(
        text,
        &one_run(text),
        &[latin_and_hebrew()?],
        &ParagraphStyle::default(),
    )?;
    assert_eq!(
        line_ranges(&groups),
        [(0, 2), (2, 2), (4, 2), (6, 3), (9, 1)]
    );
    assert_eq!(line_glyphs(&groups), [[1], [1], [1], [1], [1]]);
    Ok(())
}

#[test]
fn glyph_positions_on_a_long_line_add_up_without_drifting() -> Result<(), Box<dyn std::error::Error>>
{
    let fonts = [FontInstance {
        point_size: 10.3,
        ..latin_and_hebrew()?
    }];
    let text = "a".repeat(20_000);
    let groups = laid_out(&text, &one_run(&text), &fonts, &ParagraphStyle::default())?;
    let advance = f64::from(groups[0].glyphs[1].x - groups[0].glyphs[0].x);
    let last = groups.last().ok_or("the line has line groups")?;
    let run = last.runs.last().ok_or("the line has runs")?;
    let glyph = last.glyphs.last().ok_or("the line has glyphs")?;
    let drift = f64::from(run.x) + f64::from(glyph.x) - 19_999.0 * advance;
    assert!(drift.abs() < 0.02, "the last glyph is {drift} points off");
    Ok(())
}

#[test]
fn a_line_continues_into_the_next_line_group_between_grapheme_clusters()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{}\u{200C}b", "a".repeat(4096));
    let groups = laid_out(
        &text,
        &one_run(&text),
        &[latin_and_hebrew()?],
        &ParagraphStyle::default(),
    )?;
    assert_eq!(line_ranges(&groups), [(0, 4095), (4095, 3)]);
    Ok(())
}

#[test]
fn the_entries_of_a_continued_line_cover_text_without_glyphs()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{}\u{200B}", "a".repeat(4097));
    let fonts = [TestFont::new(&[("a", 500)]).instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &ParagraphStyle::default())?;
    assert_eq!(line_ranges(&groups), [(0, 4096), (4096, 2)]);
    Ok(())
}

#[test]
fn a_font_without_horizontal_line_metrics_takes_them_from_its_glyph_box()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "a\nb";
    let fonts = [TestFont::new(&[("ab", 500)])
        .table(*b"hhea", Vec::new())
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default())?;
    let boxes: Vec<_> = groups[0]
        .lines
        .iter()
        .map(|line| (line.top, line.height, line.baseline))
        .collect();
    assert_eq!(boxes, [(0.0, 10.0, 8.0), (10.0, 10.0, 18.0)]);
    Ok(())
}

#[test]
fn a_point_size_too_large_for_finite_ink_cannot_be_laid_out()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [FontInstance {
        point_size: 3e38,
        ..TestFont::new(&[("a", 500)]).ink(1, -500, 1500).instance()?
    }];
    let laid_out = laid_out("a", &one_run("a"), &fonts, &ParagraphStyle::default());
    assert_eq!(laid_out, Err(Error::InvalidPointSize));
    Ok(())
}

#[test]
fn marks_that_the_font_does_not_attach_stack_on_their_base_by_their_combining_classes()
-> Result<(), Box<dyn std::error::Error>> {
    let font = |circumflex: u16| {
        TestFont::new(&[
            ("xo", 500),
            ("HO", 600),
            ("\u{301}", 0),
            ("\u{323}", 0),
            ("\u{302}", circumflex),
        ])
        .outline(1, (50, 450), (0, 500))
        .outline(2, (50, 550), (0, 700))
        .outline(3, (-300, -100), (500, 700))
        .outline(4, (-300, -200), (-200, -100))
        .outline(5, (-300, -100), (500, 700))
    };
    let stacked = |fonts: &[FontInstance], text: &str| {
        laid_out(text, &one_run(text), fonts, &ParagraphStyle::default()).map(|groups| {
            let line = groups[0].lines[0];
            let glyphs: Vec<_> = groups[0].glyphs.iter().map(|glyph| glyph.x).collect();
            (
                line.right - line.left,
                glyphs,
                groups[0].vertical_offsets.clone(),
            )
        })
    };
    let without_mark_lookups = [
        [font(0).instance()?],
        [font(0).table(*b"GPOS", raising(2, 0)).instance()?],
    ];
    for fonts in without_mark_lookups {
        assert_eq!(
            stacked(&fonts, "x\u{301}\u{301}\u{323}")?,
            (
                5.0,
                vec![0.0, 5.0, 4.5, 4.5],
                vec![0.0, -0.125, -1.0, -3.875]
            )
        );
    }
    let classed_as_base = [font(0)
        .table(*b"GPOS", raising(2, 0))
        .table(*b"GDEF", base_glyph(5))
        .instance()?];
    assert_eq!(
        stacked(&classed_as_base, "x\u{302}")?,
        (5.0, vec![0.0, 5.0], vec![])
    );
    let spacing = [font(300).table(*b"GDEF", base_glyph(5)).instance()?];
    assert_eq!(
        stacked(&spacing, "x\u{302}")?,
        (8.0, vec![0.0, 5.0], vec![])
    );
    let slanted = [FontInstance {
        matrix: FontMatrix {
            c: 0.25,
            ..FontMatrix::IDENTITY
        },
        ..font(0).instance()?
    }];
    assert_eq!(
        stacked(&slanted, "x\u{301}\u{301}")?,
        (5.0, vec![0.0, 3.0, 3.0], vec![0.0, -1.0, -3.875])
    );
    let missing = [font(0).outline(0, (0, 500), (0, 2000)).instance()?];
    assert_eq!(
        stacked(&missing, "x\u{315}\u{301}")?,
        (5.0, vec![0.0, 4.5, 0.0], vec![0.0, -0.62, -5.62])
    );
    let decomposed = [TestFont::new(&[
        ("A", 500),
        ("\u{C1}", 500),
        ("\u{1EA0}", 500),
        ("\u{301}\u{308}", 300),
        ("\u{323}", 0),
        ("\u{344}", 0),
    ])
    .table(*b"GDEF", glyph_classes(1, &[1, 1, 1, 1, 3, 3]))
    .instance()?];
    assert_eq!(stacked(&decomposed, "\u{C1}\u{323}")?.0, 5.0);
    assert_eq!(stacked(&decomposed, "A\u{344}")?.0, 5.0);
    assert_eq!(stacked(&decomposed, "A\u{308}")?.0, 8.0);
    Ok(())
}

#[test]
fn a_mark_that_the_font_does_not_attach_centers_over_a_digit_in_hebrew_text()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("0", 500), ("\u{338}", 0)])
        .outline(1, (50, 450), (0, 700))
        .outline(2, (0, 100), (0, 700))
        .table(*b"GPOS", raising(2, 0))
        .instance()?];
    let digit = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default()).map(|groups| {
            groups[0]
                .glyphs
                .iter()
                .filter(|glyph| glyph.id != 0)
                .map(|glyph| (glyph.id, glyph.x))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(digit("0\u{338}")?, [(1, 0.0), (2, 2.0)]);
    assert_eq!(digit("\u{5D0}0\u{338}")?, [(1, 0.0), (2, 2.0)]);
    Ok(())
}

#[test]
fn a_mark_that_starts_a_line_moves_right_until_its_ink_starts_at_the_pen()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{301}", 0),
        ("a", 500),
        ("\u{591}", 0),
        ("\u{5D0}", 600),
        ("\t", 500),
        ("\u{323}", 0),
        ("\u{E34}", 0),
        ("\u{E01}", 500),
        ("\u{17DD}", 300),
        ("\u{1780}", 500),
        ("\u{915}", 500),
        ("\u{4E00}", 1000),
        ("\u{341}", 0),
        ("\u{340}", 0),
        ("\u{300}", 0),
        ("\u{3164}", 500),
    ])
    .outline(1, (-300, -100), (500, 700))
    .outline(3, (-150, 150), (-200, -100))
    .outline(6, (-500, -400), (-200, -100))
    .outline(7, (-400, -100), (500, 700))
    .outline(9, (-100, 200), (500, 700))
    .outline(14, (-300, -100), (500, 700))
    .outline(15, (-200, -100), (500, 700))
    .instance()?];
    let lines = |text: &str| placements(text, &fonts);
    assert_eq!(lines("\u{301}a")?, [(8.0, vec![(1, 3.0), (2, 3.0)])]);
    assert_eq!(
        lines("a\n\u{301}a")?,
        [(5.0, vec![(2, 0.0)]), (8.0, vec![(1, 3.0), (2, 3.0)])]
    );
    assert_eq!(lines("\u{591}\u{5D0}")?, [(7.5, vec![(4, 0.0), (3, 7.5)])]);
    assert_eq!(
        lines("\u{301}\u{323}a")?,
        [(8.0, vec![(1, 3.0), (6, 6.0), (2, 3.0)])]
    );
    let widths = |text: &str| {
        lines(text).map(|lines| lines.iter().map(|(width, _)| *width).collect::<Vec<_>>())
    };
    assert_eq!(widths("a\u{301}")?, [5.0]);
    assert_eq!(widths("\u{301}\u{341}a")?, [8.0]);
    assert_eq!(widths("\u{341}\u{301}a")?, [5.0]);
    assert_eq!(widths("\u{340}a")?, [8.0]);
    assert_eq!(widths("\u{340}\u{200D}a")?, [8.0]);
    assert_eq!(widths("\u{340}\u{FE0E}a")?, [8.0]);
    assert_eq!(widths("\u{200B}\u{301}a")?, [8.0]);
    assert_eq!(widths("\u{200B}\u{2060}\u{301}a")?, [8.0]);
    assert_eq!(widths("a\n\u{200D}\u{301}a")?, [5.0, 8.0]);
    assert_eq!(widths("\u{202A}\u{301}a")?, [8.0]);
    assert_eq!(widths("\u{200B}\u{340}a")?, [8.0]);
    assert_eq!(widths("\u{3164}\u{200B}\u{301}a")?, [10.0]);
    let after = |count: usize| format!("{}\u{301}a", "\u{200B}".repeat(count));
    assert_eq!(
        (widths(&after(255))?, widths(&after(256))?),
        (vec![8.0], vec![5.0])
    );
    assert_eq!(widths("\u{200B}a")?, [5.0]);
    assert_eq!(widths("a\u{200B}\u{301}a")?, [10.0]);
    assert_eq!(widths("\u{200F}\u{591}\u{5D0}")?, [7.5]);
    assert_eq!(widths("\u{200F}\u{301}\u{3164}")?, [8.0]);
    assert_eq!(
        lines("\u{340}\u{301}a")?,
        [(8.0, vec![(15, 2.0), (1, 3.5), (2, 3.0)])]
    );
    assert_eq!(widths("a\t\u{301}a")?, [33.0]);
    assert_eq!(widths("\u{E34}\u{E01}")?, [5.0]);
    assert_eq!(widths("\u{301}\u{E01}")?, [5.0]);
    assert_eq!(widths("\u{17DD}\u{1780}")?, [8.0]);
    assert_eq!(widths("\u{301}\u{915}")?, [5.0]);
    assert_eq!(widths("\u{301}\u{4E00}")?, [13.0]);
    assert_eq!(widths("\u{E34}a")?, [5.0]);
    assert_eq!(widths("\u{301}\u{E34}a")?, [5.0]);
    assert_eq!(widths("\u{E01}\u{2028}\u{301}a")?, [5.0, 5.0]);
    assert_eq!(widths("\u{5D0}\u{2028}\u{591}")?, [6.0, 0.0]);
    assert_eq!(widths("\u{5D0}\u{2028}\u{591}\u{8}")?, [6.0, 0.0]);
    Ok(())
}

/// TextKit 2 breaks `"ab ab \u{301}ab"` in the system font at 17 points and 42.5 points wide
/// between the space and the mark, and the mark then starts the second line 0.71 points wide, as
/// on the iOS 26.5 and 27.2 simulators (2026-12-18). It chooses where that line ends with the mark
/// beside the space, so in Arial at 17 points and 24 points wide `"ab \u{323}ab"` keeps `b` on
/// its second line, which the mark then widens to 25.41 points, as on macOS 27.0.1 (2026-12-18).
#[test]
fn a_mark_that_starts_a_line_after_a_space_moves_once_the_line_ends()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("\u{301}", 0), ("a", 500), (" ", 250)])
        .outline(1, (-300, -100), (500, 700))
        .instance()?];
    let text = "a \u{301}aa";
    let style = width(12.0);
    let groups = laid_out(text, &one_run(text), &fonts, &style)?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 3)]);
    let lines = placements_in(text, &one_run(text), &fonts, &style)?;
    assert_eq!(
        lines.last(),
        Some(&(13.0, vec![(1, 3.0), (2, 3.0), (2, 8.0)]))
    );
    Ok(())
}

/// TextKit 2 measures a line that starts with a mark after a space with the mark moved when the
/// line holds a tab, ends right before one or draws a hyphen. In Arial at 17 points and 25 points
/// wide, `"ab \u{301}ab\u{AD}cd"` draws no hyphen. At 42 points wide, `"abcd \u{301}abc\tx"`
/// breaks before the tab. At 28 points wide, `"W \u{301}aa i\t!"` moves `i` to the tab's line.
/// TextKit 2 does all of this on macOS 27.0.1 (2026-12-18). A long line that starts at U+200C
/// after a space, with no mark to move, still fits as a plain line though it holds a tab.
#[test]
fn a_mark_that_starts_a_line_after_a_space_counts_where_the_line_holds_a_tab_or_a_hyphen()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{301}", 0),
        ("a", 500),
        (" ", 250),
        ("b", 450),
        ("\u{2010}", 250),
        ("W", 1_600),
    ])
    .outline(1, (-300, -100), (500, 700))
    .instance()?];
    let widths = |text: &str, width: f64| line_widths(text, &fonts, &self::width(width));
    assert_eq!(widths("a \u{301}a\u{AD}a", 9.5)?, [5.0, 8.0, 5.0]);
    let text = "aaaaa \u{301}bbbbbb\tb";
    let groups = laid_out(text, &one_run(text), &fonts, &width(40.0))?;
    assert_eq!(line_ranges(&groups), [(0, 6), (6, 7), (13, 2)]);
    let groups = laid_out(text, &one_run(text), &fonts, &width(28.5))?;
    assert_eq!(line_ranges(&groups)[1], (6, 6));
    let text = "aaaaa \u{301}bbbbbb\u{200E}\tb";
    let groups = laid_out(text, &one_run(text), &fonts, &width(28.5))?;
    assert_eq!(line_ranges(&groups)[1], (6, 6));
    let text = format!("{} \u{200C}ab\t{}a", "W".repeat(47), "a ".repeat(83));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(760.0))?;
    assert_eq!(line_ranges(&groups), [(0, 48), (48, 171)]);
    Ok(())
}

/// TextKit 2 keeps marks that start a line right after a space in place when the font attaches
/// one of them to another, unless it attaches one to the space. In Arial at 17 points and 24
/// points wide, `"ab \u{308}\u{301}ab"` puts the second line's `a` at 0, and at 42 points wide
/// `"abcd \u{308}\u{301}abc\tx"` keeps the tab on the second line. Both marks move at the start
/// of a paragraph, and after the space in STIX Two Text, which attaches marks to the space, as
/// TextKit 2 does on macOS 27.0.1 (2026-12-19).
#[test]
fn marks_that_start_a_line_after_a_space_stay_in_place_when_the_font_attaches_one_to_another()
-> Result<(), Box<dyn std::error::Error>> {
    let font = || {
        TestFont::new(&[
            ("\u{300}", 0),
            ("\u{301}", 0),
            ("a", 500),
            (" ", 250),
            ("b", 450),
        ])
        .outline(1, (-300, -100), (500, 700))
    };
    let attached = [font()
        .table(*b"GPOS", lookups(*b"mkmk", 6, &attachment(2, 1, 500)))
        .instance()?];
    let text = "a \u{300}\u{301}a";
    let lines = placements_in(text, &one_run(text), &attached, &width(9.0))?;
    assert_eq!(
        lines.last(),
        Some(&(5.0, vec![(1, 0.0), (2, 0.0), (3, 0.0)]))
    );
    assert_eq!(
        placements("\u{300}\u{301}a", &attached)?,
        [(8.0, vec![(1, 3.0), (2, 3.0), (3, 3.0)])]
    );
    let text = "aaaaa \u{300}\u{301}bbbbbb\tb";
    let groups = laid_out(text, &one_run(text), &attached, &width(40.0))?;
    assert_eq!(line_ranges(&groups), [(0, 6), (6, 10)]);
    let gpos = layout_table(
        &[(*b"mark", &[0]), (*b"mkmk", &[1])],
        &[(4, &attachment(1, 4, 700)), (6, &attachment(2, 1, 500))],
    );
    let on_space = [font().table(*b"GPOS", gpos).instance()?];
    assert_eq!(
        line_widths("a \u{300}\u{301}a", &on_space, &width(9.0))?,
        [5.0, 8.0]
    );
    Ok(())
}

/// In a font with a `GPOS` table, as in Arial, shaping can cut the text's glyphs right before
/// U+200C inside a grapheme cluster, and U+2066 after it puts the mark in an item of its own. The
/// mark still moves on a line that starts there, so the line keeps its place whatever text follows
/// it, as Arial's `"ab \u{200C}\u{301}aT"` and `"ab \u{200C}\u{2066}\u{301}aT"` keep their second
/// lines at 17 points and 24 points wide in TextKit 2 on macOS 27.0.1 (2026-12-18).
#[test]
fn a_mark_that_starts_a_line_inside_a_cluster_moves_where_shaping_can_cut_before_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("\u{301}", 0), ("a", 500), (" ", 250)])
        .outline(1, (-300, -100), (500, 700))
        .table(*b"GPOS", moving(2, 0))
        .instance()?];
    for text in [
        "a \u{200C}\u{301}aa",
        "a \u{200C}\u{301}aa a",
        "a \u{200C}\u{2066}\u{301}aa",
        "a \u{200C}\u{2066}\u{301}aa a",
    ] {
        let lines = placements_in(text, &one_run(text), &fonts, &width(12.0))?;
        assert_eq!(lines[1].0, 13.0);
        assert!(lines[1].1.contains(&(1, 3.0)));
    }
    Ok(())
}

#[test]
fn a_leading_mark_moves_by_its_side_bearing_unless_a_variable_font_composes_its_glyph()
-> Result<(), Box<dyn std::error::Error>> {
    let font = |(left, right): (i16, i16), side_bearing: i16, composite: bool, variable: bool| {
        let font = TestFont::new(&[("\u{301}", 0), ("a", 500), ("\u{302}", 0)])
            .outline(if composite { 3 } else { 1 }, (left, right), (500, 700))
            .side_bearing(1, side_bearing);
        let font = if composite {
            font.component(1, 3)
        } else {
            font
        };
        if variable { font.variable() } else { font }.instance()
    };
    let starts_right = [(5.0, vec![(1, 0.0), (2, 0.0)])];
    let starts_left = [(8.0, vec![(1, 3.0), (2, 3.0)])];
    for (composite, variable) in [(false, false), (true, false), (false, true)] {
        assert_eq!(
            placements("\u{301}a", &[font((100, 300), -300, composite, variable)?])?,
            starts_left
        );
        assert_eq!(
            placements("\u{301}a", &[font((-300, -100), 100, composite, variable)?])?,
            starts_right
        );
    }
    assert_eq!(
        placements("\u{301}a", &[font((100, 300), -300, true, true)?])?,
        starts_right
    );
    assert_eq!(
        placements("\u{301}a", &[font((-300, -100), 100, true, true)?])?,
        starts_left
    );
    Ok(())
}

#[test]
fn a_leading_mark_moves_by_the_box_that_the_font_matrix_makes_of_its_ink()
-> Result<(), Box<dyn std::error::Error>> {
    let font = TestFont::new(&[("\u{301}", 0), ("a", 500)])
        .outline(1, (-300, -100), (500, 700))
        .instance()?;
    let placed = |a: f32, c: f32| {
        let fonts = [FontInstance {
            matrix: FontMatrix {
                a,
                c,
                ..FontMatrix::IDENTITY
            },
            ..font.clone()
        }];
        placements("\u{301}a", &fonts)
    };
    assert_eq!(placed(1.0, 0.25)?, [(6.75, vec![(1, 1.75), (2, 1.75)])]);
    assert_eq!(placed(1.0, -0.25)?, [(9.75, vec![(1, 4.75), (2, 4.75)])]);
    assert_eq!(placed(1.5, 0.0)?, [(12.0, vec![(1, 4.5), (2, 4.5)])]);
    assert_eq!(placed(1.0, 0.75)?, [(5.0, vec![(1, 0.0), (2, 0.0)])]);
    Ok(())
}

#[test]
fn a_leading_mark_whose_cluster_holds_another_character_or_a_missing_glyph_does_not_move()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{301}", 0),
        ("\u{302}", 0),
        ("a", 500),
        ("x", 500),
        ("b", 500),
    ])
    .outline(1, (-300, -100), (500, 700))
    .table(*b"GSUB", ligature(2, 3, 4))
    .instance()?];
    assert_eq!(
        placements("\u{301}\u{302}ab", &fonts)?,
        [(10.0, vec![(1, 0.0), (4, 0.0), (5, 5.0)])]
    );
    assert_eq!(
        placements("\u{301}\u{20DD}a", &fonts)?,
        [(5.0, vec![(1, 0.0), (0, 0.0), (3, 0.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_mark_after_a_variation_selector_that_the_font_maps_stays_in_place()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{301}", 0), ("a", 500), ("\u{FE0E}", 0)])
            .outline(1, (-300, -100), (500, 700))
            .instance()?,
    ];
    assert_eq!(
        placements("\u{FE0E}\u{301}a", &fonts)?,
        [(5.0, vec![(1, 0.0), (2, 0.0)])]
    );
    assert_eq!(
        placements("\u{FE00}\u{301}a", &fonts)?,
        [(8.0, vec![(1, 3.0), (2, 3.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_mark_moves_by_the_runs_of_its_font_and_style() -> Result<(), Box<dyn std::error::Error>>
{
    let font = || {
        TestFont::new(&[("\u{301}", 0), ("a", 500), ("\u{200B}", 0)])
            .outline(1, (-300, -100), (500, 700))
            .instance()
    };
    let fonts = [font()?, font()?];
    let split = |text: &str, at: &str, font: u16, style: u16| {
        let at = u32::try_from(at.len()).unwrap_or(u32::MAX);
        let end = u32::try_from(text.len()).unwrap_or(u32::MAX);
        [
            StyleRun {
                range: 0..at,
                font: 0,
                style: 0,
            },
            StyleRun {
                range: at..end,
                font,
                style,
            },
        ]
    };
    let text = "a\u{200B}\u{301}a";
    assert_eq!(
        placements_in(
            text,
            &split(text, "a", 1, 0),
            &fonts,
            &ParagraphStyle::default()
        )?,
        [(13.0, vec![(2, 0.0), (1, 8.0), (2, 8.0)])]
    );
    assert_eq!(
        placements_in(
            text,
            &split(text, "a", 0, 1),
            &fonts,
            &ParagraphStyle::default()
        )?,
        [(10.0, vec![(2, 0.0), (1, 7.0), (2, 5.0)])]
    );
    for text in ["\u{200B}\u{301}a", "\u{200B}\u{34F}\u{301}a"] {
        for (font, style) in [(1, 0), (0, 1)] {
            assert_eq!(
                placements_in(
                    text,
                    &split(text, "\u{200B}", font, style),
                    &fonts,
                    &ParagraphStyle::default()
                )?,
                [(5.0, vec![(1, 0.0), (2, 0.0)])]
            );
        }
    }
    let text = "\u{200B}\u{FE00}\u{301}a";
    assert_eq!(
        placements_in(
            text,
            &split(text, "\u{200B}", 1, 0),
            &fonts,
            &ParagraphStyle::default()
        )?,
        [(8.0, vec![(1, 3.0), (2, 3.0)])]
    );
    let text = "a\u{2028}\u{301}a";
    assert_eq!(
        placements_in(
            text,
            &split(text, "a\u{2028}", 1, 0),
            &fonts,
            &ParagraphStyle::default()
        )?,
        [(5.0, vec![(2, 0.0)]), (5.0, vec![(1, 0.0), (2, 0.0)])]
    );
    let text = "a\n\u{301}a";
    assert_eq!(
        placements_in(
            text,
            &split(text, "a\n", 1, 0),
            &fonts,
            &ParagraphStyle::default()
        )?,
        [(5.0, vec![(2, 0.0)]), (8.0, vec![(1, 3.0), (2, 3.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_mark_stays_in_place_after_a_mark_glyph_or_a_drawn_joiner()
-> Result<(), Box<dyn std::error::Error>> {
    let font = |substitutes: bool| {
        let font = TestFont::new(&[
            ("\u{301}", 0),
            ("a", 500),
            ("\u{200B}", 0),
            ("\u{200C}", 0),
            ("\u{200D}", 0),
            ("\u{34F}", 0),
        ])
        .outline(1, (-300, -100), (500, 700));
        if substitutes {
            font.table(*b"GSUB", contextual(2, 2, 2)).instance()
        } else {
            font.instance()
        }
    };
    let text = "\u{301}\u{200B}\u{301}a";
    let runs = [(0..2, 0), (2..8, 1)].map(|(range, font)| StyleRun {
        range,
        font,
        style: 0,
    });
    assert_eq!(
        placements_in(
            text,
            &runs,
            &[font(false)?, font(false)?],
            &ParagraphStyle::default()
        )?,
        [(8.0, vec![(1, 3.0), (1, 5.0), (2, 3.0)])]
    );
    for (text, acute) in [
        ("\u{200C}\u{301}a", 2.0),
        ("\u{200D}\u{301}a", 2.0),
        ("\u{34F}\u{301}a", 0.0),
    ] {
        assert_eq!(
            placements(text, &[font(false)?])?,
            [(5.0, vec![(1, acute), (2, 0.0)])]
        );
        assert_eq!(
            placements(text, &[font(true)?])?,
            [(8.0, vec![(1, 3.0), (2, 3.0)])]
        );
    }
    let text = "\u{200B}\u{301}a";
    assert_eq!(
        placements(text, &[font(false)?])?,
        [(8.0, vec![(1, 3.0), (2, 3.0)])]
    );
    Ok(())
}

#[test]
fn a_mark_that_starts_a_font_run_stays_in_place_after_a_mark_whatever_its_glyph_class()
-> Result<(), Box<dyn std::error::Error>> {
    let after = |before: &str, font: TestFont| -> Result<Vec<f32>, Box<dyn std::error::Error>> {
        let text = format!("{before}\u{200B}\u{301}a");
        let at = u32::try_from(before.len()).unwrap_or(u32::MAX);
        let end = u32::try_from(text.len()).unwrap_or(u32::MAX);
        let runs = [(0..at, 0), (at..end, 1)].map(|(range, font)| StyleRun {
            range,
            font,
            style: 0,
        });
        let marks = TestFont::new(&[("\u{301}", 0), ("a", 500), ("\u{200B}", 0)]).outline(
            1,
            (-300, -100),
            (500, 700),
        );
        Ok(placements_in(
            &text,
            &runs,
            &[font.instance()?, marks.instance()?],
            &ParagraphStyle::default(),
        )?
        .into_iter()
        .map(|(width, _)| width)
        .collect())
    };
    let letters = || TestFont::new(&[("a", 500), ("\u{FE0E}\u{F7F}", 500), ("\u{301}\u{200B}", 0)]);
    let moved = [13.0];
    assert_eq!(after("a", letters())?, moved);
    assert_eq!(after("a\u{FE0E}", TestFont::new(&[("a", 500)]))?, moved);
    assert_eq!(
        after("a\u{FE0E}", TestFont::new(&[("a", 500), ("\u{FE0E}", 0)]))?,
        [10.0]
    );
    assert_eq!(after("a\u{F7F}", letters())?, [15.0]);
    assert_eq!(
        after("a\u{F7F}", letters().table(*b"GDEF", base_glyph(2)))?,
        [15.0]
    );
    assert_eq!(
        after("a\u{301}", letters().table(*b"GDEF", base_glyph(3)))?,
        [10.0]
    );
    assert_eq!(after("a", letters().table(*b"GDEF", mark_glyph(1)))?, [8.0]);
    let hidden = "\u{200B}".repeat(255);
    assert_eq!(after(&format!("\u{301}{hidden}"), letters())?, [5.0]);
    assert_eq!(after(&hidden, letters())?, [8.0]);
    assert_eq!(after(&format!("{hidden}\u{200B}"), letters())?, [5.0]);
    Ok(())
}

#[test]
fn a_style_run_that_opens_with_a_hidden_mark_keeps_a_mark_in_place_wherever_shaping_starts()
-> Result<(), Box<dyn std::error::Error>> {
    let instance = TestFont::new(&[("\u{301}", 0), ("a", 500), ("\u{200B}", 0)])
        .outline(1, (-300, -100), (500, 700))
        .instance()?;
    let text = "\u{200B}\u{34F}\u{200B}\u{301}a";
    let width = |style_run_start: usize, start: usize| -> Result<f64, Box<dyn std::error::Error>> {
        let properties = SegmentProperties {
            direction: WritingDirection::LeftToRight,
            script: *b"Latn",
            language: None,
            font_run_start: 0,
            style_run_start,
            font_run_follows_mark: false,
            text_starts_line: true,
        };
        let mut glyphs = Vec::new();
        shape(&instance, text, start..text.len(), &properties, &mut glyphs)?;
        Ok(glyphs.iter().map(|glyph| glyph.x_advance).sum())
    };
    assert_eq!(width(0, 0)?, 8.0);
    assert_eq!(width(5, 5)?, 8.0);
    for start in [3, 5, 8] {
        assert_eq!(width(3, start)?, 5.0, "{start}");
    }
    Ok(())
}

#[test]
fn a_mark_that_starts_text_that_starts_no_line_stays_where_the_font_puts_it()
-> Result<(), Box<dyn std::error::Error>> {
    let instance = TestFont::new(&[("\u{301}", 0), ("a", 500), ("\u{308}", 0)])
        .outline(1, (-300, -100), (500, 700))
        .outline(3, (-400, -200), (500, 700))
        .instance()?;
    let placed = |text: &str, start: usize, text_starts_line: bool| {
        let properties = SegmentProperties {
            direction: WritingDirection::LeftToRight,
            script: *b"Latn",
            language: None,
            font_run_start: 0,
            style_run_start: 0,
            font_run_follows_mark: false,
            text_starts_line,
        };
        let mut glyphs = Vec::new();
        shape(&instance, text, start..text.len(), &properties, &mut glyphs).map(|()| {
            glyphs
                .iter()
                .map(|glyph| (glyph.id, glyph.x_offset, glyph.x_advance))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(placed("\u{301}a", 0, true)?, [(1, 3.0, 3.0), (2, 0.0, 5.0)]);
    assert_eq!(
        placed("\u{301}a", 0, false)?,
        [(1, 0.0, 0.0), (2, 0.0, 5.0)]
    );
    assert_eq!(placed("\u{344}", 0, true)?, [(3, 4.0, 0.0), (1, 4.0, 4.0)]);
    assert_eq!(placed("\u{344}", 0, false)?, [(3, 0.0, 0.0), (1, 0.0, 0.0)]);
    assert_eq!(
        placed("a\n\u{301}a", 2, false)?,
        [(1, 3.0, 3.0), (2, 0.0, 5.0)]
    );
    Ok(())
}

#[test]
fn a_leading_mark_moves_when_the_font_replaces_a_mark_after_it_with_the_space_glyph()
-> Result<(), Box<dyn std::error::Error>> {
    let substitution = bytes(&[
        &2_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &5_u16.to_be_bytes(),
        &coverage(2),
    ]);
    let fonts = [TestFont::new(&[
        ("\u{301}", 0),
        ("\u{302}", 0),
        ("a", 500),
        ("\u{200D}", 0),
        (" ", 100),
    ])
    .outline(1, (-300, -100), (500, 700))
    .table(*b"GSUB", lookups(*b"ccmp", 1, &substitution))
    .table(*b"GDEF", base_glyph(5))
    .instance()?];
    assert_eq!(
        placements("\u{301}\u{302}a", &fonts)?,
        [(8.0, vec![(1, 3.0), (5, 3.0), (3, 3.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_mark_moves_when_the_font_replaces_a_mark_after_it()
-> Result<(), Box<dyn std::error::Error>> {
    let substitution = bytes(&[
        &2_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &5_u16.to_be_bytes(),
        &coverage(2),
    ]);
    let fonts = [TestFont::new(&[
        ("\u{301}", 0),
        ("\u{302}", 0),
        ("a", 500),
        ("\u{200D}", 0),
        ("x", 100),
    ])
    .outline(1, (-300, -100), (500, 700))
    .table(*b"GSUB", lookups(*b"ccmp", 1, &substitution))
    .table(*b"GDEF", base_glyph(5))
    .instance()?];
    assert_eq!(
        placements("\u{301}\u{302}a", &fonts)?,
        [(8.0, vec![(1, 3.0), (5, 3.0), (3, 3.0)])]
    );
    assert_eq!(
        placements("\u{301}\u{302}\u{200D}a", &fonts)?,
        [(8.0, vec![(1, 3.0), (5, 3.0), (3, 3.0)])]
    );
    let visarga = bytes(&[
        &2_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &5_u16.to_be_bytes(),
        &coverage(4),
    ]);
    let fonts = [TestFont::new(&[
        ("\u{301}", 0),
        ("\u{302}", 0),
        ("a", 500),
        ("\u{F7F}", 0),
        ("x", 300),
    ])
    .outline(1, (-300, -100), (500, 700))
    .table(*b"GSUB", lookups(*b"ccmp", 1, &visarga))
    .table(*b"GDEF", base_glyph(5))
    .instance()?];
    assert_eq!(
        placements("\u{301}\u{302}\u{F7F}a", &fonts)?,
        [(11.0, vec![(1, 3.0), (2, 3.0), (5, 3.0), (3, 6.0)])]
    );
    let fonts = [TestFont::new(&[
        ("\u{301}", 0),
        ("\u{323}", 0),
        ("a", 500),
        ("\u{F7F}", 0),
        ("x", 300),
    ])
    .outline(1, (-300, -100), (500, 700))
    .table(*b"GSUB", multiple(4, 4, 5))
    .table(*b"GDEF", base_glyph(5))
    .instance()?];
    assert_eq!(
        placements("\u{301}\u{323}\u{F7F}a", &fonts)?,
        [(11.0, vec![(2, 3.0), (1, 3.0), (4, 3.0), (5, 3.0), (3, 6.0)])]
    );
    let both = bytes(&[
        &2_u16.to_be_bytes(),
        &10_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &6_u16.to_be_bytes(),
        &5_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
    ]);
    let fonts = [TestFont::new(&[
        ("\u{301}", 0),
        ("\u{302}", 0),
        ("a", 500),
        ("\u{F7F}", 0),
        ("x", 300),
        ("y", 0),
    ])
    .outline(1, (-300, -100), (500, 700))
    .table(*b"GSUB", lookups(*b"ccmp", 1, &both))
    .table(*b"GDEF", base_glyph(5))
    .instance()?];
    assert_eq!(
        placements("\u{301}\u{302}\u{F7F}a", &fonts)?,
        [(11.0, vec![(1, 3.0), (6, 3.0), (5, 3.0), (3, 6.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_mark_that_a_ligature_takes_does_not_move() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{301}", 0), ("\u{302}", 0), ("a", 500), ("x", 0)])
            .outline(1, (-300, -100), (500, 700))
            .table(*b"GSUB", ligature(1, 2, 4))
            .instance()?,
    ];
    assert_eq!(
        placements("\u{301}\u{302}\u{301}a", &fonts)?,
        [(5.0, vec![(4, 0.0), (1, 0.0), (3, 0.0)])]
    );
    assert_eq!(
        placements("\u{301}\u{302}\u{341}a", &fonts)?,
        [(5.0, vec![(4, 0.0), (1, 0.0), (3, 0.0)])]
    );
    Ok(())
}

#[test]
fn a_right_to_left_leading_mark_moves_whatever_the_styles_after_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("\u{591}", 0), ("\u{5D0}", 600)])
        .outline(1, (-150, 150), (-200, -100))
        .instance()?];
    let runs = [
        StyleRun {
            range: 0..2,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 2..4,
            font: 0,
            style: 1,
        },
    ];
    let groups = laid_out("\u{591}\u{5D0}", &runs, &fonts, &ParagraphStyle::default())?;
    let widths: Vec<f32> = groups
        .iter()
        .flat_map(|group| group.lines.iter().map(|line| line.right - line.left))
        .collect();
    assert_eq!(widths, [7.5]);
    Ok(())
}

/// A font with a Hebrew accent whose ink reaches 1.5 points left of its origin, Hebrew letters,
/// spaces and a hyphen, at 1 point per 100 units.
fn mark_and_hebrew() -> Result<FontInstance, font::Error> {
    TestFont::new(&[
        ("\u{591}", 0),
        ("\u{5D0}", 600),
        (" ", 500),
        ("\u{2010}", 300),
        ("\u{2007}", 500),
        ("\u{5B0}", 0),
    ])
    .outline(1, (-150, 150), (-200, -100))
    .instance()
}

fn line_widths(
    text: &str,
    fonts: &[FontInstance],
    style: &ParagraphStyle,
) -> Result<Vec<f32>, Error> {
    let groups = laid_out(text, &one_run(text), fonts, style)?;
    Ok(groups
        .iter()
        .flat_map(|group| group.lines.iter().map(|line| line.right - line.left))
        .collect())
}

#[test]
fn a_right_to_left_mark_moves_by_what_follows_it_on_its_own_line()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [mark_and_hebrew()?];
    let widths = |text: &str, style: ParagraphStyle| line_widths(text, &fonts, &style);
    assert_eq!(widths("\u{591}\u{5D0}", width(8.0))?, [7.5]);
    assert_eq!(widths("\u{591}\u{5D0}", width(7.0))?, [0.0, 6.0]);
    assert_eq!(widths("\u{591} \u{5D0}", width(7.0))?, [0.0, 6.0]);
    assert_eq!(
        widths("\u{5D0}\n\u{591}\u{5D0}", width(7.0))?,
        [6.0, 0.0, 6.0]
    );
    assert_eq!(
        widths("\u{591}\u{2007}\u{5B0}\u{5D0}", width(7.0))?,
        [6.5, 6.0]
    );
    assert_eq!(widths("\u{591}\u{AD}\u{5D0}", width(7.0))?, [4.5, 6.0]);
    assert_eq!(
        widths("\u{591}\u{AD}\u{2007}\u{5D0}", right_to_left(4.6))?,
        [4.5, 5.0, 6.0]
    );
    assert!(widths("\u{591}\u{AD}\u{2007}", right_to_left(4.0))?[0] <= 4.0);
    assert!(widths("\u{591}\u{AD}\t", right_to_left(4.0))?[0] <= 4.0);
    assert_eq!(widths("\u{591}\u{AD}\u{5D0}", width(4.0))?, [0.0, 6.0]);
    assert_eq!(
        widths("\u{591}\u{2007}\u{200B}\u{5B0}\u{5D0}", width(7.0))?,
        [6.5, 6.0]
    );
    assert_eq!(widths("\u{591}\u{2007}\u{34F}", right_to_left(6.0))?, [5.0]);
    assert_eq!(
        widths(
            "\u{591}\u{2007}\u{200B}\u{200D}\u{5B0}\u{2007}\u{5B0}",
            right_to_left(7.0)
        )?,
        [5.0, 5.0]
    );
    let hidden_hyphens = "\u{2061}\u{AD}".repeat(1_024);
    assert_eq!(
        widths(
            &format!("\u{591}\u{5D0}{hidden_hyphens}\u{5D0}"),
            right_to_left(100.0)
        )?,
        [13.5]
    );
    let hidden = "\u{200B}".repeat(254);
    assert_eq!(
        widths(&format!("\u{591}{hidden}\u{AD}\u{5D0}"), width(5.0))?,
        [4.5, 6.0]
    );
    let left_to_right = |width: f64| ParagraphStyle {
        width,
        direction: Some(WritingDirection::LeftToRight),
        ..ParagraphStyle::default()
    };
    assert_eq!(
        widths("\u{200F}\u{591}\u{5D0}", left_to_right(7.0))?,
        [1.5, 6.0]
    );
    assert_eq!(
        widths("\u{200F}\u{591}", left_to_right(f64::INFINITY))?,
        [1.5]
    );
    Ok(())
}

#[test]
fn a_right_to_left_mark_after_u0085_moves_by_the_direction_of_the_text_after_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{591}", 0), ("\u{5D0}", 600), ("a", 600)])
            .outline(1, (-150, 150), (-200, -100))
            .instance()?,
    ];
    let widths = |text: &str, style: ParagraphStyle| line_widths(text, &fonts, &style);
    assert_eq!(
        widths("\u{5D0}\u{85}\u{591}a", width(7.0))?,
        [6.0, 1.5, 6.0]
    );
    assert_eq!(
        widths("\u{5D0}\u{85}\u{591}\u{5D0}", width(7.0))?,
        [6.0, 0.0, 6.0]
    );
    assert_eq!(
        widths("\u{5D0}\u{85}a\u{85}\u{591}\u{5D0}", width(7.0))?,
        [6.0, 6.0, 0.0, 6.0]
    );
    assert_eq!(widths("\u{591}\u{85}\u{5D0}", width(7.0))?, [1.5, 6.0]);
    assert_eq!(
        widths("\u{5D0}\u{85}\u{591}a", right_to_left(7.0))?,
        [6.0, 0.0, 6.0]
    );
    Ok(())
}

#[test]
fn a_right_to_left_line_ends_where_it_fits_with_the_overhang_that_the_text_after_it_gives_its_mark()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [mark_and_hebrew()?];
    let text = "\u{591}\u{2007}\u{5D0}";
    assert_eq!(line_widths(text, &fonts, &width(6.0))?, [0.0, 5.0, 6.0]);
    assert_eq!(line_widths(text, &fonts, &width(7.0))?, [5.0, 6.0]);
    Ok(())
}

#[test]
fn a_right_to_left_mark_before_another_style_moves_by_what_follows_it_on_its_own_line()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [mark_and_hebrew()?];
    let text = "\u{591}\u{2007}\u{2007}\u{5B0}";
    let runs = [
        StyleRun {
            range: 0..2,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 2..10,
            font: 0,
            style: 1,
        },
    ];
    let groups = laid_out(text, &runs, &fonts, &right_to_left(7.0))?;
    let widths: Vec<f32> = groups
        .iter()
        .flat_map(|group| group.lines.iter().map(|line| line.right - line.left))
        .collect();
    assert_eq!(widths, [5.0, 5.0]);
    Ok(())
}

#[test]
fn a_right_to_left_line_that_drops_its_hyphen_keeps_its_mark_in_place()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [mark_and_hebrew()?];
    assert_eq!(
        line_widths(
            "\u{591}\u{2007}\u{AD}\u{2007}\u{2007}\u{5D0}",
            &fonts,
            &right_to_left(7.0)
        )?,
        [5.0, 5.0, 5.0, 6.0]
    );
    Ok(())
}

#[test]
fn a_right_to_left_line_that_starts_inside_a_cluster_counts_the_mark_that_its_hyphen_moves()
-> Result<(), Box<dyn std::error::Error>> {
    let large = mark_and_hebrew()?;
    let small = FontInstance {
        point_size: 5.0,
        ..large.clone()
    };
    let runs = [
        StyleRun {
            range: 0..2,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 2..9,
            font: 1,
            style: 0,
        },
        StyleRun {
            range: 9..17,
            font: 0,
            style: 0,
        },
    ];
    let groups = laid_out(
        "\u{5D0}\u{200B}\u{591}\u{AD}\u{2007}\u{2007}\u{5D0}",
        &runs,
        &[small, large],
        &right_to_left(4.0),
    )?;
    let widths: Vec<f32> = groups
        .iter()
        .flat_map(|group| group.lines.iter().map(|line| line.right - line.left))
        .collect();
    assert_eq!(widths, [3.0, 2.5, 2.5, 3.0]);
    Ok(())
}

#[test]
fn a_right_to_left_soft_hyphen_before_another_style_counts_the_mark_it_moves()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [mark_and_hebrew()?];
    let text = "\u{591}\u{AD}\u{2007}\u{5D0}";
    let runs = [
        StyleRun {
            range: 0..4,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 4..9,
            font: 0,
            style: 1,
        },
    ];
    let groups = laid_out(text, &runs, &fonts, &right_to_left(4.0))?;
    let widths: Vec<f32> = groups
        .iter()
        .flat_map(|group| group.lines.iter().map(|line| line.right - line.left))
        .collect();
    assert_eq!(widths, [0.0, 5.0, 6.0]);
    Ok(())
}

#[test]
fn a_right_to_left_line_ends_after_a_soft_hyphen_that_it_cannot_draw_before_another_style()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{591}", 0), ("\u{202F}", 350), ("\u{2010}", 500)])
            .outline(1, (-150, 150), (-200, -100))
            .instance()?,
    ];
    let text = "\u{591}\u{AD}\u{202F}\u{202F}\u{AD}\u{34F}";
    let runs = [
        StyleRun {
            range: 0..4,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 4..14,
            font: 0,
            style: 1,
        },
    ];
    let groups = laid_out(text, &runs, &fonts, &right_to_left(6.0))?;
    let widths: Vec<f32> = groups
        .iter()
        .flat_map(|group| group.lines.iter().map(|line| line.right - line.left))
        .collect();
    assert_eq!(widths, [3.5, 3.5]);
    Ok(())
}

#[test]
fn a_right_to_left_mark_that_reads_past_a_later_mark_in_another_font_counts_the_hyphen()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        mark_and_hebrew()?,
        TestFont::new(&[
            ("\u{5B0}", 0),
            ("\u{3164}", 500),
            ("\u{2010}", 300),
            ("\u{2007}", 500),
        ])
        .instance()?,
    ];
    let text = "\u{591}\u{200B}\u{5B0}\u{3164}\u{AD}\u{2007}";
    let runs = [
        StyleRun {
            range: 0..2,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 2..15,
            font: 1,
            style: 0,
        },
    ];
    let groups = laid_out(text, &runs, &fonts, &right_to_left(9.0))?;
    let widths: Vec<f32> = groups
        .iter()
        .flat_map(|group| group.lines.iter().map(|line| line.right - line.left))
        .collect();
    assert!(widths.iter().all(|&width| width <= 9.0), "{widths:?}");
    Ok(())
}

#[test]
fn a_right_to_left_soft_hyphen_far_past_the_width_leaves_the_checks_for_later_lines()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [mark_and_hebrew()?];
    let letters = "\u{5D0}".repeat(65);
    let text = format!("{letters}\u{200B}\u{591}\u{AD}\u{5D0}\u{5D0}");
    let runs = [
        StyleRun {
            range: 0..130,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 130..u32::try_from(text.len())?,
            font: 0,
            style: 1,
        },
    ];
    let groups = laid_out(&text, &runs, &fonts, &right_to_left(10.0))?;
    assert_eq!(line_ranges(&groups).len(), 67);
    Ok(())
}

#[test]
fn a_leading_mark_widens_its_line_by_its_own_overhang_wherever_shaping_puts_it()
-> Result<(), Box<dyn std::error::Error>> {
    let font = || {
        TestFont::new(&[("\u{301}", 0), ("a", 500), ("\u{31B}", 100)]).outline(
            1,
            (-300, -100),
            (500, 700),
        )
    };
    let attached = [font().table(*b"GPOS", shifting(1, -200)).instance()?];
    assert_eq!(
        placements("\u{301}a", &attached)?,
        [(8.0, vec![(1, 3.0), (2, 3.0)])]
    );
    let after_a_spacing_mark = [font()
        .outline(3, (-200, -100), (500, 700))
        .table(*b"morx", empty_morx())
        .instance()?];
    assert_eq!(
        placements("\u{301}\u{31B}a", &after_a_spacing_mark)?,
        [(8.0, vec![(3, 3.0), (1, 3.0), (2, 3.0)])]
    );
    assert_eq!(
        placements("\u{31B}\u{31B}a", &after_a_spacing_mark)?,
        [(8.0, vec![(3, 2.0), (3, 2.0), (2, 3.0)])]
    );
    for follower in ["\u{F7F}", "\u{F90}"] {
        let before_a_follower =
            [
                TestFont::new(&[("\u{F72}", 0), (follower, 300), ("\u{F40}", 500)])
                    .outline(1, (-400, -100), (500, 700))
                    .table(*b"morx", empty_morx())
                    .instance()?,
            ];
        assert_eq!(
            placements(&format!("\u{F72}{follower}\u{F40}"), &before_a_follower)?,
            [(12.0, vec![(1, 4.0), (2, 4.0), (3, 7.0)])]
        );
    }
    let before_a_stacked_mark_and_a_visarga = [TestFont::new(&[
        ("\u{F72}", 0),
        ("\u{F82}", 100),
        ("\u{F7F}", 300),
        ("\u{F40}", 500),
    ])
    .outline(1, (-400, -100), (500, 700))
    .table(*b"morx", empty_morx())
    .instance()?];
    assert_eq!(
        placements(
            "\u{F72}\u{F82}\u{F7F}\u{F40}",
            &before_a_stacked_mark_and_a_visarga
        )?,
        [(12.0, vec![(1, 4.0), (2, 4.0), (3, 4.0), (4, 7.0)])]
    );
    for stacked in ["\u{20DD}", "\u{20D2}"] {
        let before_a_stacked_mark = [TestFont::new(&[("\u{338}", 0), (stacked, 200), ("a", 500)])
            .outline(1, (-300, -100), (500, 700))
            .table(*b"morx", empty_morx())
            .instance()?];
        assert_eq!(
            placements(&format!("\u{338}{stacked}a"), &before_a_stacked_mark)?,
            [(8.0, vec![(1, 3.0), (2, 3.0), (3, 3.0)])]
        );
    }
    let decomposing = [TestFont::new(&[
        ("\u{344}", 0),
        ("\u{308}", 200),
        ("\u{301}", 200),
        ("\u{300}", 200),
        ("a", 500),
    ])
    .outline(1, (-500, -100), (500, 700))
    .outline(2, (-100, -50), (500, 700))
    .table(*b"morx", empty_morx())
    .instance()?];
    assert_eq!(
        placements("\u{344}\u{300}a", &decomposing)?,
        [(10.0, vec![(2, 1.0), (3, 1.0), (4, 1.0), (5, 5.0)])]
    );
    Ok(())
}

#[test]
fn a_drawn_tibetan_decomposition_reaches_as_far_under_a_slanted_font_matrix_as_upright()
-> Result<(), Box<dyn std::error::Error>> {
    let upright = TestFont::new(&[
        ("\u{F75}", 300),
        ("\u{F71}", 300),
        ("\u{F74}", 300),
        ("\u{F87}", 0),
        ("\u{F40}", 500),
    ])
    .outline(1, (-400, -100), (-100, 700))
    .outline(2, (-100, 200), (-100, 700))
    .table(*b"morx", empty_morx())
    .instance()?;
    let slanted = [FontInstance {
        matrix: FontMatrix {
            c: 0.25,
            ..FontMatrix::IDENTITY
        },
        ..upright
    }];
    assert_eq!(
        placements("\u{F75}\u{F87}\u{F40}", &slanted)?,
        [(12.0, vec![(2, 1.0), (3, 4.0), (4, 7.0), (5, 7.0)])]
    );
    Ok(())
}

#[test]
fn another_drawn_decomposition_reaches_as_far_as_its_slanted_ink()
-> Result<(), Box<dyn std::error::Error>> {
    let upright = TestFont::new(&[("\u{340}", 300), ("\u{300}", 0), ("\u{34F}", 0), ("a", 500)])
        .outline(1, (-300, -100), (100, 700))
        .outline(2, (-300, -100), (100, 700))
        .table(*b"morx", empty_morx())
        .instance()?;
    let slanted = [FontInstance {
        matrix: FontMatrix {
            c: -0.25,
            ..FontMatrix::IDENTITY
        },
        ..upright
    }];
    assert_eq!(
        placements("\u{34F}\u{340}a", &slanted)?,
        [(9.75, vec![(2, 4.75), (4, 4.75)])]
    );
    Ok(())
}

#[test]
fn the_glyphs_after_a_decomposed_mark_that_do_not_stack_start_where_the_glyph_of_the_mark_reaches()
-> Result<(), Box<dyn std::error::Error>> {
    let font = |advance, base| {
        TestFont::new(&[("\u{340}", 0), ("\u{300}", advance), ("a", 500)])
            .outline(1, (-300, -100), (500, 700))
            .table(*b"GDEF", base_glyph(base))
    };
    assert_eq!(
        placements("\u{340}\u{300}a", &[font(200, 2).instance()?])?,
        [(10.0, vec![(2, 0.0), (2, 3.0), (3, 5.0)])]
    );
    assert_eq!(
        placements("\u{340}\u{300}a", &[font(200, 3).instance()?])?,
        [(8.0, vec![(2, 0.0), (2, 0.0), (3, 3.0)])]
    );
    assert_eq!(
        placements("\u{340}\u{300}a", &[font(0, 2).instance()?])?,
        [(8.0, vec![(2, 0.0), (2, 0.0), (3, 3.0)])]
    );
    let slanted = [FontInstance {
        matrix: FontMatrix {
            c: -0.25,
            ..FontMatrix::IDENTITY
        },
        ..font(200, 2)
            .outline(2, (-300, -100), (500, 700))
            .instance()?
    }];
    assert_eq!(
        placements("\u{340}\u{300}a", &slanted)?,
        [(11.75, vec![(2, 4.75), (2, 4.75), (3, 6.75)])]
    );
    Ok(())
}

#[test]
fn the_glyph_of_a_hidden_character_after_a_decomposed_mark_does_not_take_its_reach()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{340}", 0),
        ("\u{300}", 200),
        ("a", 500),
        ("\u{301}", 200),
        (" ", 250),
    ])
    .outline(1, (-300, -100), (500, 700))
    .table(*b"GDEF", base_glyph(3))
    .instance()?];
    assert_eq!(
        placements("\u{340}\u{301}a", &fonts)?,
        [(8.0, vec![(2, 0.0), (4, 0.0), (3, 3.0)])]
    );
    assert_eq!(
        placements("\u{340}\u{34F}\u{301}a", &fonts)?,
        [(8.0, vec![(2, 0.0), (5, 0.0), (4, 0.0), (3, 3.0)])]
    );
    Ok(())
}

#[test]
fn a_decomposed_mark_keeps_the_advances_of_its_parts_when_its_own_glyph_has_an_advance()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{F75}", 300),
        ("\u{F71}", 300),
        ("\u{F74}", 300),
        ("\u{F87}", 0),
        ("\u{F40}", 500),
    ])
    .table(*b"morx", empty_morx())
    .instance()?];
    assert_eq!(
        placements("\u{F75}\u{F87}\u{F40}", &fonts)?,
        [(11.0, vec![(2, 0.0), (3, 3.0), (4, 6.0), (5, 6.0)])]
    );
    let reaching = [TestFont::new(&[
        ("\u{F75}", 300),
        ("\u{F71}", 300),
        ("\u{F74}", 300),
        ("\u{F87}", 0),
        ("\u{F40}", 500),
    ])
    .outline(1, (-400, -100), (-100, 700))
    .outline(2, (-100, 200), (-100, 700))
    .table(*b"morx", empty_morx())
    .instance()?];
    assert_eq!(
        placements("\u{F75}\u{F87}\u{F40}", &reaching)?,
        [(12.0, vec![(2, 1.0), (3, 4.0), (4, 7.0), (5, 7.0)])]
    );
    let substituting = [TestFont::new(&[
        ("\u{F75}", 300),
        ("\u{F71}", 300),
        ("\u{F74}", 300),
        ("\u{F87}", 0),
        ("\u{F40}", 500),
    ])
    .table(*b"GDEF", base_glyph(5))
    .table(*b"GPOS", kerning(5, 5, -100))
    .instance()?];
    assert_eq!(
        placements("\u{F75}\u{F87}\u{F40}", &substituting)?,
        [(11.0, vec![(2, 0.0), (3, 3.0), (4, 6.0), (5, 6.0)])]
    );
    let greek = [TestFont::new(&[
        ("\u{344}", 300),
        ("\u{308}", 300),
        ("\u{301}", 300),
        ("\u{338}", 0),
        ("a", 500),
    ])
    .table(*b"GDEF", base_glyph(5))
    .table(*b"GPOS", kerning(5, 5, -100))
    .instance()?];
    assert_eq!(
        placements("\u{344}\u{338}a", &greek)?,
        [(5.0, vec![(2, 0.0), (3, 0.0), (4, 0.0), (5, 0.0)])]
    );
    let shared = [TestFont::new(&[
        ("\u{344}", 300),
        ("\u{308}\u{301}", 300),
        ("\u{338}", 0),
        ("a", 500),
    ])
    .table(*b"GDEF", base_glyph(4))
    .instance()?];
    assert_eq!(
        placements("\u{344}\u{338}a", &shared)?,
        [(5.0, vec![(2, 0.0), (2, 0.0), (3, 0.0), (4, 0.0)])]
    );
    let replacing = [TestFont::new(&[
        ("\u{344}", 300),
        ("\u{308}", 300),
        ("\u{301}", 300),
        ("\u{338}", 0),
        ("a", 500),
    ])
    .table(*b"GDEF", base_glyph(5))
    .table(*b"GSUB", contextual(3, 3, 5))
    .instance()?];
    assert_eq!(
        placements("\u{344}\u{301}\u{301}a", &replacing)?,
        [(
            19.0,
            vec![(2, 0.0), (5, 3.0), (3, 8.0), (3, 11.0), (5, 14.0)]
        )]
    );
    Ok(())
}

#[test]
fn a_tibetan_mark_that_the_font_does_not_map_keeps_the_advances_of_its_parts()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{F71}", 300),
        ("\u{F74}", 300),
        ("\u{F7F}", 300),
        ("\u{F40}", 500),
    ])
    .outline(1, (-400, -100), (-100, 700))
    .table(*b"GDEF", base_glyph(4))
    .table(*b"GPOS", kerning(4, 4, -100))
    .instance()?];
    assert_eq!(
        placements("\u{F75}\u{F7F}\u{F40}", &fonts)?,
        [(18.0, vec![(1, 4.0), (2, 7.0), (3, 10.0), (4, 13.0)])]
    );
    Ok(())
}

#[test]
fn a_mark_after_a_spacing_mark_keeps_its_advance_when_a_leading_mark_moves()
-> Result<(), Box<dyn std::error::Error>> {
    let digits = [TestFont::new(&[
        ("\u{300}", 0),
        ("\u{F7F}", 300),
        ("\u{20DD}", 100),
        ("1", 500),
        ("\u{5B0}", 0),
    ])
    .outline(1, (-400, -100), (500, 700))
    .table(*b"morx", empty_morx())
    .instance()?];
    let fonts = [TestFont::new(&[
        ("\u{300}", 0),
        ("\u{F7F}", 300),
        ("\u{20DD}", 100),
        ("a", 500),
    ])
    .outline(1, (-400, -100), (500, 700))
    .table(*b"morx", empty_morx())
    .instance()?];
    assert_eq!(
        placements("\u{300}\u{20DD}\u{F7F}a", &fonts)?,
        [(12.0, vec![(1, 4.0), (3, 4.0), (2, 4.0), (4, 7.0)])]
    );
    assert_eq!(
        placements("\u{300}\u{F7F}\u{20DD}a", &fonts)?,
        [(13.0, vec![(1, 4.0), (2, 4.0), (3, 7.0), (4, 8.0)])]
    );
    assert_eq!(
        placements("\u{300}\u{20DD}\u{F7F}\u{20DD}a", &fonts)?,
        [(13.0, vec![(1, 4.0), (3, 4.0), (2, 4.0), (3, 7.0), (4, 8.0)])]
    );
    assert_eq!(
        placements("\u{300}\u{5B0}\u{20DD}\u{F7F}\u{20DD}1", &digits)?,
        [(
            13.0,
            vec![(1, 4.0), (5, 4.0), (3, 4.0), (2, 4.0), (3, 7.0), (4, 8.0)]
        )]
    );
    assert_eq!(
        placements("\u{202E}\u{300}\u{20DD}\u{F7F}\u{20DD}a\u{202C}", &fonts)?,
        [(
            13.0,
            vec![(4, 0.0), (1, 9.0), (3, 9.0), (2, 9.0), (3, 12.0)]
        )]
    );
    let pointed = [
        TestFont::new(&[("\u{300}", 0), ("\u{651}", 0), ("\u{5BD}", 100), ("a", 500)])
            .outline(1, (-400, -100), (500, 700))
            .table(*b"morx", empty_morx())
            .instance()?,
    ];
    assert_eq!(
        placements("\u{300}\u{651}\u{5BD}a", &pointed)?,
        [(9.0, vec![(1, 4.0), (2, 4.0), (3, 4.0), (4, 4.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_spacing_mark_stays_in_place_when_characters_of_its_cluster_compose()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{9C0}", 300),
        ("\u{9C7}", 200),
        ("\u{9BE}", 300),
        ("\u{9CB}", 500),
        ("\u{995}", 500),
        ("\u{9C1}", 0),
    ])
    .outline(1, (-400, -100), (500, 700))
    .outline(6, (-400, -100), (-300, -100))
    .table(*b"morx", empty_morx())
    .instance()?];
    assert_eq!(
        placements("\u{9C1}\u{9C7}\u{9BE}\u{995}", &fonts)?,
        placements("\u{9C1}\u{9CB}\u{995}", &fonts)?
    );
    assert_eq!(
        placements("\u{9C0}\u{9CB}\u{995}", &fonts)?,
        [(17.0, vec![(1, 4.0), (4, 7.0), (5, 12.0)])]
    );
    assert_eq!(
        placements("\u{9C0}\u{9C7}\u{9BE}\u{995}", &fonts)?,
        [(13.0, vec![(1, 0.0), (4, 3.0), (5, 8.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_mark_stays_in_place_when_shaping_decomposes_it_or_composes_it_into_a_spacing_mark()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{CC6}", 300),
        ("\u{CD5}", 200),
        ("\u{CBE}", 200),
        ("\u{C95}", 500),
    ])
    .outline(1, (-300, -100), (300, 700))
    .table(*b"morx", empty_morx())
    .table(*b"GDEF", base_glyph(4))
    .table(*b"GPOS", kerning(4, 4, -100))
    .instance()?];
    assert_eq!(
        placements("\u{CC6}\u{C95}", &fonts)?,
        [(11.0, vec![(1, 3.0), (4, 6.0)])]
    );
    assert_eq!(
        placements("\u{CC6}\u{CD5}\u{C95}", &fonts)?,
        [(10.0, vec![(1, 0.0), (2, 3.0), (4, 5.0)])]
    );
    assert_eq!(
        placements("\u{CC7}\u{CBE}\u{C95}", &fonts)?,
        [(12.0, vec![(1, 0.0), (2, 3.0), (3, 5.0), (4, 7.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_mark_is_the_first_copy_of_its_glyph_in_the_order_of_shaping()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{1D165}", 300),
        ("\u{20DD}", 100),
        ("a", 500),
        ("\u{2D30}", 500),
    ])
    .outline(1, (-400, -100), (500, 700))
    .table(*b"morx", empty_morx())
    .instance()?];
    assert_eq!(
        placements("\u{202E}\u{1D165}\u{20DD}\u{1D165}a\u{202C}", &fonts)?,
        [(9.0, vec![(3, 0.0), (1, 9.0), (2, 8.0), (1, 8.0)])]
    );
    assert_eq!(
        placements("\u{202E}\u{1D165}\u{20DD}\u{1D165}\u{2D30}\u{202C}", &fonts)?,
        [(12.0, vec![(4, 0.0), (1, 5.0), (2, 8.0), (1, 9.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_cluster_keeps_the_text_order_in_a_left_to_right_line()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{6DB}", 0), ("\u{6E7}", 300), ("a", 500), ("1", 500)])
            .outline(1, (-400, -100), (500, 700))
            .table(*b"GDEF", base_glyph(2))
            .instance()?,
    ];
    assert_eq!(
        placements("\u{6DB}\u{6E7}a", &fonts)?,
        [(12.0, vec![(1, 4.0), (2, 4.0), (3, 7.0)])]
    );
    assert_eq!(
        placements("\u{6DB}\u{6E7}1", &fonts)?,
        [(12.0, vec![(1, 4.0), (2, 4.0), (4, 7.0)])]
    );
    let sorted = [
        TestFont::new(&[("\u{300}", 0), ("\u{5B0}", 300), ("a", 500)])
            .outline(1, (-400, -100), (500, 700))
            .table(*b"GDEF", base_glyph(3))
            .table(*b"GPOS", kerning(3, 3, -100))
            .instance()?,
    ];
    assert_eq!(
        placements("\u{300}\u{5B0}a", &sorted)?,
        [(9.0, vec![(1, 4.0), (2, 4.0), (3, 4.0)])]
    );
    let spacing = [
        TestFont::new(&[("\u{6DB}", 300), ("\u{6ED}", 0), ("a", 500)])
            .table(*b"GDEF", base_glyph(3))
            .table(*b"GPOS", kerning(3, 3, -100))
            .instance()?,
    ];
    assert_eq!(
        placements("\u{6DB}\u{6ED}a", &spacing)?,
        [(8.0, vec![(1, 0.0), (2, 3.0), (3, 3.0)])]
    );
    let numeric = [
        TestFont::new(&[("\u{6DB}", 300), ("\u{6ED}", 0), ("1", 500)])
            .table(*b"GDEF", base_glyph(3))
            .table(*b"GPOS", kerning(3, 3, -100))
            .instance()?,
    ];
    assert_eq!(
        placements("\u{6DB}\u{6ED}1", &numeric)?,
        [(8.0, vec![(1, 0.0), (2, 3.0), (3, 3.0)])]
    );
    let joined = [TestFont::new(&[
        ("\u{6DB}", 300),
        ("\u{64B}", 0),
        ("\u{651}", 0),
        ("x", 0),
        ("a", 500),
    ])
    .table(*b"GSUB", ligature(3, 2, 4))
    .table(*b"GDEF", base_glyph(5))
    .table(*b"GPOS", kerning(5, 5, -100))
    .instance()?];
    assert_eq!(
        placements("\u{6DB}\u{64B}\u{651}a", &joined)?,
        [(8.0, vec![(1, 0.0), (4, 3.0), (5, 3.0)])]
    );
    let digit = [TestFont::new(&[
        ("\u{6E7}", 200),
        ("\u{64B}", 0),
        ("\u{651}", 0),
        ("x", 100),
        ("\u{6DB}", 300),
        ("1", 500),
    ])
    .table(*b"GSUB", ligature(3, 2, 4))
    .table(*b"GDEF", base_glyph(6))
    .table(*b"GPOS", kerning(6, 6, -100))
    .instance()?];
    assert_eq!(
        placements("\u{6E7}\u{64B}\u{651}\u{6DB}1", &digit)?,
        [(11.0, vec![(1, 0.0), (4, 2.0), (5, 3.0), (6, 6.0)])]
    );
    let hidden = [TestFont::new(&[("\u{6E3}", 0), (" ", 250), ("1", 500)])
        .outline(1, (-400, -100), (-100, 700))
        .instance()?];
    assert_eq!(
        placements("\u{6E3}\u{200D}1", &hidden)?,
        [(9.0, vec![(1, 4.0), (2, 4.0), (3, 4.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_cluster_of_a_left_to_right_script_goes_back_in_the_text_order()
-> Result<(), Box<dyn std::error::Error>> {
    let latin = [TestFont::new(&[
        ("\u{340}", 0),
        ("\u{300}", 200),
        ("\u{326}", 200),
        ("a", 500),
        (" ", 250),
    ])
    .outline(1, (-300, -100), (500, 700))
    .table(*b"GDEF", base_glyph(3))
    .instance()?];
    assert_eq!(
        placements("\u{340}\u{326}a", &latin)?,
        [(10.0, vec![(2, 0.0), (3, 3.0), (4, 5.0)])]
    );
    assert_eq!(
        placements("\u{34F}\u{340}\u{326}a", &latin)?,
        [(10.0, vec![(5, 0.0), (2, 0.0), (3, 3.0), (4, 5.0)])]
    );
    assert_eq!(
        placements("\u{202B}\u{340}\u{326}a\u{202C}", &latin)?,
        [(
            10.0,
            vec![(5, 0.0), (4, 0.0), (3, 5.0), (2, 7.0), (5, 10.0)]
        )]
    );
    let morx = [TestFont::new(&[
        ("\u{340}", 0),
        ("\u{300}", 200),
        ("\u{326}", 200),
        ("a", 500),
        (" ", 250),
    ])
    .outline(1, (-300, -100), (500, 700))
    .table(*b"GDEF", base_glyph(3))
    .table(*b"morx", empty_morx())
    .instance()?];
    assert_eq!(
        placements("\u{340}\u{326}a", &morx)?,
        [(10.0, vec![(2, 0.0), (3, 3.0), (4, 5.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_cluster_whose_later_marks_stack_with_advances_keeps_the_order_of_shaping()
-> Result<(), Box<dyn std::error::Error>> {
    let font = || {
        TestFont::new(&[
            ("\u{323}", 0),
            ("\u{327}", 300),
            ("\u{31B}", 0),
            ("\u{F18}", 0),
            ("\u{F71}", 300),
            ("a", 500),
            ("\u{F7F}", 300),
        ])
        .outline(1, (-400, -300), (-100, -100))
        .outline(4, (-400, -300), (-100, -100))
    };
    let opentype = [font().instance()?];
    let morx = [font().table(*b"morx", empty_morx()).instance()?];
    let order = |text: &str, fonts: &[FontInstance]| -> Result<_, Box<dyn std::error::Error>> {
        let groups = laid_out(text, &one_run(text), fonts, &ParagraphStyle::default())?;
        Ok(line_glyphs(&groups))
    };
    assert_eq!(order("\u{323}\u{327}a", &opentype)?, [vec![2, 1, 6]]);
    assert_eq!(order("\u{323}\u{327}a", &morx)?, [vec![2, 1, 6]]);
    assert_eq!(order("\u{323}\u{327}\u{34F}a", &morx)?, [vec![2, 1, 6]]);
    assert_eq!(order("\u{323}\u{31B}a", &morx)?, [vec![1, 3, 6]]);
    assert_eq!(order("\u{31B}\u{327}\u{31B}a", &morx)?, [vec![2, 3, 3, 6]]);
    assert_eq!(order("\u{F18}\u{F71}a", &morx)?, [vec![4, 5, 6]]);
    assert_eq!(order("\u{323}\u{327}\u{F7F}a", &morx)?, [vec![2, 1, 7, 6]]);
    Ok(())
}

#[test]
fn a_copy_of_a_glyph_that_the_font_attached_stays_after_the_glyph_it_follows()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{301}", 0), ("\u{302}", 0), ("\u{327}", 0), ("a", 500)])
            .outline(1, (-400, -100), (500, 700))
            .table(*b"GPOS", placing_second(3, 1, 200))
            .instance()?,
    ];
    assert_eq!(
        placements("\u{301}\u{302}\u{327}\u{301}a", &fonts)?,
        [(9.0, vec![(1, 4.0), (2, 4.0), (3, 4.0), (1, 6.0), (4, 4.0)])]
    );
    let fonts = [TestFont::new(&[("\u{301}", 0), ("\u{323}", 0), ("a", 500)])
        .outline(1, (-400, -100), (500, 700))
        .table(*b"GPOS", placing_second(1, 1, 200))
        .instance()?];
    assert_eq!(
        placements("\u{301}\u{323}\u{301}a", &fonts)?,
        [(9.0, vec![(1, 4.0), (2, 4.0), (1, 6.0), (3, 4.0)])]
    );
    let fonts = [TestFont::new(&[("\u{301}", 300), ("a", 500)])
        .table(*b"GDEF", base_glyph(1))
        .table(*b"GPOS", placing_second(1, 1, 200))
        .instance()?];
    assert_eq!(
        placements("\u{301}\u{301}\u{301}\u{301}a", &fonts)?,
        [(
            17.0,
            vec![(1, 0.0), (1, 5.0), (1, 6.0), (1, 11.0), (2, 12.0)]
        )]
    );
    let spaced = [TestFont::new(&[
        ("\u{301}", 300),
        ("a", 500),
        (" ", 250),
        ("\u{302}", 0),
        ("\u{327}", 0),
    ])
    .table(*b"GDEF", base_glyph(1))
    .table(*b"GPOS", placing_second(1, 1, 200))
    .instance()?];
    assert_eq!(
        placements("\u{301}\u{301}\u{301}\u{301}\u{34F}a", &spaced)?,
        [(
            17.0,
            vec![
                (1, 0.0),
                (1, 5.0),
                (1, 6.0),
                (1, 11.0),
                (3, 12.0),
                (2, 12.0)
            ]
        )]
    );
    assert_eq!(
        placements(
            "\u{301}\u{301}\u{301}\u{301}\u{34F}\u{302}\u{327}a",
            &spaced
        )?,
        [(
            17.0,
            vec![
                (1, 0.0),
                (1, 5.0),
                (1, 6.0),
                (1, 11.0),
                (3, 12.0),
                (4, 12.0),
                (5, 12.0),
                (2, 12.0)
            ]
        )]
    );
    Ok(())
}

#[test]
fn a_glyph_that_belongs_to_no_character_takes_the_place_that_its_characters_left()
-> Result<(), Box<dyn std::error::Error>> {
    let anchored = [TestFont::new(&[
        ("\u{6DB}", 300),
        ("\u{64B}", 0),
        ("\u{651}", 0),
        ("x", 0),
        (" ", 250),
        ("a", 500),
    ])
    .table(*b"GSUB", ligature(3, 2, 4))
    .table(*b"GDEF", base_glyph(6))
    .table(*b"GPOS", kerning(6, 6, -100))
    .instance()?];
    assert_eq!(
        placements("\u{6DB}\u{200D}\u{64B}\u{651}\u{6DB}a", &anchored)?,
        [(11.0, vec![(1, 0.0), (5, 3.0), (4, 3.0), (1, 3.0), (6, 6.0)])]
    );
    assert_eq!(
        placements(
            "\u{6DB}\u{64B}\u{651}\u{34F}\u{6DB}\u{64B}\u{651}a",
            &anchored
        )?,
        [(
            11.0,
            vec![(1, 0.0), (4, 3.0), (5, 3.0), (1, 3.0), (4, 6.0), (6, 6.0)]
        )]
    );
    let joined = [TestFont::new(&[
        ("\u{6DB}", 300),
        ("\u{64B}", 0),
        ("\u{651}", 0),
        ("x", 0),
        (" ", 250),
        ("a", 500),
        ("\u{200D}", 0),
    ])
    .table(*b"GSUB", ligature(3, 2, 4))
    .table(*b"GDEF", base_glyph(6))
    .table(*b"GPOS", kerning(6, 6, -100))
    .instance()?];
    assert_eq!(
        placements(
            "\u{6DB}\u{64B}\u{651}\u{200D}\u{6DB}\u{64B}\u{651}a",
            &joined
        )?,
        [(
            11.0,
            vec![(1, 0.0), (4, 3.0), (5, 3.0), (1, 3.0), (4, 6.0), (6, 6.0)]
        )]
    );
    assert_eq!(
        placements(
            "\u{6DB}\u{200D}\u{200D}\u{64B}\u{651}\u{6DB}\u{200D}\u{64B}\u{651}a",
            &joined
        )?,
        [(
            11.0,
            vec![
                (1, 0.0),
                (5, 3.0),
                (5, 3.0),
                (4, 3.0),
                (1, 3.0),
                (5, 6.0),
                (4, 6.0),
                (6, 6.0)
            ]
        )]
    );
    assert_eq!(
        placements("\u{6DB}\u{34F}\u{64B}\u{651}\u{6DB}\u{200D}a", &joined)?,
        [(
            11.0,
            vec![(1, 0.0), (5, 3.0), (4, 3.0), (1, 3.0), (5, 6.0), (6, 6.0)]
        )]
    );
    Ok(())
}

#[test]
fn a_glyph_that_substitutions_make_takes_no_place_of_a_hidden_character()
-> Result<(), Box<dyn std::error::Error>> {
    let modifiers = [TestFont::new(&[
        ("\u{6DB}", 300),
        ("\u{64B}", 0),
        ("\u{651}", 0),
        ("x", 0),
        (" ", 250),
        ("a", 500),
        ("\u{200D}", 0),
        ("\u{6ED}", 0),
        ("\u{6E7}", 0),
    ])
    .table(*b"GSUB", ligature(3, 2, 4))
    .table(*b"GDEF", base_glyph(6))
    .table(*b"GPOS", kerning(6, 6, -100))
    .instance()?];
    assert_eq!(
        placements("\u{6ED}\u{64B}\u{651}\u{6E7}\u{6DB}\u{200D}a", &modifiers)?,
        [(
            8.0,
            vec![(8, 0.0), (4, 0.0), (9, 0.0), (1, 0.0), (5, 3.0), (6, 3.0)]
        )]
    );
    Ok(())
}

#[test]
fn a_glyph_that_substitutions_make_goes_back_before_a_base_that_sorting_put_first()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{6DB}", 300),
        ("\u{64B}", 0),
        ("\u{651}", 0),
        ("x", 0),
        ("\u{300}", 0),
        ("a", 500),
        ("\u{6E3}", 0),
    ])
    .outline(5, (-300, -100), (500, 700))
    .table(*b"GSUB", ligature(3, 2, 4))
    .table(*b"GDEF", base_glyph(1))
    .table(*b"GPOS", kerning(6, 6, -100))
    .instance()?];
    assert_eq!(
        placements("\u{300}\u{64B}\u{651}\u{6DB}\u{6E3}a", &fonts)?,
        [(11.0, vec![(5, 3.0), (4, 3.0), (1, 3.0), (7, 6.0), (6, 6.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_cluster_keeps_an_order_that_the_font_chose() -> Result<(), Box<dyn std::error::Error>>
{
    let fonts = [
        TestFont::new(&[("\u{323}", 0), ("\u{301}", 200), ("a", 500)])
            .outline(1, (-300, -100), (500, 700))
            .table(*b"morx", rearranging())
            .instance()?,
    ];
    assert_eq!(
        placements("\u{323}\u{301}a", &fonts)?,
        [(8.0, vec![(2, 3.0), (1, 3.0), (3, 3.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_cluster_with_a_dotted_circle_from_the_font_keeps_the_order_of_shaping()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{7EB}", 0), ("\u{25CC}", 600), ("a", 500)])
            .outline(1, (-300, -100), (300, 700))
            .table(*b"GSUB", multiple(1, 2, 1))
            .table(*b"GDEF", base_glyph(2))
            .instance()?,
    ];
    assert_eq!(
        placements("\u{7EB}a", &fonts)?,
        [(11.0, vec![(1, 0.0), (2, 0.0), (3, 6.0)])]
    );
    Ok(())
}

#[test]
fn a_mark_whose_glyph_is_a_base_keeps_its_advance_after_a_leading_mark()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{301}", 0), ("\u{300}", 200), ("a", 500)])
            .outline(1, (-300, -100), (500, 700))
            .table(*b"GDEF", base_glyph(2))
            .instance()?,
    ];
    assert_eq!(
        placements("\u{301}\u{300}\u{300}a", &fonts)?,
        [(12.0, vec![(1, 3.0), (2, 3.0), (2, 5.0), (3, 7.0)])]
    );
    let decomposing = [TestFont::new(&[
        ("\u{30F}", 0),
        ("\u{340}", 200),
        ("\u{300}", 200),
        ("a", 500),
    ])
    .outline(1, (-300, -100), (500, 700))
    .table(*b"GDEF", base_glyph(3))
    .instance()?];
    assert_eq!(
        placements("\u{30F}\u{340}a", &decomposing)?,
        [(8.0, vec![(1, 3.0), (3, 3.0), (4, 3.0)])]
    );
    assert_eq!(
        placements("\u{30F}\u{300}\u{340}a", &decomposing)?,
        [(10.0, vec![(1, 3.0), (3, 3.0), (3, 5.0), (4, 5.0)])]
    );
    let classed = [TestFont::new(&[
        ("\u{340}", 200),
        ("\u{300}", 200),
        ("\u{301}", 0),
        ("a", 500),
    ])
    .table(*b"GDEF", base_glyph(1))
    .instance()?];
    assert_eq!(
        placements("\u{340}\u{301}a", &classed)?,
        [(7.0, vec![(2, 0.0), (3, 2.0), (4, 2.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_mark_stays_in_place_when_shaping_draws_a_later_vowel_sign_first()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{AC5}", 0), ("\u{ABF}", 300), ("\u{A95}", 500)])
            .outline(1, (-400, -100), (500, 700))
            .table(*b"morx", rearranging())
            .instance()?,
    ];
    assert_eq!(
        placements("\u{AC5}\u{ABF}\u{A95}", &fonts)?,
        [(8.0, vec![(2, 0.0), (1, 3.0), (3, 3.0)])]
    );
    Ok(())
}

#[test]
fn a_leading_mark_stays_in_place_when_the_font_draws_it_before_a_joiner()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{200C}", 0), ("\u{301}", 300), ("a", 500), (" ", 250)])
            .outline(2, (-400, -100), (500, 700))
            .table(*b"morx", rearranging())
            .table(*b"GDEF", base_glyph(3))
            .table(*b"GPOS", kerning(3, 3, -100))
            .instance()?,
    ];
    assert_eq!(
        placements("\u{200C}\u{301}a", &fonts)?,
        [(8.0, vec![(2, 0.0), (4, 3.0), (3, 3.0)])]
    );
    Ok(())
}

#[test]
fn a_line_that_ends_before_a_digit_places_its_leading_mark_as_shaping_it_alone_does()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{7A6}", 0), ("\u{7A7}", 300), ("1", 500)])
            .outline(1, (-400, -100), (500, 700))
            .table(*b"morx", rearranging())
            .table(*b"GDEF", base_glyph(3))
            .table(*b"GPOS", kerning(3, 3, -100))
            .instance()?,
    ];
    let text = "\u{7A6}\u{7A7}1";
    let lines = placements_in(text, &one_run(text), &fonts, &width(5.0))?;
    assert_eq!(lines[..1], placements("\u{7A6}\u{7A7}", &fonts)?);
    Ok(())
}

#[test]
fn a_glyph_that_the_font_adds_after_a_spacing_mark_keeps_its_advance()
-> Result<(), Box<dyn std::error::Error>> {
    let substitution = bytes(&[
        &1_u16.to_be_bytes(),
        &20_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &10_u16.to_be_bytes(),
        &14_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &3_u16.to_be_bytes(),
        &5_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &3_u16.to_be_bytes(),
    ]);
    let fonts = [TestFont::new(&[
        ("\u{301}", 0),
        ("\u{302}", 200),
        ("\u{F7F}", 300),
        ("z", 0),
        ("b", 300),
        ("a", 500),
    ])
    .outline(1, (-400, -100), (500, 700))
    .table(*b"GSUB", lookups(*b"ccmp", 2, &substitution))
    .table(*b"GDEF", base_glyph(5))
    .table(*b"GPOS", kerning(6, 6, -100))
    .instance()?];
    assert_eq!(
        placements("\u{301}\u{302}\u{F7F}a", &fonts)?,
        [(
            15.0,
            vec![(1, 4.0), (4, 4.0), (3, 4.0), (5, 7.0), (6, 10.0)]
        )]
    );
    Ok(())
}

#[test]
fn a_leading_mark_keeps_the_advances_after_it_when_the_font_replaced_one_of_two_copies()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{301}", 0),
        ("\u{302}", 200),
        ("\u{F7F}", 300),
        ("x", 200),
        ("a", 500),
    ])
    .outline(1, (-400, -100), (500, 700))
    .table(*b"GSUB", backtracking(2, 1, 4))
    .table(*b"GDEF", base_glyph(5))
    .table(*b"GPOS", kerning(5, 5, -100))
    .instance()?];
    assert_eq!(
        placements("\u{301}\u{302}\u{F7F}\u{302}a", &fonts)?,
        [(
            16.0,
            vec![(1, 4.0), (4, 4.0), (3, 6.0), (2, 9.0), (5, 11.0)]
        )]
    );
    Ok(())
}

#[test]
fn a_leading_mark_of_a_script_that_keeps_it_stays_under_a_right_to_left_override()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("\u{9C1}", 0), ("\u{995}", 500)])
        .outline(1, (-400, -100), (500, 700))
        .table(*b"morx", empty_morx())
        .instance()?];
    assert_eq!(
        placements("\u{9C1}\u{995}", &fonts)?,
        [(9.0, vec![(1, 4.0), (2, 4.0)])]
    );
    assert_eq!(
        placements("\u{202E}\u{9C1}\u{995}\u{202C}", &fonts)?,
        [(5.0, vec![(2, 0.0), (1, 5.0)])]
    );
    Ok(())
}

#[test]
fn a_spacing_mark_that_starts_a_line_moves_and_keeps_its_advance()
-> Result<(), Box<dyn std::error::Error>> {
    let font = || {
        TestFont::new(&[
            ("\u{1715}", 300),
            ("\u{1703}", 500),
            ("\u{93E}", 300),
            ("\u{915}", 500),
        ])
        .outline(1, (-500, -100), (500, 700))
        .outline(3, (-200, -100), (500, 700))
    };
    let without_morx = [font().instance()?];
    assert_eq!(
        placements("\u{1715}\u{1703}", &without_morx)?,
        [(13.0, vec![(1, 5.0), (2, 8.0)])]
    );
    let groups = laid_out(
        "\u{1715}\u{1703}",
        &one_run("\u{1715}\u{1703}"),
        &without_morx,
        &width(10.0),
    )?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 1)]);
    assert_eq!(
        placements("\u{93E}\u{915}", &without_morx)?,
        [(8.0, vec![(3, 0.0), (4, 3.0)])]
    );
    let with_morx = [font().table(*b"morx", empty_morx()).instance()?];
    assert_eq!(
        placements("\u{93E}\u{915}", &with_morx)?,
        [(10.0, vec![(3, 2.0), (4, 5.0)])]
    );
    Ok(())
}

/// Returns the placement of each line of `text` without the glyph `hidden`, whose place another
/// rule settles.
fn placements_without(
    text: &str,
    fonts: &[FontInstance],
    hidden: u16,
) -> Result<Vec<Placement>, Error> {
    Ok(placements(text, fonts)?
        .into_iter()
        .map(|(width, glyphs)| {
            (
                width,
                glyphs.into_iter().filter(|&(id, _)| id != hidden).collect(),
            )
        })
        .collect())
}

#[test]
fn a_mark_has_no_advance_in_a_morx_font_with_positioning() -> Result<(), Box<dyn std::error::Error>>
{
    let fonts = [
        TestFont::new(&[("a", 500), ("\u{301}", 200), ("b", 500), ("c", 500)])
            .table(*b"morx", empty_morx())
            .table(*b"GPOS", shifting(4, 100))
            .instance()?,
    ];
    assert_eq!(
        placements_without("a\u{301}b", &fonts, 2)?,
        [(10.0, vec![(1, 0.0), (3, 5.0)])]
    );
    assert_eq!(
        placements_without("\u{301}a", &fonts, 2)?,
        [(5.0, vec![(1, 0.0)])]
    );
    Ok(())
}

#[test]
fn only_the_mark_of_the_first_character_of_a_morx_font_run_without_positioning_has_an_advance()
-> Result<(), Box<dyn std::error::Error>> {
    let font = || {
        TestFont::new(&[
            ("\u{300}", 200),
            ("\u{301}", 300),
            ("a", 500),
            ("\u{31B}", 400),
        ])
        .table(*b"morx", empty_morx())
        .instance()
    };
    let fonts = [font()?];
    assert_eq!(
        placements("\u{301}a", &fonts)?,
        [(8.0, vec![(2, 0.0), (3, 3.0)])]
    );
    assert_eq!(
        placements_without("\u{300}\u{301}a", &fonts, 2)?,
        [(7.0, vec![(1, 0.0), (3, 2.0)])]
    );
    assert_eq!(
        placements_without("\u{300}\u{31B}a", &fonts, 4)?,
        [(7.0, vec![(1, 0.0), (3, 2.0)])]
    );
    assert_eq!(
        placements_without("\u{340}\u{31B}a", &fonts, 4)?,
        [(7.0, vec![(1, 0.0), (3, 2.0)])]
    );
    assert_eq!(
        placements_without("a\t\u{301}a", &fonts, 2)?,
        placements("a\ta", &fonts)?
    );
    assert_eq!(
        placements_without("\u{202E}a\u{31B}a\u{202C}", &fonts, 4)?,
        placements("\u{202E}aa\u{202C}", &fonts)?
    );
    assert_eq!(
        placements("\u{34F}\u{301}a", &fonts)?,
        placements("\u{301}a", &fonts)?
    );
    let text = "a\t\u{31B}a";
    let runs = [(0..2, 0), (2..5, 1)].map(|(range, font)| StyleRun {
        range,
        font,
        style: 0,
    });
    assert_eq!(
        placements_in(text, &runs, &[font()?, font()?], &ParagraphStyle::default())?,
        [(33.0, vec![(3, 0.0), (0, 5.0), (4, 28.0), (3, 28.0)])]
    );
    Ok(())
}

#[test]
fn a_glyph_that_a_mark_shares_with_another_character_keeps_that_characters_advance()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("_\u{332}", 400)])
        .table(*b"morx", empty_morx())
        .table(*b"GPOS", shifting(1, 0))
        .instance()?];
    assert_eq!(
        placements("a_a", &fonts)?,
        [(14.0, vec![(1, 0.0), (2, 5.0), (1, 9.0)])]
    );
    assert_eq!(
        placements_without("a\u{332}a", &fonts, 2)?,
        [(10.0, vec![(1, 0.0), (1, 5.0)])]
    );
    Ok(())
}

#[test]
fn a_mark_after_its_base_in_a_morx_font_without_positioning_sits_over_the_base()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("\u{301}", 200), ("b", 500)])
        .outline(1, (0, 500), (0, 500))
        .outline(2, (50, 150), (600, 700))
        .table(*b"morx", empty_morx())
        .instance()?];
    assert_eq!(
        placements("a\u{301}b", &fonts)?,
        [(10.0, vec![(1, 0.0), (2, 1.5), (3, 5.0)])]
    );
    Ok(())
}

#[test]
fn a_mark_of_a_script_that_keeps_its_advance_keeps_it_in_a_morx_font()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("\u{E01}", 500), ("\u{E34}", 200)])
        .table(*b"morx", empty_morx())
        .instance()?];
    assert_eq!(
        placements("\u{E01}\u{E34}\u{E01}", &fonts)?,
        [(12.0, vec![(1, 0.0), (2, 5.0), (1, 7.0)])]
    );
    let without_the_script_in_gsub =
        [
            TestFont::new(&[("\u{915}", 500), ("\u{300}", 200), ("a", 500), ("b", 500)])
                .table(*b"morx", empty_morx())
                .table(*b"GSUB", ligature(3, 4, 3))
                .instance()?,
        ];
    assert_eq!(
        placements("\u{915}\u{300}\u{915}", &without_the_script_in_gsub)?,
        [(12.0, vec![(1, 0.0), (2, 5.0), (1, 7.0)])]
    );
    Ok(())
}

#[test]
fn a_character_that_a_morx_font_maps_keeps_its_advance_before_a_mark_that_it_does_not_map()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("\u{2126}", 600), ("a", 500)])
        .table(*b"morx", empty_morx())
        .instance()?];
    assert_eq!(
        placements("\u{2126}\u{31B}a", &fonts)?,
        [(11.0, vec![(1, 0.0), (0, 6.0), (2, 6.0)])]
    );
    Ok(())
}

#[test]
fn a_glyph_that_a_morx_font_puts_in_place_of_a_mark_is_a_mark()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("\u{301}", 300), ("", 400)])
        .table(*b"morx", substituting(2, 3))
        .instance()?];
    assert_eq!(
        placements("\u{301}a", &fonts)?,
        [(9.0, vec![(3, 0.0), (1, 4.0)])]
    );
    assert_eq!(
        placements_without("a\t\u{301}a", &fonts, 3)?,
        placements("a\ta", &fonts)?
    );
    Ok(())
}

#[test]
fn a_mark_in_arabic_text_keeps_the_advance_that_shaping_gives_it_in_a_morx_font()
-> Result<(), Box<dyn std::error::Error>> {
    let placed = [TestFont::new(&[("\u{628}", 500), ("\u{6E3}", 300)])
        .table(*b"morx", empty_morx())
        .instance()?];
    assert_eq!(
        placements("\u{628}\u{6E3}", &placed)?,
        [(5.0, vec![(2, 0.0), (1, 0.0)])]
    );
    let kerned = [TestFont::new(&[("\u{628}", 500), ("\u{64E}", 0)])
        .table(*b"morx", empty_morx())
        .table(*b"kern", state_kerning())
        .instance()?];
    assert_eq!(
        placements("\u{628}\u{64E}", &kerned)?,
        [(7.0, vec![(2, 2.0), (1, 2.0)])]
    );
    Ok(())
}

#[test]
fn a_glyph_that_a_morx_font_classes_as_a_mark_for_another_character_keeps_its_advance()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("b", 400)])
        .table(*b"morx", empty_morx())
        .table(*b"GDEF", mark_glyph(2))
        .instance()?];
    assert_eq!(placements("ab", &fonts)?, [(9.0, vec![(1, 0.0), (2, 5.0)])]);
    Ok(())
}

/// A line's width and the glyphs that it shows with their positions.
type Placement = (f32, Vec<(u16, f32)>);

/// Returns the placement of each line of `text`.
fn placements(text: &str, fonts: &[FontInstance]) -> Result<Vec<Placement>, Error> {
    placements_in(text, &one_run(text), fonts, &ParagraphStyle::default())
}

/// Returns the placement of each line of `text` in `runs` and a paragraph of `style`.
fn placements_in(
    text: &str,
    runs: &[StyleRun],
    fonts: &[FontInstance],
    style: &ParagraphStyle,
) -> Result<Vec<Placement>, Error> {
    let groups = laid_out(text, runs, fonts, style)?;
    Ok(groups
        .iter()
        .flat_map(|group| {
            group.lines.iter().map(|line| {
                let runs = &group.runs[line.first_run as usize..][..line.run_count as usize];
                let glyphs = runs
                    .iter()
                    .flat_map(|run| {
                        group.glyphs[run.first_glyph as usize..][..run.glyph_count as usize]
                            .iter()
                            .map(|glyph| (glyph.id, run.x + glyph.x))
                    })
                    .collect();
                (line.right - line.left, glyphs)
            })
        })
        .collect())
}

/// Returns the text range and the content's left edge of every line.
fn line_lefts(
    text: &str,
    fonts: &[FontInstance],
    style: &ParagraphStyle,
) -> Result<Vec<(u32, u32, f32)>, Error> {
    let groups = laid_out(text, &one_run(text), fonts, style)?;
    Ok(groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| (line.text_start, line.text_length, line.left))
        .collect())
}

#[test]
fn the_first_line_of_a_paragraph_starts_at_the_first_line_head_indent_and_others_at_the_head_indent()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let style = ParagraphStyle {
        first_line_head_indent: 10.0,
        head_indent: 20.0,
        tail_indent: -5.0,
        ..width(50.0)
    };
    assert_eq!(
        line_lefts("ab cd ef gh ij", &fonts, &style)?,
        [(0, 6, 10.0), (6, 6, 20.0), (12, 2, 20.0)]
    );
    let text = "a\rb\u{2029}c\u{85}d\u{C}e\u{2028}f\ng";
    let lefts: Vec<f32> = line_lefts(text, &fonts, &style)?
        .iter()
        .map(|&(_, _, left)| left)
        .collect();
    assert_eq!(lefts, [10.0, 10.0, 10.0, 20.0, 20.0, 20.0, 10.0]);
    let negative = ParagraphStyle {
        first_line_head_indent: -10.0,
        head_indent: -20.0,
        ..width(50.0)
    };
    assert_eq!(
        line_lefts("ab\u{2028}cd", &fonts, &negative)?,
        [(0, 3, 0.0), (3, 2, 0.0)]
    );
    Ok(())
}

#[test]
fn a_positive_tail_indent_counts_from_the_start_edge_and_any_other_from_the_opposite_edge()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let positive = ParagraphStyle {
        first_line_head_indent: 10.0,
        head_indent: 10.0,
        tail_indent: 30.0,
        ..width(100.0)
    };
    assert_eq!(
        line_lefts("ab cd", &fonts, &positive)?,
        [(0, 3, 10.0), (3, 2, 10.0)]
    );
    let past_the_width = ParagraphStyle {
        tail_indent: 250.0,
        ..positive
    };
    assert_eq!(
        line_lefts("ab cd ef gh ij kl mn op", &fonts, &past_the_width)?,
        [(0, 18, 10.0), (18, 5, 10.0)]
    );
    let crossed = ParagraphStyle {
        first_line_head_indent: 60.0,
        head_indent: 60.0,
        tail_indent: -60.0,
        ..width(100.0)
    };
    assert_eq!(
        line_lefts("ab cd ef gh ij", &fonts, &crossed)?,
        [(0, 9, 60.0), (9, 5, 60.0)]
    );
    let text = "ab cd ef gh ij kl mn op qr";
    let beyond = ParagraphStyle {
        first_line_head_indent: 120.0,
        head_indent: 120.0,
        ..width(100.0)
    };
    assert_eq!(
        line_lefts(text, &fonts, &beyond)?,
        [(0, 21, 100.0), (21, 5, 100.0)]
    );
    let mirrored = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..beyond
    };
    assert_eq!(
        line_lefts(text, &fonts, &mirrored)?,
        [(0, 21, 0.0), (21, 5, 75.0)]
    );
    Ok(())
}

#[test]
fn only_a_paragraph_that_the_style_makes_right_to_left_mirrors_its_indents()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let style = ParagraphStyle {
        first_line_head_indent: 20.0,
        head_indent: 20.0,
        tail_indent: -15.0,
        ..width(100.0)
    };
    let mirrored = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..style
    };
    let text = "\u{5D0}\u{5D1}";
    assert_eq!(line_lefts(text, &fonts, &mirrored)?, [(0, 2, 70.0)]);
    assert_eq!(line_lefts(text, &fonts, &style)?, [(0, 2, 75.0)]);
    let short = ParagraphStyle {
        tail_indent: 30.0,
        ..mirrored
    };
    assert_eq!(line_lefts(text, &fonts, &short)?, [(0, 2, 70.0)]);
    let unbounded = ParagraphStyle {
        width: f64::INFINITY,
        ..mirrored
    };
    assert_eq!(line_lefts(text, &fonts, &unbounded)?, [(0, 2, 15.0)]);
    let ended = ParagraphStyle {
        first_line_head_indent: 5.0,
        head_indent: 5.0,
        tail_indent: 25.0,
        ..ParagraphStyle::default()
    };
    let text = "abcdefghij";
    assert_eq!(
        line_lefts(text, &fonts, &ended)?,
        [(0, 4, 5.0), (4, 4, 5.0), (8, 2, 5.0)]
    );
    let ended = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..ended
    };
    assert_eq!(
        line_lefts(text, &fonts, &ended)?,
        [(0, 4, 0.0), (4, 4, 0.0), (8, 2, 10.0)]
    );
    Ok(())
}

#[test]
fn the_empty_line_after_a_last_line_end_starts_at_the_start_edge_of_its_box()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let style = ParagraphStyle {
        first_line_head_indent: 10.0,
        head_indent: 20.0,
        tail_indent: -20.0,
        ..width(100.0)
    };
    let mirrored = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..style
    };
    let last = |text: &str, style: &ParagraphStyle| {
        line_lefts(text, &fonts, style).map(|lines| lines.last().map(|&(_, _, left)| left))
    };
    assert_eq!(last("ab\n", &style)?, Some(10.0));
    assert_eq!(last("ab\u{2028}", &style)?, Some(20.0));
    assert_eq!(last("\u{5D0}\u{5D1}\n", &style)?, Some(10.0));
    assert_eq!(last("\u{5D0}\u{5D1}\n", &mirrored)?, Some(90.0));
    assert_eq!(last("ab\n\n", &style)?, Some(0.0));
    assert_eq!(last("\u{5D0}\u{5D1}\n\n", &mirrored)?, Some(0.0));
    Ok(())
}

/// Returns tab stops with natural alignment at `locations`.
fn natural_stops(locations: &[f64]) -> Vec<TabStop> {
    locations
        .iter()
        .map(|&location| TabStop {
            location,
            alignment: TabAlignment::Natural,
        })
        .collect()
}

#[test]
fn a_tab_that_ends_a_line_reaches_its_stop_past_a_tail_indent()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let stops = natural_stops(&[40.0]);
    let style = ParagraphStyle {
        tail_indent: -15.0,
        tab_stops: &stops,
        ..width(50.0)
    };
    let text = "ab\t ";
    let lines = placements_in(text, &one_run(text), &fonts, &style)?;
    let pens: Vec<f32> = lines[0].1.iter().map(|&(_, x)| x).collect();
    assert_eq!((lines[0].0, pens), (35.0, vec![0.0, 5.0, 10.0, 40.0]));
    for stop in [1e20, 1e40] {
        let far = natural_stops(&[stop]);
        let far_style = ParagraphStyle {
            tab_stops: &far,
            ..style
        };
        let text = "ab\t\ncd";
        assert_eq!(
            placements_in(text, &one_run(text), &fonts, &far_style)?[0].0,
            35.0
        );
    }
    let spaced = [TestFont::new(&[("ab", 500), ("\u{A0}", 500)]).instance()?];
    let stops = natural_stops(&[40.0, 48.0]);
    let spaced_style = ParagraphStyle {
        tab_stops: &stops,
        ..style
    };
    let text = "ab\t\u{A0}\t";
    let lines = placements_in(text, &one_run(text), &spaced, &spaced_style)?;
    let pens: Vec<f32> = lines[0].1.iter().map(|&(_, x)| x).collect();
    assert_eq!((lines[0].0, pens), (35.0, vec![0.0, 5.0, 10.0, 40.0, 45.0]));
    let text = "a\u{2066}\t\u{A0}\t\u{2069}";
    let lines = placements_in(text, &one_run(text), &spaced, &spaced_style)?;
    let pens: Vec<f32> = lines[0].1.iter().map(|&(_, x)| x).collect();
    assert_eq!((lines[0].0, pens), (35.0, vec![0.0, 5.0, 40.0, 45.0]));
    let stops = natural_stops(&[10.0, 35.0, 70.0]);
    let indented = ParagraphStyle {
        first_line_head_indent: 10.0,
        tab_stops: &stops,
        ..style
    };
    let text = "a\tb\t ";
    let lines = placements_in(text, &one_run(text), &fonts, &indented)?;
    let pens: Vec<f32> = lines[0].1.iter().map(|&(_, x)| x).collect();
    assert_eq!(
        (lines[0].0, pens),
        (30.0, vec![10.0, 15.0, 35.0, 40.0, 50.0])
    );
    let text = format!("ab\t{}", " ".repeat(4094));
    let groups = laid_out(&text, &one_run(&text), &fonts, &style)?;
    let edges: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| (line.left, line.right))
        .collect();
    assert_eq!(edges, [(0.0, 35.0), (35.0, 35.0)]);
    Ok(())
}

#[test]
fn whitespace_reordered_before_text_stays_in_the_box_and_a_later_tab_reaches_its_stop()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let stops = natural_stops(&[40.0]);
    let style = ParagraphStyle {
        tab_stops: &stops,
        ..width(15.0)
    };
    let text = "a\u{5D0}\u{5D1}  \u{200F}\t";
    let lines = placements_in(text, &one_run(text), &fonts, &style)?;
    let pens: Vec<f32> = lines[0].1.iter().map(|&(_, x)| x).collect();
    assert_eq!(
        (lines[0].0, pens),
        (15.0, vec![0.0, 5.0, 5.0, 5.0, 5.0, 10.0, 15.0])
    );
    let indented = ParagraphStyle {
        tail_indent: -35.0,
        tab_stops: &stops,
        ..width(50.0)
    };
    let text = "a\u{5D0}\u{5D1}  \u{200F}\t ";
    let lines = placements_in(text, &one_run(text), &fonts, &indented)?;
    let pens: Vec<f32> = lines[0].1.iter().map(|&(_, x)| x).collect();
    assert_eq!(
        (lines[0].0, pens),
        (15.0, vec![0.0, 5.0, 5.0, 5.0, 5.0, 10.0, 15.0, 40.0])
    );
    Ok(())
}

#[test]
fn a_tab_after_a_negative_advance_keeps_the_content_edges_and_the_width()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), (" ", 500)])
        .table(*b"GPOS", kerning(2, 2, -1250))
        .instance()?];
    let stops = natural_stops(&[1.0, 8.0]);
    for (text, expected) in [("a\t \t", (0.0, 2.0, 2.0)), ("a\t \t\t", (0.0, 5.0, 0.0))] {
        let mut edges = Vec::new();
        for paragraph_width in [6.0, 7.0, 8.0] {
            let style = ParagraphStyle {
                tail_indent: 5.0,
                tab_stops: &stops,
                ..width(paragraph_width)
            };
            let groups = laid_out(text, &one_run(text), &fonts, &style)?;
            let line = groups[0].lines[0];
            let run = groups[0].runs[line.first_run as usize];
            let a = run.x + groups[0].glyphs[run.first_glyph as usize].x;
            edges.push((line.left, line.right, a));
            let runs = &groups[0].runs[line.first_run as usize..][..line.run_count as usize];
            let farthest = runs
                .iter()
                .flat_map(|run| {
                    groups[0].glyphs[run.first_glyph as usize..][..run.glyph_count as usize]
                        .iter()
                        .map(|glyph| run.x + glyph.x)
                })
                .fold(f32::NEG_INFINITY, f32::max);
            let bound = paragraph_width.max(f64::from(a) + 5.0);
            assert!(f64::from(farthest) <= bound, "{text:?} {farthest}");
        }
        assert_eq!(edges, [expected; 3], "{text:?}");
    }
    Ok(())
}

#[test]
fn whitespace_past_the_box_takes_the_room_up_to_the_width_in_visual_order()
-> Result<(), Box<dyn std::error::Error>> {
    let plain = [latin_and_hebrew()?];
    let kerned = [TestFont::new(&[("a", 500), (" ", 500)])
        .table(*b"GPOS", kerning_on_second(2, 2, -750))
        .instance()?];
    let stops = natural_stops(&[15.0, 30.0]);
    let style = ParagraphStyle {
        tail_indent: 12.0,
        tab_stops: &stops,
        ..width(19.0)
    };
    let text = "a\t\u{200F}  \u{200F}\t";
    for (fonts, expected) in [
        (&plain[..], [0.0, 5.0, 15.0, 15.0, 19.0, 19.0, 19.0]),
        (&kerned[..], [0.0, 5.0, 15.0, 15.0, 19.0, 16.5, 16.5]),
    ] {
        let lines = placements_in(text, &one_run(text), fonts, &style)?;
        let pens: Vec<f32> = lines[0].1.iter().map(|&(_, x)| x).collect();
        assert_eq!((lines[0].0, pens), (12.0, expected.to_vec()));
    }
    Ok(())
}

#[test]
fn a_tab_after_whitespace_clipped_at_the_width_still_reaches_its_stop()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), (" ", 500)])
        .table(*b"GPOS", kerning_on_second(2, 2, -750))
        .instance()?];
    let stops = natural_stops(&[15.0, 18.0]);
    let style = ParagraphStyle {
        tail_indent: 18.0,
        tab_stops: &stops,
        ..width(19.0)
    };
    let text = "a\t\u{200F}  \u{200F}\t";
    let groups = laid_out(text, &one_run(text), &fonts, &style)?;
    let line = groups[0].lines[0];
    let runs = &groups[0].runs[line.first_run as usize..][..line.run_count as usize];
    let end = runs
        .iter()
        .map(|run| run.x + run.advance)
        .fold(f32::NEG_INFINITY, f32::max);
    assert_eq!((line.right, end), (18.0, 18.0));
    Ok(())
}

#[test]
fn a_tab_after_the_pen_passes_the_width_moves_no_further_than_the_width()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), (" ", 500)])
        .table(*b"GPOS", kerning_on_second(2, 2, -1250))
        .instance()?];
    let stops = natural_stops(&[1.0, 8.0]);
    let style = ParagraphStyle {
        tail_indent: 5.0,
        tab_stops: &stops,
        ..width(8.0)
    };
    let text = "a  \t \t";
    let lines = placements_in(text, &one_run(text), &fonts, &style)?;
    let pens: Vec<f32> = lines[0].1.iter().map(|&(_, x)| x).collect();
    assert_eq!(
        (lines[0].0, pens),
        (4.0, vec![4.0, 9.0, 9.0, 1.5, 8.0, 0.5])
    );
    Ok(())
}

#[test]
fn tabs_around_a_space_whose_second_glyph_advances_backward_keep_their_stops()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), (" ", 500), ("b", 500)])
        .table(*b"GSUB", multiple(2, 2, 3))
        .table(*b"GPOS", moving(3, -2000))
        .instance()?];
    let stops = natural_stops(&[12.0, 20.0]);
    let style = ParagraphStyle {
        tail_indent: 10.0,
        tab_stops: &stops,
        ..width(15.0)
    };
    let text = "a\t \t";
    assert_eq!(
        placements_in(text, &one_run(text), &fonts, &style)?,
        [(
            10.0,
            vec![
                (1, 0.0),
                (2, 5.0),
                (3, -8.0),
                (2, 12.0),
                (3, -3.0),
                (2, 2.0),
                (3, -8.0)
            ]
        )]
    );
    Ok(())
}

#[test]
fn a_tab_before_a_drawn_hyphen_moves_the_pen_no_further_than_the_box()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("a", 600), (" ", 600), ("b", 600), ("\u{2010}", 600)])
            .table(*b"GPOS", kerning(2, 2, -2600))
            .instance()?,
    ];
    let stops = natural_stops(&[27.0]);
    let style = ParagraphStyle {
        tail_indent: 20.0,
        tab_stops: &stops,
        ..width(40.0)
    };
    let text = "a\t  \u{AD}bb";
    assert_eq!(
        placements_in(text, &one_run(text), &fonts, &style)?[0],
        (
            12.0,
            vec![(1, 0.0), (2, 6.0), (2, 20.0), (2, 0.0), (4, 6.0)]
        )
    );
    Ok(())
}

#[test]
fn a_tab_on_a_line_that_negative_advances_shift_ends_at_its_stop()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), (" ", 500)])
        .table(*b"GPOS", kerning(2, 2, -1250))
        .instance()?];
    let stops = natural_stops(&[1.0, 8.0]);
    for paragraph_width in [8.0, 10.0] {
        let style = ParagraphStyle {
            first_line_head_indent: 1.0,
            tail_indent: 6.0,
            tab_stops: &stops,
            ..width(paragraph_width)
        };
        let text = "a\t \t";
        let groups = laid_out(text, &one_run(text), &fonts, &style)?;
        let line = groups[0].lines[0];
        let runs = &groups[0].runs[line.first_run as usize..][..line.run_count as usize];
        let ends: Vec<f32> = runs.iter().map(|run| run.x + run.advance).collect();
        assert_eq!(
            (line.left, line.right, ends.last()),
            (1.0, 3.0, Some(&1.0)),
            "{paragraph_width}"
        );
    }
    Ok(())
}

#[test]
fn a_stop_past_the_box_moves_no_tab_further_on_a_line_that_holds_a_formula()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), (" ", 500)])
        .table(*b"GPOS", kerning(1, 1, -1500))
        .instance()?];
    let layout = formula_of_glyphs(1);
    let glyph_fonts = vec![0; layout.glyphs.len()];
    let text = "aa\u{2066}x\u{2069}\t ";
    let formulas = [inline_formula(2..9, &layout, &glyph_fonts)];
    for stop in [40.0, 48.0] {
        let stops = natural_stops(&[stop]);
        let style = ParagraphStyle {
            tail_indent: -15.0,
            tab_stops: &stops,
            ..width(50.0)
        };
        let mut groups = Vec::new();
        Typesetter::new().lay_out(text, &one_run(text), &formulas, &fonts, &style, &mut groups)?;
        let line = groups[0].lines[0];
        let runs = &groups[0].runs[line.first_run as usize..][..line.run_count as usize];
        let space = runs
            .last()
            .map(|run| (run.text_start, run.x, run.x + run.advance));
        assert_eq!(space, Some((6, 40.0, 45.0)), "{stop}");
    }
    Ok(())
}

#[test]
fn a_tab_moves_to_the_first_stop_in_the_style_past_the_pen_less_the_left_edge_of_the_box()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let stops = natural_stops(&[30.0, 80.0]);
    let indented = ParagraphStyle {
        first_line_head_indent: 10.0,
        head_indent: 10.0,
        tab_stops: &stops,
        default_tab_interval: 50.0,
        ..width(400.0)
    };
    let text = "a\tb\tc\td";
    let run = one_run(text);
    assert_eq!(
        placements_in(text, &run, &fonts, &indented)?,
        [(
            125.0,
            vec![
                (1, 10.0),
                (2, 15.0),
                (1, 30.0),
                (2, 35.0),
                (1, 80.0),
                (2, 85.0),
                (1, 130.0)
            ]
        )]
    );
    let unsorted = natural_stops(&[80.0, 30.0]);
    let out_of_order = ParagraphStyle {
        tab_stops: &unsorted,
        default_tab_interval: 40.0,
        ..width(400.0)
    };
    let starts: Vec<f32> = placements_in(text, &run, &fonts, &out_of_order)?[0]
        .1
        .iter()
        .step_by(2)
        .map(|&(_, x)| x)
        .collect();
    assert_eq!(starts, [0.0, 80.0, 110.0, 150.0]);
    let text = "a\tb\tc";
    let run = one_run(text);
    let behind = ParagraphStyle {
        first_line_head_indent: 40.0,
        head_indent: 40.0,
        tab_stops: &stops,
        ..width(400.0)
    };
    assert_eq!(
        line_lefts(text, &fonts, &behind)?,
        [(0, 3, 40.0), (3, 2, 40.0)]
    );
    let interval_only = ParagraphStyle {
        first_line_head_indent: 10.0,
        head_indent: 10.0,
        tab_stops: &[],
        default_tab_interval: 25.0,
        ..width(400.0)
    };
    let starts: Vec<f32> = placements_in(text, &run, &fonts, &interval_only)?[0]
        .1
        .iter()
        .step_by(2)
        .map(|&(_, x)| x)
        .collect();
    assert_eq!(starts, [10.0, 25.0, 50.0]);
    Ok(())
}

#[test]
fn a_tab_takes_a_stop_again_when_negative_advances_move_the_pen_back_before_it()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "\tab\tc";
    let fonts = [TestFont::new(&[("a", 500), ("b", 500), ("c", 500)])
        .table(*b"GPOS", kerning(1, 2, -1300))
        .instance()?];
    let last = |style: &ParagraphStyle| {
        placements_in(text, &one_run(text), &fonts, style).map(|lines| {
            lines
                .iter()
                .map(|line| line.1.last().map(|&(_, x)| x))
                .collect::<Vec<_>>()
        })
    };
    for locations in [&[20.0][..], &[0.0, 20.0], &[20.0, 20.0], &[20.0, 40.0]] {
        let stops = natural_stops(locations);
        let style = ParagraphStyle {
            tab_stops: &stops,
            default_tab_interval: 0.0,
            ..width(100.0)
        };
        assert_eq!(last(&style)?, [Some(20.0)], "{locations:?}");
    }
    assert_eq!(last(&width(40.0))?, [Some(28.0)]);
    Ok(())
}

#[test]
fn right_to_left_text_that_fills_its_room_up_to_rounding_starts_at_a_left_aligned_stop()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("b", 593), ("e", 537), ("a", 537), ("r", 333)]).instance()?];
    let text = format!("\t{}", "bear".repeat(33));
    let stop = [TabStop {
        location: 660.0,
        alignment: TabAlignment::Left,
    }];
    let style = ParagraphStyle {
        tab_stops: &stop,
        default_tab_interval: 0.0,
        ..right_to_left(760.0)
    };
    assert_eq!(
        line_ranges(&laid_out(&text, &one_run(&text), &fonts, &style)?),
        [(0, 1), (1, 132)]
    );
    let after = format!("{}\tbear", "bear".repeat(33));
    let stop = [TabStop {
        location: 680.0,
        alignment: TabAlignment::Left,
    }];
    let style = ParagraphStyle {
        tab_stops: &stop,
        default_tab_interval: 0.0,
        ..right_to_left(690.0)
    };
    assert_eq!(
        line_ranges(&laid_out(&after, &one_run(&after), &fonts, &style)?),
        [(0, 132), (132, 5)]
    );
    Ok(())
}

#[test]
fn a_tab_takes_a_stop_of_the_interval_that_lies_past_the_pen_by_more_than_rounding()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let text = "a\tb";
    let run = one_run(text);
    let after_tab = |style: &ParagraphStyle| {
        placements_in(text, &run, &fonts, style).map(|lines| lines[0].1[2].1)
    };
    let close = ParagraphStyle {
        tab_stops: &[],
        default_tab_interval: 5.0005,
        ..width(400.0)
    };
    let x = after_tab(&close)?;
    assert!((x - 5.0005).abs() < 0.0001, "{x}");
    let on_the_pen = ParagraphStyle {
        default_tab_interval: 5.0,
        ..close
    };
    assert_eq!(after_tab(&on_the_pen)?, 10.0);
    let explicit = natural_stops(&[5.0005]);
    let tolerated = ParagraphStyle {
        tab_stops: &explicit,
        default_tab_interval: 0.0,
        ..width(400.0)
    };
    assert_eq!(
        line_ranges(&laid_out(text, &run, &fonts, &tolerated)?),
        [(0, 1), (1, 2)]
    );
    let last_stop = ParagraphStyle {
        default_tab_interval: 10.0,
        ..tolerated
    };
    let x = after_tab(&last_stop)?;
    assert!((x - 5.0005).abs() < 0.0001, "{x}");
    let rounded = [
        TestFont::new(&[("b", 593), ("e", 537), ("a", 537), ("r", 333), ("c", 500)]).instance()?,
    ];
    let bear = "bear\tc";
    let every_20 = ParagraphStyle {
        default_tab_interval: 20.0,
        ..close
    };
    let lines = placements_in(bear, &one_run(bear), &rounded, &every_20)?;
    assert_eq!(lines[0].1.last().map(|&(_, x)| x), Some(40.0));
    let long = format!("{}\tc", "bear".repeat(33));
    let wide = ParagraphStyle {
        tab_stops: &[],
        default_tab_interval: 20.0,
        ..width(1000.0)
    };
    let lines = placements_in(&long, &one_run(&long), &rounded, &wide)?;
    assert_eq!(lines[0].1.last().map(|&(_, x)| x), Some(680.0));
    let narrow = ParagraphStyle {
        tab_stops: &[],
        default_tab_interval: 20.0,
        ..width(670.0)
    };
    assert_eq!(
        line_ranges(&laid_out(&long, &one_run(&long), &rounded, &narrow)?),
        [(0, 132), (132, 2)]
    );
    let mut large = rounded.clone();
    large[0].point_size = 40.0;
    let longest = format!("{}\tc", "bear".repeat(1_000));
    let stop = natural_stops(&[80_000.0]);
    let far = ParagraphStyle {
        tab_stops: &stop,
        default_tab_interval: 20.0,
        ..width(200_000.0)
    };
    let lines = placements_in(&longest, &one_run(&longest), &large, &far)?;
    assert_eq!(lines[0].1.last().map(|&(_, x)| x), Some(80_020.0));
    let after_a_stop = "\t12345\t6";
    let three_hundred = natural_stops(&[300.0]);
    let just_past = ParagraphStyle {
        tab_stops: &three_hundred,
        default_tab_interval: 25.000_03,
        ..width(332.0)
    };
    assert_eq!(
        line_ranges(&laid_out(
            after_a_stop,
            &one_run(after_a_stop),
            &fonts,
            &just_past
        )?),
        [(0, 8)]
    );
    Ok(())
}

#[test]
fn push_out_measures_tabs_from_the_left_edge_of_the_width_whatever_the_indents()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let text = "abc\txyz";
    let ranges = |style: &ParagraphStyle| {
        laid_out(text, &one_run(text), &fonts, style).map(|groups| line_ranges(&groups))
    };
    let one = natural_stops(&[50.0]);
    let continued = ParagraphStyle {
        head_indent: 40.0,
        tab_stops: &one,
        ..width(60.0)
    };
    assert_eq!(ranges(&continued)?, [(0, 4), (4, 3)]);
    let late = natural_stops(&[48.0, 70.0]);
    let indented = ParagraphStyle {
        first_line_head_indent: 40.0,
        head_indent: 40.0,
        tab_stops: &late,
        ..width(84.0)
    };
    assert_eq!(ranges(&indented)?, [(0, 4), (4, 3)]);
    let early = natural_stops(&[5.0, 70.0]);
    let first_line = ParagraphStyle {
        first_line_head_indent: 40.0,
        tab_stops: &early,
        ..width(84.0)
    };
    assert_eq!(ranges(&first_line)?, [(0, 3), (3, 4)]);
    Ok(())
}

#[test]
fn the_rest_of_a_paragraph_fits_on_one_line_with_its_tab_stops_measured_from_the_left_edge_of_the_width()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let ranges = |text: &str, style: &ParagraphStyle| {
        laid_out(text, &one_run(text), &fonts, style).map(|groups| line_ranges(&groups))
    };
    let stops = natural_stops(&[10.0, 60.0]);
    let indented = ParagraphStyle {
        first_line_head_indent: 10.0,
        head_indent: 10.0,
        tab_stops: &stops,
        ..width(110.0)
    };
    assert_eq!(ranges("a\tbbbbbbbbbbbb", &indented)?, [(0, 14)]);
    let hebrew = format!("\u{5D0}\t{}", "\u{5D1}".repeat(12));
    assert_eq!(ranges(&hebrew, &indented)?, [(0, 14)]);
    assert_eq!(
        ranges("a\tbbbbbbbbbbbb ccccccc", &indented)?,
        [(0, 2), (2, 20)]
    );
    let continued = ParagraphStyle {
        first_line_head_indent: 0.0,
        ..indented
    };
    assert_eq!(
        ranges("xxxxxxxxxxxxxxxxxxxxx a\tbbbbbbbbbbbb", &continued)?,
        [(0, 22), (22, 2), (24, 12)]
    );
    let far = natural_stops(&[6.0, 400.0]);
    let many_words = ParagraphStyle {
        tab_stops: &far,
        ..ParagraphStyle {
            width: 210.0,
            ..indented
        }
    };
    let words = format!("a\t{}b", "b ".repeat(17));
    assert_eq!(ranges(&words, &many_words)?, [(0, 37)]);
    let two = natural_stops(&[30.0, 80.0]);
    let past_the_last = ParagraphStyle {
        first_line_head_indent: 40.0,
        head_indent: 40.0,
        tab_stops: &two,
        ..width(1000.0)
    };
    assert_eq!(ranges("a\tb\tc", &past_the_last)?, [(0, 3), (3, 2)]);
    let a_thousandth_short = ParagraphStyle {
        first_line_head_indent: 24.0,
        head_indent: 24.0,
        ..width(56.9995)
    };
    assert_eq!(ranges("a\tb", &a_thousandth_short)?, [(0, 2), (2, 1)]);
    let twelve_and_48 = natural_stops(&[12.0, 48.0]);
    let just_short_of_37 = ParagraphStyle {
        first_line_head_indent: 10.1,
        head_indent: 10.1,
        tail_indent: -0.9,
        tab_stops: &twelve_and_48,
        ..width(47.999_999)
    };
    assert_eq!(ranges("a\t12345", &just_short_of_37)?, [(0, 1), (1, 6)]);
    Ok(())
}

/// Returns a font with the advances of Helvetica Neue at `point_size` points, which are whole
/// numbers of thousandths of a point that `f32` cannot hold.
fn thousandths(point_size: f32) -> Result<FontInstance, font::Error> {
    Ok(FontInstance {
        point_size,
        ..TestFont::new(&[
            ("ace", 537),
            ("bd", 593),
            ("f", 296),
            ("hn12", 556),
            ("il", 222),
            ("go", 574),
            ("r", 333),
            ("sy", 500),
            ("t", 315),
            ("w", 758),
            ("x", 518),
        ])
        .instance()?
    })
}

#[test]
fn tabs_and_fit_checks_measure_text_by_advances_that_are_not_rounded_to_f32()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [thousandths(17.0)?];
    let ranges = |text: &str, style: &ParagraphStyle| {
        laid_out(text, &one_run(text), &fonts, style).map(|groups| line_ranges(&groups))
    };
    let stops = natural_stops(&[20.0, 40.0]);
    let indented = |width: f64| ParagraphStyle {
        first_line_head_indent: 12.0,
        head_indent: 12.0,
        tab_stops: &stops,
        ..ParagraphStyle {
            width,
            ..ParagraphStyle::default()
        }
    };
    assert_eq!(ranges("a\tnil", &indented(49.0))?, [(0, 5)]);
    assert_eq!(ranges("a\tgoat", &indented(66.0))?, [(0, 6)]);
    assert_eq!(ranges("hrw\ta", &width(45.0))?, [(0, 3), (3, 2)]);
    Ok(())
}

#[test]
fn a_line_that_fits_draws_its_tabs_at_the_stops_that_its_fit_check_found()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [thousandths(17.0)?];
    let text = "a\thrw\ta";
    let stops = natural_stops(&[28.0, 56.0, 84.0]);
    let style = ParagraphStyle {
        tab_stops: &stops,
        ..width(73.0)
    };
    let groups = laid_out(text, &one_run(text), &fonts, &style)?;
    assert_eq!(line_ranges(&groups), [(0, 5), (5, 2)]);
    Ok(())
}

#[test]
fn a_tab_stop_is_compared_with_the_pen_after_the_start_of_the_line_is_taken_from_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [thousandths(17.0)?];
    let text = "hrw\ta";
    let stops = natural_stops(&[40.0, 68.0]);
    let style = ParagraphStyle {
        first_line_head_indent: 12.0,
        head_indent: 12.0,
        tab_stops: &stops,
        ..width(57.0)
    };
    let groups = laid_out(text, &one_run(text), &fonts, &style)?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 2)]);
    Ok(())
}

#[test]
fn a_tab_takes_an_interval_stop_or_fills_a_left_stop_just_past_the_text_before_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [FontInstance {
        point_size: 16.078_43,
        ..TestFont::new(&[("x", 600), ("y", 600)]).instance()?
    }];
    let xs = "x".repeat(34);
    let left = [TabStop {
        location: 328.0,
        alignment: TabAlignment::Left,
    }];
    let text = format!("\t{xs}");
    let right_to_left = ParagraphStyle {
        tab_stops: &left,
        default_tab_interval: 0.0,
        ..self::right_to_left(370.0)
    };
    let groups = laid_out(&text, &one_run(&text), &fonts, &right_to_left)?;
    assert_eq!(line_ranges(&groups), [(0, 35)]);
    let text = format!("{xs}\ty");
    let interval = ParagraphStyle {
        tab_stops: &[],
        default_tab_interval: 328.0,
        ..width(1000.0)
    };
    let placed = placements_in(&text, &one_run(&text), &fonts, &interval)?;
    assert_eq!(placed[0].1.last().map(|&(_, x)| x), Some(328.0));
    let fonts = [latin_and_hebrew()?];
    let text = "\t12345\t6";
    let stop = natural_stops(&[300.0]);
    let close = ParagraphStyle {
        tab_stops: &stop,
        default_tab_interval: 25.000_01,
        ..width(332.0)
    };
    let groups = laid_out(text, &one_run(text), &fonts, &close)?;
    assert_eq!(line_ranges(&groups), [(0, 8)]);
    Ok(())
}

#[test]
fn a_stop_less_than_a_thousandth_of_a_point_past_the_pen_takes_no_tab()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [thousandths(17.0)?];
    let ranges = |text: &str, style: &ParagraphStyle| {
        laid_out(text, &one_run(text), &fonts, style).map(|groups| line_ranges(&groups))
    };
    let stops = natural_stops(&[45.0, 75.0]);
    let style = ParagraphStyle {
        tab_stops: &stops,
        ..width(60.0)
    };
    assert_eq!(ranges("sweet\ta", &style)?, [(0, 5), (5, 2)]);
    assert_eq!(ranges("\thrw\ta", &width(73.0))?, [(0, 4), (4, 2)]);
    Ok(())
}

#[test]
fn an_interval_stop_that_the_text_reaches_within_rounding_takes_no_tab()
-> Result<(), Box<dyn std::error::Error>> {
    let ranges = |text: &str, point_size: f32, interval: f64, width: f64| {
        let fonts = [thousandths(point_size)?];
        let style = ParagraphStyle {
            tab_stops: &[],
            default_tab_interval: interval,
            ..self::width(width)
        };
        laid_out(text, &one_run(text), &fonts, &style)
            .map(|groups| line_ranges(&groups))
            .map_err(Box::<dyn std::error::Error>::from)
    };
    assert_eq!(ranges("accost\tx", 18.0, 18.0, 72.0)?, [(0, 6), (6, 2)]);
    assert_eq!(ranges("a\tbear\tx", 10.0, 20.0, 62.0)?, [(0, 6), (6, 2)]);
    Ok(())
}

#[test]
fn an_interval_that_f32_cannot_hold_takes_no_stop_that_the_text_reaches()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [FontInstance {
        point_size: 15.0,
        ..TestFont::new(&[(" ", 278), ("x", 518)]).instance()?
    }];
    let style = ParagraphStyle {
        tab_stops: &[],
        default_tab_interval: 16.68,
        ..width(40.0)
    };
    let text = "    \tx";
    let groups = laid_out(text, &one_run(text), &fonts, &style)?;
    assert_eq!(line_ranges(&groups), [(0, 4), (4, 2)]);
    Ok(())
}

#[test]
fn an_interval_too_small_to_count_its_stops_places_a_tab_just_past_the_text()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let style = ParagraphStyle {
        tab_stops: &[],
        default_tab_interval: f64::MIN_POSITIVE,
        ..ParagraphStyle::default()
    };
    let text = "a\tb";
    let groups = laid_out(text, &one_run(text), &fonts, &style)?;
    assert_eq!(line_ranges(&groups), [(0, 3)]);
    let stop = natural_stops(&[7.7705]);
    let past_the_text = ParagraphStyle {
        tab_stops: &stop,
        default_tab_interval: f64::from_bits(1),
        ..ParagraphStyle::default()
    };
    let text = "x\tx";
    let lines = placements_in(text, &one_run(text), &[thousandths(15.0)?], &past_the_text)?;
    assert_eq!(lines[0].1.last().map(|&(_, x)| x), Some(7.7705));
    Ok(())
}

#[test]
fn a_last_stop_too_far_before_the_text_to_count_from_keeps_the_stops_of_the_interval()
-> Result<(), Box<dyn std::error::Error>> {
    let stop = natural_stops(&[-1e308]);
    let style = ParagraphStyle {
        tab_stops: &stop,
        default_tab_interval: 0.5,
        ..ParagraphStyle::default()
    };
    let text = "x\tx";
    let fonts = [thousandths(15.0)?];
    let lines = placements_in(text, &one_run(text), &fonts, &style)?;
    assert_eq!(lines[0].1.last().map(|&(_, x)| x), Some(8.0));
    let whole_points = ParagraphStyle {
        default_tab_interval: 1.0,
        ..style
    };
    let lines = placements_in(text, &one_run(text), &fonts, &whole_points)?;
    assert_eq!(lines[0].1.last().map(|&(_, x)| x), Some(8.0));
    let indented = ParagraphStyle {
        first_line_head_indent: 0.25,
        head_indent: 0.25,
        ..style
    };
    let lines = placements_in(text, &one_run(text), &fonts, &indented)?;
    assert_eq!(lines[0].1.last().map(|&(_, x)| x), Some(8.5));
    let text = "ab\tc";
    let pulled_back = [TestFont::new(&[("a", 500), ("b", 500), ("c", 500)])
        .table(*b"GPOS", kerning(1, 2, -1300))
        .instance()?];
    let lines = placements_in(text, &one_run(text), &pulled_back, &style)?;
    assert_eq!(lines[0].1.last().map(|&(_, x)| x), Some(-2.5));
    Ok(())
}

#[test]
fn a_right_to_left_box_is_as_wide_as_its_right_edge_less_its_left_edge()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [thousandths(15.0)?];
    let style = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        first_line_head_indent: 2.1,
        head_indent: 2.1,
        tail_indent: -72.361,
        ..width(90.0)
    };
    let text = "xx";
    let groups = laid_out(text, &one_run(text), &fonts, &style)?;
    assert_eq!(line_ranges(&groups), [(0, 2)]);
    let no_room = ParagraphStyle {
        first_line_head_indent: 10.2,
        head_indent: 10.2,
        tail_indent: -89.8,
        width: 100.0,
        ..style
    };
    let groups = laid_out(text, &one_run(text), &fonts, &no_room)?;
    assert_eq!(line_ranges(&groups), [(0, 2)]);
    Ok(())
}

#[test]
fn a_width_past_the_range_of_f32_lays_out_as_an_infinite_width()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let text = "\u{5D0}\u{5D1}";
    assert_eq!(
        laid_out(text, &one_run(text), &fonts, &width(f64::MAX))?,
        laid_out(text, &one_run(text), &fonts, &width(f64::INFINITY))?
    );
    Ok(())
}

#[test]
fn a_right_to_left_tab_fills_a_left_stop_only_when_the_text_after_it_ends_short_of_the_stop()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [thousandths(14.0)?];
    let text = "after\tdate";
    let groups = laid_out(text, &one_run(text), &fonts, &right_to_left(70.0))?;
    assert_eq!(line_ranges(&groups), [(0, 5), (5, 5)]);
    let text = "dot\tx";
    let groups = laid_out(text, &one_run(text), &fonts, &right_to_left(29.0))?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 2)]);
    Ok(())
}

#[test]
fn the_text_after_a_tab_starts_at_the_stop_whatever_the_text_before_the_tab()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [thousandths(17.0)?];
    let text = "12\thrw\ta";
    let groups = laid_out(text, &one_run(text), &fonts, &width(73.0))?;
    assert_eq!(line_ranges(&groups), [(0, 6), (6, 2)]);
    Ok(())
}

#[test]
fn the_whole_paragraph_check_sums_a_line_alike_whether_or_not_a_tab_hangs_after_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [thousandths(17.0)?];
    let stops = natural_stops(&[20.0, 40.0, 85.0]);
    let style = ParagraphStyle {
        first_line_head_indent: 12.0,
        head_indent: 12.0,
        tab_stops: &stops,
        ..width(66.0)
    };
    for text in ["a\tbear", "a\tbear\t"] {
        let groups = laid_out(text, &one_run(text), &fonts, &style)?;
        assert_eq!(line_ranges(&groups), [(0, u32::try_from(text.len())?)]);
    }
    Ok(())
}

#[test]
fn a_cluster_of_several_glyphs_measures_as_the_tabs_after_it_add_its_glyphs_up()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [FontInstance {
        point_size: 17.0,
        ..TestFont::new(&[("a", 943), ("b", 704), ("c", 500), ("", 200), ("", 743)])
            .table(*b"GSUB", multiple(1, 4, 5))
            .instance()?
    }];
    let text = "ab\tc";
    let groups = laid_out(text, &one_run(text), &fonts, &width(45.0))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 2)]);
    Ok(())
}

#[test]
fn runs_side_by_side_on_a_long_line_meet_without_a_gap() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = [thousandths(17.0)?];
    let text = format!("{}b", "w".repeat(2_546));
    let runs = [
        StyleRun {
            range: 0..2_546,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 2_546..2_547,
            font: 0,
            style: 1,
        },
    ];
    let groups = laid_out(&text, &runs, &fonts, &ParagraphStyle::default())?;
    let [first, second] = groups[0].runs.as_slice() else {
        return Err("the line has two runs".into());
    };
    assert_eq!(first.x + first.advance, second.x);
    Ok(())
}

#[test]
fn tabs_at_the_end_of_a_paragraph_hang_only_when_it_fits_with_stops_from_the_left_edge_of_the_width()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let text = "a\tb\t";
    let ranges = |style: &ParagraphStyle| {
        laid_out(text, &one_run(text), &fonts, style).map(|groups| line_ranges(&groups))
    };
    let indented = ParagraphStyle {
        first_line_head_indent: 10.0,
        head_indent: 10.0,
        ..width(40.0)
    };
    assert_eq!(ranges(&indented)?, [(0, 3), (3, 1)]);
    let wider = ParagraphStyle {
        width: 43.0,
        ..indented
    };
    assert_eq!(ranges(&wider)?, [(0, 4)]);
    assert_eq!(ranges(&width(33.0))?, [(0, 4)]);
    let stops = natural_stops(&[50.0, 60.0, 80.0]);
    let two_tabs = "a\tb\t\t";
    let fitting_first = ParagraphStyle {
        first_line_head_indent: 40.0,
        head_indent: 40.0,
        tab_stops: &stops,
        ..width(70.0)
    };
    assert_eq!(
        line_ranges(&laid_out(
            two_tabs,
            &one_run(two_tabs),
            &fonts,
            &fitting_first
        )?),
        [(0, 4), (4, 1)]
    );
    Ok(())
}

#[test]
fn a_right_to_left_line_measures_its_stops_from_the_left_edge_of_its_box()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let stops = natural_stops(&[30.0, 80.0]);
    let style = ParagraphStyle {
        first_line_head_indent: 20.0,
        head_indent: 20.0,
        tail_indent: -15.0,
        tab_stops: &stops,
        ..width(100.0)
    };
    let mirrored = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..style
    };
    let text = "\u{5D0}\t\u{5D1}";
    let run = one_run(text);
    let after_tab = |style: &ParagraphStyle| {
        placements_in(text, &run, &fonts, style)
            .map(|lines| lines[0].1.iter().find(|&&(id, _)| id == 3).map(|&(_, x)| x))
    };
    assert_eq!(after_tab(&mirrored)?, Some(60.0));
    assert_eq!(after_tab(&style)?, Some(70.0));
    let late = ParagraphStyle {
        first_line_head_indent: 0.0,
        head_indent: 0.0,
        tail_indent: -60.0,
        ..mirrored
    };
    assert_eq!(after_tab(&late)?, Some(75.0));
    Ok(())
}

#[test]
fn right_to_left_text_after_a_tab_starts_at_a_stop_with_natural_alignment()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let left = [TabStop {
        location: 28.0,
        alignment: TabAlignment::Left,
    }];
    let natural = natural_stops(&[28.0]);
    let style = |stops| ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        tab_stops: stops,
        ..width(100.0)
    };
    let text = "\u{5D0}\t\u{5D1}";
    assert_eq!(line_lefts(text, &fonts, &style(&left))?, [(0, 3, 72.0)]);
    assert_eq!(line_lefts(text, &fonts, &style(&natural))?, [(0, 3, 67.0)]);
    Ok(())
}

#[test]
fn a_tab_that_starts_a_line_without_a_stop_past_it_stays_on_that_line()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let text = "a\tb\tc";
    for width in [f64::INFINITY, 100.0] {
        let style = ParagraphStyle {
            tab_stops: &[],
            ..self::width(width)
        };
        assert_eq!(
            placements_in(text, &one_run(text), &fonts, &style)?,
            [
                (5.0, vec![(1, 0.0)]),
                (5.0, vec![(2, 0.0), (1, 0.0)]),
                (5.0, vec![(2, 0.0), (1, 0.0)])
            ]
        );
    }
    let indented = ParagraphStyle {
        first_line_head_indent: 400.0,
        head_indent: 400.0,
        ..width(1_000.0)
    };
    assert_eq!(
        line_lefts(text, &fonts, &indented)?,
        [(0, 1, 400.0), (1, 2, 400.0), (3, 2, 400.0)]
    );
    Ok(())
}

#[test]
fn a_line_places_at_most_256_tabs() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let style = ParagraphStyle {
        tab_stops: &[],
        default_tab_interval: 10.0,
        ..ParagraphStyle::default()
    };
    let text = "\t".repeat(300);
    assert_eq!(
        line_ranges(&laid_out(&text, &one_run(&text), &fonts, &style)?),
        [(0, 256), (256, 44)]
    );
    Ok(())
}

#[test]
fn a_tab_moves_to_the_next_default_tab_stop_and_ends_a_line_past_the_last()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let lines = |text: &str, style: &ParagraphStyle| {
        laid_out(text, &one_run(text), &fonts, style).map(|groups| {
            groups
                .iter()
                .flat_map(|group| &group.lines)
                .map(|line| (line.text_start, line.text_length, line.right - line.left))
                .collect::<Vec<_>>()
        })
    };
    let unlimited = ParagraphStyle::default();
    assert_eq!(lines("a\tb", &unlimited)?, [(0, 3, 33.0)]);
    assert_eq!(lines("\t\tb", &unlimited)?, [(0, 3, 61.0)]);
    assert_eq!(lines("a\t", &unlimited)?, [(0, 2, 28.0)]);
    assert_eq!(
        placements("a\tb", &fonts)?,
        [(33.0, vec![(1, 0.0), (2, 5.0), (1, 28.0)])]
    );
    let stops = "\t".repeat(12);
    assert_eq!(lines(&format!("{stops}b"), &unlimited)?, [(0, 13, 341.0)]);
    assert_eq!(
        lines(&format!("{stops}\tb"), &unlimited)?,
        [(0, 12, 336.0), (12, 2, 33.0)]
    );
    let long = format!("{}\tb", "a".repeat(68));
    assert_eq!(lines(&long, &unlimited)?, [(0, 68, 340.0), (68, 2, 33.0)]);
    assert_eq!(lines("a\tb", &width(28.0))?, [(0, 2, 28.0), (2, 1, 5.0)]);
    assert_eq!(
        lines("a\tb", &width(27.0))?,
        [(0, 1, 5.0), (1, 1, 27.0), (2, 1, 5.0)]
    );
    let hyphenated = [TestFont::new(&[("ab", 500), ("\u{2010}", 500)]).instance()?];
    let text = format!("{}\u{AD}\tb", "a".repeat(68));
    let groups = laid_out(&text, &one_run(&text), &hyphenated, &width(400.0))?;
    let widths: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| (line.text_start, line.text_length, line.right - line.left))
        .collect();
    assert_eq!(widths, [(0, 69, 340.0), (69, 2, 33.0)]);
    let text = format!("{stops}a\u{AD}\tb");
    let groups = laid_out(&text, &one_run(&text), &hyphenated, &width(343.0))?;
    assert_eq!(line_ranges(&groups), [(0, 14), (14, 2)]);
    Ok(())
}

#[test]
fn right_to_left_text_after_a_tab_ends_at_the_tab_stop_when_it_fits()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let style = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(100.0)
    };
    let line = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &style).map(|groups| {
            let group = &groups[0];
            let line = group.lines[0];
            let glyphs: Vec<_> = group.runs[line.first_run as usize..][..line.run_count as usize]
                .iter()
                .flat_map(|run| {
                    group.glyphs[run.first_glyph as usize..][..run.glyph_count as usize]
                        .iter()
                        .map(|glyph| run.x + glyph.x)
                })
                .collect();
            (line.left, glyphs)
        })
    };
    assert_eq!(line("\u{5D0}\t\u{5D1}")?, (72.0, vec![72.0, 77.0, 95.0]));
    let wide = format!("\u{5D0}\t{}", "\u{5D1}".repeat(5));
    assert_eq!(line(&wide)?.0, 47.0);
    let late = format!("{}\t\u{5D1}", "\u{5D0}".repeat(6));
    assert_eq!(line(&late)?.0, 44.0);
    assert_eq!(
        line("\u{5D0}\t\u{5D1} ")?,
        (77.0, vec![72.0, 77.0, 82.0, 95.0])
    );
    let narrow = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(25.0)
    };
    let text = "\u{5D0}\t\u{5D1} ";
    let groups = laid_out(text, &one_run(text), &fonts, &narrow)?;
    assert_eq!(line_ranges(&groups), [(0, 4)]);
    let spare = [FontInstance {
        point_size: 9.3333,
        ..TestFont::new(&[("\u{5D0}\u{5D1}", 1_000)]).instance()?
    }];
    let text = "\u{5D0}\t\u{5D1}\u{5D1}";
    let narrow = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(35.0)
    };
    let groups = laid_out(text, &one_run(text), &spare, &narrow)?;
    assert_eq!(line_ranges(&groups), [(0, 4)]);
    let rounded = [TestFont::new(&[("a", 565), ("w", 835)]).instance()?];
    let wide = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(40.0)
    };
    let groups = laid_out("a\taww", &one_run("a\taww"), &rounded, &wide)?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 3)]);
    let wide = [TestFont::new(&[("\u{5D0}\u{5D1}", 1_400)]).instance()?];
    let text = "\u{5D0}\t\u{5D1}";
    let groups = laid_out(text, &one_run(text), &wide, &style)?;
    assert_eq!(
        (groups[0].lines[0].left, groups[0].lines[0].right),
        (58.0, 100.0)
    );
    let kerned = [
        TestFont::new(&[("\u{5D1}", 500), ("W", 1_900), (" ", 500), ("A", 500)])
            .table(*b"GPOS", kerning(3, 4, -200))
            .instance()?,
    ];
    let narrow = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(30.0)
    };
    let text = "\u{5D1}\tW A A";
    let groups = laid_out(text, &one_run(text), &kerned, &narrow)?;
    assert_eq!(line_ranges(&groups), [(0, 4), (4, 3)]);
    assert_eq!(groups[0].lines[0].left, 5.0);
    Ok(())
}

#[test]
fn a_line_breaks_before_a_tab_only_when_its_stop_does_not_fit_and_after_it_as_uax_14_allows()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let ranges = |text: &str, style: &ParagraphStyle| {
        laid_out(text, &one_run(text), &fonts, style).map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("a\tb\tc", &width(40.0))?, [(0, 3), (3, 2)]);
    let stops = "\t".repeat(12);
    assert_eq!(
        ranges(&format!("{stops}a\tb"), &ParagraphStyle::default())?,
        [(0, 13), (13, 2)]
    );
    assert_eq!(
        ranges(&format!("{}\t\t", "a".repeat(67)), &width(400.0))?,
        [(0, 68), (68, 1)]
    );
    assert_eq!(
        ranges(&format!("{} \t\t", "a".repeat(66)), &width(400.0))?,
        [(0, 68), (68, 1)]
    );
    let right_to_left = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(40.0)
    };
    let hebrew = format!("\u{5D0}\t{}", "\u{5D1}".repeat(6));
    assert_eq!(ranges(&hebrew, &right_to_left)?, [(0, 2), (2, 6)]);
    let marked = format!("\u{5D0}\t\u{200F}{}", "\u{5D1}".repeat(6));
    assert_eq!(ranges(&marked, &right_to_left)?, [(0, 3), (3, 6)]);
    let fonts = [TestFont::new(&[("abcdefgh.)50\u{2060}", 600)]).instance()?];
    let ranges = |text: &str, width: f64| {
        laid_out(text, &one_run(text), &fonts, &self::width(width))
            .map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("abc\t.50", 35.0)?, [(0, 5), (5, 2)]);
    assert_eq!(ranges("abc\t))", 35.0)?, [(0, 5), (5, 1)]);
    assert_eq!(ranges("a\t\u{2060}b", 30.0)?, [(0, 3), (3, 1)]);
    assert_eq!(ranges("a\t.bcdefgh", 39.5)?, [(0, 3), (3, 6), (9, 1)]);
    let fonts = [TestFont::new(&[("ab", 600), ("\u{E34}", 0)]).instance()?];
    let text = "a\t\u{E34}b";
    let groups = laid_out(text, &one_run(text), &fonts, &width(30.0))?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 1)]);
    let fonts = [TestFont::new(&[("\u{1780}", 500), (" ", 250), ("\u{17B6}", 300)]).instance()?];
    let text = format!("{}\t\u{17B6}", "\u{1780} ".repeat(22));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(170.0))?;
    assert_eq!(line_ranges(&groups), [(0, 44), (44, 2)]);
    for (text, ranges) in [
        ("\u{1780} \u{1780}\t\u{17B6}", [(0, 3), (3, 2)]),
        ("\u{1780}\t\u{17B6}", [(0, 1), (1, 2)]),
    ] {
        let groups = laid_out(text, &one_run(text), &fonts, &width(30.0))?;
        assert_eq!(line_ranges(&groups), ranges);
    }
    let fonts = [TestFont::new(&[("ab", 600), ("\u{301}", 0)]).instance()?];
    for text in ["a\t\u{200D}\u{301}b", "a\t\u{200C}\u{301}b"] {
        let groups = laid_out(text, &one_run(text), &fonts, &width(8.0))?;
        assert_eq!(line_ranges(&groups), [(0, 1), (1, 3), (4, 1)]);
    }
    let fonts = [TestFont::new(&[("\u{5D0}b", 600), ("\u{301}", 0)]).instance()?];
    for (text, ranges) in [
        (
            "\u{5D0}\u{5D0}\u{5D0}\t\u{200D}\u{301}bbb",
            [(0, 6), (6, 3)],
        ),
        ("\u{5D0}\u{5D0}\u{5D0}\t\u{200D}bbb", [(0, 6), (6, 2)]),
    ] {
        let groups = laid_out(text, &one_run(text), &fonts, &width(29.0))?;
        assert_eq!(line_ranges(&groups), ranges);
    }
    let fonts = [TestFont::new(&[("ab \u{2010}\u{30FC}", 600)]).instance()?];
    let ranges = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &self::width(30.0))
            .map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("a a\t\u{2010}bbb")?, [(0, 2), (2, 2), (4, 4)]);
    assert_eq!(ranges("a a\t\u{30FC}bbb")?, [(0, 2), (2, 2), (4, 4)]);
    let fonts = [TestFont::new(&[("\u{5D0}\u{5D1}\u{201C}\u{201D}", 600)]).instance()?];
    let quoted = "\u{5D0}\u{5D1}\t\u{201C}\u{5D0}\u{201D}";
    let narrow = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(28.0)
    };
    let groups = laid_out(quoted, &one_run(quoted), &fonts, &narrow)?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 3)]);
    let fonts = [TestFont::new(&[("abc \u{201C}\u{201D}\u{AB}\u{BB}", 600)]).instance()?];
    let ranges = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &self::width(39.0))
            .map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("a a\t\u{201C}abc\u{201D}")?, [(0, 4), (4, 5)]);
    assert_eq!(ranges("a a\t\u{AB}abc\u{BB}")?, [(0, 2), (2, 3), (5, 4)]);
    Ok(())
}

#[test]
fn tabs_at_the_end_of_a_line_hang_only_between_line_ends() -> Result<(), Box<dyn std::error::Error>>
{
    let fonts = [latin_and_hebrew()?];
    let lines = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &width(12.0)).map(|groups| {
            groups
                .iter()
                .flat_map(|group| &group.lines)
                .map(|line| (line.text_start, line.text_length, line.right - line.left))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(lines("a\t")?, [(0, 2, 12.0)]);
    assert_eq!(lines("a \t\t")?, [(0, 4, 12.0)]);
    assert_eq!(lines("a\t\n")?, [(0, 3, 12.0), (3, 0, 0.0)]);
    assert_eq!(lines("a\nab\t")?, [(0, 2, 5.0), (2, 3, 12.0)]);
    assert_eq!(lines("a b\t")?, [(0, 2, 5.0), (2, 1, 5.0), (3, 1, 12.0)]);
    assert_eq!(lines("\t\ta")?, [(0, 1, 12.0), (1, 1, 12.0), (2, 1, 5.0)]);
    assert_eq!(lines("a\t \t")?, [(0, 4, 12.0)]);
    assert_eq!(lines("ab \t")?, [(0, 4, 12.0)]);
    assert_eq!(lines(&format!("a{}", "\t ".repeat(9)))?, [(0, 19, 12.0)]);
    assert_eq!(
        lines(&format!("a\t{}", " \u{3000}".repeat(20)))?,
        [(0, 42, 12.0)]
    );
    let right_to_left = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(40.0)
    };
    let text = "\u{5D0}\t\t";
    let groups = laid_out(text, &one_run(text), &fonts, &right_to_left)?;
    let glyphs: Vec<_> = groups[0]
        .runs
        .iter()
        .flat_map(|run| {
            groups[0].glyphs[run.first_glyph as usize..][..run.glyph_count as usize]
                .iter()
                .map(move |glyph| run.x + glyph.x)
        })
        .collect();
    assert_eq!(glyphs, [0.0, 12.0, 35.0]);
    let fonts = [TestFont::new(&[("a", 500), ("\u{2007}\u{202F}", 500)]).instance()?];
    let ranges = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &width(8.0)).map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("a\t\u{2007}")?, [(0, 3)]);
    assert_eq!(ranges("a\u{202F}\t")?, [(0, 3)]);
    assert_eq!(ranges("a\t\u{34F}")?, [(0, 3)]);
    assert_eq!(ranges("a\t\u{FE0E}")?, [(0, 3)]);
    let fonts = [TestFont::new(&[("a", 600), (" ", 278), ("-\u{2010}", 600)]).instance()?];
    let text = format!("\ta{}\t", "\u{2061}\u{AD}".repeat(17));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(36.0))?;
    assert_eq!(line_ranges(&groups), [(0, 37)]);
    Ok(())
}

#[test]
fn a_right_to_left_line_places_its_last_tab_with_the_text_that_follows_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [latin_and_hebrew()?];
    let right_to_left = |width: f64| ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..self::width(width)
    };
    let ranges = |text: &str, width: f64| {
        laid_out(text, &one_run(text), &fonts, &right_to_left(width))
            .map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("\u{5D0}\t\u{5D1}", 25.0)?, [(0, 2), (2, 1)]);
    assert_eq!(ranges("\u{5D0}\t\u{5D1}", 22.0)?, [(0, 1), (1, 1), (2, 1)]);
    let three = "\u{5D0}\t\u{5D1}\u{5D1}\u{5D1}";
    assert_eq!(ranges(three, 22.0)?, [(0, 2), (2, 3)]);
    assert_eq!(ranges(three, 17.0)?, [(0, 1), (1, 1), (2, 3)]);
    assert_eq!(
        ranges("\u{5D0}\t\t\u{5D1}", 25.0)?,
        [(0, 1), (1, 1), (2, 1), (3, 1)]
    );
    assert_eq!(
        ranges("\u{5D0}\t\u{5D1}\u{2028}\u{5D2}\u{5D2}\u{5D2}", 20.0)?,
        [(0, 1), (1, 1), (2, 2), (4, 3)]
    );
    assert_eq!(ranges("\u{5D0}\t\u{5D1}  ", 18.0)?, [(0, 5)]);
    let spaces = "\u{5D0}\t\u{5D1}    ";
    assert_eq!(ranges(spaces, 24.0)?, [(0, 7)]);
    assert_eq!(ranges(spaces, 30.0)?, [(0, 2), (2, 5)]);
    assert_eq!(ranges(spaces, 14.0)?, [(0, 1), (1, 1), (2, 5)]);
    let text = "\u{5D0}\t\u{5D1} \u{5D2} \u{5D2}";
    let groups = laid_out(text, &one_run(text), &fonts, &right_to_left(20.0))?;
    assert_eq!(line_ranges(&groups), [(0, 4), (4, 3)]);
    assert_eq!(groups[0].lines[0].left, -3.0);
    let fonts = [TestFont::new(&[("\u{5D0} ", 600)]).instance()?];
    let text = "\t\u{5D0}\u{5D0}\u{5D0}  \t";
    let groups = laid_out(text, &one_run(text), &fonts, &right_to_left(25.0))?;
    assert_eq!(line_ranges(&groups), [(0, 6), (6, 1)]);
    Ok(())
}

#[test]
fn a_pen_that_rounding_leaves_short_of_a_tab_stop_moves_past_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 560), ("b", 500)]).instance()?];
    let placed = placements("aaaaa\tb", &fonts)?;
    assert_eq!(placed[0].1.last(), Some(&(2, 56.0)));
    for (point_size, stop) in [(27.99901, 56.0), (27.9989, 28.0)] {
        let fonts = [FontInstance {
            point_size,
            ..TestFont::new(&[("a", 1_000), ("b", 500)]).instance()?
        }];
        let placed = placements("a\tb", &fonts)?;
        let pen = placed[0].1.last().map(|glyph| glyph.1);
        assert_eq!(pen, Some(stop), "{point_size}");
    }
    Ok(())
}

#[test]
fn a_tab_keeps_the_kerning_before_it_but_never_joins_the_glyphs_before_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 710), (" ", 500), ("b", 500)])
        .table(*b"GPOS", kerning(1, 2, -50))
        .instance()?];
    let placed = placements("aaaa\tb", &fonts)?;
    assert_eq!(placed[0].1.last(), Some(&(3, 28.0)));
    let fonts = [TestFont::new(&[("a", 710), (" ", 500), ("b", 500)])
        .table(*b"GPOS", kerning_on_second(1, 2, -50))
        .instance()?];
    let placed = placements("aaaa\tb", &fonts)?;
    assert_eq!(placed[0].1.last(), Some(&(3, 28.0)));
    let fonts = [
        TestFont::new(&[("a", 500), (" ", 500), ("b", 500), ("", 250), ("", 250)])
            .table(*b"GSUB", multiple(2, 4, 5))
            .table(*b"GPOS", kerning_on_second(4, 5, -100))
            .instance()?,
    ];
    let placed = placements("a\tb", &fonts)?;
    assert_eq!(placed[0].0, 33.0);
    assert_eq!(placed[0].1.last(), Some(&(3, 28.0)));
    let fonts = [FontInstance {
        tracking: -50,
        ..TestFont::new(&[("a", 984), (" ", 500), ("b", 500)]).instance()?
    }];
    let placed = placements("aaa\tb", &fonts)?;
    assert_eq!(placed[0].1.last(), Some(&(3, 56.0)));
    let fonts = [TestFont::new(&[("A", 722), (" ", 250), ("b", 500)])
        .table(*b"kern", legacy_kerning(1, 2, -110))
        .instance()?];
    let placed = placements("A\tb", &fonts)?;
    let tab = placed[0].1[1].1;
    assert!((tab - 6.12).abs() < 1e-4, "{tab}");
    let fonts = [TestFont::new(&[("a", 1_200), (" ", 500), ("b", 500)])
        .table(*b"GPOS", kernings(1, &[(1, -100), (2, -100)]))
        .instance()?];
    let groups = laid_out("aaaa\tb", &one_run("aaaa\tb"), &fonts, &width(32.5))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 3), (5, 1)]);
    let fonts = [TestFont::new(&[("a", 500), (" ", 500), ("", 900)])
        .table(*b"GSUB", ligature(1, 2, 3))
        .instance()?];
    let placed = placements("a\ta", &fonts)?;
    assert_eq!(placed[0].0, 33.0);
    assert_eq!(placed[0].1.last(), Some(&(1, 28.0)));
    let fonts = [TestFont::new(&[
        ("z", 500),
        ("a", 500),
        (" ", 500),
        ("b", 500),
        ("", 3_500),
        ("", 850),
    ])
    .table(*b"GSUB", ligatures(2, &[(2, 5), (3, 6)]))
    .instance()?];
    let text = "zaa\tb";
    let placed = placements_in(text, &one_run(text), &fonts, &width(37.0))?;
    assert_eq!(placed.len(), 2);
    assert_eq!(placed[1].1.last(), Some(&(4, 28.0)));
    let fonts = [TestFont::new(&[("\u{5D0}", 500), (" ", 500), ("", 900)])
        .table(*b"GSUB", ligature(1, 2, 3))
        .instance()?];
    let right_to_left = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..ParagraphStyle::default()
    };
    let text = "\u{5D0}\t\u{5D0}";
    let placed = placements_in(text, &one_run(text), &fonts, &right_to_left)?;
    assert_eq!(placed, [(28.0, vec![(1, 0.0), (2, 5.0), (1, 23.0)])]);
    Ok(())
}

/// Core Text shapes a character that ends a line as the space glyph when the font maps no glyph
/// to it, and draws that glyph without an advance, so the glyph before it keeps the kerning of the
/// pair in either direction. Here a period and a space kern by −100 units, and the character that
/// ends the line takes no glyph of its own.
#[test]
fn the_glyph_before_a_line_end_keeps_its_kerning_against_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("a", 500), (".", 500), (" ", 500), ("\u{627}", 500)])
            .table(*b"GPOS", kerning(2, 3, -100))
            .instance()?,
    ];
    assert_eq!(
        placements("a.\na", &fonts)?,
        [(9.0, vec![(1, 0.0), (2, 5.0)]), (5.0, vec![(1, 0.0)])]
    );
    let text = "\u{627}.\u{2028}\u{627}";
    let style = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..ParagraphStyle::default()
    };
    assert_eq!(
        placements_in(text, &one_run(text), &fonts, &style)?,
        [(9.0, vec![(2, 0.0), (4, 4.0)]), (5.0, vec![(4, 0.0)])]
    );
    Ok(())
}

#[test]
fn a_kern_table_gives_its_whole_kerning_to_the_first_glyph_of_a_pair()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("a", 500), ("V", 700), (" ", 250), ("\u{301}", 0)])
            .table(*b"kern", legacy_kerning(2, 3, -200))
            .instance()?,
    ];
    let placed = |text: &str| placements_in(text, &one_run(text), &fonts, &width(10.5));
    let first = vec![(1, 0.0), (2, 5.0), (3, 10.0)];
    assert_eq!(placed("aV a")?, [(10.0, first), (5.0, vec![(1, 0.0)])]);
    let first = vec![(1, 0.0), (2, 5.0), (3, 11.0), (3, 10.0)];
    assert_eq!(
        placed("aV\u{200B} a")?,
        [(10.0, first), (5.0, vec![(1, 0.0)])]
    );
    let second = vec![(2, 0.0), (4, 7.0), (3, 7.0)];
    let last = vec![(1, 0.0)];
    assert_eq!(
        placed("aV\u{301} a")?,
        [(5.0, vec![(1, 0.0)]), (7.0, second), (5.0, last.clone())]
    );
    let second = vec![(2, 0.0), (3, 7.0), (3, 7.0)];
    assert_eq!(
        placed("aV\u{200C} a")?,
        [(5.0, last.clone()), (7.0, second), (5.0, last.clone())]
    );
    let second = vec![(2, 0.0), (3, 7.0), (3, 7.0), (3, 7.0)];
    assert_eq!(
        placed("aV\u{200B}\u{FE0F} a")?,
        [(5.0, last.clone()), (7.0, second), (5.0, last.clone())]
    );
    let second = vec![(2, 0.0), (3, 7.0), (4, 7.0), (3, 7.0)];
    assert_eq!(
        placed("aV\u{200B}\u{301} a")?,
        [(5.0, last.clone()), (7.0, second), (5.0, last.clone())]
    );
    let fonts = [
        TestFont::new(&[("a", 500), ("V", 700), (" ", 250), ("\u{2DE}", 500)])
            .table(*b"kern", legacy_kerning(2, 3, -200))
            .table(*b"GDEF", mark_glyph(4))
            .instance()?,
    ];
    let placed = |text: &str| placements_in(text, &one_run(text), &fonts, &width(10.5));
    let contextual = [TestFont::new(&[("a", 500), ("V", 700), (" ", 250)])
        .table(*b"kern", legacy_kerning_with_state_machine(2, 3, -200))
        .instance()?];
    assert_eq!(
        placements_in("aV a", &one_run("aV a"), &contextual, &width(10.5))?,
        [
            (5.0, last.clone()),
            (6.0, vec![(2, 0.0), (3, 5.0)]),
            (5.0, last.clone())
        ]
    );
    let second = vec![(2, 0.0), (4, 1.0), (3, 7.0)];
    assert_eq!(
        placed("aV\u{2DE} a")?,
        [(5.0, last.clone()), (7.0, second), (5.0, last)]
    );
    let fonts = [
        TestFont::new(&[("a", 500), ("i", 100), (" ", 250), ("b", 500)])
            .table(*b"kern", legacy_kerning(2, 4, -200))
            .instance()?,
    ];
    let placed = placements_in("a ib", &one_run("a ib"), &fonts, &width(5.5))?;
    let second = vec![(2, 0.0), (4, -1.0)];
    assert_eq!(placed, [(5.0, vec![(1, 0.0), (3, 5.0)]), (4.0, second)]);
    let fonts = [TestFont::new(&[("a", 500), ("-", 500), ("b", 500)])
        .table(*b"kern", legacy_kerning(1, 1, -10))
        .table(*b"GPOS", moving(3, -100))
        .instance()?];
    let placed = placements_in("a-b", &one_run("a-b"), &fonts, &width(9.5))?;
    let second = vec![(2, 0.0), (3, 4.0)];
    assert_eq!(placed, [(5.0, vec![(1, 0.0)]), (9.0, second)]);
    Ok(())
}

#[test]
fn a_line_group_keeps_pen_positions_when_its_first_run_moves_a_glyph()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("b", 500)])
        .table(*b"GPOS", shifting(1, -200))
        .instance()?];
    let groups = laid_out("ab", &one_run("ab"), &fonts, &width(100.0))?;
    let placed: Vec<_> = groups
        .iter()
        .map(|group| {
            let origins: Vec<_> = group.glyphs.iter().map(|glyph| glyph.x).collect();
            (origins, group.pen_positions.clone())
        })
        .collect();
    assert_eq!(placed, [(vec![-2.0, 5.0], vec![0.0, 5.0])]);
    Ok(())
}

#[test]
fn a_line_that_fits_by_its_own_glyphs_measures_its_tabs_with_them()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("z", 500), ("f", 500), ("b", 500), ("", 900)])
            .table(*b"GSUB", ligature(2, 2, 4))
            .instance()?,
    ];
    let text = format!("z{}\tb", "f".repeat(69));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(172.0))?;
    let lines: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| (line.text_start, line.text_length, line.right - line.left))
        .collect();
    assert_eq!(lines, [(0, 38, 172.0), (38, 33, 168.0), (71, 1, 5.0)]);
    let right_to_left = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(18.0)
    };
    let text = "zzff\tbb";
    let groups = laid_out(text, &one_run(text), &fonts, &right_to_left)?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 2), (5, 2)]);
    let fonts = [TestFont::new(&[
        ("z", 500),
        ("f", 500),
        ("b", 500),
        ("", 900),
        (" )", 500),
        ("\u{2010}", 500),
    ])
    .table(*b"GSUB", ligature(2, 2, 4))
    .instance()?];
    let ranges = |text: &str, width: f64| {
        laid_out(text, &one_run(text), &fonts, &self::width(width))
            .map(|groups| line_ranges(&groups))
    };
    assert_eq!(
        ranges(&format!("z{} bbb\t)", "f".repeat(69)), 172.0)?,
        [(0, 38), (38, 33), (71, 5)]
    );
    assert_eq!(
        ranges(&format!("z{} b\u{AD}\tb", "f".repeat(148)), 343.0)?,
        [(0, 76), (76, 76), (152, 2)]
    );
    let fonts = [TestFont::new(&[
        ("z", 500),
        ("f", 500),
        ("b", 500),
        ("", 1_200),
        ("\u{2010}", 500),
    ])
    .table(*b"GSUB", ligature(2, 2, 4))
    .instance()?];
    let text = format!("z{}\u{AD}\tb", "f".repeat(110));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(334.0))?;
    let widths: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| (line.text_start, line.text_length, line.right - line.left))
        .collect();
    assert_eq!(widths, [(0, 56, 334.0), (56, 56, 334.0), (112, 2, 33.0)]);
    let fonts = [TestFont::new(&[("z", 500), ("T", 1_038), ("o", 945)])
        .table(*b"GPOS", kerning(2, 3, -160))
        .instance()?];
    let text = format!("z{}", "To".repeat(1_250));
    let count = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &width(240.0))
            .map(|groups| line_ranges(&groups).len())
    };
    assert_eq!((count(&text)?, count(&format!("{text}\t"))?), (97, 97));
    Ok(())
}

#[test]
fn an_unbounded_line_ends_only_where_it_must_whatever_its_tabs()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("中", 500)])
        .table(*b"GPOS", kerning(1, 1, -50))
        .instance()?];
    let text = format!("\t{}", "中".repeat(1_200));
    let groups = laid_out(&text, &one_run(&text), &fonts, &ParagraphStyle::default())?;
    assert_eq!(line_ranges(&groups), [(0, 1_201)]);
    Ok(())
}

#[test]
fn the_last_glyph_before_a_line_feed_counts_toward_the_width()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "a b\nc";
    let groups = laid_out(text, &one_run(text), &[latin_and_hebrew()?], &width(10.0))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 2), (4, 1)]);
    Ok(())
}

#[test]
fn a_line_feed_takes_no_part_in_shaping() -> Result<(), Box<dyn std::error::Error>> {
    let text = "a\na";
    let fonts = [TestFont::new(&[("a", 500), (" ", 500), ("", 900)])
        .table(*b"GSUB", ligature(1, 2, 3))
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default())?;
    assert_eq!(line_glyphs(&groups), [[1], [1]]);
    Ok(())
}

#[test]
fn rule_l1_never_splits_a_grapheme_cluster() -> Result<(), Box<dyn std::error::Error>> {
    let text = "a\u{200C}";
    let groups = laid_out(
        text,
        &one_run(text),
        &[latin_and_hebrew()?],
        &ParagraphStyle::default(),
    )?;
    let runs: Vec<_> = groups[0]
        .runs
        .iter()
        .map(|run| (run.text_start, run.text_length))
        .collect();
    assert_eq!(runs, [(0, 2)]);
    Ok(())
}

#[test]
fn hanging_whitespace_lies_at_the_visual_end_of_its_line() -> Result<(), Box<dyn std::error::Error>>
{
    let text = "aאב\u{A0}גד";
    let fonts = [TestFont::new(&[("aאבגד", 500), ("\u{A0}", 500)]).instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(15.0))?;
    let group = &groups[0];
    let first = group.lines[0];
    let runs: Vec<_> = group.runs[..usize::try_from(first.run_count)?]
        .iter()
        .map(|run| (run.text_start, run.x))
        .collect();
    assert_eq!(runs, [(0, 0.0), (1, 5.0), (3, 15.0)]);
    assert_eq!((first.left, first.right), (0.0, 15.0));
    Ok(())
}

#[test]
fn a_grapheme_cluster_of_color_and_outline_glyphs_stays_in_one_line_group()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{}\u{301}", "a".repeat(4096));
    let fonts = [TestFont::new(&[("a", 500), ("\u{301}", 0)])
        .table(*b"COLR", color_layers(2))
        .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &ParagraphStyle::default())?;
    assert_eq!(line_ranges(&groups), [(0, 4095), (4095, 2)]);
    Ok(())
}

#[test]
fn a_line_continues_where_the_text_on_each_side_does_not_interleave()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{}אבגדa", "a".repeat(4095));
    let groups = laid_out(
        &text,
        &one_run(&text),
        &[latin_and_hebrew()?],
        &ParagraphStyle::default(),
    )?;
    assert_eq!(line_ranges(&groups), [(0, 4095), (4095, 5)]);
    Ok(())
}

#[test]
fn a_grapheme_cluster_longer_than_a_glyph_run_continues_across_line_groups()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("a{}\u{301}", "\u{200C}".repeat(65_536));
    let groups = laid_out(
        &text,
        &one_run(&text),
        &[latin_and_hebrew()?],
        &ParagraphStyle::default(),
    )?;
    let ranges = line_ranges(&groups);
    assert_eq!(ranges.len(), 17);
    let end = ranges.iter().map(|(start, length)| start + length).max();
    assert_eq!(end, Some(65_538));
    Ok(())
}

/// A line's top, height and baseline.
type LineBox = (f32, f32, f32);

/// Lays out `text` with its bytes before `split` in a font 10 points high and the rest in one 20
/// points high, and returns each line's top, height and baseline.
fn split_line_boxes(
    text: &str,
    split: u32,
    style: &ParagraphStyle,
) -> Result<Vec<LineBox>, Box<dyn std::error::Error>> {
    let length = u32::try_from(text.len()).unwrap_or(u32::MAX);
    let runs = [(0..split, 0), (split..length, 1)].map(|(range, font)| StyleRun {
        range,
        font,
        style: 0,
    });
    styled_line_boxes(text, &runs, style)
}

/// Lays out `text` with `runs` over a font 10 points high and one 20 points high, and returns
/// each line's top, height and baseline.
fn styled_line_boxes(
    text: &str,
    runs: &[StyleRun],
    style: &ParagraphStyle,
) -> Result<Vec<LineBox>, Box<dyn std::error::Error>> {
    line_boxes_with(latin_and_hebrew()?, text, runs, style)
}

/// Lays out `text` as [`styled_line_boxes`] does, with `first` as the font 10 points high.
fn line_boxes_with(
    first: FontInstance,
    text: &str,
    runs: &[StyleRun],
    style: &ParagraphStyle,
) -> Result<Vec<LineBox>, Box<dyn std::error::Error>> {
    let fonts = [
        first,
        TestFont::new(&[("ab", 500)])
            .line(1500, -500, 0)
            .instance()?,
    ];
    let groups = laid_out(text, runs, &fonts, style)?;
    Ok(groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| (line.top, line.height, line.baseline))
        .collect())
}

#[test]
fn text_that_ends_with_a_line_end_ends_with_an_empty_line() -> Result<(), Box<dyn std::error::Error>>
{
    let boxes = |text: &str, split: u32| split_line_boxes(text, split, &width(30.0));
    for end in ["\n", "\r", "\u{C}", "\u{85}", "\u{2028}", "\u{2029}"] {
        let text = format!("a{end}");
        let lines = boxes(&text, 1)?;
        assert_eq!(lines, [(0.0, 10.0, 8.0), (10.0, 10.0, 18.0)], "{end:?}");
    }
    assert_eq!(boxes("a\u{B}", 1)?, [(0.0, 20.0, 15.0)]);
    assert_eq!(boxes("ab\n", 1)?, [(0.0, 20.0, 15.0), (20.0, 20.0, 35.0)]);
    assert_eq!(
        boxes("a\n\n", 1)?,
        [(0.0, 10.0, 8.0), (10.0, 20.0, 25.0), (24.0, 14.0, 35.0)]
    );
    let fonts = [latin_and_hebrew()?];
    let empty_line = |text: &str, style: &ParagraphStyle| {
        laid_out(text, &one_run(text), &fonts, style).map(|groups| {
            let lines: Vec<_> = groups.iter().flat_map(|group| &group.lines).collect();
            lines
                .last()
                .map(|line| (line.left, line.run_count, line.direction))
        })
    };
    let right_to_left = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(30.0)
    };
    assert_eq!(
        empty_line("a\n", &right_to_left)?,
        Some((30.0, 0, WritingDirection::RightToLeft))
    );
    for end in ["\n", "\r", "\u{C}", "\u{85}", "\u{2028}", "\u{2029}"] {
        assert_eq!(
            empty_line(&format!("\u{5D0}{end}"), &width(30.0))?,
            Some((0.0, 0, WritingDirection::RightToLeft)),
            "{end:?}"
        );
    }
    let ranges = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &width(30.0)).map(|groups| line_ranges(&groups))
    };
    assert_eq!(ranges("a\u{2028}\u{2028}")?, [(0, 2), (2, 1), (3, 0)]);
    assert_eq!(ranges("a\u{2028}b")?, [(0, 2), (2, 1)]);
    assert_eq!(laid_out("", &[], &fonts, &width(30.0))?, []);
    Ok(())
}

#[test]
fn the_empty_line_after_an_empty_last_paragraph_has_the_height_and_place_textkit_gives_it()
-> Result<(), Box<dyn std::error::Error>> {
    let style = ParagraphStyle {
        line_spacing: 4.0,
        minimum_line_height: 30.0,
        ..width(30.0)
    };
    let last_two = |text: &str,
                    style: &ParagraphStyle|
     -> Result<(f32, LineBox), Box<dyn std::error::Error>> {
        let lines = styled_line_boxes(text, &one_run(text), style)?;
        match lines.as_slice() {
            [.., before, last] => Ok((before.0, *last)),
            _ => Err(format!("{text:?} has fewer than two lines").into()),
        }
    };
    for text in [
        "\n",
        "\r",
        "\u{C}",
        "\u{85}",
        "\u{2028}",
        "\u{2029}",
        "a\n\n",
        "a\r\r",
        "a\n\r",
        "a\u{2029}\u{2028}",
    ] {
        let (before, last) = last_two(text, &style)?;
        assert_eq!(last, (before + 14.0, 14.0, before + 25.0), "{text:?}");
    }
    assert_eq!(
        styled_line_boxes("a\n\n\nb", &one_run("a\n\n\nb"), &style)?,
        [
            (0.0, 30.0, 28.0),
            (30.0, 34.0, 58.0),
            (64.0, 34.0, 92.0),
            (102.0, 30.0, 130.0)
        ]
    );
    for text in ["\r\n", "a\u{2028}\n", "a\u{C}\u{C}", "a\u{85}\u{2029}"] {
        let (before, last) = last_two(text, &style)?;
        assert_eq!(last, (before + 34.0, 30.0, before + 62.0), "{text:?}");
    }
    let inked = TestFont::new(&[("a", 500), ("b", 500)])
        .ink(1, -780, 500)
        .ink(2, 0, 1600)
        .instance()?;
    let spaced = ParagraphStyle {
        line_spacing: 0.4,
        ..width(30.0)
    };
    assert_eq!(
        line_boxes_with(inked, "a\n\nb", &one_run("a\n\nb"), &spaced)?,
        [(0.0, 10.0, 8.0), (10.0, 10.4, 18.0), (20.8, 13.0, 31.8)]
    );
    let fonts = [latin_and_hebrew()?];
    let right_to_left = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(30.0)
    };
    for (text, left) in [
        ("\n", 0.0),
        ("a\n\n", 0.0),
        ("\u{5D0}\u{2029}\n", 0.0),
        ("a\n", 30.0),
    ] {
        let groups = laid_out(text, &one_run(text), &fonts, &right_to_left)?;
        let last = groups.iter().flat_map(|group| &group.lines).last();
        assert_eq!(
            last.map(|line| (line.left, line.right, line.direction)),
            Some((left, left, WritingDirection::RightToLeft)),
            "{text:?}"
        );
    }
    Ok(())
}

#[test]
fn the_empty_line_takes_the_font_before_the_line_end_only_where_textkit_does()
-> Result<(), Box<dyn std::error::Error>> {
    let boxes = |text: &str, split: u32| split_line_boxes(text, split, &width(30.0));
    let font_before = [(0.0, 10.0, 8.0), (10.0, 10.0, 18.0)];
    let own_font = [(0.0, 10.0, 8.0), (10.0, 20.0, 25.0)];
    assert_eq!(boxes("abcdef\n", 6)?, font_before);
    assert_eq!(boxes("a\r\n", 1)?, own_font);
    assert_eq!(split_line_boxes("a\n", 1, &width(3.0))?, own_font);
    let mapping_each = |text: &str| -> Result<Vec<LineBox>, Box<dyn std::error::Error>> {
        let font = TestFont::new(&[
            ("a\u{8}\t\u{5D0}\u{61F}\u{200B}\u{202F}", 500),
            ("\u{3000}\u{6771}\u{A4D0}\u{A4FE}\u{A700}", 500),
            ("\u{D788}\u{E000}\u{FEFF}\u{10100}\u{16F51}", 500),
            ("\u{A48C}\u{A48D}", 500),
            ("\u{301}", 0),
        ])
        .instance()?;
        let split = u32::try_from(text.len() - 1).unwrap_or(u32::MAX);
        let length = u32::try_from(text.len()).unwrap_or(u32::MAX);
        let runs = [(0..split, 0), (split..length, 1)].map(|(range, font)| StyleRun {
            range,
            font,
            style: 0,
        });
        line_boxes_with(font, text, &runs, &width(30.0))
    };
    for text in [
        "\u{61F}a\n",
        "\u{A4FE}\n",
        "\u{A700}\n",
        "a\u{8}\n",
        "a\u{7}\n",
        "a\u{AD}a\n",
        "\u{A48C}\n",
    ] {
        assert_eq!(mapping_each(text)?, font_before, "{text:?}");
    }
    for text in [
        "a\u{301}\n",
        "a\t\n",
        "\u{5D0}\n",
        "a\u{200B}\n",
        "a\u{202F}\n",
        "\u{6771}\u{3000}\n",
        "\u{A4D0}\n",
        "\u{D788}\n",
        "\u{E000}\n",
        "a\u{FEFF}\n",
        "\u{10100}\n",
        "a\u{16F51}\n",
        "\u{A48D}\n",
        "b\n",
    ] {
        assert_eq!(mapping_each(text)?, own_font, "{text:?}");
    }
    let right_to_left = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(30.0)
    };
    assert_eq!(split_line_boxes("a\n", 1, &right_to_left)?, own_font);
    let minimum = ParagraphStyle {
        minimum_line_height: 5.0,
        ..width(30.0)
    };
    assert_eq!(split_line_boxes("a\n", 1, &minimum)?, own_font);
    let wide = width(10_000.0);
    let long = |count: usize| format!("{}\n", "a".repeat(count));
    assert_eq!(split_line_boxes(&long(512), 512, &wide)?, font_before);
    assert_eq!(split_line_boxes(&long(513), 513, &wide)?, own_font);
    let wrapped = [(0.0, 10.0, 8.0), (10.0, 10.0, 18.0), (20.0, 20.0, 35.0)];
    assert_eq!(boxes("abcdefg\n", 7)?, wrapped);
    assert_eq!(boxes("a b c d\n", 7)?, wrapped);
    assert_eq!(boxes("a\u{2028}b\n", 5)?, wrapped);
    let styles = [(0..1, 0), (1..2, 1), (2..3, 0)].map(|(range, font)| StyleRun {
        range,
        font,
        style: 0,
    });
    assert_eq!(
        styled_line_boxes("ab\n", &styles, &width(30.0))?,
        [(0.0, 20.0, 15.0), (20.0, 10.0, 28.0)]
    );
    Ok(())
}

/// Returns a character map whose one subtable, a symbol subtable in format 4, lists each code of
/// `entries` with its glyph.
fn symbol_character_map(entries: &[(u16, u16)]) -> Vec<u8> {
    let segments = u16::try_from(entries.len() + 1).unwrap_or(u16::MAX);
    let codes = |pick: fn(&(u16, u16)) -> u16| -> Vec<u8> {
        entries
            .iter()
            .map(pick)
            .chain([0xFFFF])
            .flat_map(u16::to_be_bytes)
            .collect()
    };
    let deltas: Vec<u8> = entries
        .iter()
        .map(|&(code, glyph)| glyph.wrapping_sub(code))
        .chain([1])
        .flat_map(u16::to_be_bytes)
        .collect();
    let length = 16 + 8 * segments;
    bytes(&[
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &3_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &12_u32.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &length.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &(2 * segments).to_be_bytes(),
        &[0; 6],
        &codes(|entry| entry.0),
        &0_u16.to_be_bytes(),
        &codes(|entry| entry.0),
        &deltas,
        &vec![0; 2 * usize::from(segments)],
    ])
}

#[test]
fn the_empty_line_keeps_no_font_whose_symbol_subtable_lists_a_stand_in_under_another_code()
-> Result<(), Box<dyn std::error::Error>> {
    let heights =
        |entries: &[(u16, u16)], character: char| -> Result<Vec<f32>, Box<dyn std::error::Error>> {
            let symbols = TestFont::new(&[("a", 500)])
                .table(*b"cmap", symbol_character_map(entries))
                .instance()?;
            let text = format!("{character}\n");
            let split = u32::try_from(character.len_utf8())?;
            let runs = [(0..split, 0), (split..split + 1, 1)].map(|(range, font)| StyleRun {
                range,
                font,
                style: 0,
            });
            let lines = line_boxes_with(symbols, &text, &runs, &width(30.0))?;
            Ok(lines.iter().map(|line| line.1).collect())
        };
    let shifted = [(0xF020, 1), (0xF02D, 1)];
    let unshifted = [(0x0020, 1), (0x002D, 1)];
    for (entries, kept, lost) in [
        (shifted, ['-', '\u{A0}'], ['\u{2010}', '\u{2011}']),
        (unshifted, ['\u{2010}', '\u{2011}'], ['-', '\u{A0}']),
    ] {
        for character in kept {
            let lines = heights(&entries, character)?;
            assert_eq!(lines[1], lines[0], "{entries:?} {character:?}");
        }
        for character in lost {
            assert_eq!(
                heights(&entries, character)?[1],
                20.0,
                "{entries:?} {character:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn the_empty_line_takes_the_font_before_the_line_end_only_from_8_points_high()
-> Result<(), Box<dyn std::error::Error>> {
    let heights = |point_size: f32, d: f32| -> Result<Vec<f32>, Box<dyn std::error::Error>> {
        let first = FontInstance {
            point_size,
            matrix: FontMatrix {
                d,
                ..FontMatrix::IDENTITY
            },
            ..latin_and_hebrew()?
        };
        let runs = [(0..1, 0), (1..2, 1)].map(|(range, font)| StyleRun {
            range,
            font,
            style: 0,
        });
        let lines = line_boxes_with(first, "a\n", &runs, &width(30.0))?;
        Ok(lines.iter().map(|line| line.1).collect())
    };
    for (point_size, d) in [(8.0, 1.0), (16.0, 0.5), (32.0, 0.25)] {
        let lines = heights(point_size, d)?;
        assert_eq!(lines[1], lines[0], "{point_size} {d}");
    }
    for (point_size, d) in [(7.99, 1.0), (8.0008, 0.9999), (16.0, 0.49), (32.0, 0.24)] {
        assert_eq!(heights(point_size, d)?[1], 20.0, "{point_size} {d}");
    }
    Ok(())
}

#[test]
fn line_tops_add_up_without_drifting_in_a_long_paragraph() -> Result<(), Box<dyn std::error::Error>>
{
    let text = "a\n".repeat(20_000);
    let style = ParagraphStyle {
        line_spacing: 1.2,
        ..ParagraphStyle::default()
    };
    let groups = laid_out(&text, &one_run(&text), &[latin_and_hebrew()?], &style)?;
    let last = groups
        .last()
        .and_then(|group| group.lines.last())
        .ok_or("the paragraph has lines")?;
    let drift = f64::from(last.top) - 20_000.0 * 11.2;
    assert!(drift.abs() < 0.05, "the last line is {drift} points off");
    Ok(())
}

#[test]
fn hanging_whitespace_too_wide_for_finite_positions_cannot_be_laid_out()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [FontInstance {
        point_size: 3e38,
        ..latin_and_hebrew()?
    }];
    let style = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(3e38)
    };
    let laid_out = laid_out("   ", &one_run("   "), &fonts, &style);
    assert_eq!(laid_out, Err(Error::InvalidPointSize));
    Ok(())
}

#[test]
fn a_cluster_whose_hanging_characters_have_no_glyphs_counts_toward_the_width()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "ab\u{200B}";
    let fonts = [TestFont::new(&[("ab", 500)]).instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(5.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 2)]);
    Ok(())
}

#[test]
fn a_cut_keeps_a_substitution_that_the_text_after_it_makes()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "abb";
    let fonts = [TestFont::new(&[("a", 500), ("b", 500), ("", 1500)])
        .table(*b"GSUB", contextual(1, 2, 3))
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(12.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 2)]);
    Ok(())
}

#[test]
fn a_mark_after_a_separator_stays_in_its_own_grapheme_cluster()
-> Result<(), Box<dyn std::error::Error>> {
    for text in ["a\t\u{301}b", "a\u{1C}\u{301}b"] {
        let groups = laid_out(
            text,
            &one_run(text),
            &[latin_and_hebrew()?],
            &ParagraphStyle::default(),
        )?;
        let runs: Vec<_> = groups[0]
            .runs
            .iter()
            .map(|run| (run.text_start, run.text_length, run.glyph_count))
            .collect();
        assert_eq!(runs, [(0, 1, 1), (1, 1, 1), (2, 2, 2)], "{text:?}");
    }
    Ok(())
}

#[test]
fn each_entry_of_a_continued_line_holds_a_stretch_of_text_of_its_own()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("a{}b", "א".repeat(4097));
    let groups = laid_out(
        &text,
        &one_run(&text),
        &[latin_and_hebrew()?],
        &ParagraphStyle::default(),
    )?;
    assert_eq!(line_ranges(&groups), [(0, 1), (2, 4096), (1, 1), (4098, 1)]);
    Ok(())
}

#[test]
fn a_clipped_glyph_run_ends_between_grapheme_clusters() -> Result<(), Box<dyn std::error::Error>> {
    let text = format!("a{}\u{200C}\u{200C}b", "\u{2060}".repeat(65_533));
    let fonts = [TestFont::new(&[("ab", 500)]).instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &ParagraphStyle::default())?;
    let run = groups[0].runs[0];
    assert_eq!((run.text_start, run.text_length), (0, 65_534));
    Ok(())
}

#[test]
fn a_line_fits_a_width_that_its_advances_add_up_to_in_points()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "aaa bbb";
    let fonts = [FontInstance {
        point_size: 16.0,
        ..TestFont::new(&[("ab", 550), (" ", 200)]).instance()?
    }];
    let groups = laid_out(text, &one_run(text), &fonts, &width(56.0))?;
    assert_eq!(line_ranges(&groups), [(0, 7)]);
    assert_eq!(groups[0].lines[0].right, 56.0);
    Ok(())
}

#[test]
fn the_kerning_of_a_word_against_hanging_whitespace_counts_toward_its_line()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "ab\u{A0}c";
    let fonts = [
        TestFont::new(&[("a", 500), ("b", 500), ("c", 500), ("\u{A0}", 500)])
            .table(*b"GPOS", kerning(2, 4, 200))
            .instance()?,
    ];
    let groups = laid_out(text, &one_run(text), &fonts, &width(10.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 2), (3, 1)]);
    let spaced = [
        TestFont::new(&[("a", 500), ("b", 500), ("c", 500), (" ", 500)])
            .table(*b"GPOS", kerning(2, 4, 200))
            .instance()?,
    ];
    let groups = laid_out("ab c", &one_run("ab c"), &spaced, &width(10.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 2), (3, 1)]);
    let groups = laid_out("b c", &one_run("b c"), &spaced, &width(5.0))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 1)]);
    Ok(())
}

#[test]
fn a_cut_keeps_the_kerning_that_the_text_after_it_gives_a_ligature()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "abcd";
    let fonts = [
        TestFont::new(&[("a", 500), ("b", 1000), ("c", 500), ("d", 500), ("", 300)])
            .table(*b"GSUB", ligature(2, 3, 5))
            .table(*b"GPOS", kerning(5, 4, 500))
            .instance()?,
    ];
    let groups = laid_out(text, &one_run(text), &fonts, &width(9.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 2), (3, 1)]);
    Ok(())
}

#[test]
fn a_line_that_breaks_at_a_soft_hyphen_draws_a_hyphen() -> Result<(), Box<dyn std::error::Error>> {
    let text = "x of\u{AD}fice";
    let hyphen = TestFont::new(&[
        ("abcdefghijklmnopqrstuvwxyz", 500),
        (" ", 500),
        ("\u{2010}", 300),
    ])
    .instance()?;
    let groups = laid_out(text, &one_run(text), &[hyphen], &width(22.0))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 3), (5, 4)]);
    assert_eq!(line_glyphs(&groups)[1], [1, 1, 3]);
    assert_eq!(groups[0].lines[1].right, 13.0);

    let groups = laid_out(text, &one_run(text), &[latin_and_hebrew()?], &width(100.0))?;
    assert_eq!(groups[0].lines[0].right, 40.0);

    let text = "ab\u{AD}cd";
    let fonts = [TestFont::new(&[("abcd", 500), ("-", 300)]).instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(14.0))?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 2)]);
    assert_eq!(line_glyphs(&groups)[0], [1, 1, 2]);
    Ok(())
}

#[test]
fn a_glyph_run_clips_a_long_cluster_once_however_often_its_colors_change()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("\u{300}", 0), ("\u{301}", 0)])
        .table(*b"COLR", color_layers(3))
        .instance()?];
    let time = |pairs: usize| -> Result<Duration, Error> {
        let text = format!("a{}", "\u{300}\u{301}".repeat(pairs));
        let runs = one_run(&text);
        let mut groups = Vec::new();
        let start = thread_time();
        Typesetter::new().lay_out(
            &text,
            &runs,
            &[],
            &fonts,
            &ParagraphStyle::default(),
            &mut groups,
        )?;
        Ok(thread_time().saturating_sub(start))
    };
    let within = time(32_767)?;
    let past = time(32_768)?;
    assert!(
        past < within * 10,
        "a cluster within a run took {within:?} and one past it took {past:?}"
    );
    Ok(())
}

#[test]
fn the_entry_of_a_continued_line_covers_a_cluster_longer_than_its_run()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{}{}b", "a".repeat(4096), "\u{34F}".repeat(65_535));
    let fonts = [TestFont::new(&[("a", 500), ("b", 500)]).instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &ParagraphStyle::default())?;
    assert_eq!(line_ranges(&groups), [(0, 69_631), (69_631, 1)]);
    Ok(())
}

#[test]
fn only_a_split_cluster_shares_its_text_between_the_entries_of_a_line()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("a{}אב", "\u{301}".repeat(8190));
    let groups = laid_out(
        &text,
        &one_run(&text),
        &[latin_and_hebrew()?],
        &ParagraphStyle::default(),
    )?;
    assert_eq!(line_ranges(&groups), [(0, 8191), (0, 8191), (8191, 2)]);
    Ok(())
}

#[test]
fn glyphs_shaped_again_at_a_line_end_join_the_rest_only_where_both_allow_it()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "ffi";
    let fonts = [TestFont::new(&[("f", 500), ("i", 500), ("", 900)])
        .table(*b"GSUB", ligature(1, 2, 3))
        .table(*b"GPOS", kerning(1, 1, 200))
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(10.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 2)]);
    Ok(())
}

#[test]
fn a_soft_hyphen_whose_hyphen_does_not_fit_stays_invisible()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("abcde", 500), ("i", 200), ("\u{2010}", 500)]).instance()?];
    let text = "ab\u{AD}i";
    let groups = laid_out(text, &one_run(text), &fonts, &width(13.0))?;
    assert_eq!(line_ranges(&groups), [(0, 4)]);
    let text = "ab\u{AD}cde";
    let groups = laid_out(text, &one_run(text), &fonts, &width(13.5))?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 2), (5, 1)]);
    assert_eq!(line_glyphs(&groups)[0], [1, 1]);
    Ok(())
}

#[test]
fn a_hyphen_stays_in_the_bidi_run_of_the_word_before_it() -> Result<(), Box<dyn std::error::Error>>
{
    let text = "abc\u{AD}def";
    let fonts = [TestFont::new(&[("abcdef", 500), ("\u{2010}", 300)]).instance()?];
    let style = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(20.0)
    };
    let groups = laid_out(text, &one_run(text), &fonts, &style)?;
    let first = groups[0].lines[0];
    let runs: Vec<_> = groups[0].runs[..first.run_count as usize]
        .iter()
        .map(|run| (run.text_start, run.text_length, run.x, run.bidi_level))
        .collect();
    assert_eq!(runs, [(0, 4, 2.0, 2)]);
    assert_eq!(line_glyphs(&groups)[0], [1, 1, 1, 2]);
    Ok(())
}

#[test]
fn a_hyphen_keeps_every_glyph_that_its_font_shapes_it_to() -> Result<(), Box<dyn std::error::Error>>
{
    let text = "ab\u{AD}cd";
    let fonts = [
        TestFont::new(&[("abcd", 500), ("\u{2010}", 200), ("", 100)])
            .table(*b"GSUB", multiple(2, 2, 3))
            .instance()?,
    ];
    let groups = laid_out(text, &one_run(text), &fonts, &width(14.0))?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 2)]);
    assert_eq!(line_glyphs(&groups)[0], [1, 1, 2, 3]);
    Ok(())
}

#[test]
fn glyph_runs_never_split_a_grapheme_cluster_that_shaping_split()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "\u{FFF9}\u{200D}\u{200C}";
    let groups = laid_out(
        text,
        &one_run(text),
        &[latin_and_hebrew()?],
        &ParagraphStyle::default(),
    )?;
    let runs: Vec<_> = groups[0]
        .runs
        .iter()
        .map(|run| (run.text_start, run.text_length))
        .collect();
    assert_eq!(runs, [(0, 1), (1, 2)]);
    Ok(())
}

#[test]
fn lines_stacked_past_the_largest_finite_position_cannot_be_laid_out()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "\n".repeat(10);
    let style = ParagraphStyle {
        minimum_line_height: f64::from(f32::MAX) / 10.0,
        ..ParagraphStyle::default()
    };
    let stacked = laid_out(&text, &one_run(&text), &[latin_and_hebrew()?], &style);
    assert_eq!(stacked, Err(Error::InvalidPointSize));
    let style = ParagraphStyle {
        minimum_line_height: 2e38,
        line_spacing: 2e38,
        ..ParagraphStyle::default()
    };
    let groups = laid_out("a", &one_run("a"), &[latin_and_hebrew()?], &style)?;
    assert_eq!(line_ranges(&groups), [(0, 1)]);
    Ok(())
}

#[test]
fn a_glyph_run_too_wide_for_a_finite_advance_cannot_be_laid_out()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "abbbb";
    let fonts = [FontInstance {
        point_size: 1e38,
        ..TestFont::new(&[("a", 500), ("b", 1000)])
            .table(*b"GPOS", kerning(1, 2, -1500))
            .table(*b"COLR", color_layers(2))
            .instance()?
    }];
    let laid_out = laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default());
    assert_eq!(laid_out, Err(Error::InvalidPointSize));
    Ok(())
}

#[test]
fn a_word_breaks_between_clusters_past_a_soft_hyphen_whose_hyphen_does_not_fit()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("abcde", 500), ("i", 200), ("\u{2010}", 500), (" ", 500)]).instance()?,
    ];
    let text = "ab\u{AD}icde";
    let groups = laid_out(text, &one_run(text), &fonts, &width(13.5))?;
    assert_eq!(line_ranges(&groups), [(0, 4), (4, 2), (6, 1)]);
    assert_eq!(line_glyphs(&groups)[0], [1, 1, 4, 2]);
    let text = format!("{}a", "\u{2061}\u{AD}".repeat(8));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(1.0))?;
    assert_eq!(line_ranges(&groups), [(0, 16), (16, 1)]);
    Ok(())
}

#[test]
fn a_line_that_starts_at_an_unsafe_break_opportunity_keeps_the_kerning_where_it_breaks_a_word()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a ", 500), ("b", 500), ("d", 500)])
        .table(*b"GPOS", kerning(1, 1, -50))
        .instance()?];
    for (text, ranges, widths) in [
        (
            format!("b {}", "a".repeat(40)),
            vec![(0, 2), (2, 16), (18, 16), (34, 8)],
            vec![5.0, 72.0, 72.0, 36.5],
        ),
        (
            format!("b ad{}", "a".repeat(40)),
            vec![(0, 2), (2, 15), (17, 16), (33, 11)],
            vec![5.0, 68.5, 72.0, 50.0],
        ),
    ] {
        let groups = laid_out(&text, &one_run(&text), &fonts, &width(72.0))?;
        assert_eq!(line_ranges(&groups), ranges);
        assert_eq!(line_widths(&text, &fonts, &width(72.0))?, widths);
    }
    Ok(())
}

#[test]
fn the_lines_that_break_a_kerned_word_keep_its_kerning() -> Result<(), Box<dyn std::error::Error>> {
    let text = "a".repeat(64);
    let fonts = [TestFont::new(&[("a", 500)])
        .table(*b"GPOS", kerning(1, 1, -50))
        .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(72.0))?;
    assert_eq!(
        line_ranges(&groups),
        [(0, 16), (16, 16), (32, 16), (48, 15), (63, 1)]
    );
    Ok(())
}

#[test]
fn a_ligature_that_a_line_forms_at_its_start_counts_once() -> Result<(), Box<dyn std::error::Error>>
{
    let text = "zffff";
    let fonts = [TestFont::new(&[("f", 500), ("z", 900), ("", 900)])
        .table(*b"GSUB", ligature(1, 1, 3))
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(14.0))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 3)]);
    Ok(())
}

#[test]
fn a_safe_cut_too_wide_does_not_rule_out_a_later_end_that_kerning_narrows()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "中文字形";
    let fonts = [
        TestFont::new(&[("中文", 500), ("字", 200), ("形", 500), ("", 700)])
            .table(*b"GSUB", ligature(2, 3, 4))
            .table(*b"GPOS", kerning(1, 2, -300))
            .instance()?,
    ];
    let groups = laid_out(text, &one_run(text), &fonts, &width(9.0))?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 1)]);
    Ok(())
}

#[test]
fn a_glyph_too_far_from_the_start_of_its_run_for_a_finite_position_cannot_be_laid_out()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "abxxxab";
    let fonts = [FontInstance {
        point_size: 1e38,
        ..TestFont::new(&[("a", 500), ("b", 1000), ("x", 1500)])
            .table(*b"GPOS", kerning(1, 2, -3000))
            .table(*b"COLR", color_layers(2))
            .instance()?
    }];
    let mut groups = Vec::new();
    let laid_out = Typesetter::new().lay_out(
        text,
        &one_run(text),
        &[],
        &fonts,
        &ParagraphStyle::default(),
        &mut groups,
    );
    assert_eq!(laid_out, Err(Error::InvalidPointSize));
    Ok(())
}

#[test]
fn a_line_measured_across_glyphs_that_cannot_join_fits_by_its_own_glyphs()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "a".repeat(100);
    let fonts = [TestFont::new(&[("a", 500), ("", 600)])
        .table(*b"GSUB", backtracking(1, 1, 2))
        .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(298.0))?;
    assert_eq!(line_ranges(&groups)[0], (0, 49));
    for line in groups.iter().flat_map(|group| &group.lines) {
        assert!(line.right - line.left <= 298.0, "{line:?}");
    }
    Ok(())
}

#[test]
fn a_line_that_cannot_end_inside_a_shaped_cluster_ends_between_grapheme_clusters()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("a{}q\u{200C}\u{301}", "\u{200E}".repeat(16));
    let fonts = [
        TestFont::new(&[("a", 500), ("q", 500), (" ", 500), ("", 900)])
            .table(*b"GSUB", ligature(1, 2, 4))
            .instance()?,
    ];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(3.0))?;
    assert_eq!(line_ranges(&groups), [(0, 16), (16, 4)]);
    let text = "中".repeat(20);
    let fonts = [TestFont::new(&[("中", 500), ("", 500)])
        .table(*b"GSUB", ligature_of_copies(1, 20, 2))
        .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(4.0))?;
    let mut ranges: Vec<_> = (0..16).map(|start| (start, 1)).collect();
    ranges.push((16, 4));
    assert_eq!(line_ranges(&groups), ranges);
    Ok(())
}

#[test]
fn spaces_before_a_soft_hyphen_that_stays_invisible_do_not_end_the_search()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("word{}\u{AD}\u{A0}", " ".repeat(16));
    let groups = laid_out(&text, &one_run(&text), &[latin_and_hebrew()?], &width(20.0))?;
    assert_eq!(line_ranges(&groups), [(0, 22)]);
    Ok(())
}

#[test]
fn a_glyph_too_far_from_the_line_origin_for_a_finite_position_cannot_be_laid_out()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [FontInstance {
        point_size: 1e38,
        ..TestFont::new(&[("a", 500)])
            .table(*b"GPOS", shifting(1, 1000))
            .instance()?
    }];
    let style = ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        ..width(3e38)
    };
    let mut groups = Vec::new();
    let laid_out = Typesetter::new().lay_out("a", &one_run("a"), &[], &fonts, &style, &mut groups);
    assert_eq!(laid_out, Err(Error::InvalidPointSize));
    Ok(())
}

#[test]
fn a_huge_glyph_leaves_the_widths_of_the_glyphs_after_it_exact()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        FontInstance {
            point_size: 1e20,
            ..latin_and_hebrew()?
        },
        latin_and_hebrew()?,
    ];
    let runs = |huge: u32| {
        [
            StyleRun {
                range: 0..huge,
                font: 0,
                style: 0,
            },
            StyleRun {
                range: huge..huge + 3,
                font: 1,
                style: 0,
            },
        ]
    };
    let groups = laid_out("a\nbbb", &runs(2), &fonts, &width(5.0))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 1), (3, 1), (4, 1)]);
    let groups = laid_out("abbb", &runs(1), &fonts, &width(5.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 1), (2, 1), (3, 1)]);
    Ok(())
}

#[test]
fn a_soft_hyphen_after_a_line_measured_across_glyphs_that_cannot_join_hangs_on_it()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("{}\u{AD}{}", "a".repeat(33), "a".repeat(40));
    let fonts = [TestFont::new(&[("a", 100), ("\u{2010}", 500)])
        .table(*b"GPOS", kerning(1, 1, -10))
        .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(30.0))?;
    assert_eq!(line_ranges(&groups), [(0, 34), (34, 33), (67, 7)]);
    Ok(())
}

#[test]
fn a_line_that_its_start_window_measures_too_wide_fits_by_its_own_glyphs()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("z{}", "f".repeat(67));
    let fonts = [TestFont::new(&[("z", 500), ("f", 500), ("", 900)])
        .table(*b"GSUB", ligature(2, 2, 3))
        .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(154.0))?;
    assert_eq!(line_ranges(&groups), [(0, 34), (34, 34)]);
    Ok(())
}

#[test]
fn a_line_after_a_cut_fits_by_the_whole_texts_glyphs() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 100), ("z", 500), ("", 400)])
        .table(*b"GSUB", backtracking(1, 2, 3))
        .instance()?];
    let text = format!("z{}", "a".repeat(48));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(40.0))?;
    assert_eq!(
        line_ranges(&groups),
        [(0, 9), (9, 10), (19, 10), (29, 10), (39, 10)]
    );
    Ok(())
}

#[test]
fn an_estimate_with_glyphs_that_cannot_join_does_not_rule_out_a_line_that_fits()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("中", 100), ("文", 500), ("", 400)])
        .table(*b"GSUB", backtracking(1, 2, 3))
        .instance()?];
    let text = format!("文{}", "中".repeat(44));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(40.0))?;
    assert_eq!(line_ranges(&groups), [(0, 9), (9, 36)]);
    Ok(())
}

#[test]
fn directional_marks_at_the_end_of_a_line_hang() -> Result<(), Box<dyn std::error::Error>> {
    for mark in ["\u{200E}", "\u{200F}", "\u{61C}"] {
        let text = format!("a {mark}");
        let groups = laid_out(&text, &one_run(&text), &[latin_and_hebrew()?], &width(5.0))?;
        assert_eq!(line_ranges(&groups), [(0, 3)]);
    }
    Ok(())
}

#[test]
fn a_font_matrix_scales_line_metrics_by_the_size_of_d_and_transforms_ink()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [FontInstance {
        matrix: FontMatrix {
            a: 1.0,
            b: 0.0,
            c: 0.5,
            d: -2.0,
        },
        ..TestFont::new(&[("a", 500)]).ink(1, -100, 500).instance()?
    }];
    let groups = laid_out("a", &one_run("a"), &fonts, &ParagraphStyle::default())?;
    let line = groups[0].lines[0];
    assert_eq!(
        (line.height, line.baseline, line.ink_top, line.ink_bottom),
        (20.0, 16.0, 14.0, 26.0)
    );
    Ok(())
}

#[test]
fn a_font_matrix_scales_line_metrics_as_core_text_computes_them()
-> Result<(), Box<dyn std::error::Error>> {
    for (point_size, d, ascender, ascent) in [
        (15.0, 0.9, 1000, 14.0),
        (30.0, 1.05, 1000, 32.0),
        (12.0, 0.7, 1250, 11.0),
        (18.0, 0.75, 1000, 13.0),
    ] {
        let fonts = [FontInstance {
            point_size,
            matrix: FontMatrix {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d,
            },
            ..TestFont::new(&[("a", 500)])
                .line(ascender, 0, 0)
                .instance()?
        }];
        let groups = laid_out("a", &one_run("a"), &fonts, &ParagraphStyle::default())?;
        let line = groups[0].lines[0];
        assert_eq!((line.baseline, line.height), (ascent, ascent));
    }
    Ok(())
}

#[test]
fn line_metrics_round_what_core_text_computes_for_them() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = [FontInstance {
        point_size: 18.0,
        ..TestFont::new(&[("a", 500)]).line(750, -250, 0).instance()?
    }];
    let groups = laid_out("a", &one_run("a"), &fonts, &ParagraphStyle::default())?;
    let line = groups[0].lines[0];
    assert_eq!((line.baseline, line.height), (13.0, 18.0));
    Ok(())
}

#[test]
fn a_soft_hyphen_alone_on_a_line_draws_a_hyphen_when_it_fits()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "\u{AD}aaa";
    let fonts = [TestFont::new(&[("a", 500), ("\u{2010}", 500)]).instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(6.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 1), (2, 1), (3, 1)]);
    assert_eq!(line_glyphs(&groups)[0], [2]);
    let groups = laid_out(text, &one_run(text), &fonts, &width(4.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 1), (2, 1), (3, 1)]);
    assert_eq!(line_glyphs(&groups)[0], [0_u16; 0]);
    Ok(())
}

#[test]
fn a_glyph_drawn_from_an_svg_document_covers_the_bounding_box_of_its_font()
-> Result<(), Box<dyn std::error::Error>> {
    let document = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    let fonts = [TestFont::new(&[("a", 500), ("b", 500)])
        .ink(2, 0, 500)
        .table(*b"SVG ", svg(1, document))
        .instance()?];
    let groups = laid_out("a", &one_run("a"), &fonts, &ParagraphStyle::default())?;
    let line = groups[0].lines[0];
    assert_eq!((line.ink_top, line.ink_bottom), (0.0, 10.0));
    Ok(())
}

#[test]
fn a_line_grows_so_that_its_ink_stays_below_the_ink_of_the_lines_before_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("b", 500)])
        .ink(1, -900, 500)
        .ink(2, 0, 1600)
        .instance()?];
    let text = "a\nb";
    let groups = laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default())?;
    let lines: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| {
            (
                line.top,
                line.height,
                line.baseline,
                line.ink_top,
                line.ink_bottom,
            )
        })
        .collect();
    assert_eq!(
        lines,
        [(0.0, 10.0, 8.0, 3.0, 17.0), (10.0, 25.0, 33.0, 17.0, 33.0)]
    );
    let fonts = [TestFont::new(&[("a", 500), ("b", 500)])
        .line(800, -200, 20)
        .ink(1, -200, 800)
        .ink(2, -220, 1400)
        .instance()?];
    let text = "a\nb\nb\nb";
    let groups = laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default())?;
    let baselines: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| line.baseline)
        .collect();
    assert_eq!(baselines, [8.0, 24.2, 40.4, 56.6]);
    Ok(())
}

#[test]
fn rounding_grows_no_line_by_a_point_more_where_its_ink_meets_the_ink_before_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)]).ink(1, -220, 1400).instance()?];
    let style = ParagraphStyle {
        line_spacing: 2.2,
        ..ParagraphStyle::default()
    };
    let text = "a\na\na\na";
    let groups = laid_out(text, &one_run(text), &fonts, &style)?;
    let baselines: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| line.baseline)
        .collect();
    assert_eq!(baselines, [8.0, 24.2, 40.4, 56.6]);
    Ok(())
}

#[test]
fn text_after_a_line_feed_leaves_the_lines_before_it_in_place()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)])
        .table(*b"GPOS", kerning(1, 1, -50))
        .instance()?];
    let text = format!("{}\n", "a".repeat(100));
    let before = line_ranges(&laid_out(&text, &one_run(&text), &fonts, &width(380.0))?);
    let longer = format!("{text}\n");
    let after = line_ranges(&laid_out(
        &longer,
        &one_run(&longer),
        &fonts,
        &width(380.0),
    )?);
    let kept = before.len() - 1;
    assert_eq!(after[..kept], before[..kept]);
    Ok(())
}

#[test]
fn a_glyph_drawn_from_a_bitmap_covers_the_ascent_and_descent_of_its_font()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)])
        .line(800, -250, 0)
        .ink(1, 0, 800)
        .table(*b"sbix", sbix(1, 2, PNG))
        .instance()?];
    let groups = laid_out("a", &one_run("a"), &fonts, &ParagraphStyle::default())?;
    let line = groups[0].lines[0];
    assert_eq!(
        (line.baseline, line.ink_top, line.ink_bottom),
        (8.0, 0.0, 10.5)
    );
    Ok(())
}

#[test]
fn an_instance_that_enlarges_small_emoji_draws_images_larger_and_every_glyph_lower()
-> Result<(), Box<dyn std::error::Error>> {
    let emoji = TestFont::new(&[("a", 960), ("b", 960)])
        .line(800, -100, 0)
        .ink(2, 0, 800)
        .table(*b"sbix", sbix(1, 3, PNG_EM))
        .instance()?;
    let fonts = [FontInstance {
        enlarges_small_emoji: true,
        ..emoji
    }];
    let line = |text: &str| -> Result<_, Box<dyn std::error::Error>> {
        let line = laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default())?[0].lines[0];
        Ok((line.baseline, line.ink_top, line.ink_bottom, line.right))
    };
    assert_eq!(line("a")?, (8.0, -2.0, 10.5, 12.0));
    assert_eq!(line("b")?, (8.0, 2.5, 10.5, 12.0));
    Ok(())
}

#[test]
fn a_glyph_drawn_from_a_bitmap_keeps_its_ink_under_a_font_matrix()
-> Result<(), Box<dyn std::error::Error>> {
    for (d, expected) in [(2.0, (16.0, 8.0, 18.5)), (0.5, (4.0, -4.0, 6.5))] {
        let fonts = [FontInstance {
            matrix: FontMatrix {
                d,
                ..FontMatrix::IDENTITY
            },
            ..TestFont::new(&[("a", 500)])
                .line(800, -250, 0)
                .ink(1, 0, 800)
                .table(*b"sbix", sbix(1, 2, PNG))
                .instance()?
        }];
        let groups = laid_out("a", &one_run("a"), &fonts, &ParagraphStyle::default())?;
        let line = groups[0].lines[0];
        assert_eq!(
            (line.baseline, line.ink_top, line.ink_bottom),
            expected,
            "{d}"
        );
    }
    Ok(())
}

#[test]
fn a_glyph_whose_image_core_text_cannot_draw_takes_the_ink_of_its_outline()
-> Result<(), Box<dyn std::error::Error>> {
    let font = || {
        TestFont::new(&[("a", 500)])
            .line(800, -250, 0)
            .ink(1, -600, 1100)
    };
    let header_only = &PNG[..33];
    let laid_out_in = |font: TestFont| -> Result<_, Box<dyn std::error::Error>> {
        let groups = laid_out(
            "a",
            &one_run("a"),
            &[font.instance()?],
            &ParagraphStyle::default(),
        )?;
        let line = groups[0].lines[0];
        Ok((line.baseline, line.ink_top, line.ink_bottom))
    };
    assert_eq!(
        laid_out_in(font().table(*b"sbix", sbix(1, 2, header_only)))?,
        laid_out_in(font())?
    );
    Ok(())
}

#[test]
fn a_mark_whose_image_core_text_cannot_draw_sits_where_its_outline_puts_it()
-> Result<(), Box<dyn std::error::Error>> {
    let font = || {
        TestFont::new(&[("a", 500), ("b", 500), ("\u{301}", 0)])
            .ink(1, 0, 500)
            .ink(3, 500, 1100)
    };
    let text = "b\na\u{301}";
    let header_only = &PNG[..33];
    let lines = |font: TestFont| -> Result<Vec<_>, Box<dyn std::error::Error>> {
        let groups = laid_out(
            text,
            &one_run(text),
            &[font.instance()?],
            &ParagraphStyle::default(),
        )?;
        Ok(groups
            .iter()
            .flat_map(|group| group.lines.iter())
            .map(|line| (line.baseline, line.ink_top, line.ink_bottom))
            .collect())
    };
    assert_eq!(
        lines(font().table(*b"sbix", sbix(3, 4, header_only)))?,
        lines(font())?
    );
    Ok(())
}

#[test]
fn a_leading_mark_whose_image_core_text_cannot_draw_moves_by_its_outline()
-> Result<(), Box<dyn std::error::Error>> {
    let font = || TestFont::new(&[("\u{301}", 0), ("a", 500)]).outline(1, (-300, -100), (500, 700));
    let header_only = &PNG[..33];
    assert_eq!(
        placements(
            "\u{301}a",
            &[font().table(*b"sbix", sbix(1, 3, header_only)).instance()?]
        )?,
        placements("\u{301}a", &[font().instance()?])?
    );
    Ok(())
}

#[test]
fn words_that_fit_stay_whole_however_many_lines_come_before_them()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a ", 500)])
        .table(*b"GPOS", kerning(1, 1, -50))
        .instance()?];
    let word = format!("{} ", "a".repeat(40));
    let text = word.repeat(30);
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(190.0))?;
    let expected: Vec<_> = (0..30).map(|line| (line * 41, 41)).collect();
    assert_eq!(line_ranges(&groups), expected);
    Ok(())
}

#[test]
fn a_line_broken_right_after_a_soft_hyphen_inside_a_word_draws_the_hyphen_that_fits()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "\u{5D0}\u{5D1}\u{AD}\u{5D2}\u{5D3}";
    let fonts = [
        TestFont::new(&[("\u{5D0}\u{5D1}\u{5D2}\u{5D3}", 500), ("\u{2010}", 300)]).instance()?,
    ];
    let groups = laid_out(text, &one_run(text), &fonts, &width(13.0))?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 2)]);
    let line = groups[0].lines[0];
    assert_eq!(line.right - line.left, 13.0);
    Ok(())
}

#[test]
fn a_control_character_that_draws_a_glyph_counts_toward_the_content()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("\u{1B}", 500)]).instance()?];
    let groups = laid_out("a\u{1B}", &one_run("a\u{1B}"), &fonts, &width(100.0))?;
    let line = groups[0].lines[0];
    assert_eq!((line.left, line.right), (0.0, 10.0));
    Ok(())
}

#[test]
fn lines_whose_ink_only_touches_keep_the_same_height() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = [FontInstance {
        point_size: 17.0,
        ..TestFont::new(&[("a", 500)]).ink(1, -200, 800).instance()?
    }];
    let text = "a\na\na";
    let groups = laid_out(text, &one_run(text), &fonts, &ParagraphStyle::default())?;
    let heights: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| line.height)
        .collect();
    assert_eq!(heights, [17.0, 17.0, 17.0]);
    Ok(())
}

#[test]
fn a_glyph_with_a_negative_advance_can_make_a_later_line_end_fit()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("a", 500), ("x", 10), (" ", 100), ("b", 100), ("c", 100)])
            .table(*b"GPOS", kerning(4, 5, -500))
            .instance()?,
    ];
    let text = format!("aa{} bc", "x".repeat(15));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(9.8))?;
    assert_eq!(line_ranges(&groups), [(0, 20)]);
    Ok(())
}

#[test]
fn a_noncharacter_that_draws_a_glyph_counts_toward_the_content()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), ("\u{FFFF}", 500)]).instance()?];
    let groups = laid_out("a\u{FFFF}", &one_run("a\u{FFFF}"), &fonts, &width(100.0))?;
    let line = groups[0].lines[0];
    assert_eq!((line.left, line.right), (0.0, 10.0));
    Ok(())
}

#[test]
fn a_line_shaped_again_as_a_whole_measures_exactly_however_long_the_text()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)])
        .table(*b"GPOS", kerning(1, 1, -50))
        .instance()?];
    let text = "a".repeat(2_000);
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(90.5))?;
    let ranges = line_ranges(&groups);
    assert!(ranges.iter().all(|&(_, length)| length == 20), "{ranges:?}");
    Ok(())
}

#[test]
fn a_glyph_that_only_shaping_a_line_again_makes_negative_can_make_it_fit()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("a", 500),
        ("x", 10),
        (" ", 100),
        ("b", 100),
        ("-", 100),
        ("c", 100),
        ("", 100),
    ])
    .table(*b"GSUB", ligature(5, 6, 7))
    .table(*b"GPOS", kerning(4, 5, -500))
    .instance()?];
    let text = format!("aa{} b-c c\n", "x".repeat(15));
    for text in [text.clone(), format!("{text}b-")] {
        let groups = laid_out(&text, &one_run(&text), &fonts, &width(9.8))?;
        assert_eq!(line_ranges(&groups)[0], (0, 20));
    }
    Ok(())
}

#[test]
fn content_edges_stay_the_same_where_style_runs_split_glyphs_with_negative_advances()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("a", 500), (" ", 100), ("b", 100), ("c", 100)])
            .table(*b"GPOS", kerning(3, 4, -500))
            .instance()?,
    ];
    let split = [
        StyleRun {
            range: 0..2,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 2..4,
            font: 0,
            style: 1,
        },
    ];
    for runs in [one_run("a bc"), split.to_vec()] {
        let groups = laid_out("a bc", &runs, &fonts, &width(5.0))?;
        let line = groups[0].lines[0];
        assert_eq!((line.left, line.right), (0.0, 3.0));
    }
    Ok(())
}

#[test]
fn a_line_breaks_when_negative_advances_make_its_content_span_wider_than_the_width()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 100), ("b", 100)])
        .table(*b"GPOS", kerning(1, 2, -500))
        .instance()?];
    let groups = laid_out("ab", &one_run("ab"), &fonts, &width(2.0))?;
    assert_eq!(line_ranges(&groups), [(0, 1), (1, 1)]);
    Ok(())
}

#[test]
fn adjacent_style_runs_with_the_same_font_and_style_shape_as_one()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("A", 500), ("V", 500)])
        .table(*b"GPOS", kerning(1, 2, -200))
        .instance()?];
    let split = [
        StyleRun {
            range: 0..1,
            font: 0,
            style: 0,
        },
        StyleRun {
            range: 1..2,
            font: 0,
            style: 0,
        },
    ];
    for runs in [one_run("AV"), split.to_vec()] {
        let groups = laid_out("AV", &runs, &fonts, &width(8.0))?;
        assert_eq!(line_ranges(&groups), [(0, 2)]);
    }
    Ok(())
}

#[test]
fn each_part_of_a_continued_line_spans_its_own_content_when_advances_are_negative()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 100), ("b", 100)])
        .table(*b"GPOS", kerning(1, 2, -500))
        .instance()?];
    let text = "ab".repeat(2_049);
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(7_000.0))?;
    let edges: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| (line.left, line.right))
        .collect();
    assert_eq!(edges, [(3.0, 6_147.0), (0.0, 3.0)]);
    let fonts = [TestFont::new(&[("a", 100), ("b", 100), ("c", 100)])
        .table(*b"GPOS", kerning(2, 3, -500))
        .instance()?];
    let text = format!("{}bc", "a".repeat(4_096));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(5_000.0))?;
    let edges: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.lines)
        .map(|line| (line.left, line.right))
        .collect();
    assert_eq!(edges, [(0.0, 4_096.0), (4_093.0, 4_096.0)]);
    Ok(())
}

#[test]
fn whitespace_after_a_word_wider_than_the_line_hangs_on_its_line()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 1000), (" \u{A0}", 300), ("b", 500)]).instance()?];
    let text = "a \u{A0}\nb";
    let groups = laid_out(text, &one_run(text), &fonts, &width(8.0))?;
    assert_eq!(line_ranges(&groups), [(0, 4), (4, 1)]);
    Ok(())
}

#[test]
fn words_that_fit_stay_whole_after_a_word_much_longer_than_a_line()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a ", 500)])
        .table(*b"GPOS", kerning(1, 1, -50))
        .instance()?];
    let word = format!("{} ", "a".repeat(40));
    let text = format!("{} {}", "a".repeat(3_300), word.repeat(5));
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(190.0))?;
    let ranges = line_ranges(&groups);
    let expected: Vec<_> = (0..5).map(|line| (3_301 + line * 41, 41)).collect();
    assert_eq!(ranges[ranges.len() - 5..], expected);
    Ok(())
}

#[test]
fn whitespace_after_a_soft_hyphen_that_draws_nothing_hangs_on_its_line()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 1000), ("\u{A0}", 300)]).instance()?];
    let text = "a\u{AD}\u{A0}";
    let groups = laid_out(text, &one_run(text), &fonts, &width(8.0))?;
    assert_eq!(line_ranges(&groups), [(0, 3)]);
    Ok(())
}

/// A glyph run's font and text, as its start and length in UTF-16 code units.
type GlyphRun = (u16, u32, u16);

/// A fallback provider that picks the font listed for each grapheme cluster and gives a fixed
/// cascade list, and records the clusters it was asked about.
struct Provider {
    fonts: Vec<FontInstance>,
    /// Fonts that join `fonts` when the provider refreshes them, as those that a call during
    /// another layout added join a provider that took its fonts earlier.
    late: Vec<FontInstance>,
    /// A cache and another provider that lays the cluster out with it when this provider is first
    /// asked about one, before this provider answers.
    racing: Option<(Arc<FallbackCache>, Box<Provider>)>,
    picks: Vec<(&'static str, u16)>,
    cascade: Vec<u16>,
    asked: Vec<(u16, Option<String>, String)>,
    cascade_calls: usize,
}

impl Provider {
    fn new(fonts: Vec<FontInstance>, picks: &[(&'static str, u16)], cascade: &[u16]) -> Self {
        Self {
            fonts,
            late: Vec::new(),
            racing: None,
            picks: picks.to_vec(),
            cascade: cascade.to_vec(),
            asked: Vec::new(),
            cascade_calls: 0,
        }
    }

    /// Lays out `text` in runs of `(length in bytes, base font)` with a fresh cache, and returns
    /// its glyph runs.
    fn runs(
        &mut self,
        text: &str,
        runs: &[(u32, u16)],
    ) -> Result<Vec<GlyphRun>, Box<dyn std::error::Error>> {
        self.runs_with(
            text,
            runs,
            &FallbackCache::new(),
            &ParagraphStyle::default(),
        )
    }

    fn runs_with(
        &mut self,
        text: &str,
        runs: &[(u32, u16)],
        cache: &FallbackCache,
        style: &ParagraphStyle,
    ) -> Result<Vec<GlyphRun>, Box<dyn std::error::Error>> {
        let mut start = 0;
        let runs: Vec<StyleRun> = runs
            .iter()
            .map(|&(length, font)| {
                start += length;
                StyleRun {
                    range: start - length..start,
                    font,
                    style: 0,
                }
            })
            .collect();
        let mut groups = Vec::new();
        Typesetter::new().lay_out_with_fallback(
            text,
            &runs,
            &[],
            self,
            cache,
            style,
            &mut groups,
        )?;
        Ok(groups
            .iter()
            .flat_map(|group| &group.runs)
            .map(|run| (run.font, run.text_start, run.text_length))
            .collect())
    }
}

impl FallbackProvider for Provider {
    fn fonts(&self) -> &[FontInstance] {
        &self.fonts
    }

    fn refresh_fonts(&mut self) {
        self.fonts.append(&mut self.late);
    }

    fn fallback_font(&mut self, base: u16, language: Option<&str>, cluster: &str) -> Option<u16> {
        if let Some((cache, mut other)) = self.racing.take() {
            let length = u32::try_from(cluster.len()).unwrap_or(u32::MAX);
            let style = ParagraphStyle::default();
            assert!(
                other
                    .runs_with(cluster, &[(length, base)], &cache, &style)
                    .is_ok()
            );
        }
        self.asked
            .push((base, language.map(str::to_owned), cluster.to_owned()));
        self.picks
            .iter()
            .find(|(picked, _)| *picked == cluster)
            .map(|&(_, font)| font)
    }

    fn cascade_font(&mut self, _: u16, _: Option<&str>, position: usize) -> Option<u16> {
        self.cascade_calls += 1;
        self.cascade.get(position).copied()
    }
}

/// Returns a base font for "ab " and its bold, with a font for 가 and 漢 and one for 漢 and 字,
/// whose line rises 14 points above the baseline.
fn fallback_fonts() -> Result<Vec<FontInstance>, font::Error> {
    Ok(vec![
        TestFont::new(&[("ab", 500), (" ", 500)]).instance()?,
        TestFont::new(&[("가", 1000), ("漢", 1000)]).instance()?,
        TestFont::new(&[("漢字", 1000)])
            .line(1400, -200, 0)
            .instance()?,
        TestFont::new(&[("ab", 600), (" ", 600)]).instance()?,
    ])
}

#[test]
fn a_cluster_keeps_the_fallback_font_before_it_only_when_that_font_covers_it_and_the_runs_share_a_font()
-> Result<(), Box<dyn std::error::Error>> {
    let picks = [("가", 1), ("漢", 2), ("字", 2)];
    let mut provider = Provider::new(fallback_fonts()?, &picks, &[]);
    assert_eq!(provider.runs("a 漢字", &[(8, 0)])?, [(0, 0, 2), (2, 2, 2)]);
    assert_eq!(provider.runs("가漢", &[(6, 0)])?, [(1, 0, 1), (1, 1, 1)]);
    assert_eq!(
        provider.runs("가漢", &[(3, 0), (3, 3)])?,
        [(1, 0, 1), (2, 1, 1)]
    );
    let asked: Vec<_> = provider
        .asked
        .iter()
        .map(|(base, _, cluster)| (*base, cluster.as_str()))
        .collect();
    assert_eq!(asked, [(0, "漢"), (0, "가"), (0, "가"), (3, "漢")]);
    Ok(())
}

#[test]
fn a_line_box_takes_the_metrics_of_the_fallback_fonts_on_its_line()
-> Result<(), Box<dyn std::error::Error>> {
    let mut provider = Provider::new(fallback_fonts()?, &[("漢", 2)], &[]);
    let runs = [StyleRun {
        range: 0..6,
        font: 0,
        style: 0,
    }];
    let mut groups = Vec::new();
    Typesetter::new().lay_out_with_fallback(
        "ab\n漢",
        &runs,
        &[],
        &mut provider,
        &FallbackCache::new(),
        &ParagraphStyle::default(),
        &mut groups,
    )?;
    let boxes: Vec<_> = groups[0]
        .lines
        .iter()
        .map(|line| (line.height, line.baseline))
        .collect();
    assert_eq!(boxes, [(10.0, 8.0), (16.0, 24.0)]);
    Ok(())
}

#[test]
fn a_font_that_covers_only_the_start_of_a_cluster_gives_way_to_the_first_cascade_font_that_covers_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a", 500)]).instance()?,
        TestFont::new(&[("中", 1000)]).instance()?,
        TestFont::new(&[("\u{301}", 0)]).instance()?,
        TestFont::new(&[("中", 1000), ("\u{301}", 0)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("中\u{301}", 1)], &[2, 9, 3, 1]);
    assert_eq!(provider.runs("中\u{301}", &[(5, 0)])?, [(3, 0, 2)]);
    assert_eq!(provider.cascade_calls, 3);
    provider.cascade = vec![2];
    assert_eq!(provider.runs("中\u{301}", &[(5, 0)])?, [(1, 0, 2)]);
    Ok(())
}

#[test]
fn a_mark_after_a_tab_takes_its_own_fallback_font() -> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("ab", 500)]).instance()?,
        TestFont::new(&[("\t", 250)]).instance()?,
        TestFont::new(&[("\u{301}", 0)]).instance()?,
    ];
    let picks = [("\t\u{301}", 1), ("\t", 1), ("\u{301}", 2)];
    let mut provider = Provider::new(fonts, &picks, &[]);
    assert_eq!(
        provider.runs("a\t\u{301}b", &[(5, 0)])?,
        [(0, 0, 1), (1, 1, 1), (2, 2, 1), (0, 3, 1)]
    );
    Ok(())
}

#[test]
fn a_cluster_that_no_font_can_show_keeps_the_missing_glyph_of_its_run_font()
-> Result<(), Box<dyn std::error::Error>> {
    let mut provider = Provider::new(fallback_fonts()?, &[], &[]);
    let runs = [StyleRun {
        range: 0..4,
        font: 0,
        style: 0,
    }];
    let mut groups = Vec::new();
    Typesetter::new().lay_out_with_fallback(
        "a字",
        &runs,
        &[],
        &mut provider,
        &FallbackCache::new(),
        &ParagraphStyle::default(),
        &mut groups,
    )?;
    assert_eq!(line_glyphs(&groups), [[1, 0]]);
    assert_eq!(groups[0].runs[0].font, 0);
    Ok(())
}

#[test]
fn the_font_for_a_cluster_on_its_own_is_cached_for_its_run_font_and_language()
-> Result<(), Box<dyn std::error::Error>> {
    let mut provider = Provider::new(fallback_fonts()?, &[("漢", 2)], &[]);
    let cache = FallbackCache::new();
    let japanese = ParagraphStyle {
        language: Some("ja"),
        ..ParagraphStyle::default()
    };
    for style in [&japanese, &japanese, &ParagraphStyle::default()] {
        assert_eq!(
            provider.runs_with("a漢", &[(4, 0)], &cache, style)?,
            [(0, 0, 1), (2, 1, 1)]
        );
    }
    provider.runs_with("a漢", &[(1, 0), (3, 3)], &cache, &japanese)?;
    assert_eq!(
        provider.asked,
        [
            (0, Some("ja".to_owned()), "漢".to_owned()),
            (0, None, "漢".to_owned()),
            (3, Some("ja".to_owned()), "漢".to_owned()),
        ]
    );
    Ok(())
}

#[test]
fn a_cached_font_that_the_provider_does_not_hold_yet_is_taken_once_it_refreshes_its_fonts()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = || -> Result<Vec<FontInstance>, font::Error> {
        Ok(vec![
            TestFont::new(&[("a", 500)]).instance()?,
            TestFont::new(&[("Ω", 600)]).instance()?,
        ])
    };
    let cache = FallbackCache::new();
    let style = ParagraphStyle::default();
    let mut first = Provider::new(fonts()?, &[("Ω", 1)], &[]);
    assert_eq!(
        first.runs_with("aΩ", &[(3, 0)], &cache, &style)?,
        [(0, 0, 1), (1, 1, 1)]
    );
    let mut lagging = Provider::new(fonts()?, &[("Ω", 1)], &[]);
    lagging.late = lagging.fonts.split_off(1);
    assert_eq!(
        lagging.runs_with("aΩ", &[(3, 0)], &cache, &style)?,
        [(0, 0, 1), (1, 1, 1)]
    );
    assert_eq!(lagging.asked.len(), 0);
    Ok(())
}

#[test]
fn a_layout_takes_the_font_that_another_layout_kept_first_for_the_same_cluster()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = || -> Result<Vec<FontInstance>, font::Error> {
        Ok(vec![
            TestFont::new(&[("a", 500)]).instance()?,
            TestFont::new(&[("Ω", 600)]).instance()?,
            TestFont::new(&[("Ω", 700)]).instance()?,
        ])
    };
    let cache = Arc::new(FallbackCache::new());
    let mut provider = Provider::new(fonts()?, &[("Ω", 1)], &[]);
    provider.late = provider.fonts.split_off(2);
    let other = Provider::new(fonts()?, &[("Ω", 2)], &[]);
    provider.racing = Some((Arc::clone(&cache), Box::new(other)));
    assert_eq!(
        provider.runs_with("aΩ", &[(3, 0)], &cache, &ParagraphStyle::default())?,
        [(0, 0, 1), (2, 1, 1)]
    );
    Ok(())
}

#[test]
fn a_cluster_keeps_the_fallback_font_before_it_unless_that_cluster_ends_with_a_variation_selector()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a", 500)]).instance()?,
        TestFont::new(&[("😀❤✉", 1000)])
            .table(*b"COLR", color_layers(1))
            .instance()?,
        TestFont::new(&[("❤✉", 800)]).instance()?,
    ];
    let picks = [
        ("😀", 1),
        ("❤\u{FE0F}", 1),
        ("❤", 2),
        ("✉\u{FE0E}", 2),
        ("✉", 1),
    ];
    let mut provider = Provider::new(fonts, &picks, &[]);
    assert_eq!(provider.runs("😀❤", &[(7, 0)])?, [(1, 0, 3)]);
    assert_eq!(
        provider.runs("❤\u{FE0F}❤", &[(9, 0)])?,
        [(1, 0, 2), (2, 2, 1)]
    );
    assert_eq!(
        provider.runs("✉\u{FE0E}✉", &[(9, 0)])?,
        [(2, 0, 2), (1, 2, 1)]
    );
    Ok(())
}

#[test]
fn an_emoji_sequence_with_u_fe0f_after_a_later_character_asks_for_emoji_presentation()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a🏋♀\u{FE0F}", 500)]).instance()?,
        TestFont::new(&[("🏋♀", 1000)])
            .table(*b"COLR", color_layers(1))
            .instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("🏋\u{200D}♀\u{FE0F}", 1)], &[]);
    assert_eq!(
        provider.runs("🏋\u{200D}♀\u{FE0F}", &[(13, 0)])?,
        [(1, 0, 5)]
    );
    Ok(())
}

#[test]
fn a_cluster_that_keeps_a_refit_font_and_then_shapes_to_the_missing_glyph_takes_its_own_font()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a😀", 500)]).instance()?,
        TestFont::new(&[("😀กำ", 1000)])
            .table(*b"COLR", color_layers(1))
            .instance()?,
        TestFont::new(&[("กำ\u{E4D}\u{E32}", 600)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("😀", 1), ("กำ", 2)], &[]);
    assert_eq!(provider.runs("😀กำ", &[(10, 0)])?, [(1, 0, 2), (2, 2, 2)]);
    Ok(())
}

#[test]
fn a_cluster_longer_than_64_bytes_is_looked_up_each_time_instead_of_cached()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = || -> Result<Vec<FontInstance>, font::Error> {
        Ok(vec![
            TestFont::new(&[("a", 500)]).instance()?,
            TestFont::new(&[("a\u{301}", 500)]).instance()?,
        ])
    };
    let cache = FallbackCache::new();
    let style = ParagraphStyle::default();
    for (marks, asked) in [(31, 1), (32, 2)] {
        let text = format!("a{}", "\u{301}".repeat(marks));
        let length = u32::try_from(text.len())?;
        let mut provider = Provider::new(fonts()?, &[], &[1]);
        for _ in 0..2 {
            provider.runs_with(&text, &[(length, 0)], &cache, &style)?;
        }
        assert_eq!(provider.asked.len(), asked, "{marks} marks");
    }
    Ok(())
}

#[test]
fn layout_with_fallback_takes_time_linear_in_the_length_of_the_text_whose_fonts_it_fixes()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = || -> Result<Vec<FontInstance>, font::Error> {
        Ok(vec![
            TestFont::new(&[("😀", 500)]).instance()?,
            TestFont::new(&[("😎😀", 1000), ("x😁", 500)])
                .table(*b"COLR", color_layers(1))
                .instance()?,
            TestFont::new(&[("😁", 1000), ("y😎", 500)])
                .table(*b"COLR", color_layers(1))
                .instance()?,
            TestFont::new(&[("😁😎", 1000), ("xy", 500)])
                .table(*b"COLR", color_layers(1))
                .instance()?,
        ])
    };
    let picks = [("😀", 1), ("😎", 1), ("😁", 2), ("x", 3), ("y", 3)];
    let style = ParagraphStyle::default();
    let lay_out = |provider: &mut Provider,
                   cache: &FallbackCache,
                   text: &str|
     -> Result<Duration, Box<dyn std::error::Error>> {
        let length = u32::try_from(text.len())?;
        let start = thread_time();
        provider.runs_with(text, &[(length, 0)], cache, &style)?;
        Ok(thread_time().saturating_sub(start))
    };
    let text = |count: usize| format!("😀{}", "x😁y😎".repeat(count));
    let (small_text, large_text) = (text(50), text(500));
    let (small_cache, large_cache) = (FallbackCache::new(), FallbackCache::new());
    let mut small_provider = Provider::new(fonts()?, &picks, &[]);
    let mut large_provider = Provider::new(fonts()?, &picks, &[]);
    let (mut small, mut large) = (Duration::MAX, Duration::MAX);
    for _ in 0..3 {
        small = small.min(lay_out(&mut small_provider, &small_cache, &small_text)?);
        large = large.min(lay_out(&mut large_provider, &large_cache, &large_text)?);
    }
    assert!(
        large < small * 30,
        "50 took {small:?} and 500 took {large:?}"
    );
    Ok(())
}

#[test]
fn a_cluster_whose_first_character_its_run_font_shows_does_not_keep_the_fallback_font_before_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("e", 500)]).instance()?,
        TestFont::new(&[("あe\u{332}", 1000)]).instance()?,
        TestFont::new(&[("e\u{332}", 600)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("あ", 1), ("e\u{332}", 2)], &[]);
    assert_eq!(
        provider.runs("あe\u{332}", &[(6, 0)])?,
        [(1, 0, 1), (2, 1, 2)]
    );
    Ok(())
}

#[test]
fn a_run_font_whose_point_size_cannot_be_laid_out_fails_the_layout_whatever_font_the_text_takes()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        FontInstance {
            point_size: f32::NAN,
            ..TestFont::new(&[("a", 500)]).instance()?
        },
        TestFont::new(&[("漢", 1000)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("漢", 1)], &[]);
    let runs = [StyleRun {
        range: 0..3,
        font: 0,
        style: 0,
    }];
    let laid_out = Typesetter::new().lay_out_with_fallback(
        "漢",
        &runs,
        &[],
        &mut provider,
        &FallbackCache::new(),
        &ParagraphStyle::default(),
        &mut Vec::new(),
    );
    assert_eq!(laid_out, Err(Error::InvalidPointSize));
    Ok(())
}

#[test]
fn a_last_resort_run_font_lets_a_cluster_keep_the_fallback_font_before_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("가漢", 1000)]).last_resort().instance()?,
        TestFont::new(&[("가漢", 1000)]).instance()?,
        TestFont::new(&[("漢", 1000)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("가", 1), ("漢", 2)], &[]);
    assert_eq!(provider.runs("가漢", &[(6, 0)])?, [(1, 0, 1), (1, 1, 1)]);
    Ok(())
}

#[test]
fn a_cluster_does_not_keep_a_font_whose_character_set_leaves_it_out()
-> Result<(), Box<dyn std::error::Error>> {
    let mut limited = TestFont::new(&[("漢㊗", 1000)]).instance()?;
    limited.font = limited
        .font
        .with_character_set(&[0x20..=0x7E, 0x4E00..=0x9FFF]);
    let fonts = vec![
        TestFont::new(&[("a", 500)]).instance()?,
        limited,
        TestFont::new(&[("㊗", 1000)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("漢", 1), ("㊗", 2)], &[]);
    assert_eq!(provider.runs("漢㊗", &[(6, 0)])?, [(1, 0, 1), (2, 1, 1)]);
    Ok(())
}

#[test]
fn a_last_resort_font_shows_only_the_cluster_that_the_provider_picked_it_for()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a", 500)]).instance()?,
        TestFont::new(&[("\u{E000}你", 1000)])
            .last_resort()
            .instance()?,
        TestFont::new(&[("你", 1000)]).instance()?,
        TestFont::new(&[("\u{E000}", 500)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("\u{E000}", 1), ("你", 2)], &[3]);
    assert_eq!(
        provider.runs("\u{E000}你", &[(6, 0)])?,
        [(1, 0, 1), (2, 1, 1)]
    );
    Ok(())
}

#[test]
fn a_run_font_without_a_glyph_for_a_variation_selector_gives_way_to_the_font_for_the_cluster()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a☺", 500)]).instance()?,
        TestFont::new(&[("☺", 600)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("☺\u{FE0E}", 1)], &[]);
    assert_eq!(provider.runs("☺", &[(3, 0)])?, [(0, 0, 1)]);
    assert_eq!(provider.runs("☺\u{FE0E}", &[(6, 0)])?, [(1, 0, 2)]);
    Ok(())
}

#[test]
fn a_cluster_with_a_variation_selector_does_not_keep_the_fallback_font_before_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a", 500)]).instance()?,
        TestFont::new(&[("🂡⚙\u{FE0E}", 1000)]).instance()?,
        TestFont::new(&[("⚙", 600)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("🂡", 1), ("⚙\u{FE0E}", 2)], &[]);
    assert_eq!(
        provider.runs("🂡⚙\u{FE0E}", &[(10, 0)])?,
        [(1, 0, 2), (2, 2, 2)]
    );
    Ok(())
}

#[test]
fn a_cluster_with_a_variation_selector_takes_the_first_cascade_font_with_a_record_for_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a", 500)]).instance()?,
        TestFont::new(&[("a辻", 1000)]).instance()?,
        TestFont::new(&[("a辻", 1000)])
            .selector_records(&['\u{FE00}', '\u{E0100}'])
            .instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("辻\u{E0100}", 1)], &[1, 2]);
    assert_eq!(provider.runs("辻\u{E0100}", &[(7, 0)])?, [(2, 0, 3)]);
    assert_eq!(provider.runs("a\u{FE00}", &[(4, 0)])?, [(2, 0, 2)]);
    assert_eq!(provider.runs("辻\u{FE0E}", &[(6, 0)])?, [(1, 0, 2)]);
    Ok(())
}

#[test]
fn a_run_font_with_a_record_for_a_variation_selector_keeps_its_cluster()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("辻", 1000)])
            .selector_records(&['\u{E0100}'])
            .instance()?,
        TestFont::new(&[("辻", 1000)])
            .selector_records(&['\u{E0100}'])
            .instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("辻\u{E0100}", 1)], &[1]);
    assert_eq!(provider.runs("辻\u{E0100}", &[(7, 0)])?, [(0, 0, 3)]);
    Ok(())
}

#[test]
fn a_cluster_with_a_variation_selector_that_no_font_has_a_record_for_keeps_its_run_font()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("辻", 1000)]).instance()?,
        TestFont::new(&[("辻", 1000)])
            .selector_records(&['\u{E0100}'])
            .instance()?,
        TestFont::new(&[("a", 500)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("辻\u{E01EF}", 1)], &[1]);
    assert_eq!(provider.runs("辻\u{E01EF}", &[(7, 0)])?, [(0, 0, 3)]);
    assert_eq!(provider.runs("辻\u{E01EF}", &[(7, 2)])?, [(1, 0, 3)]);
    Ok(())
}

#[test]
fn a_font_limited_to_a_character_set_holds_the_variation_selectors_of_that_set()
-> Result<(), Box<dyn std::error::Error>> {
    let mut holding = TestFont::new(&[("辻", 1000)]).instance()?;
    holding.font = holding
        .font
        .with_character_set(&[0x8FBB..=0x8FBB, 0xE0100..=0xE0100]);
    let mut leaving_out = TestFont::new(&[("辻", 1000)])
        .selector_records(&['\u{E0100}'])
        .instance()?;
    leaving_out.font = leaving_out
        .font
        .with_character_set(&[0x20..=0x7E, 0x8FBB..=0x8FBB]);
    let fonts = vec![
        holding,
        TestFont::new(&[("辻", 1000)])
            .selector_records(&['\u{E0100}'])
            .instance()?,
        leaving_out,
    ];
    let mut provider = Provider::new(fonts, &[("辻\u{E0100}", 1)], &[1]);
    assert_eq!(provider.runs("辻\u{E0100}", &[(7, 0)])?, [(0, 0, 3)]);
    assert_eq!(provider.runs("辻\u{E0100}", &[(7, 2)])?, [(1, 0, 3)]);
    Ok(())
}

#[test]
fn a_run_font_without_a_presentation_selector_of_a_cluster_does_not_keep_it_for_another_selector()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a", 500)]).instance()?,
        TestFont::new(&[("a", 500), ("\u{FE0E}", 0)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("a\u{FE0E}\u{FE00}", 1)], &[]);
    assert_eq!(provider.runs("a\u{FE0E}\u{FE00}", &[(7, 0)])?, [(1, 0, 3)]);
    Ok(())
}

#[test]
fn a_cascade_font_with_a_record_for_a_variation_selector_takes_its_cluster_without_its_presentation_selector()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a", 500), ("\u{FE0E}", 0)]).instance()?,
        TestFont::new(&[("a", 500), ("\u{FE0E}", 0)]).instance()?,
        TestFont::new(&[("a", 500)])
            .selector_records(&['\u{FE00}'])
            .instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("a\u{FE0E}\u{FE00}", 1)], &[2]);
    assert_eq!(provider.runs("a\u{FE0E}\u{FE00}", &[(7, 0)])?, [(2, 0, 3)]);
    Ok(())
}

#[test]
fn a_run_font_that_covers_a_cluster_with_its_variation_selectors_refits_it_as_any_other_cluster()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("\u{26AA}", 1000)])
            .selector_records(&['\u{FE00}'])
            .instance()?,
        TestFont::new(&[("\u{26AA}", 1000)])
            .selector_records(&['\u{FE00}'])
            .instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("\u{26AA}\u{FE00}", 0)], &[1]);
    assert_eq!(provider.runs("\u{26AA}\u{FE00}", &[(6, 0)])?, [(0, 0, 2)]);
    Ok(())
}

#[test]
fn a_variation_selector_that_starts_a_cluster_asks_the_provider_for_its_font()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a", 500)]).instance()?,
        TestFont::new(&[("a", 500)]).instance()?,
        TestFont::new(&[("\u{180B}", 600)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("\u{180B}", 2)], &[1]);
    provider.runs("\u{180B}", &[(3, 0)])?;
    assert_eq!(provider.asked, [(0, None, "\u{180B}".to_owned())]);
    Ok(())
}

#[test]
fn a_hangul_filler_with_a_variation_selector_takes_a_font_with_a_glyph_for_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a", 500)]).instance()?,
        TestFont::new(&[("a", 500)])
            .selector_records(&['\u{FE00}'])
            .instance()?,
        TestFont::new(&[("\u{115F}", 1000)]).instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("\u{115F}\u{FE00}", 2)], &[1]);
    assert_eq!(provider.runs("\u{115F}\u{FE00}", &[(6, 0)])?, [(2, 0, 2)]);
    Ok(())
}

#[test]
fn a_cluster_that_kept_the_font_before_it_takes_its_font_again_when_that_cluster_is_refit()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("a", 500)]).instance()?,
        TestFont::new(&[("가", 1000), ("😀", 1000), ("漢", 1000)]).instance()?,
        TestFont::new(&[("😀", 1000)])
            .table(*b"COLR", color_layers(1))
            .instance()?,
        TestFont::new(&[("漢", 1000)]).instance()?,
    ];
    let picks = [("가", 1), ("😀", 2), ("漢", 3)];
    let mut provider = Provider::new(fonts, &picks, &[]);
    assert_eq!(
        provider.runs("가😀漢", &[(10, 0)])?,
        [(1, 0, 1), (2, 1, 2), (3, 3, 1)]
    );
    Ok(())
}

#[test]
fn a_grapheme_cluster_that_shaping_splits_fits_its_presentation_by_all_its_glyphs()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("😀", 1000), (" ", 250)])
            .table(*b"COLR", color_layers(1))
            .instance()?,
        TestFont::new(&[("😀", 900)])
            .table(*b"COLR", color_layers(1))
            .instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("😀\u{200C}", 1)], &[]);
    assert_eq!(
        provider.runs("😀\u{200C}", &[(7, 0)])?,
        [(0, 0, 3), (0, 0, 3)]
    );
    Ok(())
}

#[test]
fn a_cluster_that_shapes_to_glyphs_of_the_wrong_presentation_takes_the_font_for_it_on_its_own()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("1", 500), ("\u{20E3}", 0)]).instance()?,
        TestFont::new(&[("1\u{20E3}", 1000), ("❤", 1000)])
            .table(*b"sbix", sbix(1, 3, PNG))
            .table(*b"COLR", color_layers(2))
            .instance()?,
        TestFont::new(&[("❤", 800)]).instance()?,
    ];
    let picks = [("1\u{FE0F}\u{20E3}", 1), ("❤\u{FE0F}", 1), ("❤\u{FE0E}", 2)];
    let mut provider = Provider::new(fonts, &picks, &[]);
    assert_eq!(provider.runs("1\u{FE0F}\u{20E3}", &[(7, 0)])?, [(1, 0, 3)]);
    assert_eq!(provider.runs("1\u{20E3}", &[(4, 0)])?, [(0, 0, 2)]);
    assert_eq!(
        provider.runs("❤\u{FE0F}❤\u{FE0E}", &[(12, 0)])?,
        [(1, 0, 2), (2, 2, 2)]
    );
    Ok(())
}

/// Returns a formula of one piece that holds `count` glyphs 5 points apart and a rule under them.
fn formula_of_glyphs(count: u16) -> FormulaLayout {
    let width = f32::from(count) * 5.0;
    FormulaLayout {
        width,
        height: 7.0,
        depth: 2.0,
        glyphs: (0..count)
            .map(|index| MathGlyph {
                id: 1,
                point_size: 10.0,
                x: f32::from(index) * 5.0,
                advance: 5.0,
                ..MathGlyph::default()
            })
            .collect(),
        rules: vec![MathRule {
            x: 0.0,
            y: 1.0,
            width,
            height: 0.5,
        }],
        pieces: vec![math::FormulaPiece {
            glyphs: 0..usize::from(count),
            rules: 0..1,
            right: width,
            height: 7.0,
            depth: 2.0,
            ..math::FormulaPiece::default()
        }],
        rows: Vec::new(),
    }
}

fn inline_formula<'a>(
    range: Range<u32>,
    layout: &'a FormulaLayout,
    fonts: &'a [u16],
) -> InlineFormula<'a> {
    InlineFormula {
        range,
        closed: true,
        identity: 7,
        layout,
        glyph_fonts: fonts,
        style: 1,
        error_style: 2,
        rule_color: 3,
    }
}

#[test]
fn a_formula_piece_longer_than_a_line_group_repeats_in_each_group()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)]).instance()?];
    let count = u16::try_from(MAX_GLYPHS + 10)?;
    let layout = formula_of_glyphs(count);
    let glyph_fonts = vec![0; layout.glyphs.len()];
    let text = "a\u{2066}x\u{2069}";
    let formulas = [inline_formula(1..8, &layout, &glyph_fonts)];
    let mut groups = Vec::new();
    Typesetter::new().lay_out(
        text,
        &one_run(text),
        &formulas,
        &fonts,
        &ParagraphStyle::default(),
        &mut groups,
    )?;
    let pieces: Vec<&FormulaPiece> = groups
        .iter()
        .flat_map(|group| &group.formula_pieces)
        .collect();
    let boxes: Vec<(u32, u32, u32, f32, f32, u32)> = pieces
        .iter()
        .map(|piece| {
            let ranges = (piece.formula_id, piece.text_start, piece.text_length);
            (
                ranges.0,
                ranges.1,
                ranges.2,
                piece.left,
                piece.right,
                piece.rectangle_count,
            )
        })
        .collect();
    let right = 5.0 + f32::from(count) * 5.0;
    assert_eq!(boxes, [(7, 1, 3, 5.0, right, 1), (7, 1, 3, 5.0, right, 0)]);
    let piece_glyphs: usize = groups
        .iter()
        .flat_map(|group| {
            group.formula_pieces.iter().flat_map(|piece| {
                let runs = piece.first_run as usize..(piece.first_run + piece.run_count) as usize;
                group.runs[runs].iter().map(|run| run.glyph_count as usize)
            })
        })
        .sum();
    assert_eq!(piece_glyphs, usize::from(count));
    for group in &groups {
        LineGroup::new(&group.to_bytes()?)?;
    }
    Ok(())
}

#[test]
fn formulas_that_do_not_fit_the_text_or_their_layouts_are_rejected()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)]).instance()?];
    let layout = formula_of_glyphs(2);
    let glyph_fonts = [0, 0];
    let mut past_content = layout.clone();
    past_content.pieces.push(math::FormulaPiece {
        source_start: 1,
        glyphs: 2..2,
        rules: 1..1,
        left: 10.0,
        right: 10.0,
        ..math::FormulaPiece::default()
    });
    let mut short = layout.clone();
    short.pieces[0].rules = 0..0;
    let mut stretched = layout.clone();
    stretched.rules[0].height = -1.0;
    let mut unmeasured = layout.clone();
    unmeasured.glyphs[1].advance = f32::NAN;
    let mut bottomless = layout.clone();
    bottomless.depth = f32::INFINITY;
    let text = "a\u{2066}x\u{2069}\u{2066}y\u{2069}";
    let run = |range: Range<u32>| StyleRun {
        range,
        font: 0,
        style: 0,
    };
    let runs = [run(0..1), run(1..11), run(11..15)];
    let first = |layout, glyph_fonts| inline_formula(1..8, layout, glyph_fonts);
    let cases = [
        (vec![first(&layout, &glyph_fonts)], Ok(())),
        (
            vec![first(&layout, &glyph_fonts), first(&layout, &glyph_fonts)],
            Err(Error::InvalidFormulas),
        ),
        (
            vec![inline_formula(0..8, &layout, &glyph_fonts)],
            Err(Error::InvalidFormulas),
        ),
        (
            vec![inline_formula(8..15, &layout, &glyph_fonts)],
            Err(Error::InvalidFormulas),
        ),
        (
            vec![first(&layout, &glyph_fonts[..1])],
            Err(Error::InvalidFormulas),
        ),
        (
            vec![first(&past_content, &glyph_fonts)],
            Err(Error::InvalidFormulas),
        ),
        (
            vec![first(&stretched, &glyph_fonts)],
            Err(Error::InvalidFormulas),
        ),
        (
            vec![first(&unmeasured, &glyph_fonts)],
            Err(Error::InvalidFormulas),
        ),
        (
            vec![first(&bottomless, &glyph_fonts)],
            Err(Error::InvalidFormulas),
        ),
        (
            vec![first(&short, &glyph_fonts)],
            Err(Error::InvalidFormulas),
        ),
        (
            vec![inline_formula(1..5, &layout, &glyph_fonts)],
            Err(Error::InvalidFormulas),
        ),
        (
            vec![InlineFormula {
                closed: false,
                ..first(&layout, &glyph_fonts)
            }],
            Err(Error::InvalidFormulas),
        ),
    ];
    for (formulas, expected) in cases {
        let mut groups = Vec::new();
        let laid_out = Typesetter::new().lay_out(
            text,
            &runs,
            &formulas,
            &fonts,
            &ParagraphStyle::default(),
            &mut groups,
        );
        assert_eq!(laid_out, expected);
    }
    Ok(())
}

/// Returns the layout of `x+y`, whose pieces `x+` and `y` are 10 and 5 points wide with 2 points
/// between them.
fn sum_of_two_pieces() -> FormulaLayout {
    let glyph = |x: f32| MathGlyph {
        id: 1,
        point_size: 10.0,
        x,
        advance: 5.0,
        ..MathGlyph::default()
    };
    let piece =
        |source_start: usize, glyphs: Range<usize>, (left, right): (f32, f32)| math::FormulaPiece {
            source_start,
            glyphs,
            left,
            right,
            height: 7.0,
            depth: 2.0,
            ..math::FormulaPiece::default()
        };
    FormulaLayout {
        width: 17.0,
        height: 7.0,
        depth: 2.0,
        glyphs: vec![glyph(0.0), glyph(5.0), glyph(12.0)],
        rules: Vec::new(),
        pieces: vec![piece(0, 0..2, (0.0, 10.0)), piece(2, 2..3, (12.0, 17.0))],
        rows: Vec::new(),
    }
}

#[test]
fn a_formula_inside_the_deepest_isolates_keeps_its_pieces_left_to_right()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("א", 500)]).instance()?];
    let layout = sum_of_two_pieces();
    let glyph_fonts = [0, 0, 0];
    let text = format!("א{}\u{2066}x+y\u{2069}", "\u{2067}".repeat(62));
    let start = u32::try_from(text.len() - 9)?;
    let formulas = [inline_formula(start..start + 9, &layout, &glyph_fonts)];
    for width in [f64::INFINITY, 10.0] {
        let mut groups = Vec::new();
        Typesetter::new().lay_out(
            &text,
            &one_run(&text),
            &formulas,
            &fonts,
            &ParagraphStyle {
                width,
                ..ParagraphStyle::default()
            },
            &mut groups,
        )?;
        let pieces: Vec<&FormulaPiece> = groups
            .iter()
            .flat_map(|group| &group.formula_pieces)
            .collect();
        assert_eq!(pieces.len(), 2);
        if width.is_infinite() {
            assert!(pieces[0].right <= pieces[1].left);
        }
        for group in &groups {
            LineGroup::new(&group.to_bytes()?)?;
            for piece in &group.formula_pieces {
                let runs = piece.first_run as usize..(piece.first_run + piece.run_count) as usize;
                assert!(group.runs[runs].iter().all(|run| run.bidi_level == 126));
            }
        }
    }
    Ok(())
}

#[test]
fn a_line_can_end_between_a_han_character_and_a_formula() -> Result<(), Box<dyn std::error::Error>>
{
    let fonts = [TestFont::new(&[("计", 500), ("算", 500), (" ", 500)]).instance()?];
    let layout = formula_of_glyphs(2);
    let glyph_fonts = [0, 0];
    let text = "计算\u{2066}x\u{2069} 计算 计算";
    let formulas = [inline_formula(6..13, &layout, &glyph_fonts)];
    let mut groups = Vec::new();
    Typesetter::new().lay_out(
        text,
        &one_run(text),
        &formulas,
        &fonts,
        &width(15.0),
        &mut groups,
    )?;
    assert_eq!(line_ranges(&groups).first(), Some(&(0, 2)));
    Ok(())
}

#[test]
fn an_open_formula_ends_the_text_and_its_source_can_end_with_u2069()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)]).instance()?];
    let glyph_fonts = [0, 0];
    let mut layout = formula_of_glyphs(2);
    layout.pieces.push(math::FormulaPiece {
        source_start: 1,
        glyphs: 2..2,
        rules: 1..1,
        left: 10.0,
        right: 10.0,
        ..math::FormulaPiece::default()
    });
    let mut repeated = layout.clone();
    repeated.pieces[1].glyphs = 0..2;
    let mut overlapping = layout.clone();
    overlapping.pieces[1].left = 9.0;
    let mut at_content_start = layout.clone();
    at_content_start.pieces[1].source_start = 0;
    let text = "a\u{2066}x\u{2069}";
    let open = |layout| InlineFormula {
        closed: false,
        ..inline_formula(1..8, layout, &glyph_fonts)
    };
    let cases = [
        (open(&layout), Ok(())),
        (open(&overlapping), Err(Error::InvalidFormulas)),
        (open(&at_content_start), Err(Error::InvalidFormulas)),
        (open(&repeated), Err(Error::InvalidFormulas)),
        (
            inline_formula(1..8, &layout, &glyph_fonts),
            Err(Error::InvalidFormulas),
        ),
    ];
    for (formula, expected) in cases {
        let mut groups = Vec::new();
        let laid_out = Typesetter::new().lay_out(
            text,
            &one_run(text),
            &[formula],
            &fonts,
            &ParagraphStyle::default(),
            &mut groups,
        );
        assert_eq!(laid_out, expected);
    }
    Ok(())
}

fn display_formula<'a>(
    closed: bool,
    layout: &'a FormulaLayout,
    fonts: &'a [u16],
) -> DisplayFormula<'a> {
    DisplayFormula {
        closed,
        identity: 7,
        layout,
        glyph_fonts: fonts,
        style: 1,
        error_style: 2,
        rule_color: 3,
    }
}

#[test]
fn a_display_formula_is_centered_once_it_closes_and_starts_at_the_start_edge_while_open()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)]).instance()?];
    let layout = formula_of_glyphs(4);
    let glyph_fonts = [0; 4];
    let text = "x\n+y";
    let rtl = Some(WritingDirection::RightToLeft);
    let cases = [
        (true, None, 100.0, (40.0, 60.0, false), (40.0, 60.0)),
        (true, rtl, 100.0, (40.0, 60.0, false), (40.0, 60.0)),
        (false, None, 100.0, (0.0, 20.0, false), (0.0, 20.0)),
        (false, rtl, 100.0, (80.0, 100.0, false), (80.0, 100.0)),
        (true, rtl, 10.0, (0.0, 20.0, true), (0.0, 10.0)),
        (true, None, f64::INFINITY, (0.0, 20.0, false), (0.0, 20.0)),
    ];
    for (closed, direction, width, piece_box, line_edges) in cases {
        let mut groups = Vec::new();
        Typesetter::new().lay_out_display(
            text,
            &one_run(text),
            &display_formula(closed, &layout, &glyph_fonts),
            &fonts,
            &ParagraphStyle {
                width,
                direction,
                ..ParagraphStyle::default()
            },
            &mut groups,
        )?;
        let [group] = groups.as_slice() else {
            panic!("{} line groups", groups.len());
        };
        let [line] = group.lines.as_slice() else {
            panic!("{} lines", group.lines.len());
        };
        let [piece] = group.formula_pieces.as_slice() else {
            panic!("{} pieces", group.formula_pieces.len());
        };
        assert_eq!((line.text_start, line.text_length), (0, 4));
        assert_eq!((line.left, line.right), line_edges);
        assert_eq!((piece.text_start, piece.text_length), (0, 4));
        assert_eq!(
            (piece.formula_text_start, piece.formula_text_length),
            (0, 4)
        );
        assert_eq!((piece.left, piece.right, piece.scrolls), piece_box);
        assert_eq!(group.rectangles.len(), 1);
    }
    Ok(())
}

/// Returns `formula_of_glyphs(4)`, 20 points wide, with a tag of one glyph 6 points wide whose
/// separation is 5 points and which moves 12 points down when it moves below the formula.
fn tagged_formula() -> FormulaLayout {
    let mut layout = formula_of_glyphs(4);
    layout.glyphs.push(MathGlyph {
        id: 1,
        point_size: 10.0,
        advance: 6.0,
        ..MathGlyph::default()
    });
    layout.rows = vec![math::FormulaRow {
        glyphs: 0..4,
        rules: 0..1,
        right: 20.0,
        centers: true,
        tag: Some(tag_of_glyph(4, 0.0)),
        ..math::FormulaRow::default()
    }];
    layout
}

/// Returns a tag of one glyph 6 points wide, the glyph at `index` among those of the formula,
/// whose separation is 5 points. It moves 12 points down when it moves below its row and then
/// moves the rows below it down by `shift`.
fn tag_of_glyph(index: usize, shift: f32) -> math::FormulaTag {
    math::FormulaTag {
        glyphs: index..index + 1,
        rules: 1..1,
        width: 6.0,
        height: 7.0,
        depth: 2.0,
        separation: 5.0,
        shifted_baseline: 12.0,
        shift,
    }
}

#[test]
fn a_display_formulas_tag_sits_at_the_right_edge_and_moves_below_when_the_line_has_no_room()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)]).instance()?];
    let layout = tagged_formula();
    let mut empty_tag = tagged_formula();
    if let Some(tag) = &mut empty_tag.rows[0].tag {
        tag.width = 0.0;
    }
    let glyph_fonts = [0; 5];
    let text = "x\n+y";
    let rtl = Some(WritingDirection::RightToLeft);
    let cases = [
        (true, None, 100.0, (40.0, 100.0, false), (94.0, 0.0)),
        (true, None, 40.0, (7.0, 40.0, false), (34.0, 0.0)),
        (true, None, 30.0, (5.0, 30.0, false), (24.0, 12.0)),
        (false, None, 100.0, (0.0, 100.0, false), (94.0, 0.0)),
        (false, rtl, 100.0, (69.0, 100.0, false), (94.0, 0.0)),
        (false, rtl, 30.0, (10.0, 30.0, false), (24.0, 12.0)),
        (true, None, 10.0, (0.0, 20.0, true), (4.0, 12.0)),
        (true, None, f64::INFINITY, (0.0, 36.0, false), (30.0, 0.0)),
    ];
    let cases = cases.map(|case| (&layout, case));
    let empty = [
        (false, None, 10.0, (0.0, 20.0, true), (10.0, 0.0)),
        (false, rtl, 30.0, (10.0, 30.0, false), (30.0, 0.0)),
    ];
    let empty = empty.map(|case| (&empty_tag, case));
    for (layout, (closed, direction, width, piece_box, (tag_x, tag_y))) in
        cases.into_iter().chain(empty)
    {
        let mut groups = Vec::new();
        Typesetter::new().lay_out_display(
            text,
            &one_run(text),
            &display_formula(closed, layout, &glyph_fonts),
            &fonts,
            &ParagraphStyle {
                width,
                direction,
                ..ParagraphStyle::default()
            },
            &mut groups,
        )?;
        let [group] = groups.as_slice() else {
            panic!("{} line groups", groups.len());
        };
        let [piece] = group.formula_pieces.as_slice() else {
            panic!("{} pieces", group.formula_pieces.len());
        };
        let [run] = group.runs.as_slice() else {
            panic!("{} runs", group.runs.len());
        };
        let Some(tag) = group.glyphs.last() else {
            panic!("no glyphs");
        };
        let offset = group.vertical_offsets.last().copied().unwrap_or_default();
        assert_eq!((piece.left, piece.right, piece.scrolls), piece_box);
        assert_eq!(run.x + group.glyphs[0].x, piece_box.0);
        assert_eq!((run.x + tag.x, offset), (tag_x, tag_y));
        assert_eq!((piece.height, piece.depth), (7.0, 2.0 + tag_y));
    }
    Ok(())
}

/// Returns `formula_of_glyphs(4)`, 20 points wide, as a formula of three rows whose baselines lie
/// 10 points apart and whose widths are `widths`. The first row holds one glyph and a tag, the
/// second two glyphs and the third one glyph, a rule under it and a tag. The rows center by
/// themselves when `centers` is set and start at the formula's left edge otherwise.
fn tagged_rows(centers: bool, widths: [f32; 3]) -> FormulaLayout {
    let mut layout = formula_of_glyphs(4);
    let mut end = 0;
    for (index, (count, width)) in [1, 2, 1].into_iter().zip(widths).enumerate() {
        let left = if centers { (20.0 - width) / 2.0 } else { 0.0 };
        let baseline = [-10.0, 0.0, 10.0][index];
        for (offset, glyph) in layout.glyphs[end..end + count].iter_mut().enumerate() {
            glyph.x = left + if offset == 0 { 0.0 } else { 15.0 };
            glyph.y = baseline;
        }
        layout.rows.push(math::FormulaRow {
            glyphs: end..end + count,
            rules: 0..usize::from(index == 2),
            left,
            right: left + width,
            baseline,
            centers,
            tag: match index {
                0 => Some(tag_of_glyph(4, 13.0)),
                2 => Some(tag_of_glyph(5, 0.0)),
                _ => None,
            },
        });
        end += count;
    }
    layout.rules[0].x = layout.glyphs[3].x;
    layout.rules[0].y = 11.0;
    for _ in 0..2 {
        layout.glyphs.push(MathGlyph {
            id: 1,
            point_size: 10.0,
            advance: 6.0,
            ..MathGlyph::default()
        });
    }
    layout
}

#[test]
fn the_tags_of_rows_sit_beside_them_or_move_below_and_push_the_next_rows_down()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)]).instance()?];
    let text = "x\n+y";
    let (open, closed) = (false, true);
    let ltr = WritingDirection::LeftToRight;
    let rtl = WritingDirection::RightToLeft;
    let narrow = [5.0, 20.0, 5.0];
    let wide = [5.0, 20.0, 20.0];
    let beside = [false, false];
    let below = [true, true];
    let align = [
        (
            narrow,
            closed,
            ltr,
            100.0,
            ([40.0, 40.0, 40.0], 94.0, beside),
        ),
        (narrow, closed, ltr, 20.0, ([0.0, 0.0, 0.0], 14.0, below)),
        (wide, closed, ltr, 40.0, ([7.0, 7.0, 7.0], 34.0, beside)),
        (
            wide,
            closed,
            ltr,
            30.0,
            ([5.0, 5.0, 5.0], 24.0, [false, true]),
        ),
        (narrow, open, rtl, 30.0, ([10.0, 10.0, 10.0], 24.0, beside)),
        (wide, open, rtl, 40.0, ([9.0, 9.0, 9.0], 34.0, beside)),
        (
            narrow,
            closed,
            ltr,
            f64::INFINITY,
            ([0.0, 0.0, 0.0], 30.0, beside),
        ),
    ];
    let gather = [
        (
            narrow,
            closed,
            ltr,
            100.0,
            ([47.5, 40.0, 47.5], 94.0, beside),
        ),
        (narrow, closed, ltr, 26.0, ([7.5, 3.0, 7.5], 20.0, beside)),
        (narrow, closed, ltr, 20.0, ([7.5, 0.0, 7.5], 14.0, below)),
        (narrow, open, ltr, 21.0, ([5.0, 0.0, 5.0], 15.0, beside)),
    ];
    let align = align.into_iter().map(|case| (false, case));
    for (centers, case) in align.chain(gather.into_iter().map(|case| (true, case))) {
        let (widths, closed, direction, width, (lefts, tag, moved)) = case;
        let mut groups = Vec::new();
        Typesetter::new().lay_out_display(
            text,
            &one_run(text),
            &display_formula(closed, &tagged_rows(centers, widths), &[0; 6]),
            &fonts,
            &ParagraphStyle {
                width,
                direction: Some(direction),
                ..ParagraphStyle::default()
            },
            &mut groups,
        )?;
        let ([group], [run]) = (groups.as_slice(), groups[0].runs.as_slice()) else {
            panic!("{} line groups", groups.len());
        };
        let placed: Vec<_> = group
            .glyphs
            .iter()
            .zip(&group.vertical_offsets)
            .map(|(glyph, &y)| (run.x + glyph.x, y))
            .collect();
        let shift = if moved[0] { 13.0 } else { 0.0 };
        let [first_tag, last_tag] = [(-10.0, moved[0]), (10.0 + shift, moved[1])]
            .map(|(y, moved)| if moved { y + 12.0 } else { y });
        let expected = [
            (lefts[0], -10.0),
            (lefts[1], shift),
            (lefts[1] + 15.0, shift),
            (lefts[2], 10.0 + shift),
            (tag, first_tag),
            (tag, last_tag),
        ];
        assert_eq!(placed, expected, "{case:?} {centers}");
        let ([rule], [piece]) = (group.rectangles.as_slice(), group.formula_pieces.as_slice())
        else {
            panic!("{} pieces", group.formula_pieces.len());
        };
        let rule = (rule.x, rule.y - group.lines[0].baseline);
        assert_eq!(rule, (lefts[2], 11.0 + shift));
        assert_eq!(piece.depth, last_tag + 2.0);
    }
    Ok(())
}

#[test]
fn display_formulas_without_text_have_no_lines_and_others_must_match_their_text()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500)]).instance()?];
    let layout = formula_of_glyphs(2);
    let glyph_fonts = [0; 2];
    let two_pieces = sum_of_two_pieces();
    let tagged = tagged_formula();
    let mut tag_in_piece = tagged.clone();
    let mut tag_rule_in_piece = tagged.clone();
    let mut inverted_tag = tagged.clone();
    if let (Some(glyphs), Some(rules), Some(inverted)) = (
        &mut tag_in_piece.rows[0].tag,
        &mut tag_rule_in_piece.rows[0].tag,
        &mut inverted_tag.rows[0].tag,
    ) {
        glyphs.glyphs = 3..5;
        rules.rules = 0..1;
        inverted.depth = -8.0;
    }
    let mut row_without_glyph = tagged_rows(true, [5.0, 20.0, 5.0]);
    row_without_glyph.rows[1].glyphs = 2..3;
    let run = |range: Range<u32>| StyleRun {
        range,
        font: 0,
        style: 0,
    };
    let cases = [
        ("", vec![], &layout, &glyph_fonts[..], Ok(0)),
        ("x+y", one_run("x+y"), &layout, &glyph_fonts[..], Ok(1)),
        ("x+y", one_run("x+y"), &tagged, &[0; 5][..], Ok(1)),
        (
            "x+y",
            one_run("x+y"),
            &tag_in_piece,
            &[0; 5][..],
            Err(Error::InvalidFormulas),
        ),
        (
            "x+y",
            one_run("x+y"),
            &tag_rule_in_piece,
            &[0; 5][..],
            Err(Error::InvalidFormulas),
        ),
        (
            "x+y",
            one_run("x+y"),
            &inverted_tag,
            &[0; 5][..],
            Err(Error::InvalidFormulas),
        ),
        (
            "x+y",
            one_run("x+y"),
            &row_without_glyph,
            &[0; 6][..],
            Err(Error::InvalidFormulas),
        ),
        (
            "x+y",
            vec![run(0..1), run(1..3)],
            &layout,
            &glyph_fonts[..],
            Err(Error::InvalidFormulas),
        ),
        (
            "x+y",
            one_run("x+y"),
            &two_pieces,
            &[0; 3][..],
            Err(Error::InvalidFormulas),
        ),
        (
            "x+y",
            one_run("x+y"),
            &layout,
            &glyph_fonts[..1],
            Err(Error::InvalidFormulas),
        ),
    ];
    for (text, runs, layout, glyph_fonts, expected) in cases {
        let mut groups = Vec::new();
        let laid_out = Typesetter::new()
            .lay_out_display(
                text,
                &runs,
                &display_formula(true, layout, glyph_fonts),
                &fonts,
                &ParagraphStyle::default(),
                &mut groups,
            )
            .map(|()| groups.iter().map(|group| group.lines.len()).sum::<usize>());
        assert_eq!(laid_out, expected);
    }
    Ok(())
}

#[test]
fn runs_of_text_that_hangs_past_the_end_of_a_line_say_so() -> Result<(), Box<dyn std::error::Error>>
{
    let fonts = [TestFont::new(&[("abc", 500), (" \u{2007}", 500)]).instance()?];
    let runs = |text: &str| {
        laid_out(text, &one_run(text), &fonts, &width(12.0)).map(|groups| {
            groups[0]
                .runs
                .iter()
                .map(|run| (run.hangs, run.text_start, run.text_length))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(runs("ab  c")?, [(false, 0, 2), (true, 2, 2), (false, 4, 1)]);
    assert_eq!(
        runs("ab\u{2007}\u{2060} c")?,
        [(false, 0, 2), (false, 2, 1), (true, 3, 2), (false, 5, 1)]
    );
    Ok(())
}

#[test]
fn a_line_that_starts_inside_a_ligature_takes_no_glyph_of_the_text_after_it()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "ffff";
    let fonts = [TestFont::new(&[("f", 500), ("", 900)])
        .table(*b"GSUB", ligature(1, 1, 2))
        .table(*b"GPOS", kerning(2, 2, -50))
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(5.0))?;
    assert_eq!(line_glyphs(&groups), [vec![1], vec![1], vec![1], vec![1]]);
    Ok(())
}

#[test]
fn a_line_that_starts_inside_a_ligature_breaks_a_word_without_the_kerning_after_it()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("dddfi{}", "a".repeat(12));
    let fonts = [
        TestFont::new(&[("d", 500), ("f", 500), ("i", 500), ("a", 500), ("", 900)])
            .table(*b"GSUB", ligature(2, 3, 5))
            .table(*b"GPOS", kerning(4, 4, -50))
            .instance()?,
    ];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(23.0))?;
    assert_eq!(line_ranges(&groups), [(0, 4), (4, 4), (8, 5), (13, 4)]);
    assert_eq!(
        line_widths(&text, &fonts, &width(23.0))?,
        [20.0, 19.0, 22.5, 18.5]
    );
    Ok(())
}

#[test]
fn a_line_that_starts_at_a_joiner_after_a_space_breaks_a_word_without_the_kerning_after_it()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("b \u{200C}{}", "a".repeat(12));
    let fonts = [
        TestFont::new(&[("b", 500), (" ", 250), ("\u{200C}", 0), ("a", 500)])
            .table(*b"GPOS", kerning(4, 4, -50))
            .instance()?,
    ];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(22.6))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 5), (7, 5), (12, 3)]);
    assert_eq!(
        line_widths(&text, &fonts, &width(22.6))?,
        [5.0, 18.5, 22.5, 14.0]
    );
    Ok(())
}

#[test]
fn a_line_that_starts_with_a_mark_draws_the_kerning_where_it_breaks_a_word()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("\u{301}{}", "a".repeat(12));
    let fonts = [TestFont::new(&[("\u{301}", 0), ("a", 500)])
        .table(*b"GPOS", kerning(2, 2, -50))
        .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(22.6))?;
    assert_eq!(line_ranges(&groups), [(0, 6), (6, 5), (11, 2)]);
    assert_eq!(line_widths(&text, &fonts, &width(22.6))?, [22.5, 22.5, 9.5]);
    Ok(())
}

#[test]
fn a_line_longer_than_its_start_window_keeps_the_kerning_inside_and_after_it()
-> Result<(), Box<dyn std::error::Error>> {
    let text = format!("b {}", "a".repeat(40));
    let fonts = [TestFont::new(&[("a ", 500), ("b", 500)])
        .table(*b"GPOS", kerning(1, 1, -50))
        .instance()?];
    let groups = laid_out(&text, &one_run(&text), &fonts, &width(76.6))?;
    assert_eq!(line_ranges(&groups), [(0, 2), (2, 17), (19, 17), (36, 6)]);
    assert_eq!(
        line_widths(&text, &fonts, &width(76.6))?,
        [5.0, 76.5, 76.5, 27.5]
    );
    Ok(())
}

#[test]
fn a_line_that_starts_where_it_breaks_a_word_draws_the_kerning_that_measured_it()
-> Result<(), Box<dyn std::error::Error>> {
    let text = "aaaabbb a";
    let fonts = [TestFont::new(&[("a ", 500), ("b", 400)])
        .table(*b"GPOS", kerning_on_second(1, 1, -100))
        .instance()?];
    let groups = laid_out(text, &one_run(text), &fonts, &width(16.0))?;
    assert_eq!(line_ranges(&groups), [(0, 3), (3, 5), (8, 1)]);
    assert_eq!(line_widths(text, &fonts, &width(16.0))?, [14.0, 16.0, 5.0]);
    Ok(())
}

#[test]
fn a_line_that_ends_after_a_zero_width_space_or_an_undrawn_soft_hyphen_keeps_the_kerning_across_it()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[("a", 500), (" ", 250), ("\u{2010}", 500)])
        .table(*b"GPOS", kerning(1, 1, -50))
        .instance()?];
    for text in ["aaaa\u{200B}aaaa", "aaaa\u{AD}aaaa"] {
        let groups = laid_out(text, &one_run(text), &fonts, &width(18.2))?;
        assert_eq!(line_ranges(&groups), [(0, 5), (5, 3), (8, 1)], "{text:?}");
        assert_eq!(
            line_widths(text, &fonts, &width(18.2))?,
            [18.0, 13.5, 5.0],
            "{text:?}"
        );
    }
    let text = "aaaa\u{200B}aaaa";
    assert_eq!(line_widths(text, &fonts, &width(20.0))?, [18.0, 18.5]);
    Ok(())
}

/// A `SplitMix64` generator, so that a seed gives the same values on every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(bound).unwrap_or(1)).unwrap_or(0)
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// The pieces that streamed paragraphs are made of. They hold ligatures and kerning pairs that a
/// change can split, Arabic letters that join across a zero width space, a glyph that moves the
/// pen back so that a later break fits again, and neutrals and brackets whose bidi levels the text
/// after them decides. They also hold Thai words and Burmese syllables, whose breaks a dictionary
/// can move when text follows them, marks and joiners, spaces, hyphens and separators that change
/// where lines end, and a character that no font covers.
const STREAMED_PIECES: &[&str] = &[
    "a",
    "v",
    "av",
    "va",
    "v ",
    "f",
    "i",
    "fi",
    "ffi",
    "x",
    "y",
    "xyy",
    "word",
    "lorem",
    "ipsum",
    "dolor",
    " ",
    " ",
    " ",
    " ",
    "  ",
    "\u{A0}",
    "\u{AD}",
    "\u{2028}",
    "\n",
    ".",
    ",",
    "(",
    ")",
    "[",
    "]",
    "!",
    "-",
    "12",
    "3",
    "\u{301}",
    "e\u{301}",
    "\u{200D}",
    "a\u{200D}v",
    "\u{200C}",
    "שלום",
    "עברית",
    "א",
    "(א)",
    "\u{5B4}",
    "مرحبا",
    "ب",
    "مب",
    "حمبحم",
    "مب\u{200B}ح",
    "\u{200B}",
    "\u{64E}",
    "สวัสดี",
    "ภาษาไทย",
    "ครับ",
    "ก",
    "မင်္ဂလာ",
    "သည်",
    "များ",
    "က",
    "**",
    "*",
    "~",
    "~~~~~~",
    "\t",
    "\u{201C}",
    "\u{201D}",
    " \u{201D}",
    "中",
    "中文",
    "\u{E000}",
];

/// A platform that breaks text by the dictionaries of ICU4X.
struct DictionaryBreaks;

impl BreakIterator for DictionaryBreaks {
    fn line_breaks(&self, text: &str, breaks: &mut Vec<usize>) {
        breaks.extend(LineSegmenter::new_dictionary(LineBreakOptions::default()).segment_str(text));
    }
}

/// Returns a font with the characters of [`STREAMED_PIECES`] and `tables`, in which glyph 3 is
/// the ligature of `f` and `i`, the one for `x` before `yy` and the final form of an Arabic
/// letter, and glyph 18 is the one for `~`.
fn streamed_font(tables: Vec<([u8; 4], Vec<u8>)>) -> Result<FontInstance, font::Error> {
    let font = TestFont::new(&[
        ("f", 300),
        ("i", 250),
        ("", 520),
        ("a", 500),
        ("v", 480),
        ("x", 500),
        ("y", 450),
        ("bcdeghjklmnopqrstuwz", 500),
        ("0123456789", 500),
        (" \u{A0}\t", 250),
        ("()[].,!-\u{2010}", 300),
        ("אבגדהוזחטיכלמנסעפצקרשתם", 500),
        ("ابحرم", 450),
        ("กคดทบภยรวษสาไ", 500),
        ("ကဂငညမလသ\u{102C}\u{1038}", 500),
        (
            "\u{301}\u{5B4}\u{64E}\u{E31}\u{E35}\u{1039}\u{103A}\u{103B}",
            0,
        ),
        ("\u{200B}\u{200C}\u{200D}\u{2066}\u{2069}", 0),
        ("*", 400),
        ("~", 500),
        ("\u{201C}\u{201D}", 400),
        ("中文", 1000),
    ]);
    tables
        .into_iter()
        .fold(font, |font, (tag, table)| font.table(tag, table))
        .instance()
}

/// Returns a `GSUB` table whose `fina` feature replaces `glyph` with `replacement`, as an Arabic
/// font gives a letter that joins only the letter before it its final form.
fn final_form(glyph: u16, replacement: u16) -> Vec<u8> {
    lookups(*b"fina", 1, &single(glyph, replacement))
}

/// Returns a subtable of a `GSUB` lookup of type 2 that replaces `glyph` with `replacements`.
fn sequence(glyph: u16, replacements: &[u16]) -> Vec<u8> {
    let count = u16::try_from(replacements.len()).unwrap_or(0);
    bytes(&[
        &1_u16.to_be_bytes(),
        &(10 + 2 * count).to_be_bytes(),
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &count.to_be_bytes(),
        &replacements
            .iter()
            .copied()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
        &coverage(glyph),
    ])
}

/// Returns a subtable of a `GSUB` lookup of type 3 that gives `glyph` the alternates
/// `alternates`.
fn alternates(glyph: u16, alternates: &[u16]) -> Vec<u8> {
    let count = u16::try_from(alternates.len()).unwrap_or(0);
    bytes(&[
        &1_u16.to_be_bytes(),
        &(10 + 2 * count).to_be_bytes(),
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &count.to_be_bytes(),
        &alternates
            .iter()
            .copied()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
        &coverage(glyph),
    ])
}

/// Returns a subtable of a `GSUB` lookup of type 1 that replaces `glyph` with `replacement`.
fn single(glyph: u16, replacement: u16) -> Vec<u8> {
    bytes(&[
        &2_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &replacement.to_be_bytes(),
        &coverage(glyph),
    ])
}

/// Returns a subtable of a `GSUB` lookup of type 1 that replaces the first glyph of each pair of
/// `replacements`, which are sorted by it, with the second.
fn singles(replacements: &[(u16, u16)]) -> Vec<u8> {
    let count = u16::try_from(replacements.len()).unwrap_or(0);
    [2, 6 + 2 * count, count]
        .into_iter()
        .chain(replacements.iter().map(|&(_, replacement)| replacement))
        .chain([1, count])
        .chain(replacements.iter().map(|&(glyph, _)| glyph))
        .flat_map(u16::to_be_bytes)
        .collect()
}

/// Returns a `GSUB` table whose `calt` feature replaces each glyph of `replacements`, sorted by
/// the glyph that they replace, with its replacement from the end of the text back when `next` or
/// a replacement follows it, so that `next` after a row of those glyphs changes the whole row.
fn cascading(replacements: &[(u16, u16)], next: u16) -> Vec<u8> {
    lookups(*b"calt", 8, &reverse_chaining(replacements, next))
}

/// Returns the subtable of a `GSUB` lookup of type 8 that [`cascading`] describes.
fn reverse_chaining(replacements: &[(u16, u16)], next: u16) -> Vec<u8> {
    let count = u16::try_from(replacements.len()).unwrap_or(0);
    let mut following: Vec<u16> = replacements
        .iter()
        .map(|&(_, replacement)| replacement)
        .collect();
    following.push(next);
    following.sort_unstable();
    following.dedup();
    let words = |values: &mut dyn Iterator<Item = u16>| -> Vec<u8> {
        values.flat_map(u16::to_be_bytes).collect()
    };
    bytes(&[
        &1_u16.to_be_bytes(),
        &(12 + 2 * count).to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &(16 + 4 * count).to_be_bytes(),
        &count.to_be_bytes(),
        &words(&mut replacements.iter().map(|&(_, replacement)| replacement)),
        &1_u16.to_be_bytes(),
        &count.to_be_bytes(),
        &words(&mut replacements.iter().map(|&(glyph, _)| glyph)),
        &1_u16.to_be_bytes(),
        &u16::try_from(following.len()).unwrap_or(0).to_be_bytes(),
        &words(&mut following.into_iter()),
    ])
}

/// Returns a subtable of a `GSUB` lookup of type 6 that applies the lookup at `nested` to `first`
/// when the eighth glyph after it is one of `last` and the seven before that are each one of
/// `between`, where both lists are sorted.
fn eighth_after(first: u16, between: &[u16], last: &[u16], nested: u16) -> Vec<u8> {
    let between_at = 38_u16;
    let last_at = between_at + 4 + 2 * u16::try_from(between.len()).unwrap_or(0);
    let glyphs = |glyphs: &[u16]| -> Vec<u8> {
        [1, u16::try_from(glyphs.len()).unwrap_or(0)]
            .into_iter()
            .chain(glyphs.iter().copied())
            .flat_map(u16::to_be_bytes)
            .collect()
    };
    bytes(&[
        &3_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &32_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &between_at.to_be_bytes().repeat(7),
        &last_at.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &nested.to_be_bytes(),
        &coverage(first),
        &glyphs(between),
        &glyphs(last),
    ])
}

/// A version of a streamed paragraph.
struct Version {
    text: String,
    runs: Vec<StyleRun>,
    formulas: Vec<Range<u32>>,
}

/// Returns the versions of a paragraph that streams in, made of random pieces and, in some
/// paragraphs, tabs and formulas, and cut into random chunks, with a version now and then that
/// changes the text or style before the end, as the closing `**` of a strong span does, which the
/// next version takes back.
fn streamed_versions(random: &mut Random, fonts: &[u16]) -> Vec<Version> {
    let mut text = String::new();
    let mut formulas = Vec::new();
    let length = 20 + random.below(1200);
    let tabs_and_formulas = random.chance(30);
    while text.len() < length {
        let piece = *random.pick(STREAMED_PIECES);
        if tabs_and_formulas && random.chance(3) {
            let start = u32::try_from(text.len()).unwrap_or(0);
            text.push_str("\u{2066}x\u{2069}");
            formulas.push(start..u32::try_from(text.len()).unwrap_or(0));
        } else if tabs_and_formulas || piece != "\t" {
            text.push_str(piece);
        }
    }
    let mut runs: Vec<StyleRun> = Vec::new();
    for (offset, character) in text.char_indices() {
        let offset = u32::try_from(offset).unwrap_or(0);
        let end = offset + u32::try_from(character.len_utf8()).unwrap_or(0);
        let splits = random.chance(if character == '\u{200B}' { 50 } else { 8 });
        match runs.last_mut() {
            Some(run) if !splits => run.range.end = end,
            _ => runs.push(StyleRun {
                range: offset..end,
                font: *random.pick(fonts),
                style: u16::try_from(random.below(3)).unwrap_or(0),
            }),
        }
    }
    let mut versions = Vec::new();
    let mut cut = 0;
    while cut < text.len() {
        cut = text
            .char_indices()
            .map(|(offset, _)| offset)
            .chain([text.len()])
            .find(|&offset| offset > cut)
            .unwrap_or(text.len());
        for _ in 0..random.below(12) {
            cut = text[cut..]
                .char_indices()
                .nth(1)
                .map_or(text.len(), |(offset, _)| cut + offset);
        }
        let end = u32::try_from(cut).unwrap_or(0);
        let prefix = Version {
            text: text[..cut].to_owned(),
            runs: runs
                .iter()
                .filter(|run| run.range.start < end)
                .map(|run| StyleRun {
                    range: run.range.start..run.range.end.min(end),
                    ..run.clone()
                })
                .collect(),
            formulas: formulas
                .iter()
                .filter(|formula| formula.end <= end)
                .cloned()
                .collect(),
        };
        if random.chance(15) {
            versions.push(changed_before_the_end(random, &prefix));
        }
        versions.push(prefix);
    }
    versions
}

/// Returns `version` with `**` put in at a random character boundary outside its formulas, or
/// with the style of the text from there on changed.
fn changed_before_the_end(random: &mut Random, version: &Version) -> Version {
    let boundaries: Vec<u32> = version
        .text
        .char_indices()
        .map(|(offset, _)| u32::try_from(offset).unwrap_or(0))
        .filter(|&offset| {
            !version
                .formulas
                .iter()
                .any(|formula| formula.start < offset && offset < formula.end)
        })
        .collect();
    let at = *random.pick(&boundaries);
    if random.chance(50) {
        let runs = version
            .runs
            .iter()
            .flat_map(|run| {
                let split = at.clamp(run.range.start, run.range.end);
                [
                    StyleRun {
                        range: run.range.start..split,
                        ..run.clone()
                    },
                    StyleRun {
                        range: split..run.range.end,
                        style: 3,
                        ..run.clone()
                    },
                ]
            })
            .filter(|run| !run.range.is_empty())
            .collect();
        return Version {
            text: version.text.clone(),
            runs,
            formulas: version.formulas.clone(),
        };
    }
    let mut text = version.text.clone();
    text.insert_str(usize::try_from(at).unwrap_or(0), "**");
    let shift = |offset: u32| if offset > at { offset + 2 } else { offset };
    let runs = version
        .runs
        .iter()
        .map(|run| StyleRun {
            range: shift(run.range.start)..shift(run.range.end),
            ..run.clone()
        })
        .collect();
    let formulas = version
        .formulas
        .iter()
        .map(|formula| {
            let moved = if formula.start >= at { 2 } else { 0 };
            formula.start + moved..formula.end + moved
        })
        .collect();
    Version {
        text,
        runs,
        formulas,
    }
}

/// Returns where `actual` first differs from `expected`, or `None` when they are equal.
fn first_group_difference(
    actual: &[LineGroupContents],
    expected: &[LineGroupContents],
) -> Option<String> {
    if actual == expected {
        return None;
    }
    let index = actual
        .iter()
        .zip(expected)
        .position(|(actual, expected)| actual != expected)
        .unwrap_or(actual.len().min(expected.len()));
    Some(format!(
        "group {index} of {} against {}: {:?} against {:?}",
        actual.len(),
        expected.len(),
        actual.get(index),
        expected.get(index),
    ))
}

/// Returns the fonts of streamed paragraphs, whose lookups form ligatures, kern, move the pen
/// back, take final forms and change glyphs for the glyphs after or before them. The font at index
/// 3 lacks the characters of most pieces, so that fallback has to find other fonts for them.
fn streamed_fonts() -> Result<[FontInstance; 6], font::Error> {
    Ok([
        streamed_font(vec![
            (*b"GSUB", ligature(1, 2, 3)),
            (*b"GPOS", kerning(4, 5, -120)),
        ])?,
        streamed_font(vec![
            (*b"GSUB", contextual(6, 7, 3)),
            (*b"GPOS", moving(18, -1500)),
            (*b"kern", legacy_kerning(5, 17, -90)),
        ])?,
        streamed_font(vec![
            (*b"GSUB", final_form(13, 3)),
            (*b"GPOS", kerning(5, 4, -60)),
        ])?,
        TestFont::new(&[
            ("abcdefghijklmnopqrstuvwxyz*0123456789", 500),
            (" ", 250),
            ("~", 500),
        ])
        .table(*b"GPOS", moving(3, -1500))
        .instance()?,
        streamed_font(vec![
            (*b"GSUB", cascading(&[(6, 3)], 7)),
            (*b"GPOS", kerning(5, 6, -70)),
        ])?,
        streamed_font(vec![
            (*b"GSUB", backtracking(6, 7, 8)),
            (*b"GPOS", kerning(8, 4, -40)),
        ])?,
    ])
}

#[test]
fn a_paragraph_laid_out_again_after_each_change_matches_its_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = streamed_fonts()?;
    let layout = formula_of_glyphs(2);
    let glyph_fonts = vec![0; layout.glyphs.len()];
    let tab_stops = [TabStop {
        location: 12.0,
        alignment: TabAlignment::Left,
    }];
    let mut random = Random(0x5EED_0001);
    for stream in 0..150 {
        let falls_back = random.chance(40);
        let style = ParagraphStyle {
            width: *random.pick(&[18.0, 24.5, 33.3, 47.0, 80.0, 160.0]),
            direction: *random.pick(&[
                None,
                Some(WritingDirection::LeftToRight),
                Some(WritingDirection::RightToLeft),
            ]),
            first_line_head_indent: *random.pick(&[0.0, 3.0]),
            head_indent: *random.pick(&[0.0, 1.5]),
            tail_indent: *random.pick(&[0.0, -2.0]),
            tab_stops: if random.chance(50) { &tab_stops } else { &[] },
            line_spacing: *random.pick(&[0.0, 1.5]),
            minimum_line_height: *random.pick(&[0.0, 14.0]),
            ..ParagraphStyle::default()
        };
        let run_fonts: &[u16] = if falls_back {
            &[3, 3, 1, 4, 5]
        } else {
            &[0, 1, 1, 2, 4, 5]
        };
        let mut paragraph = ParagraphLayout::new();
        let break_iterator = random
            .chance(70)
            .then(|| Arc::new(DictionaryBreaks) as Arc<dyn BreakIterator>);
        paragraph.set_break_iterator(break_iterator.clone());
        let cache = FallbackCache::new();
        let mut provider = Provider::new(fonts.to_vec(), &[], &[2, 0, 1]);
        for (number, version) in streamed_versions(&mut random, run_fonts).iter().enumerate() {
            let formulas: Vec<InlineFormula<'_>> = version
                .formulas
                .iter()
                .map(|range| inline_formula(range.clone(), &layout, &glyph_fonts))
                .collect();
            let (text, runs) = (version.text.as_str(), version.runs.as_slice());
            let mut expected = Vec::new();
            let mut typesetter = Typesetter::new();
            typesetter.set_break_iterator(break_iterator.clone());
            let (laid_out, fresh) = if falls_back {
                (
                    paragraph.lay_out_with_fallback(
                        text,
                        runs,
                        &formulas,
                        &mut provider,
                        &cache,
                        &style,
                    ),
                    typesetter.lay_out_with_fallback(
                        text,
                        runs,
                        &formulas,
                        &mut provider,
                        &cache,
                        &style,
                        &mut expected,
                    ),
                )
            } else {
                (
                    paragraph.lay_out(text, runs, &formulas, &fonts, &style),
                    typesetter.lay_out(text, runs, &formulas, &fonts, &style, &mut expected),
                )
            };
            let context = format!("stream {stream}, version {number}: {text:?} {runs:?} {style:?}");
            assert_eq!(laid_out, fresh, "{context}");
            if let Some(difference) = first_group_difference(paragraph.line_groups(), &expected) {
                panic!("{context}: {difference}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_change_that_a_chain_of_lookups_carries_far_back_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let reverted = layout_table(
        &[(*b"calt", &[0]), (*b"liga", &[1])],
        &[
            (8, &reverse_chaining(&[(4, 8), (6, 3)], 7)),
            (1, &single(3, 6)),
        ],
    );
    let mut steps = vec![(6, eighth_after(6, &[3, 6], &[3, 7], 14)); 12];
    steps.extend([
        (6, eighth_after(4, &[3, 6], &[3], 15)),
        (1, single(3, 6)),
        (1, single(6, 3)),
        (1, single(4, 8)),
    ]);
    let steps: Vec<(u16, &[u8])> = steps
        .iter()
        .map(|(kind, subtable)| (*kind, subtable.as_slice()))
        .collect();
    let stepping = layout_table(&[(*b"calt", &(0..14).collect::<Vec<_>>())], &steps);
    let fonts = [
        streamed_font(vec![(*b"GSUB", cascading(&[(6, 3), (10, 9)], 7))])?,
        streamed_font(vec![(*b"GSUB", backtracking(6, 7, 8))])?,
        streamed_font(vec![(*b"GSUB", cascading(&[(10, 9), (12, 3)], 15))])?,
        streamed_font(vec![(*b"GSUB", backtracking(12, 11, 13))])?,
        streamed_font(vec![(*b"GSUB", reverted), (*b"GPOS", kerning(6, 6, -30))])?,
        streamed_font(vec![(*b"GSUB", stepping), (*b"GPOS", kerning(6, 6, -30))])?,
    ];
    let texts = [
        (
            0,
            format!("{}{}y ipsum", "lorem ipsum ".repeat(60), "x ".repeat(60)),
        ),
        (
            2,
            format!("{}{}\u{5B4} סוף", "שלום עולם ".repeat(60), "ש ".repeat(60)),
        ),
        (
            0,
            format!("{}{}y ipsum", "lorem ipsum ".repeat(60), "x".repeat(40)),
        ),
        (
            0,
            format!("{}{}y ipsum", "lorem ipsum ".repeat(60), "x".repeat(100)),
        ),
        (1, format!("lorem y{} ipsum", "x".repeat(400))),
        (
            2,
            format!("{}{}\u{5B4} סוף", "שלום עולם ".repeat(60), "ש".repeat(40)),
        ),
        (
            2,
            format!("{}{}\u{5B4} סוף", "שלום עולם ".repeat(60), "ש".repeat(100)),
        ),
        (3, format!("שלום ({} סוף", "ש".repeat(400))),
        (4, format!("lorem a{}y ipsum", "x".repeat(110))),
        (5, format!("lorem a{}y ipsum", "x".repeat(103))),
    ];
    let mut random = Random(0x5EED_0002);
    for (font, text) in &texts {
        for style in [width(47.0), right_to_left(160.0)] {
            let mut paragraph = ParagraphLayout::new();
            let mut versions = Vec::new();
            let mut cut = 0;
            while cut < text.len() {
                cut = text[cut..]
                    .char_indices()
                    .nth(1 + random.below(12))
                    .map_or(text.len(), |(offset, _)| cut + offset);
                versions.push(Version {
                    text: text[..cut].to_owned(),
                    runs: vec![StyleRun {
                        range: 0..u32::try_from(cut)?,
                        font: *font,
                        style: 0,
                    }],
                    formulas: Vec::new(),
                });
            }
            let last = versions.len() - 1;
            for _ in 0..4 {
                versions.push(changed_before_the_end(&mut random, &versions[last]));
                versions.push(Version {
                    text: versions[last].text.clone(),
                    runs: versions[last].runs.clone(),
                    formulas: Vec::new(),
                });
            }
            for version in &versions {
                let (text, runs) = (version.text.as_str(), version.runs.as_slice());
                let mut expected = Vec::new();
                Typesetter::new().lay_out(text, runs, &[], &fonts, &style, &mut expected)?;
                paragraph.lay_out(text, runs, &[], &fonts, &style)?;
                if let Some(difference) = first_group_difference(paragraph.line_groups(), &expected)
                {
                    panic!("font {font}, {text:?} {runs:?} {style:?}: {difference}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_leading_mark_that_text_after_a_change_moves_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [mark_and_hebrew()?];
    for spaces in [6, 100] {
        let start = format!("\u{591}{}", "\u{2007}".repeat(spaces));
        let texts = [
            format!("{start} "),
            format!("{start}\u{5D0}"),
            start.clone(),
            format!("{start}\u{5D0}"),
            format!("{start} "),
        ];
        for split in [None, Some(2)] {
            for width in [6.0, 26.0, 56.0, 1000.0] {
                let style = right_to_left(width);
                let mut paragraph = ParagraphLayout::new();
                for text in &texts {
                    let mut runs = one_run(text);
                    if let Some(split) = split {
                        runs[0].range.end = split;
                        runs.push(StyleRun {
                            range: split..u32::try_from(text.len())?,
                            font: 0,
                            style: 1,
                        });
                    }
                    let mut expected = Vec::new();
                    Typesetter::new().lay_out(text, &runs, &[], &fonts, &style, &mut expected)?;
                    paragraph.lay_out(text, &runs, &[], &fonts, &style)?;
                    if let Some(difference) =
                        first_group_difference(paragraph.line_groups(), &expected)
                    {
                        panic!("{text:?} {runs:?} {style:?}: {difference}");
                    }
                }
            }
        }
    }
    Ok(())
}

/// Lays out each of `texts` in one run of the first of `fonts` in one layout that lays out each
/// again, and returns an error that says where that layout first differs from a fresh layout of
/// the same text.
fn check_each_layout_is_fresh(
    fonts: &[FontInstance],
    texts: &[String],
    style: &ParagraphStyle<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut paragraph = ParagraphLayout::new();
    for text in texts {
        let runs = one_run(text);
        let mut expected = Vec::new();
        Typesetter::new().lay_out(text, &runs, &[], fonts, style, &mut expected)?;
        paragraph.lay_out(text, &runs, &[], fonts, style)?;
        if let Some(difference) = first_group_difference(paragraph.line_groups(), &expected) {
            return Err(format!("{text:?} {style:?}: {difference}").into());
        }
    }
    Ok(())
}

#[test]
fn a_change_that_a_lookup_reads_far_before_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let substitution = lookup_list(
        *b"calt",
        &[(6, &after_copies(7, 6, 68)), (1, &single(7, 3))],
    );
    let fonts = [streamed_font(vec![
        (*b"GSUB", substitution),
        (*b"GPOS", kerning(6, 18, -30)),
    ])?];
    let start = "x".repeat(130);
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}y")],
        &width(1000.0),
    )
}

#[test]
fn a_change_after_glyphs_that_a_lookup_skips_as_marks_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let classed = flagged_layout_table(
        &[(*b"calt", &[0])],
        &[(6, 8, &before_two(4, 7, 1)), (1, 0, &single(4, 3))],
    );
    let substituted = flagged_layout_table(
        &[(*b"calt", &[0, 1])],
        &[
            (1, 0, &single(6, 8)),
            (6, 8, &before_two(4, 7, 2)),
            (1, 0, &single(4, 3)),
        ],
    );
    let start = format!("a{}y", "x".repeat(100));
    for (substitution, mark) in [(classed, 6), (substituted, 8)] {
        let fonts = [streamed_font(vec![
            (*b"GSUB", substitution),
            (*b"GPOS", kerning(mark, 18, -30)),
            (*b"GDEF", mark_glyph(mark)),
        ])?];
        check_each_layout_is_fresh(
            &fonts,
            &[start.clone(), format!("{start}y")],
            &width(1000.0),
        )?;
    }
    Ok(())
}

#[test]
fn a_change_in_a_slanted_font_lays_out_as_a_fresh_layout() -> Result<(), Box<dyn std::error::Error>>
{
    let fonts = [FontInstance {
        matrix: FontMatrix {
            c: 0.25,
            ..FontMatrix::IDENTITY
        },
        ..streamed_font(vec![
            (*b"GSUB", lookups(*b"kern", 1, &single(7, 3))),
            (*b"GPOS", kerning(4, 5, -60)),
        ])?
    }];
    let start = format!("av{}", "x".repeat(100));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}y")],
        &width(1000.0),
    )
}

#[test]
fn a_change_in_text_that_shaping_reverses_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [streamed_font(vec![(*b"GSUB", final_form(13, 3))])?];
    let start = format!("\u{628}\u{202D}\u{627}{}", "1".repeat(105));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}\u{628}")],
        &width(1000.0),
    )
}

#[test]
fn layouts_can_be_shared_between_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<Typesetter>();
    shared::<ParagraphLayout>();
}

#[test]
fn a_paragraph_layout_keeps_its_text_out_of_debug_output() -> Result<(), Box<dyn std::error::Error>>
{
    let fonts = [streamed_font(Vec::new())?];
    let mut paragraph = ParagraphLayout::new();
    paragraph.lay_out("hidden", &one_run("hidden"), &[], &fonts, &width(100.0))?;
    assert!(!format!("{paragraph:?}").contains("hidden"));
    Ok(())
}

#[test]
fn a_mark_that_the_font_does_not_attach_takes_the_same_offset_wherever_shaping_starts()
-> Result<(), Box<dyn std::error::Error>> {
    let font = TestFont::new(&[("w", 59_977), ("x", 503), ("\u{301}", 0)])
        .outline(2, (53, 457), (0, 503))
        .outline(3, (-307, -101), (509, 701))
        .instance()?;
    let text = format!("{}x\u{301}", "w".repeat(1000));
    for step in 0..3000_u16 {
        let instance = FontInstance {
            point_size: f32::from(step).mul_add(0.000_37, 10.0),
            ..font.clone()
        };
        let mut shaped = [Vec::new(), Vec::new()];
        for (start, glyphs) in [0, 940].into_iter().zip(&mut shaped) {
            let properties = SegmentProperties {
                direction: WritingDirection::LeftToRight,
                script: *b"Latn",
                language: None,
                font_run_start: start,
                style_run_start: start,
                font_run_follows_mark: false,
                text_starts_line: true,
            };
            shape(&instance, &text, start..text.len(), &properties, glyphs)?;
            glyphs.drain(..glyphs.len() - 2);
        }
        assert_eq!(shaped[0], shaped[1], "{} points", instance.point_size);
    }
    Ok(())
}

#[test]
fn a_change_after_clusters_that_shaping_composes_into_marks_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let substitution = flagged_layout_table(
        &[(*b"calt", &[0])],
        &[(6, 8, &before_two(1, 2, 1)), (1, 0, &single(1, 7))],
    );
    let fonts = [TestFont::new(&[
        ("a", 500),
        ("y", 450),
        ("e", 500),
        ("\u{E9}", 500),
        ("\u{301}", 0),
        ("~", 500),
        ("", 520),
    ])
    .table(*b"GSUB", substitution)
    .table(*b"GPOS", kerning(4, 6, -30))
    .table(*b"GDEF", mark_glyph(4))
    .instance()?];
    let start = format!("a{}y", "e\u{301}".repeat(100));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}y")],
        &width(1000.0),
    )
}

#[test]
fn a_change_after_characters_that_arabic_joining_passes_over_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("\u{628}", 450), ("\u{FFF9}", 300), ("", 520)])
            .table(*b"GSUB", lookups(*b"init", 1, &single(1, 3)))
            .table(*b"GPOS", kerning(2, 2, -30))
            .instance()?,
    ];
    let start = format!("\u{628}{}", "\u{FFF9}".repeat(100));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}\u{628}")],
        &right_to_left(1000.0),
    )
}

#[test]
fn a_change_after_clusters_whose_letters_shaping_deletes_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let substitution = flagged_layout_table(
        &[(*b"calt", &[0, 1])],
        &[
            (2, 0, &sequence(3, &[])),
            (6, 8, &before_two(1, 2, 2)),
            (1, 0, &single(1, 6)),
        ],
    );
    let fonts = [TestFont::new(&[
        ("a", 500),
        ("y", 450),
        ("x", 500),
        ("\u{301}", 0),
        ("~", 500),
        ("", 520),
    ])
    .table(*b"GSUB", substitution)
    .table(*b"GPOS", kerning(4, 5, -30))
    .instance()?];
    let start = format!("a{}y", "x\u{301}".repeat(100));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}y")],
        &width(1000.0),
    )
}

#[test]
fn a_change_after_marks_that_shaping_turns_into_other_glyphs_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let start = format!("a{}y", "x".repeat(300));
    for (kind, replacement) in [
        (1, single(3, 5)),
        (2, sequence(3, &[5])),
        (3, alternates(3, &[5])),
        (4, ligature_subtable(3, &[(3, 5)])),
    ] {
        let substitution = flagged_layout_table(
            &[(*b"calt", &[0, 1])],
            &[
                (6, 8, &before_two(1, 2, 2)),
                (kind, 0, &replacement),
                (1, 0, &single(1, 4)),
            ],
        );
        let fonts = [
            TestFont::new(&[("a", 500), ("y", 450), ("x", 500), ("", 520), ("~", 500)])
                .table(*b"GSUB", substitution)
                .table(*b"GDEF", mark_glyph(3))
                .instance()?,
        ];
        check_each_layout_is_fresh(
            &fonts,
            &[start.clone(), format!("{start}y")],
            &width(1000.0),
        )?;
    }
    Ok(())
}

#[test]
fn a_change_after_joiners_that_shaping_turns_into_visible_glyphs_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let substitution = flagged_layout_table(
        &[(*b"calt", &[0, 1])],
        &[
            (6, 8, &before_two(1, 2, 2)),
            (1, 0, &single(5, 6)),
            (1, 0, &single(1, 4)),
        ],
    );
    let fonts = [TestFont::new(&[
        ("a", 500),
        ("y", 450),
        ("x", 500),
        ("", 520),
        ("\u{200D}", 0),
        ("~", 500),
    ])
    .table(*b"GSUB", substitution)
    .table(*b"GDEF", mark_glyph(3))
    .instance()?];
    let start = format!("a{}y", "x\u{200D}".repeat(130));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}y")],
        &width(1000.0),
    )
}

#[test]
fn a_change_after_more_ignored_glyphs_than_shaping_marks_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    for applied in [&[0, 1, 2, 3][..], &[0, 1, 2, 3, 6]] {
        let substitution = flagged_layout_table(
            &[(*b"calt", applied)],
            &[
                (6, 8, &after(2, &[&[7], &[1]], 4)),
                (6, 0, &after(2, &[&[4]], 4)),
                (6, 0, &after(3, &[&[4]], 5)),
                (1, 0, &single(4, 2)),
                (1, 0, &single(2, 4)),
                (1, 0, &single(3, 5)),
                (2, 0, &sequence(7, &[7; 255])),
            ],
        );
        let fonts = [TestFont::new(&[
            ("y", 450),
            ("x", 500),
            ("a", 500),
            ("", 520),
            ("", 540),
            ("\u{200B}\u{301}", 0),
            ("w", 480),
        ])
        .table(*b"GSUB", substitution)
        .table(*b"GPOS", kerning(2, 2, -30))
        .instance()?];
        for ignored in ["\u{200B}", "\u{301}"] {
            let start = format!("y{}w{}", ignored.repeat(255), "x".repeat(100));
            check_each_layout_is_fresh(
                &fonts,
                &[start.clone(), format!("{start}a")],
                &width(1000.0),
            )?;
        }
    }
    Ok(())
}

#[test]
fn a_change_after_marks_that_shaping_adds_and_deletes_again_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let marks = [&[7_u16][..], &[8; 256]].concat();
    let substitution = flagged_layout_table(
        &[(*b"calt", &[0, 1, 2, 3, 4])],
        &[
            (2, 0, &sequence(6, &marks)),
            (6, 8, &after(2, &[&[4, 7]], 5)),
            (6, 8, &after(3, &[&[4]], 6)),
            (1, 0, &single(4, 2)),
            (2, 0, &sequence(8, &[])),
            (1, 0, &single(2, 4)),
            (1, 0, &single(3, 5)),
        ],
    );
    let fonts = [TestFont::new(&[
        ("y", 450),
        ("x", 500),
        ("a", 500),
        ("", 520),
        ("", 540),
        ("z", 500),
        ("", 560),
        ("", 0),
    ])
    .table(*b"GSUB", substitution)
    .table(*b"GPOS", kerning(2, 2, -30))
    .table(*b"GDEF", mark_glyph(8))
    .instance()?];
    let start = format!("yz{}", "x".repeat(100));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}a")],
        &width(1000.0),
    )
}

#[test]
fn a_change_in_a_font_that_picks_random_alternates_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [
        TestFont::new(&[("x", 500), ("a", 500), ("", 520), ("", 540)])
            .table(*b"GSUB", lookups(*b"rand", 3, &alternates(1, &[3, 4])))
            .instance()?,
    ];
    let start = format!("x{}", "a".repeat(400));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}x")],
        &width(10_000.0),
    )
}

#[test]
fn a_change_after_a_letter_that_shaping_stretches_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("\u{628}", 450),
        ("\u{627}", 450),
        ("", 100),
        ("", 450),
        ("", 100),
    ])
    .table(*b"GSUB", lookups(*b"stch", 2, &sequence(1, &[3, 4, 5])))
    .instance()?];
    let start = format!("\u{628}{}", "\u{627}".repeat(257));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}\u{627}")],
        &right_to_left(10_000.0),
    )
}

#[test]
fn a_change_whose_glyphs_only_the_whole_text_has_room_for_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let gsub = flagged_layout_table(
        &[(*b"ccmp", &[0, 1])],
        &[
            (2, 0, &sequence(2, &[3; 300])),
            (2, 0, &sequence(3, &[4; 300])),
        ],
    );
    let fonts = [TestFont::new(&[("a", 500), ("b", 500), ("", 1), ("", 1)])
        .table(*b"GSUB", gsub)
        .instance()?];
    let start = "a".repeat(400);
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}b")],
        &width(1_000_000.0),
    )
}

#[test]
fn a_change_after_hanging_characters_that_reach_the_end_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("ab", 500),
        ("\u{A0} ", 250),
        ("-\u{2010}", 300),
        ("\u{AD}", 0),
    ])
    .table(*b"GPOS", kerning(1, 1, -30))
    .instance()?];
    let hanging = format!("a{}", "\u{A0}\u{AD}".repeat(19));
    for after in ["a", "\n", " ", "\u{2007}"] {
        let longer = format!("{hanging}{after}");
        check_each_layout_is_fresh(
            &fonts,
            &[longer.clone(), hanging.clone(), longer],
            &width(5.0),
        )?;
    }
    Ok(())
}

#[test]
fn a_change_after_spaces_without_an_advance_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let widening = bytes(&[
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &200_u16.to_be_bytes(),
        &coverage(3),
    ]);
    let widened = lookup_list(
        *b"kern",
        &[(8, &after(3, &[&[2], &[1]], 1)), (1, &widening)],
    );
    let fonts = [
        TestFont::new(&[("x", 500), ("y", 500), ("v", 500), ("a", 500), (" ", 0)])
            .table(*b"GPOS", widened)
            .instance()?,
    ];
    let start = format!("xyv{}", " ".repeat(66));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}\u{200C}a")],
        &width(1000.0),
    )
}

#[test]
fn a_fraction_slash_after_many_digits_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let fractions = lookup_list(
        *b"frac",
        &[(6, &after(2, &[&[1]], 1)), (3, &alternates(2, &[3, 4, 5]))],
    );
    let mut font = TestFont::new(&[
        ("a", 500),
        ("0123456789", 500),
        ("b", 400),
        ("c", 600),
        ("d", 700),
        ("\u{2044}", 300),
    ])
    .table(*b"GSUB", fractions)
    .instance()?;
    font.features = vec![FeatureSetting {
        tag: *b"frac",
        value: 2,
    }];
    let start = format!("a{}", "1".repeat(330));
    check_each_layout_is_fresh(
        &[font],
        &[start.clone(), format!("{start}\u{2044}1")],
        &width(10_000.0),
    )
}

#[test]
fn a_mark_that_shaping_splits_off_a_letter_keeps_its_kerning_beside_other_marks()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = [TestFont::new(&[
        ("a", 500),
        ("e", 500),
        ("\u{E9}", 500),
        ("\u{301}", 0),
        ("b", 500),
    ])
    .table(*b"GSUB", lookups(*b"ccmp", 2, &sequence(3, &[4, 2])))
    .table(*b"GPOS", kerning(1, 4, -200))
    .instance()?];
    let texts = ["a\u{E9}b", "a\u{E9}bb\u{301}"].map(str::to_owned);
    for text in &texts {
        let mut groups = Vec::new();
        Typesetter::new().lay_out(
            text,
            &one_run(text),
            &[],
            &fonts,
            &width(100.0),
            &mut groups,
        )?;
        let origins: Vec<f32> = groups[0].glyphs[..4].iter().map(|glyph| glyph.x).collect();
        assert_eq!(origins, [0.0, 3.0, 3.0, 8.0], "{text:?}");
    }
    check_each_layout_is_fresh(&fonts, &texts, &width(100.0))
}

#[test]
fn a_change_after_glyphs_that_a_chained_lookup_multiplies_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let multiplying = [1, 24, 2, 10, 20, 4, 7, 7, 7, 5, 1, 5, 1, 2, 2, 3]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    let substitution = flagged_layout_table(
        &[(*b"calt", &[0, 1, 2])],
        &[
            (6, 0, &between(&[&[1, 5]], &[2, 3], &[], 3)),
            (6, 0, &after(4, &[&[5]], 4)),
            (1, 0, &single(5, 3)),
            (2, 0, &multiplying),
            (1, 0, &single(4, 6)),
        ],
    );
    let fonts = [TestFont::new(&[
        ("y", 500),
        ("v", 500),
        ("x", 500),
        ("a", 500),
        ("", 520),
        ("", 480),
        ("", 100),
    ])
    .table(*b"GSUB", substitution)
    .table(*b"GPOS", kerning(3, 1, -30))
    .instance()?];
    let start = format!("yv{}", "x".repeat(130));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}a")],
        &width(1000.0),
    )
}

#[test]
fn an_append_after_one_that_marked_earlier_breaks_unsafe_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let before = [&[1, 2][..]; 64];
    let mut following = [&[2][..]; 8];
    following[7] = &[3];
    let substitution = layout_table(
        &[(*b"calt", &[0, 1, 2, 3])],
        &[
            (6, &between(&before, &[2], &following, 4)),
            (6, &between(&[&[5, 7]], &[2, 3], &[], 4)),
            (6, &after(4, &[&[5]], 5)),
            (1, &singles(&[(5, 2), (7, 3)])),
            (1, &singles(&[(2, 5), (3, 7)])),
            (1, &single(4, 6)),
        ],
    );
    let fonts = [TestFont::new(&[
        ("v", 500),
        ("x", 500),
        ("y", 500),
        ("a", 500),
        ("", 510),
        ("", 480),
        ("", 520),
    ])
    .table(*b"GSUB", substitution)
    .table(*b"GPOS", kerning(2, 2, -30))
    .instance()?];
    let start = format!("{}{}", "v".repeat(35), "x".repeat(65));
    check_each_layout_is_fresh(
        &fonts,
        &[
            start.clone(),
            format!("{start}yxxxx"),
            format!("{start}yxxxxa"),
        ],
        &width(1000.0),
    )
}

#[test]
fn a_change_after_marks_that_mirroring_brings_lays_out_as_a_fresh_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let multiplying = sequence(6, &[6; 256]);
    let joining = ligature_subtable(6, &[(6, 6)]);
    let absorbing = ligature_subtable(1, &[(6, 1)]);
    let (first, next) = (after(2, &[&[8], &[1]], 15), after(2, &[&[4]], 15));
    let (read, restoring) = (after(3, &[&[4]], 16), single(4, 2));
    let (pairing, keeping) = (after(2, &[&[2]], 17), single(2, 2));
    let (replacing, reading) = (single(2, 4), single(3, 5));
    let mut lookups: Vec<(u16, u16, &[u8])> = vec![
        (2, 0, &multiplying),
        (6, 8, &first),
        (6, 0, &next),
        (6, 0, &read),
        (1, 0, &restoring),
    ];
    lookups.extend([(4, 0, &*joining); 8]);
    lookups.extend([
        (4, 0, &*absorbing),
        (6, 0, &*pairing),
        (1, 0, &*replacing),
        (1, 0, &*reading),
        (1, 0, &*keeping),
    ]);
    let fonts = [TestFont::new(&[
        ("א", 450),
        ("ג", 500),
        ("ד", 500),
        ("", 520),
        ("", 540),
        ("(", 300),
        (")", 300),
        ("ב", 480),
    ])
    .table(
        *b"GSUB",
        flagged_layout_table(&[(*b"calt", &(0..15).collect::<Vec<_>>())], &lookups),
    )
    .table(*b"GDEF", glyph_classes(1, &[1, 1, 1, 1, 1, 3, 1, 1]))
    .instance()?];
    let start = format!("א)ב{}", "ג".repeat(100));
    check_each_layout_is_fresh(
        &fonts,
        &[start.clone(), format!("{start}ד")],
        &width(1000.0),
    )
}

#[test]
fn an_emoji_appended_to_right_to_left_text_takes_a_color_font()
-> Result<(), Box<dyn std::error::Error>> {
    let fonts = vec![
        TestFont::new(&[("אב⌚", 500), (" ", 250)]).instance()?,
        TestFont::new(&[("⌚", 1000)])
            .table(*b"COLR", color_layers(1))
            .instance()?,
    ];
    let mut provider = Provider::new(fonts, &[("⌚", 1)], &[]);
    let cache = FallbackCache::new();
    let mut paragraph = ParagraphLayout::new();
    for text in ["אב ", "אב ⌚"] {
        paragraph.lay_out_with_fallback(
            text,
            &one_run(text),
            &[],
            &mut provider,
            &cache,
            &ParagraphStyle::default(),
        )?;
    }
    let line_groups = paragraph.line_groups();
    let fonts: Vec<_> = line_groups[0].runs.iter().map(|run| run.font).collect();
    assert_eq!(fonts, [1, 0]);
    Ok(())
}

#[test]
fn an_append_asks_for_no_font_for_the_clusters_before_it() -> Result<(), Box<dyn std::error::Error>>
{
    let mut provider = Provider::new(fallback_fonts()?, &[], &[]);
    let cache = FallbackCache::new();
    let mut paragraph = ParagraphLayout::new();
    let stacked = format!("a{} ", "\u{301}".repeat(32));
    let mut text = format!("{}{}", stacked.repeat(3), "ab ".repeat(20));
    let mut asked = Vec::new();
    for appended in ["", "a", &stacked] {
        text.push_str(appended);
        provider.asked.clear();
        paragraph.lay_out_with_fallback(
            &text,
            &one_run(&text),
            &[],
            &mut provider,
            &cache,
            &ParagraphStyle::default(),
        )?;
        asked.push(provider.asked.len());
    }
    assert_eq!(asked[1], 0);
    assert_eq!(asked[2] * 3, asked[0]);
    Ok(())
}
