//! Tests of the exports that set the widths of a table's columns.

use super::*;

const METRICS: RmdTableMetrics = RmdTableMetrics {
    width: 370.0,
    point_size: 17.0,
    cell_padding: 24.0,
};

/// Calls `rmd_table_column_widths` for `columns` columns whose widths hold a stale value.
fn widths(cells: &[RmdCellWidths], columns: usize) -> (RmdStatus, Vec<f32>) {
    let mut widths = vec![-1.0; columns];
    // SAFETY: `cells` holds `cells.len()` readable values, and `widths` holds `columns` writable
    // ones.
    let status = unsafe {
        rmd_table_column_widths(
            cells.as_ptr(),
            cells.len(),
            columns,
            METRICS,
            widths.as_mut_ptr(),
        )
    };
    (status, widths)
}

fn cell(column: u32, text: f32, word: f32) -> RmdCellWidths {
    RmdCellWidths {
        column,
        text,
        word,
        piece: 0.0,
    }
}

#[test]
fn a_table_gets_one_width_for_each_column() {
    let _exclusive = exclusive();
    let cells = [
        cell(0, 38.0, 38.0),
        cell(1, 90.0, 90.0),
        cell(0, 52.0, 52.0),
        cell(1, 640.0, 31.0),
    ];
    assert_eq!(widths(&cells, 2), (RMD_OK, vec![56.0, 266.0]));
    let formula = RmdCellWidths {
        piece: 270.0,
        ..cell(1, 290.0, 0.0)
    };
    let cells = [cells.as_slice(), &[formula]].concat();
    assert_eq!(widths(&cells, 2), (RMD_OK, vec![52.0, 270.0]));
    assert_eq!(widths(&[], 2), (RMD_OK, vec![0.0, 0.0]));
    assert_eq!(widths(&[], 0), (RMD_OK, vec![]));
}

#[test]
fn invalid_table_arguments_leave_empty_outputs() {
    let _exclusive = exclusive();
    let negative = [cell(0, 38.0, 38.0), cell(1, -1.0, 0.0)];
    assert_eq!(widths(&negative, 2), (RMD_INVALID_ARGUMENT, vec![0.0, 0.0]));
    let piece = [RmdCellWidths {
        piece: f32::NAN,
        ..cell(0, 38.0, 38.0)
    }];
    assert_eq!(widths(&piece, 1), (RMD_INVALID_ARGUMENT, vec![0.0]));
    let outside = [cell(1, 38.0, 38.0)];
    assert_eq!(widths(&outside, 1), (RMD_INVALID_ARGUMENT, vec![0.0]));
    let mut stale = [-1.0];
    // SAFETY: Every pointer is null or points to as many values as the call is told.
    let statuses = unsafe {
        [
            rmd_table_column_widths(ptr::null(), 1, 1, METRICS, stale.as_mut_ptr()),
            rmd_table_column_widths(ptr::null(), 0, 1, METRICS, ptr::null_mut()),
        ]
    };
    assert_eq!((statuses, stale), ([RMD_INVALID_ARGUMENT; 2], [0.0]));
}

#[cfg(feature = "panic-injection")]
#[test]
fn a_panic_in_a_table_export_leaves_empty_outputs() {
    let _exclusive = exclusive();
    let outcome = inject(Function::TableColumnWidths, || {
        widths(&[cell(0, 38.0, 38.0)], 1)
    });
    assert_eq!(outcome, (RMD_PANIC, vec![0.0]));
}
