//! The exports that set the widths of a table's columns.

use std::mem::MaybeUninit;

use rork_markdown_layout::table::{self, CellWidths, TableMetrics};

use crate::layout::{outputs, values, write};
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus, clear, guarded, input,
    panic_if_selected,
};

/// A part of a text, in UTF-16 code units from the start of the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdTextRange {
    /// The offset where the part starts.
    pub start: u32,
    /// The offset where the part ends, which is `start` for an empty one.
    pub end: u32,
}

/// The column of a table cell and the widths of its text in points, measured on lines that do not
/// wrap.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdCellWidths {
    /// The index of the cell's column, from 0 for the first one of a row.
    pub column: u32,
    /// The width of the cell's widest line.
    pub text: f32,
    /// The width of the widest word in a cell of the header row. In any other cell, the width of
    /// the text from its start to the end of its first word, so that white space before the word
    /// counts too. The words are the ranges that `rmd_word_ranges` finds. A word that reaches into
    /// a formula ends where a line can break inside the formula, and each part of it counts as a
    /// word. The width is 0 for a cell without words.
    pub word: f32,
    /// The width of the widest piece of a formula in the cell, or 0 for a cell without formulas. A
    /// piece is a part that no line can break, such as a fraction.
    pub piece: f32,
}

/// The measures of a table that all its columns share, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdTableMetrics {
    /// The width that the table can take without scrolling.
    pub width: f32,
    /// The point size of the table's text, which is one em.
    pub point_size: f32,
    /// The padding of a cell on its left and right sides together.
    pub cell_padding: f32,
}

