//! Tests of the export that keeps a scrolled table in its place.

use std::mem::MaybeUninit;
use std::ptr;

use crate::{
    RMD_INVALID_ARGUMENT, RMD_OK, RmdColumn, RmdStatus, RmdTableContents, rmd_table_adjusted_offset,
};

/// Describes the columns of a wide table.
fn contents(columns: &[RmdColumn]) -> RmdTableContents {
    RmdTableContents {
        columns: columns.as_ptr(),
        column_count: columns.len(),
        left: 0.0,
        right: 400.0,
        is_right_to_left: false,
        scrolls: true,
    }
}

/// Returns two columns without padding, the first one with this width.
fn columns(first_width: f64) -> [RmdColumn; 2] {
    let second = RmdColumn {
        left: first_width,
        width: 200.0,
    };
    let first = RmdColumn {
        left: 0.0,
        width: first_width,
    };
    [first, second]
}

/// Returns the status of the export and the offset that it gives for 150 points in a view of 300.
fn adjust(
    earlier: Option<&RmdTableContents>,
    latest: Option<&RmdTableContents>,
) -> (RmdStatus, f64) {
    let mut offset = MaybeUninit::uninit();
    // SAFETY: The contents describe the columns of the caller, and the export always writes the
    // offset.
    unsafe {
        let status = rmd_table_adjusted_offset(150.0, 300.0, earlier, latest, Some(&mut offset));
        (status, offset.assume_init())
    }
}

#[test]
fn a_scrolled_table_keeps_its_text_in_place() {
    let (earlier, latest) = (columns(100.0), columns(124.0));
    let (earlier, latest) = (contents(&earlier), contents(&latest));
    assert_eq!(adjust(Some(&earlier), Some(&latest)), (RMD_OK, 174.0));
}

#[test]
fn missing_columns_leave_the_offset_of_a_table() {
    let columns = columns(100.0);
    let table = contents(&columns);
    let null = RmdTableContents {
        columns: ptr::null(),
        ..contents(&columns)
    };
    let invalid = (RMD_INVALID_ARGUMENT, 150.0);
    assert_eq!(adjust(None, Some(&table)), invalid);
    assert_eq!(adjust(Some(&table), None), invalid);
    assert_eq!(adjust(Some(&null), Some(&table)), invalid);
    let (earlier, latest) = (Some(&table), Some(&table));
    // SAFETY: The contents describe columns that the test owns, and the offset is null.
    let status = unsafe { rmd_table_adjusted_offset(150.0, 300.0, earlier, latest, None) };
    assert_eq!(status, RMD_INVALID_ARGUMENT);
}
