//! Reads the headers of the PNG, JPEG and TIFF images in an `sbix` table, which decide whether
//! Core Text draws a glyph's image or its outline.

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

/// The largest length, width or height that the PNG specification allows.
const PNG_LIMIT: u32 = 0x7FFF_FFFF;

const PNG_INDEXED_COLOR: u8 = 3;

/// Returns the length of the header of a PNG image at the start of `data`, from the signature to
/// the end of the 8 bytes that start its first `IDAT` chunk, when Core Text accepts the chunks
/// before that one, as [`Font::is_color_glyph`](super::Font::is_color_glyph) describes. Returns
/// `None` when Core Text refuses the image.
///
/// The answer depends on no byte past that length, so data that starts with the same header
/// gives the same answer, and data shorter than the header gives `None`.
pub(super) fn png_header_length(data: &[u8]) -> Option<usize> {
    let mut rest = data.strip_prefix(PNG_SIGNATURE.as_slice())?;
    let mut color_type = None;
    let mut has_palette = false;
    while let Some((&[l0, l1, l2, l3, k0, k1, k2, k3], tail)) = rest.split_first_chunk::<8>() {
        let length = u32::from_be_bytes([l0, l1, l2, l3]);
        let kind = [k0, k1, k2, k3];
        if length > PNG_LIMIT || !kind.iter().all(u8::is_ascii_alphabetic) {
            return None;
        }
        if &kind == b"IDAT" {
            return color_type
                .is_some_and(|color_type| color_type != PNG_INDEXED_COLOR || has_palette)
                .then(|| data.len() - tail.len());
        }
        let (contents, tail) = usize::try_from(length)
            .ok()
            .and_then(|length| tail.split_at_checked(length))?;
        let (crc, tail) = tail.split_first_chunk::<4>()?;
        let is_critical = k0.is_ascii_uppercase();
        let is_accepted = match (&kind, color_type) {
            (b"CgBI", _) | (b"cICP", None) => contents.len() == 4,
            (b"iDOT", None) => true,
            (b"IHDR", None) => {
                color_type = png_color_type(contents);
                color_type.is_some()
            }
            (b"PLTE", Some(color)) => {
                let is_first = !has_palette;
                has_palette = true;
                is_first && is_png_palette(color, contents.len())
            }
            (_, Some(_)) => !is_critical,
            (_, None) => false,
        };
        if !is_accepted || (is_critical && crc32(&[&kind, contents]) != u32::from_be_bytes(*crc)) {
            return None;
        }
        rest = tail;
    }
    None
}

/// Returns the color type of a PNG image from the contents of its `IHDR` chunk, or `None` when
/// the size is 0 or past [`PNG_LIMIT`], or the values are ones that the PNG specification does
/// not define.
fn png_color_type(header: &[u8]) -> Option<u8> {
    let &[
        w0,
        w1,
        w2,
        w3,
        h0,
        h1,
        h2,
        h3,
        depth,
        color_type,
        0,
        0,
        0 | 1,
    ] = header
    else {
        return None;
    };
    let depths: &[u8] = match color_type {
        0 => &[1, 2, 4, 8, 16],
        PNG_INDEXED_COLOR => &[1, 2, 4, 8],
        2 | 4 | 6 => &[8, 16],
        _ => &[],
    };
    let sizes = [[w0, w1, w2, w3], [h0, h1, h2, h3]].map(u32::from_be_bytes);
    (sizes.iter().all(|size| (1..=PNG_LIMIT).contains(size)) && depths.contains(&depth))
        .then_some(color_type)
}

/// Returns whether Core Text accepts a `PLTE` chunk of `length` bytes in a PNG image of
/// `color_type`. An image in indexed color needs 1 to 256 entries of 3 bytes. Another image in
/// color needs a palette that is not empty, and a grayscale image ignores it.
fn is_png_palette(color_type: u8, length: usize) -> bool {
    match color_type {
        PNG_INDEXED_COLOR => length.is_multiple_of(3) && (3..=768).contains(&length),
        2 | 6 => length > 0,
        _ => true,
    }
}

/// The CRC-32 of each byte value, with the polynomial that PNG uses.
const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut crc = byte;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[byte as usize] = crc;
        byte += 1;
    }
    table
};

/// Returns the CRC-32 that a PNG chunk ends with, of `parts` one after another.
fn crc32(parts: &[&[u8]]) -> u32 {
    !parts.iter().copied().flatten().fold(u32::MAX, |crc, byte| {
        (crc >> 8) ^ CRC_TABLE[usize::from(crc.to_le_bytes()[0] ^ byte)]
    })
}

/// The length of the contents of a JFIF `APP0` segment without a thumbnail.
const JFIF_HEADER_LENGTH: usize = 14;

