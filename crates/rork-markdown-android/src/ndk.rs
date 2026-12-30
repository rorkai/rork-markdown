//! The part of the Android NDK that picks fonts and reads their files, as `font_matcher.h`, `font.h`
//! and `sys/mman.h` declare it.
//!
//! Every function is there from API level 29, the first that the library supports.

use std::ffi::{c_char, c_int, c_long, c_void};
use std::ptr;

/// The protection of memory that a program only reads.
pub const PROT_READ: c_int = 1;

/// The protection of memory that a program also changes, together with [`PROT_READ`].
pub const PROT_WRITE: c_int = 2;

/// The flag for a mapping whose changes no other program sees.
pub const MAP_PRIVATE: c_int = 2;

/// What [`mmap`] returns when it fails.
pub const MAP_FAILED: *mut c_void = ptr::without_provenance_mut(usize::MAX);

unsafe extern "C" {
    pub fn mmap(
        address: *mut c_void,
        length: usize,
        protection: c_int,
        flags: c_int,
        file: c_int,
        offset: c_long,
    ) -> *mut c_void;
    pub fn munmap(address: *mut c_void, length: usize) -> c_int;
}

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
