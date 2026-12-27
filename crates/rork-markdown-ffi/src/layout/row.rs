//! The exports that lay out a table row.
//!
//! The columns of a table are as wide as the text of their cells asks for, so a host lays out a row
//! in two steps. `rmd_table_row_create` lays out the cells on lines that do not wrap, and
//! `rmd_table_column_widths` takes the widths of their text. `rmd_unit_layout_create_row` then puts
//! the cells in the columns, and lays out again only those whose lines wrap.

use std::mem::{self, MaybeUninit};
use std::ptr;
use std::sync::Arc;

use rork_markdown_layout::unit::{RowCell, RowMetrics, TextWidths, lay_out_row};

use super::unit::{TextLayout, line_groups, narrow, paragraphs};
use super::unit_text::{ParagraphLayout, RmdUnit, UnitText};
use super::{RmdFontState, RmdUnitLayout, outputs, values, write};
use crate::table::RmdCellWidths;
use crate::{Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus};
use crate::{clear, guarded, panic_if_selected};

/// Where a cell lies in its row, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdCellPlacement {
    /// The left edge of the column's text.
    pub left: f64,
    /// The width of the column's text, at which the lines of the cell wrap. In a column without
    /// width they do not wrap.
    pub width: f64,
    /// The width of the cell's text that `rmd_table_row_widths` gave, or infinity when the caller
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
    cells: Box<[Arc<TextLayout>]>,
}

