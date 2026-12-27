//! Tests that lay out table rows through the row exports.

use super::unit::{EMPTY, PLAIN, contents, create, free, paragraph};
use super::*;

/// A row with the cells `ab cd` and `e` and one without text, in the font that [`tables`] describes
/// at 10 points. The tail indent of its style would wrap every line.
struct TestRow {
    fonts: Fonts,
    text: Vec<u16>,
    paragraphs: [RmdStyledParagraphs; 1],
    runs: [RmdTextRun; 1],
    cells: [RmdCellText; 3],
}

/// The columns of the row, in which every cell has just the room that it needs.
const PLACES: [RmdCellPlacement; 3] = [
    RmdCellPlacement {
        left: 10.0,
        width: 25.0,
        text_width: f64::INFINITY,
    },
    RmdCellPlacement {
        left: 50.0,
        width: 20.0,
        text_width: 5.0,
    },
    RmdCellPlacement {
        left: 90.0,
        width: 5.0,
        text_width: 0.0,
    },
];

impl TestRow {
    fn new() -> Self {
        let fonts = Fonts::new();
        let source = TestSource::new(tables());
        assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
        let cell = |start, end, alignment| RmdCellText {
            start,
            end,
            alignment,
            ..RmdCellText::default()
        };
        Self {
            fonts,
            text: "ab cd\te\t".encode_utf16().collect(),
            paragraphs: [RmdStyledParagraphs {
                style: RmdParagraphStyle {
                    tail_indent: 1.0,
                    ..STYLE
                },
                end: 8,
            }],
            runs: [RmdTextRun { end: 8, ..PLAIN }],
            cells: [
                cell(0, 5, RMD_CELL_ALIGNMENT_START),
                cell(6, 7, RMD_CELL_ALIGNMENT_RIGHT),
                cell(8, 8, RMD_CELL_ALIGNMENT_CENTER),
            ],
        }
    }

    fn unit(&self) -> RmdUnit {
        RmdUnit {
            text: self.text.as_ptr(),
            text_length: self.text.len(),
            runs: self.runs.as_ptr(),
            run_count: self.runs.len(),
            styled_paragraphs: self.paragraphs.as_ptr(),
            styled_paragraph_count: self.paragraphs.len(),
            cells: self.cells.as_ptr(),
            cell_count: self.cells.len(),
            ..EMPTY
        }
    }

    fn measure(&self) -> *mut RmdTableRow {
        let (status, row) = create_row(self.fonts.state(), Some(&self.unit()));
        assert_eq!(status, RMD_OK);
        row
    }

    fn place(
        &self,
        row: *mut RmdTableRow,
        placement: &RmdRowPlacement,
    ) -> (RmdStatus, *mut RmdUnitLayout) {
        place(self.fonts.state(), Some(&self.unit()), row, Some(placement))
    }
}

/// Returns a placement in some columns with a line of 1 point above the row.
fn placement(places: &[RmdCellPlacement]) -> RmdRowPlacement {
    RmdRowPlacement {
        cells: places.as_ptr(),
        cell_count: places.len(),
        top_padding: 2.0,
        bottom_padding: 3.0,
        border_width: 1.0,
        least_wrapping_width: 0.0,
        is_right_to_left: false,
    }
}

/// Calls `rmd_table_row_create` with an output that holds a stale pointer.
fn create_row(
    state: Option<&RmdFontState>,
    unit: Option<&RmdUnit>,
) -> (RmdStatus, *mut RmdTableRow) {
    let mut row = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: The unit's arrays hold as many readable values as their counts say, unless they are
    // null.
    let status = unsafe { rmd_table_row_create(state, unit, Some(&mut row)) };
    // SAFETY: `rmd_table_row_create` writes its output before anything else.
    (status, unsafe { row.assume_init() })
}

/// Calls `rmd_unit_layout_create_row` with an output that holds a stale pointer.
fn place(
    state: Option<&RmdFontState>,
    unit: Option<&RmdUnit>,
    row: *mut RmdTableRow,
    placement: Option<&RmdRowPlacement>,
) -> (RmdStatus, *mut RmdUnitLayout) {
    let mut layout = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: The arrays hold as many readable values as their counts say, unless they are null. The
    // row is null or came from `rmd_table_row_create` and has not been freed.
    let status = unsafe {
        rmd_unit_layout_create_row(state, unit, row.as_ref(), placement, Some(&mut layout))
    };
    // SAFETY: `rmd_unit_layout_create_row` writes its output before anything else.
    (status, unsafe { layout.assume_init() })
}

