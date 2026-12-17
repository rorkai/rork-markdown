//! Shapes text with fonts whose tables the tests write by hand, as the OpenType specification and
//! Apple's `trak` specification lay them out.
//!
//! The fonts have 1,000 units to the em, and glyph `n` is `n` × 100 units wide.

use std::collections::HashMap;

use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::font::{self, Font, TableData};
use rork_markdown_layout::shape::{Error, FontInstance, SegmentProperties, ShapedGlyph, shape};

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

/// Returns a `GSUB` table whose `feature`, for every script, has one lookup of `lookup_type` with
/// `subtable` as its only subtable.
fn gsub(feature: [u8; 4], lookup_type: u16, subtable: &[u8]) -> Vec<u8> {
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
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &8_u16.to_be_bytes(),
        subtable,
    ])
}

/// Returns a `GSUB` table with a contextual substitution in format 3 that applies itself again to
/// glyph 1, so its nesting has no end.
fn gsub_calling_itself() -> Vec<u8> {
    gsub(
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
    gsub(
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

/// Returns a `GSUB` table whose `frac` feature turns glyph 1 into glyph 2.
fn gsub_fractions() -> Vec<u8> {
    gsub(
        *b"frac",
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
        after_variation_selector: false,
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
    let instance = FontInstance {
        font: latin_font().expect("the font has a character map"),
        point_size: 20.0,
    };
    let glyphs = shaped(&instance, "añb c", 1..4).expect("the text shapes");
    let summary: Vec<(u16, u32, f32)> = glyphs
        .iter()
        .map(|glyph| (glyph.id, glyph.cluster, glyph.x_advance))
        .collect();
    assert_eq!(summary, [(2, 1, 4.0), (3, 3, 6.0)]);
}

#[test]
fn right_to_left_glyphs_come_in_visual_order() {
    let instance = FontInstance {
        font: latin_font().expect("the font has a character map"),
        point_size: 10.0,
    };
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
    let instance = FontInstance {
        font: arabic,
        point_size: 10.0,
    };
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
    let instance = FontInstance {
        font: symbol,
        point_size: 10.0,
    };
    let ids: Vec<u16> = shaped(&instance, "A\u{F041}", 0..4)
        .expect("the text shapes")
        .iter()
        .map(|glyph| glyph.id)
        .collect();
    assert_eq!(ids, [0, 2]);
}

#[test]
fn the_point_size_picks_the_tracking() {
    let tracked = font(
        character_map(&[((3, 10), format_12(&[(u32::from('a'), 1)]))]),
        vec![(*b"STAT", stat()), (*b"trak", trak())],
    )
    .expect("the font has a character map");
    let advance = |point_size: f32| {
        let instance = FontInstance {
            font: tracked.clone(),
            point_size,
        };
        shaped(&instance, "a", 0..1).map(|glyphs| glyphs[0].x_advance)
    };
    assert_eq!(advance(10.0), Ok(1.0));
    assert_eq!(advance(20.0), Ok(4.0));
    let between = advance(15.25).expect("the text shapes");
    assert!((between - 152.5 * 0.015_25).abs() < 1e-4, "{between}");
}

#[test]
fn lookups_past_harfrust_limits_fail_to_shape() {
    let looping = font(
        character_map(&[((3, 10), format_12(&[(u32::from('a'), 1)]))]),
        vec![(*b"GSUB", gsub_calling_itself())],
    )
    .expect("the font has a character map");
    let instance = FontInstance {
        font: looping,
        point_size: 10.0,
    };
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
    Ok(FontInstance {
        font,
        point_size: 10.0,
    })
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
fn a_symbol_font_reads_latin_1_by_its_own_code_after_a_variation_selector() {
    let font = font(character_map(&[((3, 0), format_4(0xA9, 2))]), Vec::new())
        .expect("the font has a character map");
    let instance = FontInstance {
        font,
        point_size: 10.0,
    };
    let ids = |text: &str, after_variation_selector: bool| {
        let properties = SegmentProperties {
            after_variation_selector,
            ..properties(WritingDirection::LeftToRight, *b"Zyyy")
        };
        let mut glyphs = Vec::new();
        shape(&instance, text, 0..text.len(), &properties, &mut glyphs).expect("the text shapes");
        glyphs.iter().map(|glyph| glyph.id).collect::<Vec<_>>()
    };
    assert_eq!(
        (ids("\u{A9}", false), ids("\u{A9}", true)),
        (vec![0], vec![2])
    );
    assert_eq!(ids("\u{A9}\u{FE0E}\u{A9}", false), [2, 2]);
    assert_eq!(ids("\u{A9}\u{A9}\u{FE0F}\u{A9}", false), [0, 0, 2]);
}

#[test]
fn digits_around_a_fraction_slash_keep_their_glyphs() {
    let fractions = font(
        character_map(&[(
            (3, 10),
            format_12(&[(u32::from('1'), 1), (0x2044, 3), (u32::from('2'), 5)]),
        )]),
        vec![(*b"GSUB", gsub_fractions())],
    )
    .expect("the font has a character map");
    let instance = FontInstance {
        font: fractions,
        point_size: 10.0,
    };
    let ids: Vec<u16> = shaped(&instance, "1\u{2044}2", 0..5)
        .expect("the text shapes")
        .iter()
        .map(|glyph| glyph.id)
        .collect();
    assert_eq!(ids, [1, 3, 5]);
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
    let instance = FontInstance {
        font: substituting,
        point_size: 10.0,
    };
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
        let instance = FontInstance {
            font: wide.clone(),
            point_size,
        };
        let result = shape(&instance, "ab", 0..2, &latin, &mut glyphs);
        assert_eq!(result, Err(Error::InvalidPointSize), "{point_size}");
    }
    assert_eq!(glyphs, [ShapedGlyph::default()]);
}

#[test]
fn a_range_off_character_boundaries_is_rejected() {
    let instance = FontInstance {
        font: latin_font().expect("the font has a character map"),
        point_size: 10.0,
    };
    let latin = properties(WritingDirection::LeftToRight, *b"Latn");
    let mut glyphs = vec![ShapedGlyph::default()];
    for range in [2..3, 0..9] {
        let result = shape(&instance, "añb", range, &latin, &mut glyphs);
        assert_eq!(result, Err(Error::InvalidRange));
    }
    assert_eq!(glyphs, [ShapedGlyph::default()]);
}
