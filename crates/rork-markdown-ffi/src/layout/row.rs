//! The exports that lay out a table row.
//!
//! The columns of a table are as wide as the text of their cells asks for, so a host lays out a row
//! in two steps. `rmd_table_row_create` lays out the cells on lines that do not wrap, and
//! `rmd_table_measures_create` takes the widths of their text. `rmd_layout_fragment_create_row`
//! then puts the cells in the columns, and lays out again only those whose lines wrap.

use std::mem::{self, MaybeUninit};
use std::ptr;

use rork_markdown_layout::font_state::{CellPlacement, MeasuredRow, RowPlacement};
use rork_markdown_layout::fragment::RowMetrics;
use rork_markdown_layout::table::RowWidths;

use super::attributed_text::RmdLayoutInput;
use super::{RmdFontState, RmdLayoutFragment, status, values};
use crate::{Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus};
use crate::{clear, guarded, panic_if_selected};

/// The most in points that drawing a row can move its ink down to put it on whole pixels, on a
/// screen with 2 pixels per point or more.
const DRAWING_SHIFT: f64 = 0.5;

/// Where a cell lies in its row, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdCellPlacement {
    /// The left edge of the column's text.
    pub left: f64,
    /// The width of the column's text, at which the lines of the cell wrap. In a column without
    /// width they do not wrap.
    pub width: f64,
    /// The width of the cell's text that `rmd_table_measures_row` gave, or infinity when the caller
    /// does not know it.
    ///
    /// A cell that fits its column by this width lays out without wrapping first. With an
    /// `RmdTableRow` the core takes the width from there, but this one still has to be valid.
    pub text_width: f64,
}

/// The columns that a table row lies in and the space around its cells, in points.
#[derive(Debug)]
#[repr(C)]
pub struct RmdRowPlacement {
    /// The places of the cells in the order of the text, at least as many as the row has.
    pub cells: *const RmdCellPlacement,
    /// The number of `cells`.
    pub cell_count: usize,
    /// The space above the cell whose first line is the tallest.
    pub top_padding: f64,
    /// The space below the lowest cell.
    pub bottom_padding: f64,
    /// The width of the lines between two rows, which the ink of the cells stays clear of.
    pub border_width: f64,
    /// The least width of a column in which text may wrap, or 0 for columns that fit the text of
    /// the row.
    ///
    /// A host that estimates the columns of a long table from some of its rows sets it, so that a
    /// wide character does not lie over the next column.
    pub least_wrapping_width: f64,
    /// Whether the table starts at the right.
    pub is_right_to_left: bool,
}

/// The cells of a table row on lines that do not wrap.
///
/// Create one with `rmd_table_row_create` and free it with `rmd_table_row_free`. It never changes
/// and stays valid after the font state that it came from is freed. Every call that takes one,
/// except the free call, may run on any thread at the same time as others.
#[derive(Debug)]
pub struct RmdTableRow {
    row: MeasuredRow,
}

impl RmdTableRow {
    /// Returns the widths of the text in the cells.
    pub(crate) fn widths(&self) -> RowWidths {
        self.row.widths()
    }
}

/// Lays out the cells of a table row on lines that do not wrap.
///
/// `input` is an input with `cells`, or an empty one. Each cell lays out alone, as
/// `rmd_layout_fragment_create` does it, and the widths and the tail indents above 0 in the styles
/// of the input do not count.
///
/// The caller owns the row and releases it with `rmd_table_row_free`. It keeps no pointer to the
/// input or the state. The call fails as `rmd_layout_fragment_create` does. It also returns
/// `RMD_INVALID_ARGUMENT` for text without `cells`, and when the cells have an unknown alignment,
/// a font that the state does not hold, or offsets that are not in the order of the text. A formula
/// that lies in no cell gives the same status, and so does an attachment or a shape. A panic leaves
/// `*out_row` null, and there is nothing to free.
///
/// # Safety
///
/// `state` and `input` keep the promises that `rmd_layout_fragment_create` asks for. `out_row` is
/// null or points to aligned storage for a pointer, which may be uninitialized and which nothing
/// else reads or writes until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_table_row_create(
    state: Option<&RmdFontState>,
    input: Option<&RmdLayoutInput>,
    out_row: Option<&mut MaybeUninit<*mut RmdTableRow>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_row = clear(out_row, ptr::null_mut());
        let (Some(state), Some(input), Some(out_row)) = (state, input, out_row) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees what `read` asks for until the call returns.
        let row = unsafe {
            input.read(|text, host| {
                panic_if_selected(Function::TableRowCreate);
                let row = state.state.measure_row(text, host);
                row.map_err(|error| status(&error))
            })
        };
        match row {
            Ok(row) => {
                *out_row = Box::into_raw(Box::new(RmdTableRow { row }));
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

/// Frees a table row and sets the caller's pointer to null.
///
/// A null `row` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. If freeing it panics, the call returns `RMD_PANIC` and the pointer is null
/// anyway. The call may run on any thread. The layouts that `rmd_layout_fragment_create_row` made
/// from the row stay valid.
///
/// # Safety
///
/// `row` is null or points to a null pointer or to a row from `rmd_table_row_create` that the
/// caller owns and that no other call uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_table_row_free(row: Option<&mut *mut RmdTableRow>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = row else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees or uses it. The caller's pointer is already null.
            let row = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::TableRowFree);
            drop(row);
        }
        RMD_OK
    })
}