/// Finds the words that a table column should be wide enough for, in UTF-16 code units. A host
/// measures them for `rmd_table_column_widths`.
///
/// `text` holds UTF-8 text. A line can end between two of these words. White space and invisible
/// characters at the end of a word do not belong to it, while a no-break space before a word does.
/// No word splits a grapheme cluster. An address such as `https://example.com/docs` is several
/// words, since a line can end after a slash. A soft hyphen does not end a word, although a line
/// can end there. The scripts whose words only a dictionary finds, such as Thai, count as if a line
/// could end between any two of their grapheme clusters. The call reads the source of a formula as
/// plain text, so an unspaced sum such as `x+x+x` is one word, although lines can break between the
/// formula's pieces. A host cuts the ranges at those breaks before it measures them, and gives the
/// width of the widest piece as `piece`.
///
/// The call writes at most `capacity` ranges to `out_ranges`, in the order of the text, and sets
/// `*out_count` to the number of words, which can exceed `capacity`. A caller that needs only the
/// first word passes room for one. `out_ranges` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `out_count` is null, when `text` is null with a
/// nonzero length or `out_ranges` is null with a nonzero capacity, and when the text is not UTF-8
/// or is 4 GiB or longer. It reads `text` only while it runs, and it may run on any thread. A
/// panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `text` points to `len` readable bytes unless `len` is 0, which stay unchanged during the call.
/// `out_ranges` points to `capacity` writable `RmdTextRange` values unless `capacity` is 0, and
/// they may be uninitialized. `out_count` is null or points to aligned storage for a `size_t`,
/// which may be uninitialized. The outputs do not overlap, and nothing else reads or writes them
/// during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_word_ranges(
    text: *const u8,
    len: usize,
    out_ranges: *mut RmdTextRange,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_ranges` points to `capacity` writable values
        // that nothing else uses during the call, unless `capacity` is 0, and `outputs` checks the
        // null pointer.
        let out_ranges = unsafe { outputs(out_ranges, capacity) };
        // SAFETY: The caller guarantees that `text` points to `len` readable bytes unless `len` is
        // 0, and `input` checks the null pointer.
        let text = unsafe { input(text, len) }.and_then(|text| std::str::from_utf8(text).ok());
        let (Some(text), Some(out_ranges), Some(out_count)) = (text, out_ranges, out_count) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::WordRanges);
        let Ok(words) = table::word_ranges(text) else {
            return RMD_INVALID_ARGUMENT;
        };
        let mut position = 0;
        let mut utf16_position = 0;
        let mut utf16_offset = |offset: usize| {
            let units = text[position..offset].encode_utf16().count();
            position = offset;
            utf16_position += u32::try_from(units).unwrap_or(u32::MAX);
            utf16_position
        };
        let ranges = words.into_iter().map(|word| RmdTextRange {
            start: utf16_offset(word.start),
            end: utf16_offset(word.end),
        });
        *out_count = write(ranges, out_ranges);
        RMD_OK
    })
}

/// Sets the widths in points of a table's columns, without the padding of its cells.
///
/// `cells` holds `cell_count` cells in reading order. The first `column_count` of them are the
/// header row, and a later row can leave out cells without text. The call writes one width for
/// each of the `column_count` columns to `out_widths`.
///
/// A table whose cells all fit on one line within `metrics.width` takes just the width that its
/// text needs, rounded up to steps of 8 points as far as they fit. In a wider table, columns with
/// little text keep the width of their text, and the others share the rest equally and wrap. A
/// column that wraps stays at least 8 em wide. Half of `metrics.width` is enough when it holds 6
/// em, so that two columns fit side by side in larger text too.
///
/// When even these least widths do not fit, the table is wider than `metrics.width` and has to
/// scroll. Each column then takes the width of its text up to 16 em before it wraps. The limit is
/// lower when less than 3 em of `metrics.width` would stay free beside such a column with its
/// padding, but never below the least width.
///
/// A column is also as wide as each `word` in its header cell, and in any other cell that comes
/// before the first cell of the column that wraps. A later word that is wider than its column ends
/// up on several lines. No word makes a column wider than `metrics.width` without the padding of
/// one cell.
///
/// Every column is at least as wide as each `piece` in its cells, even when that makes the table
/// wider than `metrics.width`.
///
/// While a table streams, its last cell gets wider and new cells follow it. That makes no column
/// wider while an earlier cell of the column wraps, as long as no measure gets smaller and the
/// `word` of the last cell stays as it is once more text follows the word. There are two
/// exceptions. The cell that makes the table wider than `metrics.width` can change the width of
/// every column once, and no column of such a table gets narrower while more of it arrives. A
/// `piece` widens its column wherever it arrives. A cell that is back on one line after either of
/// them counts as one that never wrapped. The widths depend only on the arguments, so a table that
/// streamed ends up with the widths that it has when it is laid out at once.
///
/// The call returns `RMD_INVALID_ARGUMENT` when a measure is negative or not finite, when the
/// column of a cell is not below `column_count`, and when `cells` is null with a nonzero
/// `cell_count` or `out_widths` is null with a nonzero `column_count`. It reads `cells` only while
/// it runs, and it may run on any thread. Every width is 0 after an error or a panic.
///
/// # Safety
///
/// `cells` points to `cell_count` readable values unless `cell_count` is 0, which stay unchanged
/// during the call. `out_widths` points to `column_count` writable `float` values unless
/// `column_count` is 0, which may be uninitialized, do not overlap `cells`, and which nothing else
/// reads or writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_table_column_widths(
    cells: *const RmdCellWidths,
    cell_count: usize,
    column_count: usize,
    metrics: RmdTableMetrics,
    out_widths: *mut f32,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        // SAFETY: The caller guarantees that `out_widths` points to `column_count` writable values
        // that nothing else uses during the call, unless `column_count` is 0, and `outputs` checks
        // the null pointer.
        let Some(out_widths) = (unsafe { outputs(out_widths, column_count) }) else {
            return RMD_INVALID_ARGUMENT;
        };
        for width in &mut *out_widths {
            width.write(0.0);
        }
        // SAFETY: The caller guarantees that `cells` points to `cell_count` readable values unless
        // `cell_count` is 0, and `values` checks the null pointer.
        let Some(cells) = (unsafe { values(cells, cell_count) }) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TableColumnWidths);
        let cells: Vec<_> = cells
            .iter()
            .map(|cell| CellWidths {
                column: usize::try_from(cell.column).unwrap_or(usize::MAX),
                text: cell.text,
                word: cell.word,
                piece: cell.piece,
            })
            .collect();
        let metrics = TableMetrics {
            width: metrics.width,
            point_size: metrics.point_size,
            cell_padding: metrics.cell_padding,
        };
        let Ok(widths) = table::column_widths(&cells, column_count, &metrics) else {
            return RMD_INVALID_ARGUMENT;
        };
        write(widths.into_iter(), out_widths);
        RMD_OK
    })
}
