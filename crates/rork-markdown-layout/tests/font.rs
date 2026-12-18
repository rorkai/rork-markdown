//! Reads glyphs and color glyphs from a font whose tables the tests write by hand, as the
//! OpenType specification lays them out.
//!
//! The character map gives A glyph 1, U+2764 glyph 2 and U+53D8 glyph 4. Its variation sequences
//! give U+2764 with U+FE0E its default glyph, U+2764 with U+FE0F glyph 3, and U+53D8 with U+E0101
//! glyph 8. Each color table has artwork for one glyph, and some tests replace a table to test
//! another case.
//!
//! - Glyph 3 has an `sbix` image.
//! - Glyph 5 has a `CBDT` image.
//! - Glyph 6 has `COLR` layers.
//! - Glyph 7 has an `SVG ` document.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rork_markdown_layout::font::{Error, Font, TableData};

const GLYPH_COUNT: u16 = 12;

type Tables = Vec<([u8; 4], Vec<u8>)>;

/// A glyph and its `CBDT` image, given as the image format and the image data.
type Bitmap = (u16, (u16, Vec<u8>));

fn bytes(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn u24(value: u32) -> [u8; 3] {
    let [_, high, middle, low] = value.to_be_bytes();
    [high, middle, low]
}

fn format_12(groups: &[(u32, u32)]) -> Vec<u8> {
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

fn format_13(groups: &[(u32, u32)]) -> Vec<u8> {
    let mut subtable = format_12(groups);
    subtable[..2].copy_from_slice(&13_u16.to_be_bytes());
    subtable
}

fn format_8(groups: &[(u32, u32)]) -> Vec<u8> {
    let count = u32::try_from(groups.len()).unwrap_or(0);
    let mut subtable = bytes(&[
        &8_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &(8208 + 12 * count).to_be_bytes(),
        &0_u32.to_be_bytes(),
        &[0; 8192],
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

/// Returns a format 2 subtable with the given keys for high bytes and these two subheaders.
///
/// | Subheader | Low bytes | Entries | Delta |
/// | --- | --- | --- | --- |
/// | First, at byte 0 | A, N, 0x8E, 0xE9 | 1, 2, 7, 8 | 0 |
/// | Second, at byte 8 | 0x40, 0x41, 0x42 | 3, 4, 0 | 2 |
///
/// Low byte 0x42 in the second subheader gives glyph 2 only to a reading that adds the delta to
/// its entry of 0, and no glyph to one that takes that entry as no glyph.
fn format_2(keys: &[(u8, u16)]) -> Vec<u8> {
    let mut key_of_byte = [0_u16; 256];
    for (high, key) in keys {
        key_of_byte[usize::from(*high)] = *key;
    }
    let mut single = [0_u16; 256];
    single[0x41] = 1;
    single[0x4E] = 2;
    single[0x8E] = 7;
    single[0xE9] = 8;
    let mut subtable = bytes(&[
        &2_u16.to_be_bytes(),
        &1052_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
    ]);
    subtable.extend(key_of_byte.iter().flat_map(|key| key.to_be_bytes()));
    subtable.extend(bytes(&[
        &0_u16.to_be_bytes(),
        &256_u16.to_be_bytes(),
        &0_i16.to_be_bytes(),
        &10_u16.to_be_bytes(),
        &0x40_u16.to_be_bytes(),
        &3_u16.to_be_bytes(),
        &2_i16.to_be_bytes(),
        &514_u16.to_be_bytes(),
    ]));
    subtable.extend(single.iter().flat_map(|glyph| glyph.to_be_bytes()));
    subtable.extend(bytes(&[
        &3_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
    ]));
    subtable
}

/// The byte at which the first subheader of [`format_2`] keeps its delta.
const FIRST_DELTA: usize = 6 + 512 + 4;

/// The byte at which the second subheader of [`format_2`] keeps its range offset.
const SECOND_RANGE_OFFSET: usize = 6 + 512 + 8 + 6;

fn format_4(character: u16, glyph: u16) -> Vec<u8> {
    format_4_entries(&[(character, glyph)])
}

/// Returns a format 4 subtable with one segment for each character and its glyph, in the order of
/// the characters.
fn format_4_entries(entries: &[(u16, u16)]) -> Vec<u8> {
    let segments = u16::try_from(entries.len() + 1).unwrap_or(u16::MAX);
    let selector = segments.ilog2();
    let search_range = 2_u16 << selector;
    let mut subtable = bytes(&[
        &4_u16.to_be_bytes(),
        &(16 + 8 * segments).to_be_bytes(),
        &0_u16.to_be_bytes(),
        &(2 * segments).to_be_bytes(),
        &search_range.to_be_bytes(),
        &u16::try_from(selector).unwrap_or(0).to_be_bytes(),
        &(2 * segments - search_range).to_be_bytes(),
    ]);
    let codes = entries.iter().map(|&(character, _)| character);
    subtable.extend(codes.clone().chain([0xFFFF]).flat_map(u16::to_be_bytes));
    subtable.extend(0_u16.to_be_bytes());
    subtable.extend(codes.chain([0xFFFF]).flat_map(u16::to_be_bytes));
    let deltas = entries
        .iter()
        .map(|&(character, glyph)| glyph.wrapping_sub(character));
    subtable.extend(deltas.chain([1]).flat_map(u16::to_be_bytes));
    subtable.extend(
        entries
            .iter()
            .chain([&(0, 0)])
            .flat_map(|_| 0_u16.to_be_bytes()),
    );
    subtable
}

/// Returns a format 0 subtable that gives each byte the glyph that `glyphs` lists for it.
fn format_0(glyphs: &[(u8, u8)]) -> Vec<u8> {
    let mut array = [0_u8; 256];
    for &(byte, glyph) in glyphs {
        array[usize::from(byte)] = glyph;
    }
    bytes(&[
        &0_u16.to_be_bytes(),
        &262_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &array,
    ])
}

fn format_10(character: u32, glyph: u16) -> Vec<u8> {
    bytes(&[
        &10_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &22_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &character.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &glyph.to_be_bytes(),
    ])
}

fn format_14() -> Vec<u8> {
    let records_end = 10 + 11 * 3_u32;
    let default_fe0e = records_end;
    let mapping_fe0f = default_fe0e + 8;
    let mapping_e0101 = mapping_fe0f + 9;
    let length = mapping_e0101 + 9;
    bytes(&[
        &14_u16.to_be_bytes(),
        &length.to_be_bytes(),
        &3_u32.to_be_bytes(),
        &u24(0xFE0E),
        &default_fe0e.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &u24(0xFE0F),
        &0_u32.to_be_bytes(),
        &mapping_fe0f.to_be_bytes(),
        &u24(0xE0101),
        &0_u32.to_be_bytes(),
        &mapping_e0101.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &u24(0x2764),
        &[0],
        &1_u32.to_be_bytes(),
        &u24(0x2764),
        &3_u16.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &u24(0x53D8),
        &8_u16.to_be_bytes(),
    ])
}

fn format_14_default(character: u32, selector: u32) -> Vec<u8> {
    bytes(&[
        &14_u16.to_be_bytes(),
        &29_u32.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &u24(selector),
        &21_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &u24(character),
        &[0],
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

fn cmap() -> Vec<u8> {
    character_map(&[
        ((0, 5), format_14()),
        ((3, 10), format_12(&[(0x41, 1), (0x2764, 2), (0x53D8, 4)])),
    ])
}

fn maxp() -> Vec<u8> {
    bytes(&[&0x0000_5000_u32.to_be_bytes(), &GLYPH_COUNT.to_be_bytes()])
}

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn length(data: &[u8]) -> u32 {
    u32::try_from(data.len()).unwrap_or(u32::MAX)
}

fn crc32(parts: &[&[u8]]) -> u32 {
    let mut crc = u32::MAX;
    for byte in parts.concat() {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn chunk(kind: [u8; 4], contents: &[u8]) -> Vec<u8> {
    bytes(&[
        &length(contents).to_be_bytes(),
        &kind,
        contents,
        &crc32(&[&kind, contents]).to_be_bytes(),
    ])
}

/// Returns the `IHDR` chunk of a PNG image one pixel high and `width` pixels wide, with eight
/// bits for each sample of its `color_type`.
fn png_header(width: u32, color_type: u8) -> Vec<u8> {
    chunk(
        *b"IHDR",
        &bytes(&[
            &width.to_be_bytes(),
            &1_u32.to_be_bytes(),
            &[8, color_type, 0, 0, 0],
        ]),
    )
}

/// Returns the `IDAT` chunk of a PNG image of one green pixel in RGB.
fn png_pixel() -> Vec<u8> {
    chunk(*b"IDAT", &[120, 218, 99, 96, 56, 193, 0, 0, 1, 148, 0, 201])
}

fn png(chunks: &[Vec<u8>]) -> Vec<u8> {
    bytes(&[&PNG_SIGNATURE, &chunks.concat()])
}

/// Returns a PNG image of one green pixel.
fn sbix_png() -> Vec<u8> {
    png(&[png_header(1, 2), png_pixel(), chunk(*b"IEND", &[])])
}

fn segment(marker: u8, contents: &[u8]) -> Vec<u8> {
    let length = u16::try_from(contents.len() + 2).unwrap_or(u16::MAX);
    bytes(&[&[0xFF, marker], &length.to_be_bytes(), contents])
}

/// Returns the marker segments of a baseline JPEG image of one gray component, 8 pixels high and
/// `width` wide, from its quantization table to its scan header.
fn jpeg_header(width: u16) -> Vec<Vec<u8>> {
    vec![
        segment(0xDB, &bytes(&[&[0], &[1; 64]])),
        segment(
            0xC0,
            &bytes(&[
                &[8],
                &8_u16.to_be_bytes(),
                &width.to_be_bytes(),
                &[1, 1, 0x11, 0],
            ]),
        ),
        segment(0xC4, &bytes(&[&[0x00, 1], &[0; 15], &[0]])),
        segment(0xC4, &bytes(&[&[0x10, 1], &[0; 15], &[0]])),
        segment(0xDA, &[1, 1, 0x00, 0, 63, 0]),
    ]
}

/// The contents of a JFIF `APP0` segment, version 1.1 with a density of 1 by 1 and no thumbnail.
const JFIF: [u8; 14] = *b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0";

/// The scan of a JPEG image of one gray block, which codes its DC difference and the end of its
/// block with one bit each and pads the byte with ones.
const JPEG_SCAN: [u8; 1] = [0x3F];

fn jpeg(parts: &[&[u8]]) -> Vec<u8> {
    bytes(&[&[0xFF, 0xD8], &parts.concat(), &[0xFF, 0xD9]])
}

/// Returns a JPEG image of one gray block.
fn sbix_jpeg() -> Vec<u8> {
    jpeg(&[&jpeg_header(8).concat(), &JPEG_SCAN])
}

/// A field of a TIFF image file directory, given as its tag, its type, its count and its value.
type TiffField = (u16, u16, u64, u64);

/// The width field of a TIFF image one pixel wide.
const ONE_PIXEL_WIDE: TiffField = (256, 3, 1, 1);

/// Returns a TIFF image of one gray pixel whose header gives its width in each field of `widths`,
/// with 64-bit offsets when `is_big` and its numbers in little-endian byte order when
/// `is_little_endian`. A value too large for its field follows the directory.
fn tiff(widths: &[TiffField], is_big: bool, is_little_endian: bool) -> Vec<u8> {
    let number = |value: u64, size: usize| -> Vec<u8> {
        let digits = value.to_le_bytes().into_iter().take(size);
        if is_little_endian {
            digits.collect()
        } else {
            digits.rev().collect()
        }
    };
    let (offset_size, count_size, header) = if is_big {
        (8, 8, bytes(&[&number(43, 2), &number(8, 2), &number(0, 2)]))
    } else {
        (4, 2, number(42, 2))
    };
    let order: &[u8] = if is_little_endian { b"II" } else { b"MM" };
    let pixel = order.len() + header.len() + offset_size;
    let directory = pixel + 2;
    let others = [
        (257, 3, 1, 1),
        (258, 3, 1, 8),
        (259, 3, 1, 1),
        (262, 3, 1, 1),
        (273, 4, 1, u64::try_from(pixel).unwrap_or(0)),
        (278, 3, 1, 1),
        (279, 4, 1, 1),
    ];
    let fields: Vec<TiffField> = widths.iter().copied().chain(others).collect();
    let values = directory + count_size + fields.len() * (4 + 2 * offset_size) + offset_size;
    let mut entries = number(u64::try_from(fields.len()).unwrap_or(0), count_size);
    let mut large_values = Vec::new();
    for (tag, kind, count, value) in fields {
        let value_size = match kind {
            1 | 6 => 1,
            3 | 8 => 2,
            16 | 17 => 8,
            _ => 4,
        };
        let field = if value_size > offset_size {
            let at = u64::try_from(values + large_values.len()).unwrap_or(0);
            large_values.extend(number(value, value_size));
            number(at, offset_size)
        } else {
            bytes(&[
                &number(value, value_size),
                &vec![0; offset_size - value_size],
            ])
        };
        entries.extend(bytes(&[
            &number(u64::from(tag), 2),
            &number(u64::from(kind), 2),
            &number(count, offset_size),
            &field,
        ]));
    }
    bytes(&[
        order,
        &header,
        &number(u64::try_from(directory).unwrap_or(0), offset_size),
        &[0x80, 0],
        &entries,
        &number(0, offset_size),
        &large_values,
    ])
}

fn sbix(entries: &[(u16, [u8; 4], Vec<u8>)]) -> Vec<u8> {
    let data_start = 4 + 4 * (u32::from(GLYPH_COUNT) + 1);
    let mut offsets = Vec::new();
    let mut data = Vec::new();
    for glyph in 0..GLYPH_COUNT {
        offsets.extend((data_start + length(&data)).to_be_bytes());
        if let Some((_, kind, payload)) = entries.iter().find(|entry| entry.0 == glyph) {
            data.extend(bytes(&[
                &0_i16.to_be_bytes(),
                &0_i16.to_be_bytes(),
                kind,
                payload,
            ]));
        }
    }
    offsets.extend((data_start + length(&data)).to_be_bytes());
    bytes(&[
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &12_u32.to_be_bytes(),
        &160_u16.to_be_bytes(),
        &72_u16.to_be_bytes(),
        &offsets,
        &data,
    ])
}

fn png_image() -> (u16, Vec<u8>) {
    let image = bytes(&[
        &[0; 5],
        &length(&PNG_SIGNATURE).to_be_bytes(),
        &PNG_SIGNATURE,
    ]);
    (17, image)
}

fn composite_image(glyphs: &[u16]) -> (u16, Vec<u8>) {
    let count = u16::try_from(glyphs.len()).unwrap_or(0);
    let mut image = bytes(&[&[0; 6], &count.to_be_bytes()]);
    for glyph in glyphs {
        image.extend(bytes(&[&glyph.to_be_bytes(), &[0, 0]]));
    }
    (8, image)
}

/// Returns a `CBLC` table and a `CBDT` table with one strike that holds `images`, given in glyph
/// order with each image's format.
fn bitmaps(images: &[Bitmap]) -> (Vec<u8>, Vec<u8>) {
    bitmap_strikes(&[images])
}

/// Returns a `CBLC` table and a `CBDT` table with a strike for each item of `strikes`, which
/// holds its images in glyph order with each image's format.
fn bitmap_strikes(strikes: &[&[Bitmap]]) -> (Vec<u8>, Vec<u8>) {
    let strike_count = u32::try_from(strikes.len()).unwrap_or(0);
    let mut cbdt = bytes(&[&3_u16.to_be_bytes(), &0_u16.to_be_bytes()]);
    let mut sizes = Vec::new();
    let mut index = Vec::new();
    for images in strikes {
        let count = u32::try_from(images.len()).unwrap_or(0);
        let mut array = Vec::new();
        let mut subtables = Vec::new();
        for (glyph, (format, image)) in *images {
            let subtable_offset = 8 * count + length(&subtables);
            array.extend(bytes(&[
                &glyph.to_be_bytes(),
                &glyph.to_be_bytes(),
                &subtable_offset.to_be_bytes(),
            ]));
            subtables.extend(bytes(&[
                &1_u16.to_be_bytes(),
                &format.to_be_bytes(),
                &length(&cbdt).to_be_bytes(),
                &0_u32.to_be_bytes(),
                &length(image).to_be_bytes(),
            ]));
            cbdt.extend(image);
        }
        let first = images.first().map_or(0, |image| image.0);
        let last = images.last().map_or(0, |image| image.0);
        let line_metrics = [0_u8; 12];
        sizes.extend(bytes(&[
            &(8 + 48 * strike_count + length(&index)).to_be_bytes(),
            &(24 * count).to_be_bytes(),
            &count.to_be_bytes(),
            &0_u32.to_be_bytes(),
            &line_metrics,
            &line_metrics,
            &first.to_be_bytes(),
            &last.to_be_bytes(),
            &[109, 109, 32, 1],
        ]));
        index.extend(array);
        index.extend(subtables);
    }
    let cblc = bytes(&[
        &3_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &strike_count.to_be_bytes(),
        &sizes,
        &index,
    ]);
    (cblc, cbdt)
}

fn colr(layer_count: u16) -> Vec<u8> {
    let mut table = bytes(&[
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &14_u32.to_be_bytes(),
        &20_u32.to_be_bytes(),
        &layer_count.to_be_bytes(),
        &6_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
    ]);
    for _ in 0..layer_count {
        table.extend(bytes(&[&1_u16.to_be_bytes(), &0_u16.to_be_bytes()]));
    }
    table
}

/// Returns a `PaintColrLayers` paint of `count` layers from `first` in the layer list.
fn layers(first: u32, count: u8) -> Vec<u8> {
    bytes(&[&[1, count], &first.to_be_bytes()])
}

/// Returns a `PaintSolid` paint in the palette's first color.
fn solid() -> Vec<u8> {
    bytes(&[&[2], &0_u16.to_be_bytes(), &0x4000_u16.to_be_bytes()])
}

/// Returns a `PaintGlyph` paint, which fills glyph 1's outline with `child`.
fn glyph_paint(child: &[u8]) -> Vec<u8> {
    bytes(&[&[10], &u24(6), &1_u16.to_be_bytes(), child])
}

/// Returns a `PaintTranslate` paint, which moves `child` by no distance.
fn translate(child: &[u8]) -> Vec<u8> {
    bytes(&[
        &[14],
        &u24(8),
        &0_i16.to_be_bytes(),
        &0_i16.to_be_bytes(),
        child,
    ])
}

/// Returns a `PaintTransform` paint, which draws `child` with the identity matrix, or with a
/// matrix that lies past the end of the table when `has_matrix` is false.
fn transform(child: &[u8], has_matrix: bool) -> Vec<u8> {
    let matrix = [0x0001_0000_u32, 0, 0, 0x0001_0000, 0, 0];
    let matrix_offset = if has_matrix {
        7 + length(child)
    } else {
        0xFF_FFFF
    };
    let mut paint = bytes(&[&[12], &u24(7), &u24(matrix_offset), child]);
    if has_matrix {
        paint.extend(matrix.iter().flat_map(|value| value.to_be_bytes()));
    }
    paint
}

/// Returns a `PaintLinearGradient` paint followed by its color line with `stops` stops, or with a
/// color line that lies past the end of the table when `stops` is `None`.
fn linear_gradient(stops: Option<u16>) -> Vec<u8> {
    let line_offset = if stops.is_some() { 16 } else { 0xFF_FFFF };
    let mut paint = bytes(&[&[4], &u24(line_offset), &[0; 12]]);
    if let Some(stops) = stops {
        paint.extend(bytes(&[&[0], &stops.to_be_bytes()]));
        for _ in 0..stops {
            paint.extend(bytes(&[
                &0_u16.to_be_bytes(),
                &0_u16.to_be_bytes(),
                &0x4000_u16.to_be_bytes(),
            ]));
        }
    }
    paint
}

/// Returns a `PaintColrGlyph` paint, which paints the color glyph of `glyph`.
fn colr_glyph(glyph: u16) -> Vec<u8> {
    bytes(&[&[11], &glyph.to_be_bytes()])
}

/// Returns a version 1 `COLR` table that gives each of `glyphs`, in glyph order, its paint, and
/// whose layer list holds `layers`, or that has no layer list when `layers` is empty.
fn colr_v1(glyphs: &[(u16, Vec<u8>)], layers: &[Vec<u8>]) -> Vec<u8> {
    let count = |items: usize| u32::try_from(items).unwrap_or(0);
    let mut base_glyphs = count(glyphs.len()).to_be_bytes().to_vec();
    let mut paints = Vec::new();
    for (glyph, paint) in glyphs {
        let offset = 4 + 6 * count(glyphs.len()) + length(&paints);
        base_glyphs.extend(bytes(&[&glyph.to_be_bytes(), &offset.to_be_bytes()]));
        paints.extend(paint);
    }
    base_glyphs.extend(paints);
    let mut layer_list = count(layers.len()).to_be_bytes().to_vec();
    let mut layer_paints = Vec::new();
    for paint in layers {
        let offset = 4 + 4 * count(layers.len()) + length(&layer_paints);
        layer_list.extend(offset.to_be_bytes());
        layer_paints.extend(paint);
    }
    layer_list.extend(layer_paints);
    let layer_list_offset = if layers.is_empty() {
        layer_list.clear();
        0
    } else {
        34 + length(&base_glyphs)
    };
    bytes(&[
        &1_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &34_u32.to_be_bytes(),
        &layer_list_offset.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &base_glyphs,
        &layer_list,
    ])
}

fn svg(document: &[u8]) -> Vec<u8> {
    bytes(&[
        &0_u16.to_be_bytes(),
        &10_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &7_u16.to_be_bytes(),
        &7_u16.to_be_bytes(),
        &14_u32.to_be_bytes(),
        &u32::try_from(document.len()).unwrap_or(0).to_be_bytes(),
        document,
    ])
}

fn tables() -> HashMap<[u8; 4], TableData> {
    let (cblc, cbdt) = bitmaps(&[(5, png_image())]);
    let tables: [([u8; 4], Vec<u8>); 7] = [
        (*b"cmap", cmap()),
        (*b"maxp", maxp()),
        (*b"sbix", sbix(&[(3, *b"png ", sbix_png())])),
        (*b"CBLC", cblc),
        (*b"CBDT", cbdt),
        (*b"COLR", colr(1)),
        (
            *b"SVG ",
            svg(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
        ),
    ];
    tables
        .into_iter()
        .map(|(tag, data)| (tag, TableData::from_owner(data)))
        .collect()
}

fn font() -> Result<Font, Error> {
    let tables = tables();
    Font::from_tables(move |tag| tables.get(&tag).cloned())
}

fn font_replacing(replaced: Tables) -> Result<Font, Error> {
    let mut tables = tables();
    for (tag, data) in replaced {
        tables.insert(tag, TableData::from_owner(data));
    }
    Font::from_tables(move |tag| tables.get(&tag).cloned())
}

fn font_with_character_map(cmap: Vec<u8>) -> Result<Font, Error> {
    let cmap = TableData::from_owner(cmap);
    Font::from_tables(move |tag| (&tag == b"cmap").then(|| cmap.clone()))
}

#[test]
fn glyphs_come_from_the_character_map() {
    let font = font().expect("the font has a character map");
    assert_eq!(font.glyph('A'), Some(1));
    assert_eq!(font.glyph('\u{2764}'), Some(2));
    assert_eq!(font.glyph('B'), None);
}

#[test]
fn a_unicode_subtable_answers_before_a_symbol_subtable() {
    let both = font_with_character_map(character_map(&[
        ((0, 3), format_12(&[(0xF041, 2)])),
        ((3, 0), format_4(0xF041, 2)),
    ]))
    .expect("the font has a character map");
    assert_eq!(both.glyph('A'), None);
    assert_eq!(both.glyph('\u{F041}'), Some(2));
    let full_repertoire = font_with_character_map(character_map(&[
        ((0, 4), format_12(&[])),
        ((0, 6), format_12(&[(0x42, 3)])),
        ((3, 0), format_4(0xF041, 2)),
    ]))
    .expect("the font has a character map");
    assert_eq!(full_repertoire.glyph('B'), Some(3));
}

#[test]
fn only_a_format_4_symbol_subtable_maps_ascii_to_private_use() {
    let format_4 = font_with_character_map(character_map(&[((3, 0), format_4(0xF041, 2))]))
        .expect("the font has a character map");
    assert_eq!(format_4.glyph('A'), Some(2));
    let format_12 = font_with_character_map(character_map(&[((3, 0), format_12(&[(0xF041, 2)]))]))
        .expect("the font has a character map");
    assert_eq!(format_12.glyph('A'), None);
    assert_eq!(format_12.glyph('\u{F041}'), Some(2));
}

#[test]
fn a_format_4_symbol_subtable_lists_latin_1_only_0xf000_higher() {
    let entries = [(0x20, 4), (0x41, 2), (0x2010, 6), (0xF020, 5), (0xF042, 3)];
    let symbol = font_with_character_map(character_map(&[((3, 0), format_4_entries(&entries))]))
        .expect("the font has a character map");
    let characters = ['A', 'B', '\u{F042}', ' ', '\u{A0}', '\u{2010}'];
    let glyphs: Vec<Option<u16>> = characters.iter().map(|c| symbol.glyph(*c)).collect();
    assert_eq!(glyphs, [None, Some(3), Some(3), Some(5), Some(4), Some(6)]);
    let with_roman = font_with_character_map(character_map(&[
        ((1, 0), format_4(0x41, 7)),
        ((3, 0), format_4(0x41, 2)),
    ]))
    .expect("the font has a character map");
    assert_eq!(with_roman.glyph('A'), None);
    let missing = font_with_character_map(character_map(&[(
        (3, 0),
        format_4_entries(&[(0x2D, 0), (0xF02D, 12)]),
    )]))
    .expect("the font has a character map");
    assert_eq!(missing.glyph('\u{2010}'), Some(12));
}

#[test]
fn a_symbol_subtable_gives_latin_1_its_own_entry_before_a_variation_selector() {
    let entries = [(0x0C, 6), (0x41, 2), (0x42, 4), (0xF042, 3)];
    let symbol = font_with_character_map(character_map(&[((3, 0), format_4_entries(&entries))]))
        .expect("the font has a character map");
    let selectors = [
        '\u{FE0E}',
        '\u{FE00}',
        '\u{E0100}',
        '\u{FE0F}',
        '\u{180B}',
        'B',
    ];
    let glyphs: Vec<Option<u16>> = selectors
        .iter()
        .map(|selector| symbol.variation_glyph('A', *selector))
        .collect();
    assert_eq!(glyphs, [Some(2), Some(2), Some(2), Some(2), None, None]);
    assert_eq!(symbol.variation_glyph('B', '\u{FE0E}'), None);
    assert_eq!(symbol.variation_glyph('\u{C}', '\u{FE0E}'), Some(6));
    assert_eq!((symbol.glyph('A'), symbol.glyph('B')), (None, Some(3)));
    let listed = |character: u32, selector: u32| {
        font_with_character_map(character_map(&[
            ((0, 5), format_14_default(character, selector)),
            ((3, 0), format_4_entries(&entries)),
        ]))
        .expect("the font has a character map")
    };
    assert_eq!(
        listed(0x42, 0xFE0F).variation_glyph('B', '\u{FE0F}'),
        Some(4)
    );
    assert_eq!(listed(0x41, 0x180B).variation_glyph('A', '\u{180B}'), None);
}

#[test]
fn a_ranked_format_0_subtable_gives_no_glyphs() {
    for record in [(3, 1), (3, 0), (0, 3)] {
        let font = font_with_character_map(character_map(&[
            (record, format_0(&[(0x41, 50)])),
            ((1, 0), format_4(0x41, 60)),
        ]))
        .expect("the font has a character map");
        assert_eq!(font.glyph('A'), None, "{record:?}");
    }
}

#[test]
fn a_format_10_subtable_gives_no_glyphs() {
    let preferred = font_with_character_map(character_map(&[
        ((0, 4), format_10(0x1F600, 5)),
        ((3, 1), format_4(0x41, 1)),
    ]))
    .expect("the font has a character map");
    assert_eq!(preferred.glyph('\u{1F600}'), None);
    assert_eq!(preferred.glyph('A'), None);
    let after_format_12 = font_with_character_map(character_map(&[
        ((3, 10), format_12(&[(0x41, 1)])),
        ((3, 10), format_10(0x1F600, 5)),
    ]))
    .expect("the font has a character map");
    assert_eq!(after_format_12.glyph('A'), Some(1));
    assert_eq!(after_format_12.glyph('\u{1F600}'), None);
}

#[test]
fn the_best_ranked_subtable_answers_whatever_its_format() {
    let windows = || ((3, 1), format_4(0x41, 1));
    let in_format_8 = font_with_character_map(character_map(&[
        ((0, 4), format_8(&[(0x41, 2)])),
        windows(),
    ]))
    .expect("the font has a character map");
    assert_eq!(in_format_8.glyph('A'), None);
    let unknown_format = font_with_character_map(character_map(&[
        ((0, 4), bytes(&[&99_u16.to_be_bytes(), &[0; 30]])),
        windows(),
    ]))
    .expect("the font has a character map");
    assert_eq!(unknown_format.glyph('A'), None);
    let cut_short = font_with_character_map(character_map(&[
        windows(),
        ((0, 4), 12_u16.to_be_bytes().to_vec()),
    ]))
    .expect("the font has a character map");
    assert_eq!(cut_short.glyph('A'), None);
    let past_the_end = font_with_character_map(character_map(&[windows(), ((0, 4), Vec::new())]))
        .expect("the font has a character map");
    assert_eq!(past_the_end.glyph('A'), Some(1));
    let ranked_lower = font_with_character_map(character_map(&[
        ((0, 1), format_8(&[(0x41, 2)])),
        windows(),
    ]))
    .expect("the font has a character map");
    assert_eq!(ranked_lower.glyph('A'), Some(1));
}

#[test]
fn a_subtable_cut_short_gives_the_glyphs_of_the_entries_that_the_character_map_holds()
-> Result<(), Error> {
    let format_6 = bytes(&[
        &6_u16.to_be_bytes(),
        &14_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0x41_u16.to_be_bytes(),
        &4_u16.to_be_bytes(),
        &5_u16.to_be_bytes(),
        &6_u16.to_be_bytes(),
    ]);
    assert_eq!(
        glyphs_in(&[((3, 1), format_6)], &['A', 'B', 'C'])?,
        [Some(5), Some(6), None]
    );
    let past_the_plane = bytes(&[
        &6_u16.to_be_bytes(),
        &14_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0xFFFF_u16.to_be_bytes(),
        &3_u16.to_be_bytes(),
        &5_u16.to_be_bytes(),
        &6_u16.to_be_bytes(),
    ]);
    assert_eq!(
        glyphs_in(&[((3, 1), past_the_plane)], &['\u{FFFF}', '\u{10000}'])?,
        [Some(5), None]
    );
    let mut format_12_cut_short = format_12(&[(0x41, 1)]);
    format_12_cut_short[12..16].copy_from_slice(&3_u32.to_be_bytes());
    let group = bytes(&[
        &0x42_u32.to_be_bytes(),
        &0x42_u32.to_be_bytes(),
        &2_u32.to_be_bytes(),
    ]);
    assert_eq!(
        glyphs_in(
            &[((3, 10), format_12_cut_short), ((1, 0), group)],
            &['A', 'B', 'C']
        )?,
        [Some(1), Some(2), None]
    );
    let mut out_of_order = format_12(&[(0x41, 1), (0x42, 2), (0x43, 3), (0x44, 4), (0, 0)]);
    out_of_order[12..16].copy_from_slice(&6_u32.to_be_bytes());
    assert_eq!(
        glyphs_in(&[((3, 10), out_of_order)], &['A', 'B', 'C', 'D'])?,
        [Some(1), Some(2), None, None]
    );
    let mut past_the_last_glyph = format_12(&[(0x41, u32::MAX)]);
    past_the_last_glyph[20..24].copy_from_slice(&0x43_u32.to_be_bytes());
    past_the_last_glyph[12..16].copy_from_slice(&2_u32.to_be_bytes());
    assert_eq!(
        glyphs_in(&[((3, 10), past_the_last_glyph)], &['A', 'B', 'C'])?,
        [None, None, Some(1)]
    );
    Ok(())
}

#[test]
fn a_format_2_subtable_maps_through_the_subheader_of_the_high_byte() {
    let glyphs = format_2_glyphs(
        (0, 3),
        format_2(&[(0x4E, 8)]),
        &[
            'A', 'N', '\u{4E40}', '\u{4E41}', '\u{4E42}', '\u{4E43}', '\u{4F41}', 'B',
        ],
    )
    .expect("the font has a character map");
    assert_eq!(
        glyphs,
        [
            Some(1),
            Some(2),
            Some(5),
            Some(6),
            Some(2),
            None,
            None,
            None
        ]
    );
}

#[test]
fn a_format_2_key_selects_a_subheader_for_a_single_byte_too() {
    let glyphs = format_2_glyphs(
        (0, 3),
        format_2(&[(0, 8), (0x4E, 4)]),
        &['A', '@', 'N', '\u{4E40}'],
    )
    .expect("the font has a character map");
    assert_eq!(glyphs, [Some(6), Some(5), None, None]);
}

#[test]
fn a_format_2_subtable_reads_keys_and_offsets_in_whole_words() {
    let mut subtable = format_2(&[(0, 7), (0x4E, 9), (0x4F, 10)]);
    subtable[SECOND_RANGE_OFFSET..SECOND_RANGE_OFFSET + 2].copy_from_slice(&515_u16.to_be_bytes());
    let glyphs = format_2_glyphs(
        (0, 3),
        subtable,
        &['A', '@', 'N', '\u{4E40}', '\u{4E41}', '\u{4F40}'],
    )
    .expect("the font has a character map");
    assert_eq!(glyphs, [Some(3), Some(3), None, Some(5), Some(6), None]);
}

#[test]
fn macintosh_roman_subtables_answer_last_one_first_then_in_order() {
    let mut format_2_with_delta = format_2(&[(0x4E, 8)]);
    format_2_with_delta[FIRST_DELTA..FIRST_DELTA + 2].copy_from_slice(&2_i16.to_be_bytes());
    let font = font_with_character_map(character_map(&[
        ((1, 0), format_2_with_delta),
        ((1, 0), format_4(0x41, 5)),
        ((1, 0), format_4(0x09, 10)),
        ((1, 0), format_4(0x42, 6)),
        ((1, 0), format_4(0x42, 9)),
    ]))
    .expect("the font has a character map");
    let glyphs: Vec<Option<u16>> = ['A', 'C', 'N', '\u{E9}', 'B', '\t', '\u{4E40}']
        .iter()
        .map(|character| font.glyph(*character))
        .collect();
    assert_eq!(glyphs, [Some(3), None, None, Some(9), Some(9), None, None]);
}

/// Returns `subtable`, a subtable in format 4 or 6, with `language` in its language field.
fn with_language(mut subtable: Vec<u8>, language: u16) -> Vec<u8> {
    subtable[4..6].copy_from_slice(&language.to_be_bytes());
    subtable
}

/// Returns the glyph that a font with `records` as its character map gives each of `characters`.
fn glyphs_in(
    records: &[((u16, u16), Vec<u8>)],
    characters: &[char],
) -> Result<Vec<Option<u16>>, Error> {
    let font = font_with_character_map(character_map(records))?;
    Ok(characters
        .iter()
        .map(|character| font.glyph(*character))
        .collect())
}

#[test]
fn macintosh_subtables_answer_by_script_each_in_its_own_encoding() -> Result<(), Error> {
    let roman_then_japanese = [((1, 0), format_4(0x41, 5)), ((1, 1), format_4(0x41, 7))];
    assert_eq!(glyphs_in(&roman_then_japanese, &['A'])?, [Some(7)]);
    let roman_then_cyrillic = [((1, 0), format_4(0x41, 5)), ((1, 7), format_4(0x41, 7))];
    assert_eq!(glyphs_in(&roman_then_cyrillic, &['A'])?, [Some(5)]);
    let arabic_then_hebrew = [((1, 4), format_4(0x41, 5)), ((1, 5), format_4(0x41, 7))];
    assert_eq!(glyphs_in(&arabic_then_hebrew, &['A'])?, [Some(5)]);
    let two_romans_then_japanese = [
        ((1, 0), format_4(0x41, 5)),
        ((1, 0), format_4(0x41, 6)),
        ((1, 1), format_4(0x42, 7)),
    ];
    assert_eq!(
        glyphs_in(&two_romans_then_japanese, &['A', 'B'])?,
        [Some(5), Some(7)]
    );
    let japanese = [
        ((1, 1), format_4(0x41, 9)),
        ((1, 1), format_4(0x5C, 7)),
        ((1, 1), format_4(0x80, 10)),
    ];
    assert_eq!(
        glyphs_in(&japanese, &['A', '\u{A5}', '\\'])?,
        [Some(9), Some(7), Some(10)]
    );
    let roman_then_turkish = [
        ((1, 0), format_4(0xDB, 5)),
        ((1, 0), with_language(format_4(0xDB, 9), 18)),
    ];
    assert_eq!(
        glyphs_in(&roman_then_turkish, &['\u{20AC}', '\u{11F}'])?,
        [Some(5), Some(9)]
    );
    let tamil = [((1, 14), format_4(0x41, 3))];
    assert_eq!(glyphs_in(&tamil, &['A'])?, [None]);
    let tamil_then_thai = [((1, 14), format_4(0x41, 5)), ((1, 21), format_4(0x42, 7))];
    assert_eq!(glyphs_in(&tamil_then_thai, &['A', 'B'])?, [None, None]);
    let turkish_then_cyrillic = [
        ((1, 35), format_4(0x41, 5)),
        ((1, 35), format_4(0xDB, 6)),
        ((1, 7), format_4(0x41, 8)),
    ];
    assert_eq!(
        glyphs_in(&turkish_then_cyrillic, &['A', '\u{11F}'])?,
        [Some(5), Some(6)]
    );
    let arabic = [
        ((1, 4), format_4(0x21, 2)),
        ((1, 4), format_4(0xA1, 3)),
        ((1, 5), format_4(0xA8, 4)),
    ];
    assert_eq!(
        glyphs_in(&arabic, &['!', ')', '('])?,
        [Some(3), Some(4), None]
    );
    let controls = [
        ((1, 0), format_4(0x09, 2)),
        ((1, 0), with_language(format_4(0x7F, 3), 18)),
        ((1, 7), format_4(0x0A, 4)),
    ];
    assert_eq!(
        glyphs_in(&controls, &['\t', '\u{7F}', '\n'])?,
        [None, Some(3), Some(4)]
    );
    Ok(())
}

#[test]
fn macintosh_symbol_dingbats_and_keyboard_glyphs_read_their_own_encodings() -> Result<(), Error> {
    let symbol = [((1, 33), format_4(0x41, 5))];
    assert_eq!(glyphs_in(&symbol, &['\u{391}', 'A'])?, [Some(5), None]);
    let dingbats = [((1, 34), format_4(0x8A, 6))];
    assert_eq!(
        glyphs_in(&dingbats, &['\u{2772}', '\u{3014}', '\u{8A}'])?,
        [Some(6), Some(6), None]
    );
    let keyboard_glyphs = [((1, 41), format_4(0x0D, 7))];
    assert_eq!(
        glyphs_in(&keyboard_glyphs, &['\r', '\u{2028}', '\u{2029}'])?,
        [Some(7), Some(7), Some(7)]
    );
    Ok(())
}

#[test]
fn macintosh_single_byte_subtables_read_every_byte_of_their_encoding() -> Result<(), Error> {
    let cyrillic = [((1, 7), format_4(0x80, 5))];
    assert_eq!(glyphs_in(&cyrillic, &['\u{410}'])?, [Some(5)]);
    let arabic = [((1, 4), format_4_entries(&[(0x30, 3), (0xC2, 6), (0xEE, 7)]))];
    assert_eq!(
        glyphs_in(
            &arabic,
            &['0', '\u{660}', '\u{6F0}', '\u{622}', '\u{FE82}', '\u{64E}']
        )?,
        [Some(3), Some(3), None, Some(6), Some(6), Some(7)]
    );
    let farsi = [((1, 4), with_language(format_4(0x30, 3), 32))];
    assert_eq!(
        glyphs_in(&farsi, &['0', '\u{660}', '\u{6F0}'])?,
        [Some(3), None, Some(3)]
    );
    let thai = [(
        (1, 21),
        format_4_entries(&[(0xD2, 2), (0xD3, 4), (0xE8, 7)]),
    )];
    assert_eq!(
        glyphs_in(&thai, &['\u{E32}', '\u{E33}', '\u{E48}'])?,
        [Some(2), Some(4), Some(7)]
    );
    Ok(())
}

#[test]
fn macintosh_subtables_take_the_other_platforms_in_record_order() -> Result<(), Error> {
    let with_windows_korean = [
        ((1, 0), format_4(0x42, 5)),
        ((3, 5), format_4(0x41, 7)),
        ((1, 7), format_4(0x41, 8)),
    ];
    assert_eq!(
        glyphs_in(&with_windows_korean, &['A', 'B'])?,
        [Some(7), Some(5)]
    );
    let with_windows_big5_and_korean = [
        ((1, 0), format_4(0x42, 5)),
        ((3, 4), format_4(0xA0, 7)),
        ((3, 5), format_4(0x28, 8)),
    ];
    assert_eq!(
        glyphs_in(&with_windows_big5_and_korean, &[' ', '('])?,
        [Some(7), None]
    );
    let unparsed_japanese = [
        ((1, 0), format_4(0x41, 5)),
        ((1, 0), format_4(0x41, 8)),
        ((1, 1), vec![0, 99, 0, 0, 0, 0, 0, 0]),
    ];
    assert_eq!(glyphs_in(&unparsed_japanese, &['A'])?, [Some(5)]);
    let with_iso_and_custom = [
        ((1, 0), format_4(0x42, 5)),
        ((2, 0), format_4(0x41, 7)),
        ((3, 2), format_4(0x41, 9)),
        ((4, 0), format_4(0x43, 8)),
    ];
    assert_eq!(
        glyphs_in(&with_iso_and_custom, &['A', 'B', 'C'])?,
        [Some(7), Some(5), Some(8)]
    );
    let mut unreadable_japanese = character_map(&[
        ((1, 0), format_4(0x41, 5)),
        ((1, 1), format_4(0x41, 6)),
        ((1, 2), format_4(0x41, 7)),
    ]);
    unreadable_japanese[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
    let font = font_with_character_map(unreadable_japanese)?;
    assert_eq!(font.glyph('A'), Some(7));
    Ok(())
}

fn format_2_glyphs(
    encoding: (u16, u16),
    subtable: Vec<u8>,
    characters: &[char],
) -> Result<Vec<Option<u16>>, Error> {
    let font = font_with_character_map(character_map(&[(encoding, subtable)]))?;
    Ok(characters
        .iter()
        .map(|character| font.glyph(*character))
        .collect())
}

#[test]
fn glyph_65535_in_a_format_12_or_13_subtable_is_no_glyph() {
    for subtable in [format_12, format_13] {
        let font = font_with_character_map(character_map(&[(
            (3, 10),
            subtable(&[(0x20, 1), (0x41, 0xFFFF), (0x42, 0xFFFE), (0xA0, 0xFFFF)]),
        )]))
        .expect("the font has a character map");
        assert_eq!(font.glyph('A'), None);
        assert_eq!(font.glyph('B'), Some(0xFFFE));
        assert_eq!(font.glyph('\u{A0}'), Some(1));
    }
    let in_format_4 = font_with_character_map(character_map(&[((3, 1), format_4(0x41, 0xFFFF))]))
        .expect("the font has a character map");
    assert_eq!(in_format_4.glyph('A'), Some(0xFFFF));
}

#[test]
fn a_missing_character_takes_the_glyph_of_its_stand_in() -> Result<(), Error> {
    let font = font_with_character_map(character_map(&[(
        (3, 10),
        format_12(&[
            (0x09, 6),
            (0x20, 1),
            (0x2D, 2),
            (0x3A, 3),
            (0x2009, 8),
            (0x200B, 4),
            (0xFEFF, 5),
        ]),
    )]))
    .expect("the font has a character map");
    let characters = [
        '\t', '\n', '\u{B}', '\u{C}', '\r', '\u{85}', '\u{A0}', '\u{2028}', '\u{2029}', '\u{2010}',
        '\u{2011}', '\u{A789}', '\u{2060}', '\u{FEFF}', '\u{202F}', '\u{2012}',
    ];
    let glyphs: Vec<Option<u16>> = characters.iter().map(|c| font.glyph(*c)).collect();
    let expected = [6, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 3, 4, 5, 8].map(Some);
    assert_eq!(glyphs[..15], expected);
    assert_eq!(glyphs[15], None);
    let hyphen = font_with_character_map(character_map(&[(
        (3, 10),
        format_12(&[(0x2D, 2), (0x2005, 9), (0x2010, 7), (0xFEFF, 5)]),
    )]))
    .expect("the font has a character map");
    assert_eq!(hyphen.glyph('\u{2011}'), Some(7));
    assert_eq!(hyphen.glyph('\u{202F}'), Some(9));
    assert_eq!(hyphen.glyph('\u{2060}'), Some(5));
    let roman_then_arabic = [
        ((1, 0), format_4_entries(&[(0x20, 5), (0x3A, 6)])),
        ((1, 4), format_4_entries(&[(0xA0, 7), (0xBA, 8)])),
    ];
    assert_eq!(
        glyphs_in(&roman_then_arabic, &['\u{85}', '\u{A789}'])?,
        [Some(5), Some(6)]
    );
    let arabic_colons = [((1, 4), format_4(0x3A, 6)), ((1, 5), format_4(0xBA, 8))];
    assert_eq!(
        glyphs_in(&arabic_colons, &[':', '\u{A789}'])?,
        [Some(6), Some(8)]
    );
    let arabic_colon = [((1, 4), format_4(0x3A, 6))];
    assert_eq!(glyphs_in(&arabic_colon, &['\u{A789}'])?, [None]);
    let roman_then_devanagari = [((1, 0), format_4(0x2D, 5)), ((1, 9), format_4(0x2D, 7))];
    assert_eq!(
        glyphs_in(&roman_then_devanagari, &['-', '\u{2010}'])?,
        [Some(5), Some(7)]
    );
    Ok(())
}

#[test]
fn table_data_shows_its_length_and_compares_its_bytes() {
    #[derive(Debug)]
    struct Tables {
        cmap: TableData,
    }
    let tables = Tables {
        cmap: TableData::from_owner(vec![0_u8, 0, 0, 0]),
    };
    assert_eq!(
        format!("{tables:?}"),
        "Tables { cmap: TableData { len: 4 } }"
    );
    assert_eq!(tables.cmap, TableData::from_owner([0_u8; 4]));
    assert_ne!(tables.cmap, TableData::from_owner([0_u8; 3]));
}

#[test]
fn a_delta_map_does_not_change_glyphs() {
    let dmap = character_map(&[((3, 10), format_12(&[(0x41, 8)]))]);
    let font = font_replacing(vec![(*b"DMAP", dmap)]).expect("the font has a character map");
    assert_eq!(font.glyph('A'), Some(1));
}

#[test]
fn variation_sequences_come_from_the_format_14_subtable() {
    let font = font().expect("the font has a character map");
    assert_eq!(font.variation_glyph('\u{2764}', '\u{FE0E}'), Some(2));
    assert_eq!(font.variation_glyph('\u{2764}', '\u{FE0F}'), Some(3));
    assert_eq!(font.variation_glyph('\u{53D8}', '\u{E0101}'), Some(8));
    assert_eq!(font.variation_glyph('\u{53D8}', '\u{FE0F}'), None);
    assert_eq!(font.variation_glyph('A', '\u{FE0E}'), None);
}

#[test]
fn each_color_format_marks_its_own_glyphs() {
    let font = font().expect("the font has a character map");
    let color: Vec<u16> = (0..GLYPH_COUNT)
        .filter(|glyph| font.is_color_glyph(*glyph))
        .collect();
    assert_eq!(color, [3, 5, 6, 7]);
}

#[test]
fn a_color_glyph_can_use_other_glyphs_artwork() {
    let (cblc, cbdt) = bitmaps(&[
        (5, png_image()),
        (8, composite_image(&[5])),
        (9, composite_image(&[8])),
    ]);
    let font = font_replacing(vec![
        (
            *b"sbix",
            sbix(&[
                (2, *b"png ", sbix_png()),
                (3, *b"dupe", 2_u16.to_be_bytes().to_vec()),
                (10, *b"flip", 2_u16.to_be_bytes().to_vec()),
            ]),
        ),
        (*b"CBLC", cblc),
        (*b"CBDT", cbdt),
        (
            *b"COLR",
            colr_v1(
                &[(4, layers(0, 1)), (6, translate(&colr_glyph(4)))],
                &[glyph_paint(&solid())],
            ),
        ),
    ])
    .expect("the font has a character map");
    let color: Vec<u16> = (0..GLYPH_COUNT)
        .filter(|glyph| font.is_color_glyph(*glyph))
        .collect();
    assert_eq!(color, [2, 3, 4, 5, 6, 7, 8, 9, 10]);
}

#[test]
fn color_artwork_counts_in_the_formats_that_core_text_draws() {
    let font = font_replacing(vec![
        (
            *b"sbix",
            sbix(&[
                (1, *b"jpg ", sbix_jpeg()),
                (2, *b"tiff", tiff(&[ONE_PIXEL_WIDE], false, false)),
                (3, *b"tiff", tiff(&[ONE_PIXEL_WIDE], false, true)),
                (8, *b"tiff", tiff(&[ONE_PIXEL_WIDE], true, true)),
                (9, *b"tiff", tiff(&[ONE_PIXEL_WIDE], true, false)),
                (10, *b"emjc", b"emj1".to_vec()),
                (11, *b"flip", 10_u16.to_be_bytes().to_vec()),
            ]),
        ),
        (
            *b"COLR",
            colr_v1(
                &[
                    (4, glyph_paint(&linear_gradient(Some(0)))),
                    (6, transform(&glyph_paint(&solid()), true)),
                ],
                &[],
            ),
        ),
    ])
    .expect("the font has a character map");
    let color: Vec<u16> = (0..GLYPH_COUNT)
        .filter(|glyph| font.is_color_glyph(*glyph))
        .collect();
    assert_eq!(color, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
}

#[test]
fn a_cbdt_image_counts_whatever_the_other_strikes_hold() {
    let other_glyph: &[Bitmap] = &[(4, png_image())];
    let cycle: &[Bitmap] = &[(9, composite_image(&[9]))];
    let image: &[Bitmap] = &[(9, png_image())];
    let mut after_other_glyphs = vec![other_glyph; 64];
    after_other_glyphs.push(image);
    for strikes in [after_other_glyphs, vec![cycle, image]] {
        let (cblc, cbdt) = bitmap_strikes(&strikes);
        let font = font_replacing(vec![(*b"CBLC", cblc), (*b"CBDT", cbdt)])
            .expect("the font has a character map");
        assert!(font.is_color_glyph(9));
    }
}

#[test]
fn color_tables_without_artwork_mark_no_glyph() {
    let (cblc, cbdt) = bitmaps(&[(5, png_image())]);
    let (composite_cblc, composite_cbdt) = bitmaps(&[(9, composite_image(&[4]))]);
    let (cycle_cblc, cycle_cbdt) = bitmaps(&[(9, composite_image(&[9]))]);
    let (strikes_cblc, strikes_cbdt) = bitmap_strikes(&[
        &[(9, composite_image(&[9]))],
        &[(5, png_image()), (9, composite_image(&[5]))],
    ]);
    let sbix_entry =
        |kind: &[u8; 4], data: Vec<u8>| (vec![(*b"sbix", sbix(&[(3, *kind, data)]))], 3);
    let cases: Vec<(Tables, u16)> = vec![
        sbix_entry(b"png ", Vec::new()),
        sbix_entry(b"dupe", 9_u16.to_be_bytes().to_vec()),
        sbix_entry(b"dupe", 3_u16.to_be_bytes().to_vec()),
        sbix_entry(b"flip", 9_u16.to_be_bytes().to_vec()),
        (vec![(*b"CBLC", cblc), (*b"CBDT", cbdt[..4].to_vec())], 5),
        (
            vec![(*b"CBLC", composite_cblc), (*b"CBDT", composite_cbdt)],
            9,
        ),
        (vec![(*b"CBLC", cycle_cblc), (*b"CBDT", cycle_cbdt)], 9),
        (vec![(*b"CBLC", strikes_cblc), (*b"CBDT", strikes_cbdt)], 9),
        sbix_entry(b"zzzz", sbix_png()),
        sbix_entry(b"png ", sbix_jpeg()),
        sbix_entry(b"emjc", sbix_png()),
        (
            vec![(
                *b"sbix",
                sbix(&[
                    (2, *b"zzzz", sbix_png()),
                    (3, *b"dupe", 2_u16.to_be_bytes().to_vec()),
                ]),
            )],
            3,
        ),
        (
            vec![(
                *b"COLR",
                colr_v1(&[(6, glyph_paint(&linear_gradient(None)))], &[]),
            )],
            6,
        ),
        (
            vec![(
                *b"COLR",
                colr_v1(&[(6, transform(&glyph_paint(&solid()), false))], &[]),
            )],
            6,
        ),
        (vec![(*b"COLR", colr(0))], 6),
        (
            vec![(*b"COLR", colr_v1(&[(6, layers(0, 0))], &[solid()]))],
            6,
        ),
        (vec![(*b"COLR", colr_v1(&[(6, layers(0, 1))], &[]))], 6),
        (
            vec![(*b"COLR", colr_v1(&[(6, layers(0, 1))], &[vec![255]]))],
            6,
        ),
        (vec![(*b"COLR", colr_v1(&[(6, colr_glyph(9))], &[]))], 6),
        (vec![(*b"COLR", colr_v1(&[(6, colr_glyph(6))], &[]))], 6),
        (
            vec![(*b"COLR", colr_v1(&[(6, translate(&colr_glyph(9)))], &[]))],
            6,
        ),
        (
            vec![(*b"COLR", colr_v1(&[(6, glyph_paint(&[255]))], &[]))],
            6,
        ),
        (
            vec![(*b"COLR", colr_v1(&[(6, layers(0, 1))], &[layers(0, 1)]))],
            6,
        ),
        (vec![(*b"SVG ", svg(&[]))], 7),
    ];
    for (replaced, glyph) in cases {
        let tags: Vec<[u8; 4]> = replaced.iter().map(|table| table.0).collect();
        let font = font_replacing(replaced).expect("the font has a character map");
        assert!(!font.is_color_glyph(glyph), "{tags:?}");
    }
}

fn sbix_image_counts(kind: [u8; 4], image: Vec<u8>) -> Result<bool, Error> {
    Ok(font_replacing(vec![(*b"sbix", sbix(&[(3, kind, image)]))])?.is_color_glyph(3))
}

#[test]
fn png_images_whose_headers_core_text_cannot_read_mark_no_glyph() {
    let end = chunk(*b"IEND", &[]);
    let mut wrong_crc = png_header(1, 2);
    if let Some(last) = wrong_crc.last_mut() {
        *last ^= 0xFF;
    }
    let images = [
        ("a PNG signature alone", PNG_SIGNATURE.to_vec()),
        (
            "a PNG signature and text",
            bytes(&[&PNG_SIGNATURE, b"garbage"]),
        ),
        (
            "an IHDR chunk with a wrong CRC",
            png(&[wrong_crc, png_pixel(), end.clone()]),
        ),
        (
            "a PNG image 0 pixels wide",
            png(&[png_header(0, 2), png_pixel(), end.clone()]),
        ),
        (
            "a PNG color type that does not exist",
            png(&[png_header(1, 5), png_pixel(), end.clone()]),
        ),
        (
            "a PNG image without an IDAT chunk",
            png(&[png_header(1, 2), end.clone()]),
        ),
        (
            "indexed color without a palette",
            png(&[png_header(1, 3), png_pixel(), end.clone()]),
        ),
        (
            "a chunk before the IHDR chunk",
            png(&[
                chunk(*b"tEXt", b"a\0b"),
                png_header(1, 2),
                png_pixel(),
                end.clone(),
            ]),
        ),
        (
            "an unknown critical chunk",
            png(&[png_header(1, 2), chunk(*b"ABCD", &[]), png_pixel(), end]),
        ),
    ];
    for (case, image) in images {
        let counts = sbix_image_counts(*b"png ", image).expect("the font has a character map");
        assert!(!counts, "{case}");
    }
}

#[test]
fn png_images_damaged_past_their_headers_still_count() {
    let mut wrong_crc = png_pixel();
    if let Some(last) = wrong_crc.last_mut() {
        *last ^= 0xFF;
    }
    let mut text_with_wrong_crc = chunk(*b"tEXt", b"a\0b");
    if let Some(last) = text_with_wrong_crc.last_mut() {
        *last ^= 0xFF;
    }
    let images = [
        (
            "an IDAT chunk with a wrong CRC and no IEND chunk",
            png(&[png_header(1, 2), wrong_crc]),
        ),
        (
            "an IDAT chunk of text",
            png(&[png_header(1, 2), chunk(*b"IDAT", b"garbage")]),
        ),
        (
            "an ancillary chunk with a wrong CRC",
            png(&[png_header(1, 2), text_with_wrong_crc, png_pixel()]),
        ),
        (
            "indexed color with a palette",
            png(&[
                png_header(1, 3),
                chunk(*b"PLTE", &[0, 200, 0]),
                chunk(*b"IDAT", &[120, 218, 99, 96, 0, 0, 0, 2, 0, 1]),
            ]),
        ),
        (
            "an iDOT chunk before the IHDR chunk",
            png(&[chunk(*b"iDOT", &[]), png_header(1, 2), png_pixel()]),
        ),
        (
            "a cICP chunk before the IHDR chunk",
            png(&[
                chunk(*b"cICP", &[1, 13, 0, 1]),
                png_header(1, 2),
                png_pixel(),
            ]),
        ),
        (
            "a CgBI chunk before the IHDR chunk",
            png(&[
                chunk(*b"CgBI", &[0x50, 0, 0x20, 2]),
                png_header(1, 2),
                png_pixel(),
            ]),
        ),
    ];
    for (case, image) in images {
        let counts = sbix_image_counts(*b"png ", image).expect("the font has a character map");
        assert!(counts, "{case}");
    }
}

#[test]
fn jpeg_images_whose_headers_core_text_cannot_read_mark_no_glyph() {
    let header = jpeg_header(8);
    let images = [
        (
            "a JPEG start and text",
            bytes(&[&[0xFF, 0xD8, 0xFF], b"garbage"]),
        ),
        (
            "a JPEG image that ends before its scan",
            jpeg(&[&header[..4].concat()]),
        ),
        (
            "text between JPEG segments",
            jpeg(&[&header[0], b"garbage", &header[1..].concat(), &JPEG_SCAN]),
        ),
        (
            "a JPEG segment shorter than its length",
            jpeg(&[&[0xFF, 0xE1, 0, 1], &header.concat(), &JPEG_SCAN]),
        ),
        (
            "an SOI marker without a length before the first APP0 segment",
            jpeg(&[&[0xFF, 0xD8], &header.concat(), &JPEG_SCAN]),
        ),
        (
            "a DRI segment of 1 byte",
            jpeg(&[&segment(0xDD, &[0]), &header.concat(), &JPEG_SCAN]),
        ),
        (
            "text before the first APP0 segment",
            jpeg(&[
                &header[0],
                b"garbage",
                &segment(0xE0, &JFIF),
                &header[1..].concat(),
                &JPEG_SCAN,
            ]),
        ),
        (
            "a JFIF segment shorter than a JFIF header",
            jpeg(&[&segment(0xE0, &JFIF[..13]), &header.concat(), &JPEG_SCAN]),
        ),
        (
            "a JPEG frame 0 pixels wide",
            jpeg(&[&jpeg_header(0).concat(), &JPEG_SCAN]),
        ),
    ];
    for (case, image) in images {
        let counts = sbix_image_counts(*b"jpg ", image).expect("the font has a character map");
        assert!(!counts, "{case}");
    }
}

#[test]
fn jpeg_images_damaged_past_their_headers_still_count() {
    let header = jpeg_header(8);
    let jfif = segment(0xE0, &JFIF);
    let images = [
        ("a JPEG scan of text", jpeg(&[&header.concat(), b"garbage"])),
        (
            "fill bytes before a JPEG marker",
            jpeg(&[&header[0], &[0xFF, 0xFF], &header[1..].concat(), &JPEG_SCAN]),
        ),
        (
            "a JPEG image that ends after its scan header",
            bytes(&[&[0xFF, 0xD8], &header.concat()]),
        ),
        (
            "text between JPEG segments after an APP0 segment",
            jpeg(&[
                &jfif,
                &header[0],
                b"garbage",
                &header[1..].concat(),
                &JPEG_SCAN,
            ]),
        ),
        (
            "a JPEG segment shorter than its length after an APP0 segment",
            jpeg(&[&jfif, &[0xFF, 0xE1, 0, 1], &header.concat(), &JPEG_SCAN]),
        ),
        (
            "an APP0 segment shorter than its length",
            jpeg(&[&[0xFF, 0xE0, 0, 1], &header.concat(), &JPEG_SCAN]),
        ),
        (
            "a repeated SOI marker after an APP0 segment",
            jpeg(&[&jfif, &[0xFF, 0xD8], &header.concat(), &JPEG_SCAN]),
        ),
        (
            "an RST marker with a length before the frame",
            jpeg(&[&[0xFF, 0xD0, 0, 2], &header.concat(), &JPEG_SCAN]),
        ),
        (
            "an empty arithmetic frame header before the frame",
            jpeg(&[&[0xFF, 0xC9, 0, 2], &header.concat(), &JPEG_SCAN]),
        ),
        (
            "a JPEG marker that Core Text skips before the frame",
            jpeg(&[&[0xFF, 0xC8, 0, 2], &header.concat(), &JPEG_SCAN]),
        ),
    ];
    for (case, image) in images {
        let counts = sbix_image_counts(*b"jpg ", image).expect("the font has a character map");
        assert!(counts, "{case}");
    }
}

#[test]
fn tiff_images_whose_headers_core_text_cannot_read_mark_no_glyph() {
    let mut cut_directory = tiff(&[ONE_PIXEL_WIDE], false, true);
    cut_directory.truncate(cut_directory.len() - 4);
    let mut cut_width = tiff(&[(256, 16, 1, 1)], false, true);
    cut_width.truncate(cut_width.len() - 4);
    let mut small_offsets = tiff(&[ONE_PIXEL_WIDE], true, true);
    small_offsets[4] = 4;
    let mut reserved = tiff(&[ONE_PIXEL_WIDE], true, true);
    reserved[6] = 1;
    let images = [
        ("a TIFF signature alone", b"II*\0".to_vec()),
        (
            "a TIFF image without its directory",
            bytes(&[b"II*\0", &8_u32.to_le_bytes()]),
        ),
        (
            "a TIFF directory without the offset of the next one",
            cut_directory,
        ),
        (
            "a TIFF image 0 pixels wide",
            tiff(&[(256, 3, 1, 0)], false, true),
        ),
        (
            "a TIFF width without a value",
            tiff(&[(256, 3, 0, 1)], false, true),
        ),
        (
            "a negative TIFF width",
            tiff(&[(256, 8, 1, 0xFFFF)], false, true),
        ),
        ("a 64-bit TIFF width that the data cuts short", cut_width),
        ("a BigTIFF header with 32-bit offsets", small_offsets),
        ("a BigTIFF header whose reserved field is not 0", reserved),
    ];
    for (case, image) in images {
        let counts = sbix_image_counts(*b"tiff", image).expect("the font has a character map");
        assert!(!counts, "{case}");
    }
}

#[test]
fn tiff_sizes_count_in_each_integer_type() {
    let images = [
        (
            "an unsigned 8-bit width",
            tiff(&[(256, 1, 1, 1)], false, true),
        ),
        (
            "a signed 16-bit width",
            tiff(&[(256, 8, 1, 1)], false, false),
        ),
        (
            "a signed 32-bit width",
            tiff(&[(256, 9, 1, 1)], false, true),
        ),
        (
            "an unsigned 64-bit width with 64-bit offsets",
            tiff(&[(256, 16, 1, 1)], true, false),
        ),
        (
            "a signed 64-bit width with 32-bit offsets",
            tiff(&[(256, 17, 1, 1)], false, false),
        ),
    ];
    for (case, image) in images {
        let counts = sbix_image_counts(*b"tiff", image).expect("the font has a character map");
        assert!(counts, "{case}");
    }
}

#[test]
fn a_repeated_tiff_size_counts_by_its_first_field() {
    let without_value = (256, 3, 0, 1);
    let undefined = (256, 7, 1, 1);
    for (widths, draws) in [
        ([ONE_PIXEL_WIDE, without_value], true),
        ([ONE_PIXEL_WIDE, undefined], true),
        ([without_value, ONE_PIXEL_WIDE], false),
        ([undefined, ONE_PIXEL_WIDE], false),
    ] {
        let image = tiff(&widths, false, true);
        let counts = sbix_image_counts(*b"tiff", image).expect("the font has a character map");
        assert_eq!(counts, draws, "{widths:?}");
    }
}

/// Returns an `sbix` table whose glyphs 1, 3 and 9 have entries that start at one PNG image and
/// hold the first `lengths` bytes of `image`, in that order. Glyphs 2 and 8 have entries that end
/// before they start, and the other glyphs have none.
fn sbix_at_one_offset(image: &[u8], lengths: [usize; 3]) -> Vec<u8> {
    let start = 4 + 4 * (u32::from(GLYPH_COUNT) + 1);
    let [a, b, c] = lengths.map(|length| start + 8 + u32::try_from(length).unwrap_or(u32::MAX));
    let offsets: Vec<u8> = [start, start, a, start, b, b, b, b, b, start, c, c, c]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect();
    bytes(&[
        &1_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &12_u32.to_be_bytes(),
        &160_u16.to_be_bytes(),
        &72_u16.to_be_bytes(),
        &offsets,
        &0_i16.to_be_bytes(),
        &0_i16.to_be_bytes(),
        b"png ",
        image,
    ])
}

#[test]
fn entries_at_one_image_count_when_they_hold_its_header_in_any_order() -> Result<(), Error> {
    let image = sbix_png();
    let header = PNG_SIGNATURE.len() + png_header(1, 2).len() + 8;
    for lengths in [
        [header - 1, header, image.len()],
        [image.len(), header, header - 1],
    ] {
        let font = font_replacing(vec![(*b"sbix", sbix_at_one_offset(&image, lengths))])?;
        assert_eq!(
            [1, 3, 9].map(|glyph| font.is_color_glyph(glyph)),
            lengths.map(|length| length >= header),
            "{lengths:?}"
        );
    }
    Ok(())
}

#[test]
fn a_font_without_color_tables_has_no_color_glyphs() {
    let tables = tables();
    let font = Font::from_tables(move |tag| {
        if &tag == b"cmap" || &tag == b"maxp" {
            tables.get(&tag).cloned()
        } else {
            None
        }
    })
    .expect("the font has a character map");
    assert!((0..GLYPH_COUNT).all(|glyph| !font.is_color_glyph(glyph)));
}

#[test]
fn a_font_without_a_character_map_is_rejected() {
    let tables = tables();
    let font = Font::from_tables(move |tag| {
        if &tag == b"cmap" {
            None
        } else {
            tables.get(&tag).cloned()
        }
    });
    assert_eq!(font.err(), Some(Error::MissingCharacterMap));
    let cut_short = font_with_character_map(vec![0, 0, 0, 1]);
    assert_eq!(cut_short.err(), Some(Error::MissingCharacterMap));
}

#[test]
fn each_table_is_asked_for_once() {
    let tables = tables();
    let asked = Arc::new(Mutex::new(HashMap::<[u8; 4], usize>::new()));
    let calls = Arc::new(AtomicUsize::new(0));
    let font = {
        let asked = Arc::clone(&asked);
        let calls = Arc::clone(&calls);
        Font::from_tables(move |tag| {
            calls.fetch_add(1, Ordering::Relaxed);
            *asked
                .lock()
                .expect("no test thread panics")
                .entry(tag)
                .or_default() += 1;
            tables.get(&tag).cloned()
        })
        .expect("the font has a character map")
    };
    let clone = font.clone();
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let font = clone.clone();
            std::thread::spawn(move || {
                let color = (0..GLYPH_COUNT)
                    .filter(|glyph| font.is_color_glyph(*glyph))
                    .count();
                (color, font.glyph('A'))
            })
        })
        .collect();
    for thread in threads {
        assert_eq!(thread.join().expect("the thread finishes"), (4, Some(1)));
    }
    let asked = asked.lock().expect("no test thread panics");
    assert!(asked.values().all(|count| *count == 1), "{asked:?}");
    assert_eq!(calls.load(Ordering::Relaxed), asked.len());
}