/// Returns the length of the header of a JPEG image at the start of `data`, from the start of
/// image marker to the end of the header of its first scan, when Core Text accepts the marker
/// segments before that scan, as [`Font::is_color_glyph`](super::Font::is_color_glyph) describes.
/// Returns `None` when Core Text refuses the image.
///
/// The answer depends on no byte past that length, so data that starts with the same header
/// gives the same answer, and data shorter than the header gives `None`.
pub(super) fn jpeg_header_length(data: &[u8]) -> Option<usize> {
    let mut rest = data.strip_prefix(&[0xFF, 0xD8])?;
    let mut has_frame = false;
    let mut has_app0 = false;
    loop {
        if has_app0 {
            let stray = rest.iter().take_while(|byte| **byte != 0xFF).count();
            rest = rest.get(stray..).unwrap_or_default();
        }
        let (&marker, tail) = rest
            .strip_prefix(&[0xFF])
            .and_then(|fill| fill.get(fill.iter().take_while(|byte| **byte == 0xFF).count()..))
            .and_then(<[u8]>::split_first)?;
        if marker == 0xD8 && has_app0 {
            rest = tail;
            continue;
        }
        let (length, tail) = tail.split_first_chunk::<2>()?;
        let length = usize::from(u16::from_be_bytes(*length));
        let is_first_app0 = marker == 0xE0 && !has_app0;
        if is_first_app0 && length < 2 + JFIF_HEADER_LENGTH && tail.first_chunk::<4>()? == b"JFIF" {
            return None;
        }
        has_app0 |= is_first_app0;
        let contents = if has_app0 {
            Some(length.saturating_sub(2))
        } else {
            length.checked_sub(2)
        };
        let (segment, tail) = contents.and_then(|contents| tail.split_at_checked(contents))?;
        match marker {
            0xC0..=0xC3 if is_jpeg_frame(segment) => has_frame = true,
            0xC0..=0xC3 => return None,
            0xC9 | 0xCA => has_frame |= is_jpeg_frame(segment),
            0xDA => {
                return (has_frame && is_jpeg_scan(segment)).then(|| data.len() - tail.len());
            }
            0xDD if segment.len() != 2 => return None,
            _ => {}
        }
        rest = tail;
    }
}

/// Returns whether the contents of a JPEG frame header give a height and a width that are not 0
/// and as many components as the header holds.
fn is_jpeg_frame(segment: &[u8]) -> bool {
    let [_, h0, h1, w0, w1, count, components @ ..] = segment else {
        return false;
    };
    u16::from_be_bytes([*h0, *h1]) > 0
        && u16::from_be_bytes([*w0, *w1]) > 0
        && *count > 0
        && components.len() == 3 * usize::from(*count)
}

/// Returns whether the contents of a JPEG scan header name at least one component and are as
/// long as the components they name need.
fn is_jpeg_scan(segment: &[u8]) -> bool {
    let [count, rest @ ..] = segment else {
        return false;
    };
    *count > 0 && rest.len() == 2 * usize::from(*count) + 3
}

/// Returns the length of the header of a TIFF image at the start of `data`, with 32-bit or 64-bit
/// offsets, when its first image file directory lies whole within the data and gives a width and
/// a height as single integers above 0, as [`Font::is_color_glyph`](super::Font::is_color_glyph)
/// describes. The header ends with the offset of the next directory, or with a width or height
/// stored past it. Returns `None` when Core Text refuses the image.
///
/// The answer depends on no byte past that length, so data that starts with the same header
/// gives the same answer, and data shorter than the header gives `None`.
pub(super) fn tiff_header_length(data: &[u8]) -> Option<usize> {
    let (is_little_endian, is_big) = match data.get(..4)? {
        b"II*\0" => (true, false),
        b"MM\0*" => (false, false),
        b"II+\0" => (true, true),
        b"MM\0+" => (false, true),
        _ => return None,
    };
    let number = |bytes: &[u8], at: usize, size: usize| {
        let digits = bytes.get(at..at.checked_add(size)?)?.iter().copied();
        let fold = |value: u64, digit: u8| (value << 8) | u64::from(digit);
        Some(if is_little_endian {
            digits.rev().fold(0, fold)
        } else {
            digits.fold(0, fold)
        })
    };
    if is_big && (number(data, 4, 2) != Some(8) || number(data, 6, 2) != Some(0)) {
        return None;
    }
    let (directory_at, offset_size, count_size, entry_size) =
        if is_big { (8, 8, 8, 20) } else { (4, 4, 2, 12) };
    let directory =
        number(data, directory_at, offset_size).and_then(|offset| usize::try_from(offset).ok())?;
    let count =
        number(data, directory, count_size).and_then(|count| usize::try_from(count).ok())?;
    let entries_at = directory.checked_add(count_size)?;
    let entries_end = count
        .checked_mul(entry_size)
        .and_then(|length| entries_at.checked_add(length))?;
    let directory_end = entries_end
        .checked_add(offset_size)
        .filter(|end| *end <= data.len())?;
    let entries = data.get(entries_at..entries_end)?;
    let dimension = |entry: &[u8]| {
        let (size, is_signed) = match number(entry, 2, 2)? {
            1 => (1, false),
            3 => (2, false),
            4 => (4, false),
            6 => (1, true),
            8 => (2, true),
            9 => (4, true),
            16 => (8, false),
            17 => (8, true),
            _ => return None,
        };
        if number(entry, 4, offset_size)? != 1 {
            return None;
        }
        let (value, header_end) = if size > offset_size {
            let at = usize::try_from(number(entry, 4 + offset_size, offset_size)?).ok()?;
            (number(data, at, size)?, directory_end.max(at + size))
        } else {
            (number(entry, 4 + offset_size, size)?, directory_end)
        };
        (value > 0 && !(is_signed && value >> (8 * size - 1) == 1)).then_some(header_end)
    };
    let header_end = |tag: u64| {
        entries
            .chunks_exact(entry_size)
            .find(|entry| number(entry, 0, 2) == Some(tag))
            .and_then(dimension)
    };
    Some(header_end(256)?.max(header_end(257)?))
}