/// Returns the widths of the text, the word and the piece of up to `capacity` cells, and the number
/// of cells.
fn widths(row: *mut RmdTableRow, capacity: usize) -> (RmdStatus, Vec<[f32; 3]>, usize) {
    let mut widths = Vec::with_capacity(capacity);
    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: The row is null or has not been freed, and the vector has room for `capacity` values.
    let status = unsafe {
        rmd_table_row_widths(
            row.as_ref(),
            widths.as_mut_ptr(),
            capacity,
            Some(&mut count),
        )
    };
    // SAFETY: `rmd_table_row_widths` writes `*out_count` before anything else.
    let count = unsafe { count.assume_init() };
    // SAFETY: The call wrote as many values as it counted, up to the capacity.
    unsafe { widths.set_len(count.min(capacity)) };
    let widths = widths
        .iter()
        .map(|cell: &RmdCellWidths| [cell.text, cell.word, cell.piece])
        .collect();
    (status, widths, count)
}

fn free_row(mut row: *mut RmdTableRow) {
    // SAFETY: The row came from `rmd_table_row_create`, and nothing reads it any more.
    let status = unsafe { rmd_table_row_free(Some(&mut row)) };
    assert_eq!((status, row), (RMD_OK, ptr::null_mut()));
}

/// Returns the left edge, the baseline and the first offset of each line, and the height.
fn lines(layout: *mut RmdUnitLayout) -> (Vec<(f64, f64, u32)>, f64) {
    let (status, contents) = contents(layout);
    assert_eq!(status, RMD_OK);
    // SAFETY: The layout has not been freed, and it holds `line_count` lines.
    let lines = unsafe { std::slice::from_raw_parts(contents.lines, contents.line_count) };
    let lines = lines
        .iter()
        .map(|line| (line.left, line.baseline, line.text_start));
    (lines.collect(), contents.height)
}

#[test]
fn a_row_lies_in_its_columns_with_and_without_its_measured_cells() {
    let _exclusive = exclusive();
    let test = TestRow::new();
    let row = test.measure();
    let measured = vec![[25.0, 10.0, 0.0], [5.0, 5.0, 0.0], [0.0; 3]];
    assert_eq!(widths(row, 3), (RMD_OK, measured, 3));
    assert_eq!(widths(row, 0), (RMD_OK, Vec::new(), 3));
    let mut narrow = PLACES;
    narrow[0].width = 10.0;
    let wide_lines = vec![(10.0, 10.0, 0), (65.0, 10.0, 6), (92.5, 10.0, 8)];
    let narrow_lines = vec![
        (10.0, 10.0, 0),
        (10.0, 20.0, 3),
        (65.0, 10.0, 6),
        (92.5, 10.0, 8),
    ];
    for known in [row, ptr::null_mut()] {
        for (places, expected) in [
            (&PLACES, (wide_lines.clone(), 15.0)),
            (&narrow, (narrow_lines.clone(), 25.0)),
        ] {
            let (status, layout) = test.place(known, &placement(places));
            assert_eq!(status, RMD_OK);
            assert_eq!(lines(layout), expected);
            assert_eq!(paragraph(layout, 0), (RMD_OK, Some((0, 5, 1))));
            assert_eq!(paragraph(layout, 1), (RMD_OK, Some((6, 1, 1))));
            assert_eq!(paragraph(layout, 2), (RMD_OK, Some((8, 0, 1))));
            free(layout);
        }
        let estimate = |least_wrapping_width| RmdRowPlacement {
            least_wrapping_width,
            ..placement(&narrow)
        };
        let (status, layout) = test.place(known, &estimate(10.0));
        assert_eq!((status, lines(layout).1), (RMD_OK, 25.0));
        free(layout);
        let too_narrow = test.place(known, &estimate(10.5));
        assert_eq!(too_narrow, (RMD_OK, ptr::null_mut()));
    }
    free_row(row);
}

#[test]
fn a_cell_without_text_has_no_width_in_plain_text() {
    let _exclusive = exclusive();
    let test = TestRow::new();
    let unit = RmdUnit {
        is_plain_text: true,
        ..test.unit()
    };
    let (status, row) = create_row(test.fonts.state(), Some(&unit));
    assert_eq!(status, RMD_OK);
    assert_eq!(widths(row, 3).1[2], [0.0; 3]);
    free_row(row);
}

#[test]
fn a_layout_of_a_row_outlives_the_measured_row_and_the_font_state() {
    let _exclusive = exclusive();
    let test = TestRow::new();
    let row = test.measure();
    let (_, layout) = test.place(row, &placement(&PLACES));
    free_row(row);
    drop(test);
    assert_eq!(lines(layout).0.len(), 3);
    assert_eq!(paragraph(layout, 1), (RMD_OK, Some((6, 1, 1))));
    free(layout);
}