/// Lays out the cells of a table row on lines that do not wrap.
///
/// `unit` is a unit with `cells`, or an empty one. Each cell lays out alone, as
/// `rmd_unit_layout_create` does it, and the widths and the tail indents above 0 in the styles of
/// the unit do not count.
///
/// The caller owns the row and releases it with `rmd_table_row_free`. It keeps no pointer to the
/// unit or the state. The call fails as `rmd_unit_layout_create` does. It also returns
/// `RMD_INVALID_ARGUMENT` for text without `cells`, and when the cells have an unknown alignment,
/// a font that the state does not hold, or offsets that are not in the order of the text. A formula
/// that lies in no cell gives the same status, and so does an attachment or a shape. A panic leaves
/// `*out_row` null, and there is nothing to free.
///
/// # Safety
///
/// `state` and `unit` keep the promises that `rmd_unit_layout_create` asks for. `out_row` is null
/// or points to aligned storage for a pointer, which may be uninitialized and which nothing else
/// reads or writes until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_table_row_create(
    state: Option<&RmdFontState>,
    unit: Option<&RmdUnit>,
    out_row: Option<&mut MaybeUninit<*mut RmdTableRow>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_row = clear(out_row, ptr::null_mut());
        let (Some(state), Some(unit), Some(out_row)) = (state, unit, out_row) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees what `read` asks for until the call returns.
        let row = unsafe {
            unit.read(|unit| {
                panic_if_selected(Function::TableRowCreate);
                state.measure_row(unit)
            })
        };
        match row {
            Ok(row) => {
                *out_row = Box::into_raw(Box::new(row));
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

/// Gives the widths of the text in the cells of a row, which `rmd_table_column_widths` takes.
///
/// The call writes up to `capacity` widths to `out_widths` and sets `*out_count` to the number of
/// cells, which can exceed `capacity`. `out_widths` may be null when `capacity` is 0. The column of
/// a cell is its index in the row.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `row` or `out_count` is null, and when `out_widths`
/// is null with a nonzero capacity. A panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `row` is null or a row from `rmd_table_row_create` that is not being freed. `out_widths` points
/// to `capacity` writable values unless `capacity` is 0, and they may be uninitialized. `out_count`
/// is null or points to aligned storage for a `size_t`, which may be uninitialized. The outputs do
/// not overlap, and nothing else reads or writes them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_table_row_widths(
    row: Option<&RmdTableRow>,
    out_widths: *mut RmdCellWidths,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_widths` points to `capacity` writable values that
        // nothing else uses during the call, unless `capacity` is 0, and `outputs` checks the null
        // pointer.
        let out_widths = unsafe { outputs(out_widths, capacity) };
        let (Some(row), Some(out_widths), Some(out_count)) = (row, out_widths, out_count) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TableRowWidths);
        let widths = row.cells.iter().enumerate().map(|(column, cell)| {
            let TextWidths { text, word, piece } = cell.widths;
            RmdCellWidths {
                column: narrow(column),
                text: whole(text),
                word: whole(word),
                piece: whole(piece),
            }
        });
        *out_count = write(widths, out_widths);
        RMD_OK
    })
}

/// Frees a table row and sets the caller's pointer to null.
///
/// A null `row` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. If freeing it panics, the call returns `RMD_PANIC` and the pointer is null
/// anyway. The call may run on any thread. The layouts that `rmd_unit_layout_create_row` made from
/// the row stay valid.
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
/// The layout holds the lines of all cells in the order of the text, so the lines of the second
/// cell follow those of the first one although they lie beside them. A cell without text has a line
/// too, whose display list holds a character that is not in the text of the row. The first lines of
/// the cells share a baseline, and each line lies where the alignment of its cell puts the text
/// without the white space at its end. White space can reach past the column, and the backgrounds
/// and the links end at its edges.
///
/// The height holds the ink of every cell, clear of the lines around the row. The layout does not
/// hold those lines or the background of a header row, which the host draws.
///
/// `row` is null or holds the same unit, laid out by the same state. A cell that fits its column
/// then keeps its lines, also when the state got another fallback provider since. Otherwise the
/// core lays out each cell in its column.
///
/// With a `least_wrapping_width` above 0, the columns can be too narrow for the row. When text
/// would wrap in a column narrower than that, or a part of a formula that no line can break is
/// wider than its column, the call returns `RMD_OK` and leaves `*out_layout` null. It stops at the
/// first such cell and reports no error of the cells after it.
///
/// The caller owns the layout and releases it with `rmd_unit_layout_free`. The call fails as
/// `rmd_table_row_create` does. It also returns `RMD_INVALID_ARGUMENT` when `placement` is null,
/// has fewer cells than the row or a value that is not finite or, for a width, negative, and when
/// `row` has another number of cells. Only the `text_width` of a cell can be infinite. A panic
/// leaves `*out_layout` null, and there is nothing to free.
///
/// # Safety
///
/// `state` and `unit` keep the promises that `rmd_unit_layout_create` asks for. `row` is null or a
/// row from `rmd_table_row_create` that is not being freed. `placement` is null or points to a
/// readable value whose `cells` point to `cell_count` readable values unless that is 0, and they
/// stay unchanged until the call returns. `out_layout` is null or points to aligned storage for a
/// pointer, which may be uninitialized and which nothing else reads or writes until the call
/// returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_unit_layout_create_row(
    state: Option<&RmdFontState>,
    unit: Option<&RmdUnit>,
    row: Option<&RmdTableRow>,
    placement: Option<&RmdRowPlacement>,
    out_layout: Option<&mut MaybeUninit<*mut RmdUnitLayout>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_layout = clear(out_layout, ptr::null_mut());
        let (Some(state), Some(unit), Some(placement), Some(out_layout)) =
            (state, unit, placement, out_layout)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `cells` points to `cell_count` readable values unless
        // that is 0, and `values` checks the null pointer.
        let cells = unsafe { values(placement.cells, placement.cell_count) };
        let Some(cells) = cells.filter(|cells| placement.is_valid(cells)) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees what `read` asks for until the call returns.
        let layout = unsafe {
            unit.read(|unit| {
                panic_if_selected(Function::UnitLayoutCreateRow);
                state.lay_out_row(unit, row, placement, cells)
            })
        };
        match layout {
            Ok(layout) => {
                *out_layout = layout.map_or(ptr::null_mut(), |row| Box::into_raw(Box::new(row)));
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

impl RmdRowPlacement {
    fn is_valid(&self, cells: &[RmdCellPlacement]) -> bool {
        let is_width = |width: f64| width.is_finite() && width >= 0.0;
        self.top_padding.is_finite()
            && self.bottom_padding.is_finite()
            && is_width(self.border_width)
            && is_width(self.least_wrapping_width)
            && cells
                .iter()
                .all(|cell| cell.left.is_finite() && is_width(cell.width) && cell.text_width >= 0.0)
    }
}

impl RmdFontState {
    /// Lays out the cells of a row on lines that do not wrap.
    fn measure_row(&self, unit: &UnitText<'_>) -> Result<RmdTableRow, RmdStatus> {
        let cells = self.cell_texts(unit)?;
        let cells = cells
            .iter()
            .map(|cell| Ok(Arc::new(self.lay_out_text(cell)?)));
        Ok(RmdTableRow {
            cells: cells.collect::<Result<_, RmdStatus>>()?,
        })
    }

    /// Lays out a row in the columns that `places` give, or returns `None` when they are too narrow
    /// for it.
    fn lay_out_row(
        &self,
        unit: &UnitText<'_>,
        measured: Option<&RmdTableRow>,
        placement: &RmdRowPlacement,
        places: &[RmdCellPlacement],
    ) -> Result<Option<RmdUnitLayout>, RmdStatus> {
        let texts = self.cell_texts(unit)?;
        if places.len() < texts.len() || measured.is_some_and(|row| row.cells.len() != texts.len())
        {
            return Err(RMD_INVALID_ARGUMENT);
        }
        let mut cells = Vec::with_capacity(texts.len());
        for (column, (text, place)) in texts.into_iter().zip(places).enumerate() {
            let known = measured.map(|row| Arc::clone(&row.cells[column]));
            let least = placement.least_wrapping_width;
            let Some(cell) = self.lay_out_cell(text, known, place, least)? else {
                return Ok(None);
            };
            cells.push(cell);
        }
        Ok(Some(row_layout(unit, &cells, placement, places)))
    }

    /// Lays out a cell in its column, or returns `None` when the column is too narrow for it.
    ///
    /// `known` is the cell on lines that do not wrap. Without it, the cell lays out so only when it
    /// may fit its column or can need a wider one.
    fn lay_out_cell(
        &self,
        mut text: UnitText<'_>,
        known: Option<Arc<TextLayout>>,
        place: &RmdCellPlacement,
        least_wrapping_width: f64,
    ) -> Result<Option<Arc<TextLayout>>, RmdStatus> {
        let is_estimate = least_wrapping_width > 0.0;
        let can_wrap = place.width >= least_wrapping_width;
        let can_need_room = is_estimate && !(can_wrap && text.formulas.is_empty());
        let unwrapped = match known {
            None if can_need_room || place.text_width <= place.width => {
                Some(Arc::new(self.lay_out_text(&text)?))
            }
            known => known,
        };
        if let Some(cell) = unwrapped {
            let fits = cell.widths.text <= place.width;
            if is_estimate && (cell.widths.piece > place.width || !fits && !can_wrap) {
                return Ok(None);
            }
            if fits {
                return Ok(Some(cell));
            }
        }
        text.wrap(if place.width > 0.0 {
            place.width
        } else {
            f64::INFINITY
        });
        Ok(Some(Arc::new(self.lay_out_text(&text)?)))
    }
}

/// Joins the cells of a row that are laid out in their columns.
fn row_layout(
    unit: &UnitText<'_>,
    cells: &[Arc<TextLayout>],
    placement: &RmdRowPlacement,
    places: &[RmdCellPlacement],
) -> RmdUnitLayout {
    let groups: Vec<_> = cells
        .iter()
        .map(|cell| line_groups(&cell.paragraphs))
        .collect();
    let own_paragraphs: Vec<_> = cells
        .iter()
        .zip(&groups)
        .map(|(cell, groups)| paragraphs(&cell.paragraphs, groups))
        .collect();
    let row_cells: Vec<_> = cells
        .iter()
        .zip(&own_paragraphs)
        .zip(unit.cells.iter().zip(places))
        .map(|((cell, paragraphs), (text, place))| RowCell {
            layout: &cell.layout,
            paragraphs,
            range: text.range.clone(),
            alignment: text.alignment,
            left: place.left,
            width: place.width,
        })
        .collect();
    let metrics = RowMetrics {
        top_padding: placement.top_padding,
        bottom_padding: placement.bottom_padding,
        border_width: placement.border_width,
        is_right_to_left: placement.is_right_to_left,
    };
    let layout = lay_out_row(&row_cells, &metrics);
    let mut row = TextLayout {
        layout,
        ..TextLayout::default()
    };
    for (cell, text) in cells.iter().zip(&unit.cells) {
        let in_row = |offset: u32| (text.range.start + offset).min(text.range.end);
        row.paragraphs
            .extend(cell.paragraphs.iter().map(|paragraph| ParagraphLayout {
                display_list: Arc::clone(&paragraph.display_list),
                range: in_row(paragraph.range.start)..in_row(paragraph.range.end),
            }));
        row.formulas_shown_as_source
            .extend_from_slice(&cell.formulas_shown_as_source);
    }
    RmdUnitLayout::new(row)
}

/// Returns a width in whole points as the C ABI holds it, which is exact up to 16,777,216 points.
#[expect(
    clippy::cast_possible_truncation,
    reason = "No column is as wide as the widths that an f32 rounds."
)]
fn whole(width: f64) -> f32 {
    width as f32
}
