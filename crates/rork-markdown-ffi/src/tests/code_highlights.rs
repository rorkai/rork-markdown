use std::mem::MaybeUninit;
use std::ptr;

use crate::{
    RMD_INVALID_ARGUMENT, RMD_OK, RmdCodeColor, RmdCodeHighlight, RmdStatus, rmd_code_line_colors,
};

/// Returns the status, the line, the start, the end and the number of each color that fits, and the
/// number of all colors.
fn colors(
    highlights: &[RmdCodeHighlight],
    lengths: &[u32],
    capacity: usize,
) -> (RmdStatus, Vec<[u32; 4]>, usize) {
    let mut colors: Vec<RmdCodeColor> = Vec::with_capacity(capacity);
    let mut count = MaybeUninit::uninit();
    // SAFETY: The inputs are readable, the array has room for `capacity` colors, and the count is
    // aligned storage.
    let status = unsafe {
        rmd_code_line_colors(
            highlights.as_ptr(),
            highlights.len(),
            lengths.as_ptr(),
            lengths.len(),
            colors.as_mut_ptr(),
            capacity,
            Some(&mut count),
        )
    };
    // SAFETY: The call wrote the count, and as many colors as fit.
    let count = unsafe {
        let count = count.assume_init();
        colors.set_len(count.min(capacity));
        count
    };
    let colors = colors.iter();
    let colors = colors.map(|color| [color.line, color.start, color.end, color.color]);
    (status, colors.collect(), count)
}

#[test]
fn an_array_that_is_too_small_still_gets_the_count() {
    let highlights = [
        RmdCodeHighlight {
            start: 0,
            end: 7,
            color: 1,
        },
        RmdCodeHighlight {
            start: 0,
            end: 3,
            color: 2,
        },
    ];
    let all = vec![[0, 0, 3, 2], [0, 3, 5, 1], [1, 0, 1, 1]];
    let first = vec![all[0]];
    assert_eq!(colors(&highlights, &[5, 1], 6), (RMD_OK, all, 3));
    assert_eq!(colors(&highlights, &[5, 1], 1), (RMD_OK, first, 3));
    assert_eq!(colors(&[], &[], 0), (RMD_OK, vec![], 0));
}

#[test]
fn a_null_pointer_with_a_count_is_invalid() {
    let mut count = MaybeUninit::new(9);
    let null = ptr::null();
    let out = Some(&mut count);
    // SAFETY: The call checks the null pointers, and the count is aligned storage.
    let status = unsafe { rmd_code_line_colors(null, 1, null.cast(), 0, ptr::null_mut(), 0, out) };
    assert_eq!(status, RMD_INVALID_ARGUMENT);
    // SAFETY: The call wrote the count.
    assert_eq!(unsafe { count.assume_init() }, 0);
}
