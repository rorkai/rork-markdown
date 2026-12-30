use std::mem::MaybeUninit;
use std::{ptr, slice};

use crate::{
    RMD_INVALID_ARGUMENT, RMD_OK, RmdCodeHeader, RmdExtent, RmdPadding, rmd_code_header_measure,
    rmd_code_header_place, rmd_code_language_name,
};

fn name_of(word: &[u8]) -> Option<&'static [u8]> {
    let mut name = MaybeUninit::uninit();
    let mut len = MaybeUninit::uninit();
    // SAFETY: The word is readable, and the outputs are aligned storage for their values.
    unsafe {
        let (word, count) = (word.as_ptr(), word.len());
        let status = rmd_code_language_name(word, count, Some(&mut name), Some(&mut len));
        assert_eq!(status, RMD_OK);
        let (name, len) = (name.assume_init(), len.assume_init());
        assert_eq!(name.is_null(), len == 0);
        (!name.is_null()).then(|| slice::from_raw_parts(name, len))
    }
}

#[test]
fn a_language_has_a_name_unless_the_list_lacks_its_word() {
    assert_eq!(name_of(b"JS"), Some(&b"JavaScript"[..]));
    assert_eq!(name_of(b"acme"), None);
    assert_eq!(name_of(b""), None);
    assert_eq!(name_of(b"js\xFF"), None);
}

#[test]
fn the_row_above_the_code_has_measures_and_places() {
    let mut header = MaybeUninit::uninit();
    // SAFETY: The output is aligned storage for the measures.
    let status = unsafe { rmd_code_header_measure(13.0, 15.5, 12.5, Some(&mut header)) };
    assert_eq!(status, RMD_OK);
    // SAFETY: The call wrote its output.
    let header = unsafe { header.assume_init() };
    let expected = RmdCodeHeader {
        height: 36.0,
        baseline: 22.75,
        symbol_size: 11.0,
    };
    assert_eq!(header, expected);

    let padding = RmdPadding {
        left: 10.0,
        right: 24.0,
        ..RmdPadding::default()
    };
    let mut place = MaybeUninit::uninit();
    let out = Some(&mut place);
    // SAFETY: The output is aligned storage for the place.
    let status = unsafe { rmd_code_header_place(header, 300.0, padding, true, 44.0, out) };
    assert_eq!(status, RMD_OK);
    // SAFETY: The call wrote its output.
    let place = unsafe { place.assume_init() };
    let extent = |start, length| RmdExtent { start, length };
    assert_eq!(place.name, extent(44.0, 232.0));
    assert_eq!(place.button, extent(10.0, 34.0));
    assert_eq!(place.touch_area, extent(0.0, 44.0));
}

#[test]
fn the_exports_of_the_row_need_their_arguments() {
    let (mut name, mut len) = (MaybeUninit::uninit(), MaybeUninit::uninit());
    // SAFETY: Null arguments need nothing else, and the outputs are aligned storage.
    unsafe {
        let status = rmd_code_language_name(ptr::null(), 1, Some(&mut name), Some(&mut len));
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        assert_eq!((name.assume_init(), len.assume_init()), (ptr::null(), 0));
        let status = rmd_code_language_name(ptr::null(), 0, None, Some(&mut len));
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        let status = rmd_code_header_measure(13.0, 15.5, 12.5, None);
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        let (header, padding) = (RmdCodeHeader::default(), RmdPadding::default());
        let status = rmd_code_header_place(header, 300.0, padding, false, 44.0, None);
        assert_eq!(status, RMD_INVALID_ARGUMENT);
    }
}
