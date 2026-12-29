//! The exports that read the measures of a table.

use std::mem::MaybeUninit;
use std::ptr;
use std::sync::Arc;

use rork_markdown_layout::table::TableMeasures;

use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus, clear, guarded, panic_if_selected,
};

/// Where the text of a column lies, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdColumn {
    /// The distance from the left edge of the text around the table.
    pub left: f64,
    /// The width that the lines of the column's cells wrap at.
    pub width: f64,
}

/// The columns of a table, which `rmd_table_measures_contents` gives.
///
/// `columns` stays valid for as long as the measures, and it is null when `column_count` is 0.
#[derive(Debug)]
#[repr(C)]
pub struct RmdTableContents {
    /// The columns in the order of the source.
    ///
    /// In a right-to-left table the first column is the rightmost one.
    pub columns: *const RmdColumn,
    /// The number of `columns`.
    pub column_count: usize,
    /// The left edge of the leftmost column with its padding, in points from the left edge of the
    /// text around the table.
    pub left: f64,
    /// The right edge of the rightmost column with its padding.
    pub right: f64,
    /// Whether the columns run from right to left.
    pub is_right_to_left: bool,
    /// Whether the columns are wider together than their room, so that the table scrolls sideways.
    pub scrolls: bool,
}

/// The widths of the text in a table's cells and the columns that fit them.
///
/// The core lends one with each row that it laid out, in `RmdLaidOutElement`. It never changes.
#[derive(Debug)]
pub struct RmdTableMeasures {
    measures: Arc<TableMeasures>,
    columns: Box<[RmdColumn]>,
}

/// Gives the columns of a table.
///
/// A null argument returns `RMD_INVALID_ARGUMENT`. A panic leaves `*out_contents` without columns.
///
/// # Safety
///
/// `measures` is null or came with an element whose callback has not returned.
/// `out_contents` is null or points to aligned storage for the contents, which may be uninitialized
/// and which nothing else reads or writes until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_table_measures_contents(
    measures: Option<&RmdTableMeasures>,
    out_contents: Option<&mut MaybeUninit<RmdTableContents>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_contents = clear(out_contents, RmdTableContents::EMPTY);
        let (Some(measures), Some(out_contents)) = (measures, out_contents) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TableMeasuresContents);
        *out_contents = measures.contents();
        RMD_OK
    })
}

impl RmdTableContents {
    const EMPTY: Self = Self {
        columns: ptr::null(),
        column_count: 0,
        left: 0.0,
        right: 0.0,
        is_right_to_left: false,
        scrolls: false,
    };
}

impl RmdTableMeasures {
    pub(crate) fn new(measures: Arc<TableMeasures>) -> Self {
        let columns = measures.columns().columns.iter();
        let columns = columns.map(|column| RmdColumn {
            left: column.left,
            width: column.width,
        });
        Self {
            columns: columns.collect(),
            measures,
        }
    }

    pub(crate) const fn measures(&self) -> &Arc<TableMeasures> {
        &self.measures
    }

    fn contents(&self) -> RmdTableContents {
        let columns = self.measures.columns();
        RmdTableContents {
            columns: if self.columns.is_empty() {
                ptr::null()
            } else {
                self.columns.as_ptr()
            },
            column_count: self.columns.len(),
            left: columns.left,
            right: columns.right,
            is_right_to_left: columns.is_right_to_left,
            scrolls: columns.scrolls,
        }
    }
}
