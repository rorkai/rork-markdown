//! Fonts in which each glyph has a character of its own, for Android 10 and 11.
//!
//! The canvas of these versions draws only text. The core chooses glyphs, and many of them stand for
//! no single character, such as a ligature or a part of a formula. In the fonts here, U+F0000 stands
//! for the first glyph, the character after it for the second one, and so on. Unicode leaves these
//! characters to private use. A text of one of them draws exactly its glyph.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::jni::{NativeMethod, RawEnvironment, Reference};
use crate::{call, callbacks, font_file};

/// The character of the first glyph, which the Kotlin object `GlyphFonts` names too.
const FIRST_CHARACTER: u32 = 0xF_0000;

/// The length in bytes of the table that [`characters`] returns.
const CHARACTERS_LENGTH: usize = 40;

/// Returns the functions that `CoreLibrary` declares for the fonts whose glyphs have characters.
pub fn functions() -> [NativeMethod; 2] {
    [
        NativeMethod::new(
            c"glyphFont",
            c"([BI)Ljava/nio/ByteBuffer;",
            glyph_font as *const _,
        ),
        NativeMethod::new(
            c"nameGlyphs",
            c"(Ljava/nio/ByteBuffer;I)Z",
            name_glyphs_of_app as *const _,
        ),
    ]
}

/// Gives each glyph of a font its character, in place of the characters that the font has.
///
/// The rules that turn glyphs into others or move them go too. The rest of the file stays as it is,
/// so only a few of its pages change. It returns `None` when the file has no font at `index`.
fn name_glyphs(file: &mut [u8], index: u32) -> Option<()> {
    let directory = if file.starts_with(b"ttcf") {
        let offset = 12 + 4 * usize::try_from(index).ok()?;
        offset_at(file, offset)?
    } else {
        0
    };
    let mut characters_start = None;
    let mut glyph_count = None;
    for table in 0..usize::from(number_at(file, directory + 4)?) {
        let record = directory + 12 + 16 * table;
        let start = offset_at(file, record + 8)?;
        let length = offset_at(file, record + 12)?;
        match file.get(record..record + 4)? {
            b"cmap" => characters_start = (length >= CHARACTERS_LENGTH).then_some(start),
            b"maxp" => glyph_count = number_at(file, start + 4),
            b"GSUB" | b"GPOS" => file.get_mut(record + 12..record + 16)?.fill(0),
            _ => {}
        }
    }
    let start = characters_start?;
    file.get_mut(start..start + CHARACTERS_LENGTH)?
        .copy_from_slice(&characters(glyph_count?));
    Some(())
}

/// Returns a `cmap` table with one subtable of format 12, whose only group holds a character for
/// each glyph.
fn characters(glyph_count: u16) -> [u8; CHARACTERS_LENGTH] {
    const VERSION_AND_COUNT: u32 = 1;
    const ALL_OF_UNICODE: u32 = 0x0003_000A;
    const SUBTABLE_START: u32 = 12;
    const FORMAT: u32 = 12 << 16;
    const SUBTABLE_LENGTH: u32 = 28;
    const LANGUAGE: u32 = 0;
    const GROUP_COUNT: u32 = 1;
    const FIRST_GLYPH: u32 = 0;
    let numbers = [
        VERSION_AND_COUNT,
        ALL_OF_UNICODE,
        SUBTABLE_START,
        FORMAT,
        SUBTABLE_LENGTH,
        LANGUAGE,
        GROUP_COUNT,
        FIRST_CHARACTER,
        FIRST_CHARACTER + u32::from(glyph_count.saturating_sub(1)),
        FIRST_GLYPH,
    ];
    let mut bytes = [0; CHARACTERS_LENGTH];
    for (place, number) in bytes.as_chunks_mut().0.iter_mut().zip(numbers) {
        *place = number.to_be_bytes();
    }
    bytes
}

fn number_at(file: &[u8], start: usize) -> Option<u16> {
    Some(u16::from_be_bytes(*file.get(start..)?.first_chunk()?))
}

fn offset_at(file: &[u8], start: usize) -> Option<usize> {
    let bytes = *file.get(start..)?.first_chunk()?;
    usize::try_from(u32::from_be_bytes(bytes)).ok()
}

/// Returns a file with the font whose glyphs have characters, as a buffer that stays until the
/// process ends, or `null` when it cannot be read. An empty path stands for the math font.
unsafe extern "system" fn glyph_font(
    environment: *mut RawEnvironment,
    _library: Reference,
    path: Reference,
    index: i32,
) -> Reference {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe {
        call(environment, |environment| {
            let path = environment.all_bytes(path)?;
            let file = if path.is_empty() {
                callbacks::math_font().map(|font| font.as_ref().to_vec().leak())
            } else {
                font_file::changeable(Path::new(OsStr::from_bytes(&path)))
            };
            let font = file.and_then(|file| {
                name_glyphs(file, index.cast_unsigned())?;
                Some(file)
            });
            font.map_or(Ok(Reference::default()), |font| {
                environment.direct_buffer(font)
            })
        })
    }
}

/// Gives each glyph of a font in a direct buffer its character, and returns whether that worked.
///
/// The buffer is a copy of a font of the app, which nothing else uses yet.
unsafe extern "system" fn name_glyphs_of_app(
    environment: *mut RawEnvironment,
    _library: Reference,
    file: Reference,
    index: i32,
) -> bool {
    // SAFETY: The virtual machine passes the environment of the thread, and Kotlin a buffer that
    // nothing else uses.
    unsafe {
        call(environment, |environment| {
            let file = environment.changeable_buffer(file);
            Ok(file
                .and_then(|file| name_glyphs(file, index.cast_unsigned()))
                .is_some())
        })
    }
}