/// Lays out a table row in the columns of its table.
///
/// The fragment holds the lines of all cells in the order of the text, so the lines of the second
/// cell follow those of the first one although they lie beside them. A cell without text has a line
/// too, whose display list holds a character that is not in the text of the row. The first lines of
/// the cells share a baseline, and each line lies where the alignment of its cell puts the text
/// without the white space at its end. White space can reach past the column, and the backgrounds
/// and the links end at its edges.
///
/// The height holds the ink of every cell, clear of the lines around the row. The fragment does not
/// hold those lines or the background of a header row, which the host draws.
///
/// `row` is null or holds the same input, laid out by the same state. A cell that fits its column
/// then keeps its lines, also when the state got another fallback provider since. Otherwise the
/// core lays out each cell in its column.
///
/// With a `least_wrapping_width` above 0, the columns can be too narrow for the row. When text
/// would wrap in a column narrower than that, or a part of a formula that no line can break is
/// wider than its column, the call returns `RMD_OK` and leaves `*out_fragment` null. It stops at
/// the first such cell and reports no error of the cells after it.
///
/// The caller owns the fragment and releases it with `rmd_layout_fragment_free`. The call fails as
/// `rmd_table_row_create` does. It also returns `RMD_INVALID_ARGUMENT` when `placement` is null,
/// has fewer cells than the row or a value that is not finite or, for a width, negative, and when
/// `row` has another number of cells. Only the `text_width` of a cell can be infinite. A panic
/// leaves `*out_fragment` null, and there is nothing to free.
///
/// # Safety
///
/// `state` and `input` keep the promises that `rmd_layout_fragment_create` asks for. `row` is null
/// or a row from `rmd_table_row_create` that is not being freed. `placement` is null or points to a
/// readable value whose `cells` point to `cell_count` readable values unless that is 0, and they
/// stay unchanged until the call returns. `out_fragment` is null or points to aligned storage for a
/// pointer, which may be uninitialized and which nothing else reads or writes until the call
/// returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_fragment_create_row(
    state: Option<&RmdFontState>,
    input: Option<&RmdLayoutInput>,
    row: Option<&RmdTableRow>,
    placement: Option<&RmdRowPlacement>,
    out_fragment: Option<&mut MaybeUninit<*mut RmdLayoutFragment>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_fragment = clear(out_fragment, ptr::null_mut());
        let (Some(state), Some(input), Some(placement), Some(out_fragment)) =
            (state, input, placement, out_fragment)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `cells` points to `cell_count` readable values unless
        // that is 0, and `values` checks the null pointer.
        let cells = unsafe { values(placement.cells, placement.cell_count) };
        let Some(cells) = cells else {
            return RMD_INVALID_ARGUMENT;
        };
        let cells: Vec<CellPlacement> = cells.iter().map(CellPlacement::from).collect();
        let placement = placement.with(&cells);
        // SAFETY: The caller guarantees what `read` asks for until the call returns.
        let fragment = unsafe {
            input.read(|text, host| {
                panic_if_selected(Function::LayoutFragmentCreateRow);
                let measured = row.map(|row| &row.row);
                let layout = state.state.layout_row(text, measured, &placement, host);
                layout
                    .map(|row| row.map(RmdLayoutFragment::new))
                    .map_err(|error| status(&error))
            })
        };
        match fragment {
            Ok(fragment) => {
                *out_fragment =
                    fragment.map_or(ptr::null_mut(), |row| Box::into_raw(Box::new(row)));
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

impl RmdRowPlacement {
    /// Returns the placement with its places.
    fn with<'a>(&self, cells: &'a [CellPlacement]) -> RowPlacement<'a> {
        RowPlacement {
            cells,
            metrics: RowMetrics {
                top_padding: self.top_padding,
                bottom_padding: self.bottom_padding,
                border_width: self.border_width,
                is_right_to_left: self.is_right_to_left,
                drawing_shift: DRAWING_SHIFT,
            },
            least_wrapping_width: self.least_wrapping_width,
        }
    }
}

impl From<&RmdCellPlacement> for CellPlacement {
    fn from(cell: &RmdCellPlacement) -> Self {
        Self {
            left: cell.left,
            width: cell.width,
            text_width: cell.text_width,
        }
    }
}
