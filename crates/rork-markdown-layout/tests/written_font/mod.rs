//! A font whose tables the tests write by hand.
//!
//! The font has 1,000 units to the em and is laid out at 10 points, so 100 units are a point. Its
//! lines reach 8 points above the baseline and 2 points below it.

use std::collections::HashMap;

use rork_markdown_layout::font::{Font, TableData};
use rork_markdown_layout::shape::{FontInstance, FontMetrics};

pub type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The characters of the font, in order, with the heights of their ink in font units.
///
/// Each glyph is 5 points wide, and its ink is a rectangle from 1 to 2 points right of its origin.
const INK: [(char, Option<(i16, i16)>); 5] = [
    (' ', None),
    ('T', Some((0, 1200))),
    ('a', Some((0, 500))),
    ('p', Some((-300, 500))),
    ('\u{2022}', None),
];

/// Returns the font, with one more table if it gets one.
///
/// Its underline is 1 point thick with its center 1.5 points below the baseline, and its lowercase
/// letters are 5 points high.
pub fn font_with(table: Option<([u8; 4], Vec<u8>)>) -> Result<FontInstance> {
    let count = u16::try_from(INK.len() + 1)?;
    let mut cmap = [0_u16, 1, 3, 10].map(u16::to_be_bytes).concat();
    cmap.extend(12_u32.to_be_bytes());
    cmap.extend([12_u16, 0].map(u16::to_be_bytes).concat());
    let groups = u32::try_from(INK.len())?;
    cmap.extend([16 + 12 * groups, 0, groups].map(u32::to_be_bytes).concat());
    let mut glyf = Vec::new();
    let mut loca = [0_u32, 0].map(u32::to_be_bytes).concat();
    for ((character, ink), glyph) in INK.into_iter().zip(1_u32..) {
        let character = u32::from(character);
        cmap.extend([character, character, glyph].map(u32::to_be_bytes).concat());
        if let Some((bottom, top)) = ink {
            let height = top - bottom;
            glyf.extend([1, 100, bottom, 200, top].map(i16::to_be_bytes).concat());
            glyf.extend([3_u16, 0].map(u16::to_be_bytes).concat());
            glyf.extend([1; 4]);
            glyf.extend([100, 0, 100, 0].map(i16::to_be_bytes).concat());
            glyf.extend([bottom, height, 0, -height].map(i16::to_be_bytes).concat());
        }
        loca.extend(u32::try_from(glyf.len())?.to_be_bytes());
    }
    let mut head = vec![0_u8; 54];
    head[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5_u32.to_be_bytes());
    head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
    head[36..44].copy_from_slice(&[0, -300, 500, 1200].map(i16::to_be_bytes).concat());
    head[50..52].copy_from_slice(&1_i16.to_be_bytes());
    let mut hhea = vec![0_u8; 36];
    hhea[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&800_i16.to_be_bytes());
    hhea[6..8].copy_from_slice(&(-200_i16).to_be_bytes());
    hhea[34..36].copy_from_slice(&count.to_be_bytes());
    let mut maxp = 0x0000_5000_u32.to_be_bytes().to_vec();
    maxp.extend(count.to_be_bytes());
    let hmtx = (0..count)
        .flat_map(|_| [500_u16, 100].map(u16::to_be_bytes).concat())
        .collect();
    let tables: HashMap<[u8; 4], TableData> = [
        (*b"cmap", cmap),
        (*b"glyf", glyf),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"loca", loca),
        (*b"maxp", maxp),
    ]
    .into_iter()
    .chain(table)
    .map(|(tag, data)| (tag, TableData::from_owner(data)))
    .collect();
    let font = Font::from_tables(move |tag| tables.get(&tag).cloned())?;
    Ok(FontInstance {
        metrics: Some(FontMetrics {
            ascent: 8.0,
            descent: 2.0,
            leading: 0.0,
            background_ascent: 8.0,
            background_descent: 2.0,
            x_height: 5.0,
            underline_position: -1.5,
            underline_thickness: 1.0,
        }),
        ..FontInstance::with_point_size(font, 10.0)
    })
}
