//! Tests of the exports that measure a table and place its columns.

use std::cell::RefCell;
use std::ffi::c_void;

use super::content::{TestContent, free, take_patch};
use super::layout::row::{TestRow, free_row};
use super::*;

/// What the callbacks give for the cells of a table.
struct Measured {
    /// The row that every row of the table counts as.
    row: *mut RmdTableRow,
    calls: RefCell<Vec<(usize, u32)>>,
}

unsafe extern "C" fn measure_cells(
    context: *mut c_void,
    row: usize,
    column: u32,
) -> *const RmdTableRow {
    // SAFETY: The context is the `Measured` of the test, which outlives the call.
    let measured = unsafe { &*context.cast_const().cast::<Measured>() };
    measured.calls.borrow_mut().push((row, column));
    measured.row
}

unsafe extern "C" fn stop(_: *mut c_void) -> bool {
    false
}

/// Calls `body` with the elements of a table of three columns whose rows measure as [`TestRow`]
/// does, and with options in a room of 200 points.
fn with_table(body: impl FnOnce(&[*const RmdTextElement], &mut RmdTableOptions, &Measured)) {
    let mut host = Host::with_flags(RMD_PARSER_MATH_ALL);
    let mut content = TestContent::new();
    take_patch(host.append(b"| ab cd | e | |\n| - | - | - |\n| ab cd | e | |\n"));
    assert_eq!(content.update(&mut host).0, RMD_OK);
    let elements = [content.element(0, 0), content.element(0, 1)].map(|(status, element)| {
        assert_eq!(status, RMD_OK);
        element
    });
    let row = TestRow::new();
    let measured = Measured {
        row: row.measure(),
        calls: RefCell::default(),
    };
    let mut options = RmdTableOptions {
        earlier: ptr::null(),
        unchanged_row_count: 0,
        left: 10.0,
        right: 210.0,
        direction: RMD_WRITING_DIRECTION_NATURAL,
        point_size: 10.0,
        left_padding: 4.0,
        right_padding: 6.0,
        shown_rows: ptr::null(),
        shown_row_count: 0,
        longest_row: 0,
        context: (&raw const measured).cast_mut().cast(),
        measure_cells: Some(measure_cells),
        should_continue: None,
        can_estimate: false,
    };
    body(&elements.map(<*mut _>::cast_const), &mut options, &measured);
    elements.into_iter().for_each(free);
    free_row(measured.row);
}

/// Calls `rmd_table_measures_create` with an output that holds a stale pointer.
fn create(
    rows: &[*const RmdTextElement],
    options: Option<&RmdTableOptions>,
) -> (RmdStatus, *mut RmdTableMeasures) {
    let mut measures = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: The elements have not been freed, and the arrays and callbacks of the options are
    // valid.
    let status = unsafe {
        rmd_table_measures_create(rows.as_ptr(), rows.len(), options, Some(&mut measures))
    };
    // SAFETY: `rmd_table_measures_create` writes its output before anything else.
    (status, unsafe { measures.assume_init() })
}

/// Returns the contents of some measures, whose output holds stale values before the call.
fn contents(measures: *mut RmdTableMeasures) -> (RmdStatus, RmdTableContents) {
    let mut contents = MaybeUninit::zeroed();
    // SAFETY: The measures are null or have not been freed.
    let status = unsafe { rmd_table_measures_contents(measures.as_ref(), Some(&mut contents)) };
    // SAFETY: `rmd_table_measures_contents` writes its output before anything else.
    (status, unsafe { contents.assume_init() })
}

/// Returns the text widths of up to `capacity` cells of a row, and the number of its cells.
fn row(
    measures: *mut RmdTableMeasures,
    row: usize,
    capacity: usize,
) -> (RmdStatus, Vec<f32>, usize) {
    let mut widths: Vec<RmdCellWidths> = Vec::with_capacity(capacity);
    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: The measures are null or have not been freed, and the vector has room for `capacity`
    // values.
    let status = unsafe {
        rmd_table_measures_row(
            measures.as_ref(),
            row,
            widths.as_mut_ptr(),
            capacity,
            Some(&mut count),
        )
    };
    // SAFETY: `rmd_table_measures_row` writes `*out_count` before anything else.
    let count = unsafe { count.assume_init() };
    // SAFETY: The call wrote as many values as it counted, up to the capacity.
    unsafe { widths.set_len(count.min(capacity)) };
    (status, widths.iter().map(|cell| cell.text).collect(), count)
}

fn free_measures(mut measures: *mut RmdTableMeasures) {
    // SAFETY: The measures came from `rmd_table_measures_create`, and nothing reads them any more.
    let status = unsafe { rmd_table_measures_free(Some(&mut measures)) };
    assert_eq!((status, measures), (RMD_OK, ptr::null_mut()));
}

