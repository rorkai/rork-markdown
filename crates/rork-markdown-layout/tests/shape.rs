//! Shapes text with fonts whose tables the tests write by hand, as the OpenType specification and
//! Apple's `trak` specification lay them out.
//!
//! The fonts have 1,000 units to the em, and glyph `n` is `n` × 100 units wide.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::font::{self, Font, TableData};
use rork_markdown_layout::shape::{
    Error, FeatureSetting, FontInstance, FontMatrix, SegmentProperties, ShapedGlyph, shape,
};

const GLYPH_COUNT: u16 = 12;

fn bytes(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn format_12(groups: &[(u32, u32)]) -> Vec<u8> {
    let mut groups = groups.to_vec();
    groups.sort_unstable();
    let count = u32::try_from(groups.len()).unwrap_or(0);
    let mut subtable = bytes(&[
        &12_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &(16 + 12 * count).to_be_bytes(),
        &0_u32.to_be_bytes(),
        &count.to_be_bytes(),
    ]);
    for (character, glyph) in groups {
        subtable.extend(bytes(&[
            &character.to_be_bytes(),
            &character.to_be_bytes(),
            &glyph.to_be_bytes(),
        ]));
    }
    subtable
}

fn format_4(character: u16, glyph: u16) -> Vec<u8> {
    let delta = glyph.wrapping_sub(character);
    bytes(&[
        &4_u16.to_be_bytes(),
        &32_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &character.to_be_bytes(),
        &0xFFFF_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &character.to_be_bytes(),
        &0xFFFF_u16.to_be_bytes(),
        &delta.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
    ])
}

fn character_map(subtables: &[((u16, u16), Vec<u8>)]) -> Vec<u8> {
    let count = u16::try_from(subtables.len()).unwrap_or(0);
    let mut offset = 4 + 8 * u32::from(count);
    let mut table = bytes(&[&0_u16.to_be_bytes(), &count.to_be_bytes()]);
    for ((platform, encoding), subtable) in subtables {
        table.extend(bytes(&[
            &platform.to_be_bytes(),
            &encoding.to_be_bytes(),
            &offset.to_be_bytes(),
        ]));
        offset += u32::try_from(subtable.len()).unwrap_or(0);
    }
    for (_, subtable) in subtables {
        table.extend(subtable);
    }
    table
}

fn head() -> Vec<u8> {
    let mut table = vec![0_u8; 54];
    table[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
    table[12..16].copy_from_slice(&0x5F0F_3CF5_u32.to_be_bytes());
    table[18..20].copy_from_slice(&1000_u16.to_be_bytes());
    table
}

fn hhea() -> Vec<u8> {
    let mut table = vec![0_u8; 36];
    table[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
    table[34..36].copy_from_slice(&GLYPH_COUNT.to_be_bytes());
    table
}

fn hmtx() -> Vec<u8> {
    (0..GLYPH_COUNT)
        .flat_map(|glyph| bytes(&[&(glyph * 100).to_be_bytes(), &0_i16.to_be_bytes()]))
        .collect()
}

fn maxp() -> Vec<u8> {
    bytes(&[&0x0000_5000_u32.to_be_bytes(), &GLYPH_COUNT.to_be_bytes()])
}

/// Returns a `STAT` table with no axes, which HarfRust needs before it applies a `trak` table.
fn stat() -> Vec<u8> {
    bytes(&[
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &2_u16.to_be_bytes(),
    ])
}

/// Returns a `trak` table whose normal track adds 0 units at 10 points and 100 units at 20.
fn trak() -> Vec<u8> {
    bytes(&[
        &0x0001_0000_u32.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &12_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &28_u32.to_be_bytes(),
        &0_i32.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &36_u16.to_be_bytes(),
        &(10_i32 << 16).to_be_bytes(),
        &(20_i32 << 16).to_be_bytes(),
        &0_i16.to_be_bytes(),
        &100_i16.to_be_bytes(),
    ])
}

/// Returns a `GSUB` or `GPOS` table whose `feature`, for every script, has one lookup of
/// `lookup_type` with `subtable` as its only subtable.
fn lookups(feature: [u8; 4], lookup_type: u16, subtable: &[u8]) -> Vec<u8> {
    flagged_lookups(feature, lookup_type, 0, subtable)
}

/// Returns the table that [`lookups`] returns, with `flag` as the lookup flag of its lookup.
fn flagged_lookups(feature: [u8; 4], lookup_type: u16, flag: u16, subtable: &[u8]) -> Vec<u8> {
    bytes(&[
        &0x0001_0000_u32.to_be_bytes(),
        &10_u16.to_be_bytes(),
        &30_u16.to_be_bytes(),
        &44_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        b"DFLT",
        &8_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0xFFFF_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &feature,
        &8_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &lookup_type.to_be_bytes(),
        &flag.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        subtable,
    ])
}

/// Returns `table`, a table of version 1.0 that [`lookups`] wrote, as a table of version 1.2 that
/// reaches its script and feature lists through the 32-bit offsets of that version, which leaves
/// their 16-bit offsets at 0.
fn version_1_2(table: &[u8]) -> Vec<u8> {
    bytes(&[
        &0x0001_0002_u32.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &60_u16.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &26_u32.to_be_bytes(),
        &46_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &table[10..],
    ])
}

/// Returns a `GSUB` table with a contextual substitution in format 3 that applies itself again to
/// glyph 1, so its nesting has no end.
fn gsub_calling_itself() -> Vec<u8> {
    lookups(
        *b"ccmp",
        5,
        &bytes(&[
            &3_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &12_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
        ]),
    )
}

/// Returns a `GSUB` table with a single substitution in format 3, whose delta has 24 bits, that
/// turns glyph 1 into glyph 65,536.
fn gsub_past_16_bit_glyphs() -> Vec<u8> {
    lookups(
        *b"ccmp",
        1,
        &bytes(&[
            &3_u16.to_be_bytes(),
            &9_u32.to_be_bytes(),
            &[0, 0xFF, 0xFF],
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
        ]),
    )
}

/// Returns a `GPOS` table whose `feature` draws glyphs 1 and 3 100 units to the right of their pen
/// positions and 200 units above them, and widens their advances by 300 units.
fn gpos_moving_glyphs_1_and_3(feature: [u8; 4]) -> Vec<u8> {
    lookups(
        feature,
        1,
        &bytes(&[
            &1_u16.to_be_bytes(),
            &12_u16.to_be_bytes(),
            &0x0007_u16.to_be_bytes(),
            &100_i16.to_be_bytes(),
            &200_i16.to_be_bytes(),
            &300_i16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &2_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &3_u16.to_be_bytes(),
        ]),
    )
}

/// Returns a `GPOS` table whose `kern` feature adds 300 units to the advance of glyph 0.
fn gpos_advancing_glyph_0() -> Vec<u8> {
    lookups(
        *b"kern",
        1,
        &bytes(&[
            &1_u16.to_be_bytes(),
            &8_u16.to_be_bytes(),
            &0x0004_u16.to_be_bytes(),
            &300_i16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
        ]),
    )
}

/// Returns a `GPOS` table whose `mark` feature attaches glyph 3 by its anchor at the origin to the
/// anchor of glyph 1 at 150 units to the right of its origin and 500 units above it.
fn gpos_attaching_glyph_3_to_glyph_1() -> Vec<u8> {
    lookups(
        *b"mark",
        4,
        &bytes(&[
            &1_u16.to_be_bytes(),
            &12_u16.to_be_bytes(),
            &18_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &24_u16.to_be_bytes(),
            &36_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &3_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &6_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &0_i16.to_be_bytes(),
            &0_i16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &4_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &150_i16.to_be_bytes(),
            &500_i16.to_be_bytes(),
        ]),
    )
}

/// Returns a `GDEF` table that classes glyph 3 as a mark, which loses its advance in shaping.
fn gdef_marking_glyph_3() -> Vec<u8> {
    bytes(&[
        &0x0001_0000_u32.to_be_bytes(),
        &12_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &3_u16.to_be_bytes(),
        &3_u16.to_be_bytes(),
        &3_u16.to_be_bytes(),
    ])
}

/// Returns a `GSUB` table whose `feature` turns glyph 1 into glyph 2.
fn gsub_turning_1_into_2(feature: [u8; 4]) -> Vec<u8> {
    lookups(
        feature,
        1,
        &bytes(&[
            &1_u16.to_be_bytes(),
            &6_u16.to_be_bytes(),
            &1_i16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
        ]),
    )
}

fn font(cmap: Vec<u8>, extra: Vec<([u8; 4], Vec<u8>)>) -> Result<Font, font::Error> {
    let mut tables: HashMap<[u8; 4], TableData> = [
        (*b"cmap", cmap),
        (*b"head", head()),
        (*b"hhea", hhea()),
        (*b"hmtx", hmtx()),
        (*b"maxp", maxp()),
    ]
    .into_iter()
    .chain(extra)
    .map(|(tag, data)| (tag, TableData::from_owner(data)))
    .collect();
    tables.shrink_to_fit();
    Font::from_tables(move |tag| tables.get(&tag).cloned())
}

/// Returns a `GPOS` or `GSUB` table with no scripts, features or lookups, which keeps HarfRust
/// from positioning marks on its own.
fn empty_layout() -> Vec<u8> {
    [
        0x0001_0000_u32.to_be_bytes().as_slice(),
        &10_u16.to_be_bytes(),
        &12_u16.to_be_bytes(),
        &14_u16.to_be_bytes(),
        &[0; 6],
    ]
    .concat()
}

fn latin_font() -> Result<Font, font::Error> {
    font(
        character_map(&[(
            (3, 10),
            format_12(&[
                (u32::from('a'), 1),
                (u32::from('ñ'), 2),
                (u32::from('b'), 3),
                (u32::from(' '), 4),
                (u32::from('c'), 5),
                (u32::from('א'), 6),
                (u32::from('ב'), 7),
                (u32::from('ג'), 8),
            ]),
        )]),
        Vec::new(),
    )
}

fn properties(direction: WritingDirection, script: [u8; 4]) -> SegmentProperties<'static> {
    SegmentProperties {
        direction,
        script,
        language: None,
        font_run_start: 0,
        style_run_start: 0,
        font_run_follows_mark: false,
        text_starts_line: true,
    }
}

fn shaped(
    instance: &FontInstance,
    text: &str,
    range: std::ops::Range<usize>,
) -> Result<Vec<ShapedGlyph>, Error> {
    let mut glyphs = Vec::new();
    shape(
        instance,
        text,
        range,
        &properties(WritingDirection::LeftToRight, *b"Latn"),
        &mut glyphs,
    )?;
    Ok(glyphs)
}

#[test]
fn glyphs_count_bytes_of_the_paragraph_and_advance_in_points() {
    let instance =
        FontInstance::with_point_size(latin_font().expect("the font has a character map"), 20.0);
    let glyphs = shaped(&instance, "añb c", 1..4).expect("the text shapes");
    let summary: Vec<(u16, u32, f64)> = glyphs
        .iter()
        .map(|glyph| (glyph.id, glyph.cluster, glyph.x_advance))
        .collect();
    assert_eq!(summary, [(2, 1, 4.0), (3, 3, 6.0)]);
}

#[test]
fn right_to_left_glyphs_come_in_visual_order() {
    let instance =
        FontInstance::with_point_size(latin_font().expect("the font has a character map"), 10.0);
    let mut glyphs = Vec::new();
    shape(
        &instance,
        "אבג",
        0..6,
        &properties(WritingDirection::RightToLeft, *b"Hebr"),
        &mut glyphs,
    )
    .expect("the text shapes");
    let summary: Vec<(u16, u32)> = glyphs
        .iter()
        .map(|glyph| (glyph.id, glyph.cluster))
        .collect();
    assert_eq!(summary, [(8, 4), (7, 2), (6, 0)]);
}

/// Without a `GSUB` table, HarfRust joins Arabic letters through the presentation forms in the
/// character map, so this font draws beh in each of its forms with a glyph of its own.
#[test]
fn the_text_around_the_range_joins_arabic_letters() {
    let arabic = font(
        character_map(&[(
            (3, 10),
            format_12(&[
                (0x0628, 1),
                (0xFE8F, 2),
                (0xFE90, 3),
                (0xFE91, 4),
                (0xFE92, 5),
            ]),
        )]),
        Vec::new(),
    )
    .expect("the font has a character map");
    let instance = FontInstance::with_point_size(arabic, 10.0);
    let ids = |range| {
        let mut glyphs = Vec::new();
        shape(
            &instance,
            "بب",
            range,
            &properties(WritingDirection::RightToLeft, *b"Arab"),
            &mut glyphs,
        )
        .map(|()| glyphs.iter().map(|glyph| glyph.id).collect::<Vec<u16>>())
    };
    assert_eq!(ids(0..4), Ok(vec![3, 4]));
    assert_eq!(ids(0..2), Ok(vec![4]));
    assert_eq!(ids(2..4), Ok(vec![3]));
}

#[test]
fn shaping_maps_characters_as_the_font_does() {
    let symbol = font(
        character_map(&[
            ((0, 3), format_12(&[(0xF041, 2)])),
            ((3, 0), format_4(0xF041, 2)),
        ]),
        Vec::new(),
    )
    .expect("the font has a character map");
    assert_eq!(symbol.glyph('A'), None);
    let instance = FontInstance::with_point_size(symbol, 10.0);
    let ids: Vec<u16> = shaped(&instance, "A\u{F041}", 0..4)
        .expect("the text shapes")
        .iter()
        .map(|glyph| glyph.id)
        .collect();
    assert_eq!(ids, [0, 2]);
}

/// Without layout tables, HarfRust puts a presentation form in place of a Hebrew letter and its
/// point, of lam and alef, or of an Arabic letter where it joins, whenever the character map gives
/// the form a glyph.
#[test]
fn macintosh_subtables_shape_presentation_forms_as_a_core_text_line_does() {
    let macintosh = font(
        character_map(&[
            ((1, 4), format_4(0xE4, 5)),
            ((1, 4), format_4(0xC7, 9)),
            ((1, 4), format_4(0xCE, 10)),
            ((1, 4), format_4(0xEC, 11)),
            ((1, 5), format_4(0xE1, 3)),
            ((1, 5), format_4(0xC6, 4)),
            ((1, 5), format_4(0xCC, 7)),
            ((1, 5), format_4(0xE5, 6)),
            ((1, 5), format_4(0xC8, 8)),
            ((1, 5), format_4(0xE9, 1)),
            ((1, 5), format_4(0x81, 2)),
        ]),
        Vec::new(),
    )
    .expect("the font has a character map");
    let instance = FontInstance::with_point_size(macintosh, 10.0);
    let ids = |text: &str, script| {
        let mut glyphs = Vec::new();
        shape(
            &instance,
            text,
            0..text.len(),
            &properties(WritingDirection::RightToLeft, script),
            &mut glyphs,
        )
        .map(|()| glyphs.iter().map(|glyph| glyph.id).collect::<Vec<u16>>())
    };
    assert_eq!(ids("لا", *b"Arab"), Ok(vec![9, 5]));
    assert_eq!(ids("خ", *b"Arab"), Ok(vec![10]));
    assert_eq!(ids("בּ", *b"Hebr"), Ok(vec![4, 3]));
    assert_eq!(ids("וּ", *b"Hebr"), Ok(vec![8]));
    assert_eq!(ids("יַ", *b"Hebr"), Ok(vec![7, 1]));
}

/// Core Text tracks `.SFUI-Regular` by its `trak` table and Helvetica, which has none, not at all,
/// and it adds the tracking only to a glyph with an advance in the font's `hmtx` table, so the
/// instance gives the tracking. Glyph 0 of the test font has no advance in that table and takes
/// 300 units from positioning.
#[test]
fn the_instance_gives_the_tracking_that_each_glyph_with_an_advance_takes() {
    let tracked = font(
        character_map(&[((3, 10), format_12(&[(u32::from('a'), 1)]))]),
        vec![
            (*b"STAT", stat()),
            (*b"trak", trak()),
            (*b"GPOS", gpos_advancing_glyph_0()),
        ],
    )
    .expect("the font has a character map");
    let advances = |tracking: i32| {
        let instance = FontInstance {
            tracking,
            ..FontInstance::with_point_size(tracked.clone(), 20.0)
        };
        shaped(&instance, "ab", 0..2).map(|glyphs| {
            glyphs
                .iter()
                .map(|glyph| (glyph.id, glyph.x_advance))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(advances(0), Ok(vec![(1, 2.0), (0, 6.0)]));
    assert_eq!(advances(-50), Ok(vec![(1, 1.0), (0, 6.0)]));
}

/// Core Text adds the tracking of `.SFDevanagari-Regular` to the advance of क before the font's
/// positioning, so the vowel sign of के that the font attaches to क stays where it is without
/// tracking, and the anusvara of में that the font moves without attaching it moves with the
/// tracking. In the test fonts, glyph 3 is a mark that one `GPOS` table attaches to glyph 1 and
/// another moves along with glyph 1.
#[test]
fn tracking_moves_a_mark_only_when_the_font_does_not_attach_it() {
    let marked = |gpos: Vec<u8>| {
        font(
            character_map(&[((3, 10), format_12(&[(u32::from('a'), 1), (0x0301, 3)]))]),
            vec![(*b"GPOS", gpos), (*b"GDEF", gdef_marking_glyph_3())],
        )
        .expect("the font has a character map")
    };
    let (attached, moved) = (
        marked(gpos_attaching_glyph_3_to_glyph_1()),
        marked(gpos_moving_glyphs_1_and_3(*b"mark")),
    );
    let origins = |font: &Font, tracking: i32| {
        let instance = FontInstance {
            tracking,
            ..FontInstance::with_point_size(font.clone(), 20.0)
        };
        shaped(&instance, "a\u{301}", 0.."a\u{301}".len()).map(|glyphs| {
            let mut pen = 0.0;
            glyphs
                .iter()
                .map(|glyph| {
                    let origin = (glyph.id, pen + f64::from(glyph.x_offset), glyph.y_offset);
                    pen += glyph.x_advance;
                    (origin, glyph.x_advance)
                })
                .collect::<Vec<_>>()
        })
    };
    let mark = ((3, 3.0, 10.0), 0.0);
    assert_eq!(origins(&attached, 0), Ok(vec![((1, 0.0, 0.0), 2.0), mark]));
    assert_eq!(
        origins(&attached, 100),
        Ok(vec![((1, 0.0, 0.0), 4.0), mark])
    );
    assert_eq!(
        origins(&moved, 0),
        Ok(vec![((1, 2.0, 4.0), 8.0), ((3, 10.0, 4.0), 0.0)])
    );
    assert_eq!(
        origins(&moved, 100),
        Ok(vec![((1, 2.0, 4.0), 10.0), ((3, 12.0, 4.0), 0.0)])
    );
}

/// The table here gives 0 units at 10 points and 100 at 20, which interpolate from 20 points down
/// to just below 45 at 14.5 points, so `e` advances 13 points there and not the 14 that 45 units
/// would give.
#[test]
fn an_instance_that_enlarges_small_emoji_tracks_and_rounds_its_advances() {
    let emoji = |tables: Vec<([u8; 4], Vec<u8>)>| {
        font(
            character_map(&[(
                (3, 10),
                format_12(&[
                    (u32::from('a'), 10),
                    (u32::from('b'), 1),
                    (u32::from('c'), 3),
                    (u32::from('d'), 5),
                    (u32::from('e'), 7),
                ]),
            )]),
            tables,
        )
        .expect("the font has a character map")
    };
    let (tracked, described) = (
        emoji(vec![(*b"trak", trak())]),
        emoji(vec![(*b"STAT", stat()), (*b"trak", trak())]),
    );
    let advances_in = |font: &Font, text: &str, point_size: f32, enlarges_small_emoji: bool| {
        let instance = FontInstance {
            enlarges_small_emoji,
            ..FontInstance::with_point_size(font.clone(), point_size)
        };
        shaped(&instance, text, 0..text.len()).map(|glyphs| {
            glyphs
                .iter()
                .map(|glyph| glyph.x_advance)
                .collect::<Vec<f64>>()
        })
    };
    let advances = |text: &str, point_size: f32, enlarges_small_emoji: bool| {
        advances_in(&tracked, text, point_size, enlarges_small_emoji)
    };
    assert_eq!(advances("ab", 20.0, false), Ok(vec![20.0, 2.0]));
    assert_eq!(advances("ab", 17.0, true), Ok(vec![22.0, 3.0]));
    assert_eq!(advances("ab", 12.0, true), Ok(vec![15.0, 2.0]));
    assert_eq!(advances("ab", 32.0, true), Ok(vec![35.0, 6.0]));
    assert_eq!(advances("ab", 10.98, true), Ok(vec![14.0, 1.0]));
    assert_eq!(advances("c", 14.9, true), Ok(vec![7.0]));
    assert_eq!(advances("d", 52.5, true), Ok(vec![32.0]));
    assert_eq!(advances("e", 14.5, true), Ok(vec![13.0]));
    assert_eq!(
        advances_in(&described, "ab", 32.0, true),
        Ok(vec![35.0, 6.0])
    );
}

/// Core Text draws the second person of `"\u{1FAF1}\u{1F3FB}\u{200D}\u{1FAF2}\u{1F3FE}"` at
/// the first one's origin and gives the first no advance, where shaping offsets the second back
/// over the first, as on macOS 27.0.1 (2026-12-18). Between two Hebrew letters it draws them in
/// visual order at one origin too, where shaping offsets the first forward over the second. Here
/// `a` shapes into glyphs 1 and 2, and positioning moves glyph 2 back over glyph 1 left to right,
/// and glyph 1 forward over glyph 2 right to left, where they keep their order.
#[test]
fn an_instance_that_enlarges_small_emoji_draws_glyphs_offset_over_their_cluster_at_one_origin() {
    let multiple = bytes(&[
        &1_u16.to_be_bytes(),
        &14_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
    ]);
    let pair = |glyph: u16, offset: i16| {
        let moved = bytes(&[
            &1_u16.to_be_bytes(),
            &8_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &offset.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &glyph.to_be_bytes(),
        ]);
        font(
            character_map(&[(
                (3, 10),
                format_12(&[(u32::from('a'), 1), (u32::from('b'), 3)]),
            )]),
            vec![
                (*b"GSUB", lookups(*b"ccmp", 2, &multiple)),
                (*b"GPOS", lookups(*b"kern", 1, &moved)),
            ],
        )
        .expect("the font has a character map")
    };
    let placed = |(glyph, offset): (u16, i16), direction: WritingDirection, c: f32| {
        let instance = FontInstance {
            enlarges_small_emoji: true,
            matrix: FontMatrix {
                a: 1.0,
                b: 0.0,
                c,
                d: 1.0,
            },
            ..FontInstance::with_point_size(pair(glyph, offset), 17.0)
        };
        let mut glyphs = Vec::new();
        let mut pen = 0.0;
        shape(
            &instance,
            "ab",
            0..2,
            &properties(direction, *b"Latn"),
            &mut glyphs,
        )
        .map(|()| {
            glyphs
                .iter()
                .map(|glyph| {
                    let origin = pen + f64::from(glyph.x_offset);
                    pen += glyph.x_advance;
                    (glyph.id, origin, glyph.x_advance)
                })
                .collect::<Vec<(u16, f64, f64)>>()
        })
    };
    let together = vec![(1, 0.0, 0.0), (2, 0.0, 4.0), (3, 4.0, 6.0)];
    assert_eq!(
        placed((2, -100), WritingDirection::LeftToRight, 0.0),
        Ok(together.clone())
    );
    assert_eq!(
        placed((2, -100), WritingDirection::LeftToRight, 0.25),
        Ok(together)
    );
    assert_eq!(
        placed((1, 100), WritingDirection::RightToLeft, 0.0),
        Ok(vec![(3, 0.0, 6.0), (1, 6.0, 0.0), (2, 6.0, 4.0)])
    );
}

#[test]
fn lookups_past_harfrust_limits_fail_to_shape() {
    let looping = font(
        character_map(&[((3, 10), format_12(&[(u32::from('a'), 1)]))]),
        vec![(*b"GSUB", gsub_calling_itself())],
    )
    .expect("the font has a character map");
    let instance = FontInstance::with_point_size(looping, 10.0);
    assert_eq!(shaped(&instance, "a", 0..1), Err(Error::Shaping));
}

/// A font with an acute accent, `a` and a dotted circle at 10 points.
fn marks() -> Result<FontInstance, font::Error> {
    let font = font(
        character_map(&[(
            (3, 10),
            format_12(&[(0x0301, 1), (u32::from('a'), 2), (0x25CC, 3)]),
        )]),
        Vec::new(),
    )?;
    Ok(FontInstance::with_point_size(font, 10.0))
}

#[test]
fn a_combining_accent_that_starts_the_paragraph_gets_no_dotted_circle() {
    let instance = marks().expect("the font has a character map");
    let ids: Vec<u16> = shaped(&instance, "\u{301}a", 0..3)
        .expect("the text shapes")
        .iter()
        .map(|glyph| glyph.id)
        .collect();
    assert_eq!(ids, [1, 2]);
}

#[test]
fn a_vowel_sign_without_a_base_gets_a_dotted_circle_only_in_a_font_with_gsub() {
    let cmap = || character_map(&[((3, 10), format_12(&[(0x1703, 1), (0x1712, 2), (0x25CC, 3)]))]);
    let ids = |font: Font| {
        let instance = FontInstance::with_point_size(font, 10.0);
        let mut glyphs = Vec::new();
        let properties = properties(WritingDirection::LeftToRight, *b"Tglg");
        shape(
            &instance,
            "\u{1712}\u{1703}",
            0..6,
            &properties,
            &mut glyphs,
        )
        .expect("the text shapes");
        glyphs.iter().map(|glyph| glyph.id).collect::<Vec<_>>()
    };
    let without = font(cmap(), Vec::new()).expect("the font has a character map");
    assert_eq!(ids(without), [2, 1]);
    let mut tagalog = gsub_turning_1_into_2(*b"zzzz");
    let script = tagalog
        .windows(4)
        .position(|tag| tag == b"DFLT")
        .expect("the table lists a script");
    tagalog[script..script + 4].copy_from_slice(b"tglg");
    let with = font(cmap(), vec![(*b"GSUB", tagalog)]).expect("the font has a character map");
    assert_eq!(ids(with), [3, 2, 1]);
}

#[test]
fn a_mark_that_starts_the_range_is_unsafe_to_concatenate() {
    let instance = marks().expect("the font has a character map");
    let flags: Vec<bool> = shaped(&instance, "\t\u{301}a", 1..4)
        .expect("the text shapes")
        .iter()
        .map(|glyph| glyph.unsafe_to_concat)
        .collect();
    assert_eq!(flags, [true, false]);
}

#[test]
fn a_mark_after_hidden_characters_at_a_line_start_stays_unsafe_wherever_the_range_starts() {
    let instance = marks().expect("the font has a character map");
    let flags = |text: &str, last: u32| -> Vec<(bool, bool)> {
        shaped(&instance, text, 0..text.len())
            .expect("the text shapes")
            .iter()
            .filter(|glyph| glyph.cluster <= last)
            .map(|glyph| (glyph.unsafe_to_break, glyph.unsafe_to_concat))
            .collect()
    };
    let spaced = FontInstance::with_point_size(
        font(
            character_map(&[(
                (3, 10),
                format_12(&[(0x0301, 1), (u32::from('a'), 2), (u32::from(' '), 3)]),
            )]),
            vec![(*b"GPOS", empty_layout())],
        )
        .expect("the font has a character map"),
        10.0,
    );
    let inner: Vec<(u32, bool, bool)> = shaped(&spaced, "a\u{2028}\u{200B}\u{301}a", 0..10)
        .expect("the text shapes")
        .iter()
        .filter(|glyph| (4..=7).contains(&glyph.cluster))
        .map(|glyph| (glyph.cluster, glyph.unsafe_to_break, glyph.unsafe_to_concat))
        .collect();
    assert!(
        !inner.is_empty()
            && inner
                .iter()
                .all(|&(_, unsafe_to_break, concat)| unsafe_to_break && concat)
    );
    let far = format!("{}\u{301}a", "\u{200B}".repeat(256));
    let concatenation: Vec<bool> = flags(&far, 768).iter().map(|&(_, concat)| concat).collect();
    assert!(!concatenation.is_empty() && concatenation.iter().all(|&concat| concat));
}

#[test]
fn a_digit_that_decides_the_direction_of_a_leading_mark_is_unsafe_to_break_and_to_concatenate() {
    let instance = FontInstance::with_point_size(
        font(
            character_map(&[(
                (3, 10),
                format_12(&[(0x07A6, 1), (0x07A7, 2), (u32::from('1'), 3)]),
            )]),
            Vec::new(),
        )
        .expect("the font has a character map"),
        10.0,
    );
    let mut glyphs = Vec::new();
    shape(
        &instance,
        "\u{7A6}\u{7A7}1",
        0..5,
        &properties(WritingDirection::LeftToRight, *b"Thaa"),
        &mut glyphs,
    )
    .expect("the text shapes");
    let digit: Vec<(bool, bool)> = glyphs
        .iter()
        .filter(|glyph| glyph.cluster == 4)
        .map(|glyph| (glyph.unsafe_to_break, glyph.unsafe_to_concat))
        .collect();
    assert_eq!(digit, [(true, true)]);
}

#[test]
fn a_right_to_left_mark_that_starts_a_line_is_unsafe_to_concatenate_up_to_visible_text() {
    let instance = marks().expect("the font has a character map");
    let flags = |text: &str| {
        let mut glyphs = Vec::new();
        shape(
            &instance,
            text,
            0..text.len(),
            &properties(WritingDirection::RightToLeft, *b"Hebr"),
            &mut glyphs,
        )
        .expect("the text shapes");
        glyphs.sort_by_key(|glyph| glyph.cluster);
        glyphs
            .iter()
            .map(|glyph| (glyph.cluster, glyph.unsafe_to_concat))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        flags("\u{301}  a a"),
        [
            (0, true),
            (2, true),
            (3, true),
            (4, true),
            (5, false),
            (6, false)
        ]
    );
    assert_eq!(flags("\u{301}  "), [(0, true), (2, true), (3, true)]);
}

#[test]
fn a_hidden_mark_that_starts_a_range_is_unsafe_to_concatenate_up_to_the_text_after_it() {
    let selector = FontInstance::with_point_size(
        font(
            character_map(&[(
                (3, 10),
                format_12(&[
                    (0x0301, 1),
                    (u32::from('a'), 2),
                    (u32::from(' '), 3),
                    (0xFE0E, 4),
                ]),
            )]),
            Vec::new(),
        )
        .expect("the font has a character map"),
        10.0,
    );
    let marks = marks().expect("the font has a character map");
    for (instance, text) in [
        (&marks, "\u{FE0F}a"),
        (&selector, "\u{FE0E}\u{200B}\u{301}a"),
        (&selector, "\u{34F}a"),
    ] {
        let mut glyphs = Vec::new();
        shape(
            instance,
            text,
            0..text.len(),
            &properties(WritingDirection::LeftToRight, *b"Latn"),
            &mut glyphs,
        )
        .expect("the text shapes");
        let last = u32::try_from(text.len() - 1).expect("the text is short");
        let leading = glyphs.iter().filter(|glyph| glyph.cluster < last);
        assert!(
            leading.clone().count() > 0 && leading.into_iter().all(|glyph| glyph.unsafe_to_concat),
            "{text:?}"
        );
    }
}

#[test]
fn a_range_of_hidden_characters_before_a_mark_is_unsafe_to_concatenate() {
    let instance = FontInstance::with_point_size(
        font(
            character_map(&[(
                (3, 10),
                format_12(&[(0x0301, 1), (u32::from('a'), 2), (u32::from(' '), 3)]),
            )]),
            Vec::new(),
        )
        .expect("the font has a character map"),
        10.0,
    );
    let text = "\u{200B}\u{200B}\u{200B}\u{301}a";
    let mut glyphs = Vec::new();
    shape(
        &instance,
        text,
        0..6,
        &properties(WritingDirection::LeftToRight, *b"Latn"),
        &mut glyphs,
    )
    .expect("the text shapes");
    assert_eq!(glyphs.len(), 2);
    assert!(glyphs.iter().all(|glyph| glyph.unsafe_to_concat));
}

#[test]
fn a_selector_that_the_font_maps_is_no_leading_mark_in_right_to_left_text() {
    let instance = FontInstance::with_point_size(
        font(
            character_map(&[(
                (3, 10),
                format_12(&[(0x05D0, 1), (u32::from(' '), 2), (0xFE0E, 3)]),
            )]),
            Vec::new(),
        )
        .expect("the font has a character map"),
        10.0,
    );
    let text = "\u{200B}\u{FE0E}  \u{5D0}";
    let mut glyphs = Vec::new();
    shape(
        &instance,
        text,
        0..text.len(),
        &properties(WritingDirection::RightToLeft, *b"Hebr"),
        &mut glyphs,
    )
    .expect("the text shapes");
    let after_selector = glyphs.iter().filter(|glyph| glyph.cluster >= 6);
    assert_eq!(after_selector.clone().count(), 3);
    assert!(
        after_selector
            .into_iter()
            .all(|glyph| !glyph.unsafe_to_concat)
    );
}

#[test]
fn a_hidden_character_that_starts_a_range_before_a_letter_stays_safe_to_concatenate() {
    let instance = FontInstance::with_point_size(
        font(
            character_map(&[(
                (3, 10),
                format_12(&[(u32::from('a'), 1), (u32::from(' '), 2)]),
            )]),
            Vec::new(),
        )
        .expect("the font has a character map"),
        10.0,
    );
    let text = "\u{200B}a";
    let mut glyphs = Vec::new();
    shape(
        &instance,
        text,
        0..text.len(),
        &properties(WritingDirection::LeftToRight, *b"Latn"),
        &mut glyphs,
    )
    .expect("the text shapes");
    assert_eq!(glyphs.len(), 2);
    assert!(glyphs.iter().all(|glyph| !glyph.unsafe_to_concat));
}

#[test]
fn digits_around_a_fraction_slash_keep_their_glyphs() {
    let fractions = font(
        character_map(&[(
            (3, 10),
            format_12(&[(u32::from('1'), 1), (0x2044, 3), (u32::from('2'), 5)]),
        )]),
        vec![(*b"GSUB", gsub_turning_1_into_2(*b"frac"))],
    )
    .expect("the font has a character map");
    let instance = FontInstance::with_point_size(fractions, 10.0);
    let ids: Vec<u16> = shaped(&instance, "1\u{2044}2", 0..5)
        .expect("the text shapes")
        .iter()
        .map(|glyph| glyph.id)
        .collect();
    assert_eq!(ids, [1, 3, 5]);
}

#[test]
fn a_feature_setting_applies_a_feature_that_shaping_leaves_off() {
    let fractions = font(
        character_map(&[(
            (3, 10),
            format_12(&[(u32::from('1'), 1), (0x2044, 3), (u32::from('2'), 5)]),
        )]),
        vec![(*b"GSUB", gsub_turning_1_into_2(*b"frac"))],
    )
    .expect("the font has a character map");
    let on = FeatureSetting {
        tag: *b"frac",
        value: 1,
    };
    let off = FeatureSetting { value: 0, ..on };
    for (features, expected) in [(vec![on], [2, 3, 5]), (vec![on, off], [1, 3, 5])] {
        let instance = FontInstance {
            features,
            ..FontInstance::with_point_size(fractions.clone(), 10.0)
        };
        let ids: Vec<u16> = shaped(&instance, "1\u{2044}2", 0..5)
            .expect("the text shapes")
            .iter()
            .map(|glyph| glyph.id)
            .collect();
        assert_eq!(ids, expected);
    }
}

#[test]
fn only_the_features_that_core_text_ignores_leave_horizontal_text_as_it_is() {
    for (tag, expected) in [
        (*b"vert", 1),
        (*b"vkna", 1),
        (*b"falt", 1),
        (*b"vrtr", 2),
        (*b"ss01", 2),
    ] {
        let substituting = font(
            character_map(&[((3, 10), format_12(&[(u32::from('a'), 1)]))]),
            vec![(*b"GSUB", gsub_turning_1_into_2(tag))],
        )
        .expect("the font has a character map");
        let instance = FontInstance {
            features: vec![FeatureSetting { tag, value: 1 }],
            ..FontInstance::with_point_size(substituting, 10.0)
        };
        let glyph = shaped(&instance, "a", 0..1).expect("the text shapes")[0];
        assert_eq!(glyph.id, expected, "{tag:?}");
    }
    let positioning = font(
        character_map(&[((3, 10), format_12(&[(u32::from('a'), 1)]))]),
        vec![(*b"GPOS", gpos_moving_glyphs_1_and_3(*b"vchw"))],
    )
    .expect("the font has a character map");
    let instance = FontInstance {
        features: vec![FeatureSetting {
            tag: *b"vchw",
            value: 1,
        }],
        ..FontInstance::with_point_size(positioning, 10.0)
    };
    let glyph = shaped(&instance, "a", 0..1).expect("the text shapes")[0];
    assert_eq!((glyph.x_advance, glyph.x_offset), (4.0, 1.0));
}

#[test]
fn the_matrix_scales_what_positioning_features_add_by_a_plus_c() {
    for feature in [*b"kern", *b"mark"] {
        let moving = font(
            character_map(&[(
                (3, 10),
                format_12(&[
                    (u32::from('a'), 1),
                    (u32::from('b'), 2),
                    (u32::from('c'), 3),
                ]),
            )]),
            vec![
                (*b"GPOS", gpos_moving_glyphs_1_and_3(feature)),
                (*b"GDEF", gdef_marking_glyph_3()),
            ],
        )
        .expect("the font has a character map");
        let instance = FontInstance {
            matrix: FontMatrix {
                a: 2.0,
                b: 0.0,
                c: 0.25,
                d: 3.0,
            },
            ..FontInstance::with_point_size(moving, 10.0)
        };
        let positions: Vec<(f64, f32, f32)> = shaped(&instance, "abc", 0..3)
            .expect("the text shapes")
            .iter()
            .map(|glyph| (glyph.x_advance, glyph.x_offset, glyph.y_offset))
            .collect();
        assert_eq!(
            positions,
            [(8.75, 2.25, 6.0), (4.0, 0.0, 0.0), (0.0, 2.25, 6.0)],
            "{feature:?}"
        );
    }
}

#[test]
fn a_mark_keeps_its_distance_from_its_base_scaled_by_a_plus_c() {
    let marked = font(
        character_map(&[((3, 10), format_12(&[(u32::from('a'), 1), (0x301, 3)]))]),
        vec![
            (*b"GPOS", gpos_moving_glyphs_1_and_3(*b"mark")),
            (*b"GDEF", gdef_marking_glyph_3()),
        ],
    )
    .expect("the font has a character map");
    let instance = FontInstance {
        matrix: FontMatrix {
            a: 2.0,
            b: 0.0,
            c: 0.25,
            d: 3.0,
        },
        ..FontInstance::with_point_size(marked, 10.0)
    };
    let positions: Vec<(f64, f32, f32)> = shaped(&instance, "a\u{301}", 0..3)
        .expect("the text shapes")
        .iter()
        .map(|glyph| (glyph.x_advance, glyph.x_offset, glyph.y_offset))
        .collect();
    assert_eq!(positions, [(8.75, 2.25, 6.0), (0.0, 2.5, 6.0)]);
    let instance = FontInstance {
        point_size: 10.3,
        ..instance
    };
    let alone = shaped(&instance, "a\u{301}", 0..3).expect("the text shapes")[1];
    let text = format!("{}a\u{301}", "a".repeat(100_000));
    let glyphs = shaped(&instance, &text, 0..text.len()).expect("the text shapes");
    let mark = glyphs.last().expect("the text has glyphs");
    assert_eq!(mark.x_offset, alone.x_offset, "after 100,000 glyphs");
}

#[test]
fn the_matrix_scales_what_a_feature_that_also_substitutes_adds_by_a_plus_c() {
    let both = font(
        character_map(&[(
            (3, 10),
            format_12(&[(u32::from('a'), 1), (u32::from('c'), 3)]),
        )]),
        vec![
            (*b"GSUB", gsub_turning_1_into_2(*b"ss01")),
            (*b"GPOS", gpos_moving_glyphs_1_and_3(*b"ss01")),
        ],
    )
    .expect("the font has a character map");
    let instance = FontInstance {
        features: vec![FeatureSetting {
            tag: *b"ss01",
            value: 1,
        }],
        matrix: FontMatrix {
            a: 2.0,
            b: 0.0,
            c: 0.25,
            d: 3.0,
        },
        ..FontInstance::with_point_size(both, 10.0)
    };
    let glyphs = shaped(&instance, "ac", 0..2).expect("the text shapes");
    let positions: Vec<(u16, f64, f32, f32)> = glyphs
        .iter()
        .map(|glyph| (glyph.id, glyph.x_advance, glyph.x_offset, glyph.y_offset))
        .collect();
    assert_eq!(positions, [(2, 4.0, 0.0, 0.0), (3, 12.75, 2.25, 6.0)]);
}

/// HarfRust composes a Hebrew letter and its point into a presentation form only when the font
/// has no `mark` feature, so the point keeps a glyph of its own here. HarfRust ignores a `GPOS`
/// table without the `hebr` script in Hebrew text, so the table names that script in place of
/// `DFLT`.
#[test]
fn the_matrix_scales_how_far_a_hebrew_point_moves_by_a_plus_c() {
    let mut gpos = gpos_moving_glyphs_1_and_3(*b"mark");
    gpos[12..16].copy_from_slice(b"hebr");
    let pointed = font(
        character_map(&[((3, 10), format_12(&[(0x5D0, 1), (0x5B7, 3), (0xFB2E, 2)]))]),
        vec![(*b"GPOS", gpos), (*b"GDEF", gdef_marking_glyph_3())],
    )
    .expect("the font has a character map");
    let instance = FontInstance {
        matrix: FontMatrix {
            a: 2.0,
            b: 0.0,
            c: 0.25,
            d: 3.0,
        },
        ..FontInstance::with_point_size(pointed, 10.0)
    };
    let mut glyphs = Vec::new();
    shape(
        &instance,
        "\u{5D0}\u{5B7}",
        0..4,
        &properties(WritingDirection::RightToLeft, *b"Hebr"),
        &mut glyphs,
    )
    .expect("the text shapes");
    let positions: Vec<(u16, f64, f32, f32)> = glyphs
        .iter()
        .map(|glyph| (glyph.id, glyph.x_advance, glyph.x_offset, glyph.y_offset))
        .collect();
    assert_eq!(positions, [(3, 0.0, 2.25, 6.0), (1, 8.75, 2.25, 6.0)]);
}

#[test]
fn the_matrix_scales_what_a_version_1_2_gpos_table_adds_by_a_plus_c() {
    let extended = font(
        character_map(&[((3, 10), format_12(&[(u32::from('a'), 1)]))]),
        vec![(*b"GPOS", version_1_2(&gpos_moving_glyphs_1_and_3(*b"palt")))],
    )
    .expect("the font has a character map");
    let instance = FontInstance {
        features: vec![FeatureSetting {
            tag: *b"palt",
            value: 1,
        }],
        matrix: FontMatrix {
            a: 2.0,
            b: 0.0,
            c: 0.25,
            d: 3.0,
        },
        ..FontInstance::with_point_size(extended, 10.0)
    };
    let glyph = shaped(&instance, "a", 0..1).expect("the text shapes")[0];
    assert_eq!(
        (glyph.x_advance, glyph.x_offset, glyph.y_offset),
        (8.75, 2.25, 6.0)
    );
}

#[test]
fn shaping_a_slanted_font_asks_for_each_table_once() {
    let tables: HashMap<[u8; 4], TableData> = [
        (
            *b"cmap",
            character_map(&[((3, 10), format_12(&[(u32::from('a'), 1)]))]),
        ),
        (*b"head", head()),
        (*b"hhea", hhea()),
        (*b"hmtx", hmtx()),
        (*b"maxp", maxp()),
        (*b"GPOS", gpos_moving_glyphs_1_and_3(*b"kern")),
    ]
    .into_iter()
    .map(|(tag, data)| (tag, TableData::from_owner(data)))
    .collect();
    let asked = Arc::new(Mutex::new(HashMap::<[u8; 4], usize>::new()));
    let counted = Arc::clone(&asked);
    let slanted = Font::from_tables(move |tag| {
        *counted
            .lock()
            .expect("no test thread panics")
            .entry(tag)
            .or_default() += 1;
        tables.get(&tag).cloned()
    })
    .expect("the font has a character map");
    for font in [slanted.with_variation(&[]), slanted] {
        let instance = FontInstance {
            matrix: FontMatrix {
                a: 1.0,
                b: 0.0,
                c: 0.25,
                d: 1.0,
            },
            ..FontInstance::with_point_size(font, 10.0)
        };
        let glyphs = shaped(&instance, "aa", 0..2).expect("the text shapes");
        assert_eq!(glyphs[0].x_advance, 4.75);
    }
    let asked = asked.lock().expect("no test thread panics");
    assert!(asked.contains_key(b"GPOS"), "{asked:?}");
    assert!(asked.values().all(|count| *count == 1), "{asked:?}");
}

#[test]
fn the_matrix_scales_tracking_like_the_advance_it_adds_to() {
    let tracked = font(
        character_map(&[((3, 10), format_12(&[(u32::from('a'), 1)]))]),
        vec![(*b"GPOS", gpos_moving_glyphs_1_and_3(*b"kern"))],
    )
    .expect("the font has a character map");
    let instance = FontInstance {
        tracking: 100,
        matrix: FontMatrix {
            c: 0.5,
            ..FontMatrix::IDENTITY
        },
        ..FontInstance::with_point_size(tracked, 20.0)
    };
    let glyph = shaped(&instance, "a", 0..1).expect("the text shapes")[0];
    assert_eq!(
        (glyph.x_advance, glyph.x_offset, glyph.y_offset),
        (13.0, 3.0, 4.0)
    );
}

#[test]
fn a_matrix_that_shaping_does_not_support_is_rejected() {
    let latin = latin_font().expect("the font has a character map");
    let mut glyphs = vec![ShapedGlyph::default()];
    for matrix in [
        FontMatrix {
            a: 0.0,
            ..FontMatrix::IDENTITY
        },
        FontMatrix {
            a: -1.0,
            ..FontMatrix::IDENTITY
        },
        FontMatrix {
            d: f32::NAN,
            ..FontMatrix::IDENTITY
        },
        FontMatrix {
            b: 0.5,
            ..FontMatrix::IDENTITY
        },
    ] {
        let instance = FontInstance {
            matrix,
            ..FontInstance::with_point_size(latin.clone(), 10.0)
        };
        let result = shape(
            &instance,
            "ab",
            0..2,
            &properties(WritingDirection::LeftToRight, *b"Latn"),
            &mut glyphs,
        );
        assert_eq!(result, Err(Error::InvalidMatrix), "{matrix:?}");
    }
    assert_eq!(glyphs, [ShapedGlyph::default()]);
}

#[test]
fn a_glyph_id_past_16_bits_fails_to_shape() {
    let substituting = font(
        character_map(&[(
            (3, 10),
            format_12(&[(u32::from('a'), 2), (u32::from('b'), 1)]),
        )]),
        vec![(*b"GSUB", gsub_past_16_bit_glyphs())],
    )
    .expect("the font has a character map");
    let instance = FontInstance::with_point_size(substituting, 10.0);
    let mut glyphs = vec![ShapedGlyph::default()];
    let result = shape(
        &instance,
        "ab",
        0..2,
        &properties(WritingDirection::LeftToRight, *b"Latn"),
        &mut glyphs,
    );
    assert_eq!(result, Err(Error::Shaping));
    assert_eq!(glyphs, [ShapedGlyph::default()]);
}

#[test]
fn a_point_size_without_finite_positions_is_rejected() {
    let wide = font(
        character_map(&[(
            (3, 10),
            format_12(&[(u32::from('a'), 1), (u32::from('b'), 11)]),
        )]),
        Vec::new(),
    )
    .expect("the font has a character map");
    let latin = properties(WritingDirection::LeftToRight, *b"Latn");
    let mut glyphs = vec![ShapedGlyph::default()];
    for point_size in [f32::NAN, f32::INFINITY, -1.0, f32::MAX] {
        let instance = FontInstance::with_point_size(wide.clone(), point_size);
        let result = shape(&instance, "ab", 0..2, &latin, &mut glyphs);
        assert_eq!(result, Err(Error::InvalidPointSize), "{point_size}");
    }
    assert_eq!(glyphs, [ShapedGlyph::default()]);
}

#[test]
fn kerning_that_moves_an_advance_past_finite_values_is_rejected() {
    let kern = bytes(&[
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &20_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &6_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        &3_u16.to_be_bytes(),
        &400_i16.to_be_bytes(),
    ]);
    let kerned = font(
        character_map(&[(
            (3, 10),
            format_12(&[(u32::from('a'), 8), (u32::from('b'), 3)]),
        )]),
        vec![(*b"kern", kern)],
    )
    .expect("the font has a character map");
    let latin = properties(WritingDirection::LeftToRight, *b"Latn");
    let mut glyphs = vec![ShapedGlyph::default()];
    let instance = FontInstance::with_point_size(kerned, 3.2e38);
    let result = shape(&instance, "ab", 0..2, &latin, &mut glyphs);
    assert_eq!(result, Err(Error::InvalidPointSize));
    assert_eq!(glyphs, [ShapedGlyph::default()]);
}

#[test]
fn kerning_stops_at_a_separate_mark_and_at_u200c_where_core_text_stops_it() {
    let pair_kern_table = bytes(&[
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &20_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &6_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &2_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &(-100_i16).to_be_bytes(),
    ]);
    let pair_positioning = flagged_lookups(
        *b"kern",
        2,
        0x0008,
        &bytes(&[
            &1_u16.to_be_bytes(),
            &18_u16.to_be_bytes(),
            &0x0004_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &12_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &4_u16.to_be_bytes(),
            &(-100_i16).to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &2_u16.to_be_bytes(),
        ]),
    );
    let widths = |tables: Vec<([u8; 4], Vec<u8>)>| {
        let kerned = font(
            character_map(&[(
                (3, 10),
                format_12(&[
                    (u32::from(' '), 1),
                    (u32::from('V'), 2),
                    (0x0301, 3),
                    (u32::from('A'), 4),
                ]),
            )]),
            tables,
        )
        .expect("the font has a character map");
        let instance = FontInstance::with_point_size(kerned, 10.0);
        ["VA", "V\u{301}A", "V\u{200C}A", "V\u{200B}A"].map(|text| {
            shaped(&instance, text, 0..text.len())
                .expect("the text shapes")
                .iter()
                .map(|glyph| glyph.x_advance)
                .sum::<f64>()
        })
    };
    assert_eq!(
        widths(vec![(*b"kern", pair_kern_table)]),
        [5.0, 6.0, 6.0, 5.0]
    );
    assert_eq!(
        widths(vec![(*b"GPOS", pair_positioning.clone())]),
        [5.0, 6.0, 6.0, 5.0]
    );
    assert_eq!(
        widths(vec![
            (*b"GPOS", pair_positioning),
            (*b"GDEF", gdef_marking_glyph_3())
        ]),
        [5.0, 5.0, 6.0, 5.0]
    );
}

#[test]
fn hebrew_text_kerns_in_a_font_that_draws_no_hebrew_letter() {
    let pair_positioning = lookups(
        *b"kern",
        2,
        &bytes(&[
            &1_u16.to_be_bytes(),
            &18_u16.to_be_bytes(),
            &0x0004_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &12_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &3_u16.to_be_bytes(),
            &(-100_i16).to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &2_u16.to_be_bytes(),
        ]),
    );
    let punctuation = font(
        character_map(&[(
            (3, 10),
            format_12(&[(u32::from(','), 2), (u32::from(' '), 3)]),
        )]),
        vec![(*b"GPOS", pair_positioning)],
    )
    .expect("the font has a character map");
    let instance = FontInstance::with_point_size(punctuation, 10.0);
    let text = "\u{5D0}, \u{5D1}";
    for (direction, kerned) in [
        (WritingDirection::RightToLeft, [(3, 3.0), (2, 1.0)]),
        (WritingDirection::LeftToRight, [(2, 1.0), (3, 3.0)]),
    ] {
        let mut glyphs = Vec::new();
        shape(
            &instance,
            text,
            2..4,
            &properties(direction, *b"Hebr"),
            &mut glyphs,
        )
        .expect("the text shapes");
        let advances: Vec<(u16, f64)> = glyphs
            .iter()
            .map(|glyph| (glyph.id, glyph.x_advance))
            .collect();
        assert_eq!(advances, kerned, "{direction:?}");
    }
}

#[test]
fn a_mark_between_a_pair_stays_on_its_base_when_the_kerning_across_it_goes() {
    let kerned = font(
        character_map(&[(
            (3, 10),
            format_12(&[
                (u32::from('V'), 1),
                (u32::from(' '), 2),
                (0x0301, 3),
                (u32::from('A'), 4),
            ]),
        )]),
        vec![
            (
                *b"kern",
                bytes(&[
                    &0_u16.to_be_bytes(),
                    &1_u16.to_be_bytes(),
                    &0_u16.to_be_bytes(),
                    &26_u16.to_be_bytes(),
                    &1_u16.to_be_bytes(),
                    &2_u16.to_be_bytes(),
                    &12_u16.to_be_bytes(),
                    &1_u16.to_be_bytes(),
                    &0_u16.to_be_bytes(),
                    &1_u16.to_be_bytes(),
                    &4_u16.to_be_bytes(),
                    &(-100_i16).to_be_bytes(),
                    &4_u16.to_be_bytes(),
                    &1_u16.to_be_bytes(),
                    &(-100_i16).to_be_bytes(),
                ]),
            ),
            (*b"GPOS", gpos_attaching_glyph_3_to_glyph_1()),
            (*b"GDEF", gdef_marking_glyph_3()),
        ],
    )
    .expect("the font has a character map");
    let instance = FontInstance::with_point_size(kerned, 10.0);
    let origins = |direction, script| {
        let mut glyphs = Vec::new();
        shape(
            &instance,
            "V\u{301}A",
            0.."V\u{301}A".len(),
            &properties(direction, script),
            &mut glyphs,
        )
        .expect("the text shapes");
        let mut pen = 0.0;
        glyphs
            .iter()
            .map(|glyph| {
                let origin = (glyph.id, pen + f64::from(glyph.x_offset));
                pen += glyph.x_advance;
                origin
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        origins(WritingDirection::LeftToRight, *b"Latn"),
        [(1, 0.0), (3, 1.5), (4, 1.0)]
    );
    assert_eq!(
        origins(WritingDirection::RightToLeft, *b"Arab"),
        [(4, 0.0), (3, 5.5), (1, 4.0)]
    );
}

#[test]
fn kerning_after_a_hidden_character_that_the_font_draws_moves_onto_its_glyph() {
    let shaped = |kerning: i16| {
        let substitution = lookups(
            *b"ccmp",
            1,
            &bytes(&[
                &1_u16.to_be_bytes(),
                &6_u16.to_be_bytes(),
                &2_i16.to_be_bytes(),
                &1_u16.to_be_bytes(),
                &1_u16.to_be_bytes(),
                &3_u16.to_be_bytes(),
            ]),
        );
        let kern = bytes(&[
            &0_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &20_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &6_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &0_u16.to_be_bytes(),
            &5_u16.to_be_bytes(),
            &5_u16.to_be_bytes(),
            &kerning.to_be_bytes(),
        ]);
        let drawn = font(
            character_map(&[((3, 10), format_12(&[(u32::from('b'), 2), (0x200B, 3)]))]),
            vec![(*b"GSUB", substitution), (*b"kern", kern)],
        )
        .expect("the font has a character map");
        let latin = properties(WritingDirection::LeftToRight, *b"Latn");
        let mut glyphs = Vec::new();
        let instance = FontInstance::with_point_size(drawn, 10.0);
        let text = "b\u{200B}\u{200B}\u{200B}";
        shape(&instance, text, 0..text.len(), &latin, &mut glyphs).expect("the text shapes");
        glyphs
            .iter()
            .map(|glyph| (glyph.id, glyph.x_advance, glyph.x_offset))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        shaped(-100),
        [(2, 2.0, 0.0), (5, 4.0, 0.0), (5, 4.0, 0.0), (5, 5.0, 0.0)]
    );
    assert_eq!(shaped(-1000)[0], (2, 2.0, 0.0));
}

#[test]
fn a_range_off_character_boundaries_is_rejected() {
    let instance =
        FontInstance::with_point_size(latin_font().expect("the font has a character map"), 10.0);
    let latin = properties(WritingDirection::LeftToRight, *b"Latn");
    let mut glyphs = vec![ShapedGlyph::default()];
    for range in [2..3, 0..9] {
        let result = shape(&instance, "añb", range, &latin, &mut glyphs);
        assert_eq!(result, Err(Error::InvalidRange));
    }
    assert_eq!(glyphs, [ShapedGlyph::default()]);
}
