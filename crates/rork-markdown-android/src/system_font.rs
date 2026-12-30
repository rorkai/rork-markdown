//! The font that Android picks for a piece of text, for versions before Android 12.
//!
//! Later versions tell it in Kotlin. The matcher of the NDK works only in a process that Android
//! starts for an app, so a program that runs from a shell cannot call it.

use std::ffi::{CStr, CString};
use std::ptr;

use crate::jni::{Environment, NativeMethod, RawEnvironment, Reference};
use crate::ndk;
use crate::{Failure, call};

/// Returns the functions that `CoreLibrary` declares for the fonts of the system.
pub fn functions() -> [NativeMethod; 1] {
    [NativeMethod::new(
        c"systemFont",
        c"([BIZ[B[B)[B",
        system_font as *const _,
    )]
}

/// The style and the languages that a font is picked for.
struct Request<'a> {
    /// The name of the family, such as `sans-serif`.
    family: &'a CStr,
    /// The weight from 1 to 1000, where 400 is regular and 700 is bold.
    weight: u16,
    italic: bool,
    /// BCP 47 tags in the order of preference, with commas between them.
    languages: &'a CStr,
}

/// Returns the font for the start of a text that is not empty, as `AndroidFont` reads it.
///
/// Android always picks one, also when no font has glyphs for the text.
fn pick(request: &Request, text: &[u16]) -> Result<Vec<u8>, Failure> {
    let length = u32::try_from(text.len())
        .ok()
        .filter(|length| *length > 0)
        .ok_or_else(|| Failure::IllegalArgument("The text is empty or too long.".to_owned()))?;
    // SAFETY: Each pointer that a function gets is the one that another function returned before,
    // and nothing uses the matcher or the font after the function that frees it. The strings end
    // with a zero, and `text` holds `length` units.
    unsafe {
        let matcher = ndk::AFontMatcher_create();
        ndk::AFontMatcher_setStyle(matcher, request.weight, request.italic);
        ndk::AFontMatcher_setLocales(matcher, request.languages.as_ptr());
        let font = ndk::AFontMatcher_match(
            matcher,
            request.family.as_ptr(),
            text.as_ptr(),
            length,
            ptr::null_mut(),
        );
        ndk::AFontMatcher_destroy(matcher);
        let description = describe(font);
        ndk::AFont_close(font);
        Ok(description)
    }
}

/// Writes a font as `AndroidFont` reads it.
///
/// Every number has 32 bits and starts with its highest byte. They come in this order.
///
/// 1. The font's index in its file.
/// 2. The weight.
/// 3. 1 for an italic font and 0 for an upright one.
/// 4. The number of axes.
/// 5. For each axis its tag, and its value as a floating-point number.
///
/// The remaining bytes are the path of the file.
///
/// # Safety
///
/// `font` is a font that is not closed.
unsafe fn describe(font: *const ndk::Font) -> Vec<u8> {
    // SAFETY: The caller guarantees that the font is open. Each index is below the number of axes,
    // and the path stays valid while the font is open.
    unsafe {
        let axes = u32::try_from(ndk::AFont_getAxisCount(font)).unwrap_or(0);
        let collection_index = u32::try_from(ndk::AFont_getCollectionIndex(font)).unwrap_or(0);
        let weight = u32::from(ndk::AFont_getWeight(font));
        let italic = u32::from(ndk::AFont_isItalic(font));
        let mut bytes = Vec::new();
        for number in [collection_index, weight, italic, axes] {
            bytes.extend(number.to_be_bytes());
        }
        for axis in 0..axes {
            bytes.extend(ndk::AFont_getAxisTag(font, axis).to_be_bytes());
            bytes.extend(ndk::AFont_getAxisValue(font, axis).to_be_bytes());
        }
        bytes.extend(CStr::from_ptr(ndk::AFont_getFontFilePath(font)).to_bytes());
        bytes
    }
}

fn string(environment: &Environment, bytes: Reference) -> Result<CString, Failure> {
    CString::new(environment.all_bytes(bytes)?)
        .map_err(|_| Failure::IllegalArgument("The name holds a zero.".to_owned()))
}

unsafe extern "system" fn system_font(
    environment: *mut RawEnvironment,
    _library: Reference,
    family: Reference,
    weight: i32,
    italic: u8,
    languages: Reference,
    text: Reference,
) -> Reference {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe {
        call(environment, |environment| {
            let family = string(environment, family)?;
            let languages = string(environment, languages)?;
            let text = String::from_utf8_lossy(&environment.all_bytes(text)?)
                .encode_utf16()
                .collect::<Vec<_>>();
            let weight = u16::try_from(weight.clamp(1, 1000)).unwrap_or(400);
            let request = Request {
                family: &family,
                weight,
                italic: italic != 0,
                languages: &languages,
            };
            environment.byte_array(&pick(&request, &text)?)
        })
    }
}
