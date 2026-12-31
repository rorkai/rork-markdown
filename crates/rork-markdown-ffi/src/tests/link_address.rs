//! Tests of the export that writes the address of a link.

use super::*;

fn shown(address: &[u8]) -> (RmdStatus, Option<Vec<u8>>) {
    let (start, length) = (address.as_ptr(), address.len());
    // SAFETY: The pointer and the length belong to one slice, and `output` passes aligned storage.
    let (status, buffer) = output(|buffer| unsafe { rmd_shown_address(start, length, buffer) });
    (status, take(buffer))
}

#[test]
fn an_address_comes_back_as_the_menu_shows_it() {
    let text = |text: &str| (RMD_OK, Some(text.as_bytes().to_vec()));
    assert_eq!(
        shown(b"https://me@example.com/a"),
        text("\u{2066}https://example.com/a\u{2069}")
    );
    assert_eq!(shown(b""), text("\u{2066}\u{2069}"));
    assert_eq!(shown(b"a\xFF"), text("\u{2066}a\u{FFFD}\u{2069}"));
}

#[test]
fn a_missing_address_or_output_is_an_error() {
    // SAFETY: A null address comes with a length that the export checks first, and `output` passes
    // aligned storage.
    let (status, buffer) = output(|buffer| unsafe { rmd_shown_address(ptr::null(), 1, buffer) });
    assert_eq!((status, take(buffer)), (RMD_INVALID_ARGUMENT, None));
    // SAFETY: The export takes no address and no output.
    let status = unsafe { rmd_shown_address(ptr::null(), 0, None) };
    assert_eq!(status, RMD_INVALID_ARGUMENT);
}
