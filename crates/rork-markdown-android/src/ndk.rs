//! The part of the Android NDK that picks fonts, as `font_matcher.h` and `font.h` declare it.
//!
//! Every function is there from API level 29, the first that the library supports.

use std::ffi::c_char;

/// A font of the system.
#[repr(C)]
pub struct Font {
    opaque: [u8; 0],
}

/// What picks a font, which only one thread may use.
#[repr(C)]
pub struct FontMatcher {
    opaque: [u8; 0],
}

#[link(name = "android")]
unsafe extern "C" {
    pub fn AFontMatcher_create() -> *mut FontMatcher;
    pub fn AFontMatcher_destroy(matcher: *mut FontMatcher);
    pub fn AFontMatcher_setStyle(matcher: *mut FontMatcher, weight: u16, italic: bool);
    pub fn AFontMatcher_setLocales(matcher: *mut FontMatcher, languages: *const c_char);
    pub fn AFontMatcher_match(
        matcher: *const FontMatcher,
        family: *const c_char,
        text: *const u16,
        length: u32,
        run_length: *mut u32,
    ) -> *mut Font;

    pub fn AFont_close(font: *mut Font);
    pub fn AFont_getFontFilePath(font: *const Font) -> *const c_char;
    pub fn AFont_getWeight(font: *const Font) -> u16;
    pub fn AFont_isItalic(font: *const Font) -> bool;
    pub fn AFont_getCollectionIndex(font: *const Font) -> usize;
    pub fn AFont_getAxisCount(font: *const Font) -> usize;
    pub fn AFont_getAxisTag(font: *const Font, axis: u32) -> u32;
    pub fn AFont_getAxisValue(font: *const Font, axis: u32) -> f32;
}