#[test]
fn a_table_gets_columns_and_keeps_the_widths_of_its_rows() {
    let _exclusive = exclusive();
    with_table(|rows, options, measured| {
        let (status, measures) = create(rows, Some(options));
        assert_eq!(status, RMD_OK);
        assert_eq!(
            *measured.calls.borrow(),
            [(0, RMD_NO_INDEX), (1, RMD_NO_INDEX)]
        );
        let (status, table) = contents(measures);
        assert_eq!((status, table.column_count), (RMD_OK, 3));
        // SAFETY: The measures have not been freed, and they hold `column_count` columns.
        let columns = unsafe { std::slice::from_raw_parts(table.columns, table.column_count) };
        let places: Vec<_> = columns.iter().map(|it| (it.left, it.width)).collect();
        assert_eq!(places, [(14.0, 32.0), (56.0, 8.0), (74.0, 0.0)]);
        assert_eq!((table.left, table.right), (10.0, 80.0));
        assert_eq!(table.largest_frame_row_count, 85);
        assert!(!table.is_estimate && !table.is_right_to_left && !table.scrolls);
        assert_eq!(row(measures, 1, 3), (RMD_OK, vec![25.0, 5.0, 0.0], 3));
        assert_eq!(row(measures, 1, 1), (RMD_OK, vec![25.0], 3));
        assert_eq!(row(measures, 2, 1), (RMD_OK, Vec::new(), 0));

        options.earlier = measures;
        options.unchanged_row_count = 1;
        let (status, grown) = create(rows, Some(options));
        assert_eq!(status, RMD_OK);
        assert_eq!(measured.calls.borrow()[2..], [(1, RMD_NO_INDEX)]);
        free_measures(measures);
        assert_eq!(row(grown, 0, 1), (RMD_OK, vec![25.0], 3));
        free_measures(grown);
    });
}

#[test]
fn a_table_waits_when_the_host_stops_or_wants_no_estimate() {
    let _exclusive = exclusive();
    with_table(|rows, options, measured| {
        options.longest_row = 1;
        assert_eq!(create(rows, Some(options)), (RMD_OK, ptr::null_mut()));
        options.longest_row = 0;
        options.should_continue = Some(stop);
        assert_eq!(create(rows, Some(options)), (RMD_OK, ptr::null_mut()));
        assert_eq!(*measured.calls.borrow(), []);
    });
}

#[test]
fn invalid_table_arguments_leave_empty_outputs() {
    let _exclusive = exclusive();
    let refused = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    with_table(|rows, options, _| {
        assert_eq!(create(rows, None), refused);
        assert_eq!(create(&[ptr::null()], Some(options)), refused);
        let changes: [fn(&mut RmdTableOptions); 6] = [
            |options| options.measure_cells = None,
            |options| options.shown_row_count = 1,
            |options| options.right = 0.0,
            |options| options.left = f64::NAN,
            |options| options.point_size = f64::INFINITY,
            |options| options.direction = 3,
        ];
        for change in changes {
            let mut invalid = RmdTableOptions { ..*options };
            change(&mut invalid);
            assert_eq!(create(rows, Some(&invalid)), refused);
        }
    });
    let (status, table) = contents(ptr::null_mut());
    assert_eq!((status, table.column_count), (RMD_INVALID_ARGUMENT, 0));
    let rejected = (RMD_INVALID_ARGUMENT, Vec::new(), 0);
    assert_eq!(row(ptr::null_mut(), 0, 1), rejected);
    // SAFETY: Each argument is null or points to a null pointer.
    unsafe {
        assert_eq!(rmd_table_measures_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_table_measures_free(Some(&mut ptr::null_mut())), RMD_OK);
    }
}

#[cfg(feature = "panic-injection")]
#[test]
fn a_panic_in_a_table_export_leaves_empty_outputs() {
    let _exclusive = exclusive();
    with_table(|rows, options, _| {
        let outcome = inject(Function::TableMeasuresCreate, || {
            create(rows, Some(options))
        });
        assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
        let (_, mut measures) = create(rows, Some(options));
        let (status, table) = inject(Function::TableMeasuresContents, || contents(measures));
        assert_eq!((status, table.column_count), (RMD_PANIC, 0));
        let outcome = inject(Function::TableMeasuresRow, || row(measures, 0, 3));
        assert_eq!(outcome, (RMD_PANIC, Vec::new(), 0));
        // SAFETY: The measures came from `rmd_table_measures_create`, and nothing reads them any
        // more.
        let status = inject(Function::TableMeasuresFree, || unsafe {
            rmd_table_measures_free(Some(&mut measures))
        });
        assert_eq!((status, measures), (RMD_PANIC, ptr::null_mut()));
    });
}