#[test]
fn a_row_with_an_invalid_argument_returns_nothing() {
    let _exclusive = exclusive();
    let test = TestRow::new();
    let state = test.fonts.state();
    let unit = test.unit();
    assert_eq!(
        create(state, Some(&unit)),
        (RMD_UNSUPPORTED, ptr::null_mut())
    );
    let formula = RmdTextFormula {
        start: 4,
        end: 7,
        fonts: RMD_NO_INDEX,
        ..RmdTextFormula::default()
    };
    let attachment = RmdTextAttachment::default();
    let mut unpaired_surrogate = test.text.clone();
    unpaired_surrogate[5] = 0xD800;
    let [first, second, third] = test.cells;
    let overlapping = [first, RmdCellText { start: 4, ..second }, third];
    let past_the_end = [
        first,
        second,
        RmdCellText {
            start: 9,
            end: 9,
            ..third
        },
    ];
    let misaligned = [RmdCellText {
        alignment: RMD_CELL_ALIGNMENT_RIGHT + 1,
        ..first
    }];
    let without_font = [RmdCellText { font: 1, ..first }];
    let with_cells = |cells: &[RmdCellText]| RmdUnit {
        cells: cells.as_ptr(),
        cell_count: cells.len(),
        ..test.unit()
    };
    let nothing = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    let row = test.measure();
    for unit in [
        with_cells(&[]),
        with_cells(&overlapping),
        with_cells(&past_the_end),
        with_cells(&misaligned),
        with_cells(&without_font),
        RmdUnit {
            formulas: &raw const formula,
            formula_count: 1,
            ..test.unit()
        },
        RmdUnit {
            attachments: &raw const attachment,
            attachment_count: 1,
            ..test.unit()
        },
        RmdUnit {
            styled_paragraph_count: 0,
            ..test.unit()
        },
        RmdUnit {
            text: unpaired_surrogate.as_ptr(),
            ..test.unit()
        },
    ] {
        assert_eq!(create_row(state, Some(&unit)), nothing);
        let placed = place(state, Some(&unit), row, Some(&placement(&PLACES)));
        assert_eq!(placed, (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    }
    assert_eq!(create_row(None, Some(&unit)), nothing);
    assert_eq!(create_row(state, None), nothing);
    let [mut nowhere, mut negative] = [PLACES; 2];
    nowhere[0].left = f64::NAN;
    negative[0].width = -1.0;
    let one_cell = [first];
    let (_, short_row) = create_row(state, Some(&with_cells(&one_cell)));
    for (row, placement) in [
        (row, None),
        (row, Some(placement(&PLACES[..2]))),
        (row, Some(placement(&nowhere))),
        (row, Some(placement(&negative))),
        (short_row, Some(placement(&PLACES))),
    ] {
        let placed = place(state, Some(&unit), row, placement.as_ref());
        assert_eq!(placed, (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    }
    free_row(row);
    free_row(short_row);
}

#[test]
fn the_row_exports_need_their_outputs() {
    let _exclusive = exclusive();
    let test = TestRow::new();
    let state = test.fonts.state();
    let unit = test.unit();
    let row = test.measure();
    let rejected = (RMD_INVALID_ARGUMENT, Vec::new(), 0);
    assert_eq!(widths(ptr::null_mut(), 1), rejected);
    // SAFETY: The row has not been freed, and each output can be null.
    unsafe {
        let row = row.as_ref();
        let status = rmd_table_row_widths(row, ptr::null_mut(), 0, None);
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_table_row_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_table_row_free(Some(&mut ptr::null_mut())), RMD_OK);
        let status = rmd_table_row_create(state, Some(&unit), None);
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        let columns = placement(&PLACES);
        let status = rmd_unit_layout_create_row(state, Some(&unit), row, Some(&columns), None);
        assert_eq!(status, RMD_INVALID_ARGUMENT);
    }
    free_row(row);
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_in_a_row_export_empties_its_outputs() {
    let _exclusive = exclusive();
    let test = TestRow::new();
    let state = test.fonts.state();
    let unit = test.unit();
    let outcome = inject(Function::TableRowCreate, || create_row(state, Some(&unit)));
    assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    let mut row = test.measure();
    let outcome = inject(Function::TableRowWidths, || widths(row, 3));
    assert_eq!(outcome, (RMD_PANIC, Vec::new(), 0));
    let outcome = inject(Function::UnitLayoutCreateRow, || {
        test.place(row, &placement(&PLACES))
    });
    assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    // SAFETY: The row came from `rmd_table_row_create`, and nothing reads it any more.
    let status = inject(Function::TableRowFree, || unsafe {
        rmd_table_row_free(Some(&mut row))
    });
    assert_eq!((status, row), (RMD_PANIC, ptr::null_mut()));
}
