//! Stands in for the system's `fstat` inside the xcframework, as docs/Packaging.md describes.

#![no_std]

use core::ffi::{c_int, c_void};

/// Returns `-1`, as `fstat` does when it fails, and leaves `errno` as it is.
///
/// The function neither reads nor keeps `_status`, which stays the caller's.
#[unsafe(no_mangle)]
pub extern "C" fn fstat(_descriptor: c_int, _status: *mut c_void) -> c_int {
    -1
}
