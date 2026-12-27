//! Tests that lay out table rows through the row exports.

use super::fragment::{EMPTY, PLAIN, contents, create, free, paragraph};
use super::*;

/// A row with the cells `ab cd` and `e` and one without text, in the font that [`tables`] describes
/// at 10 points. The tail indent of its style would wrap every line.
pub(in crate::tests) struct TestRow {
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
    pub(in crate::tests) fn new() -> Self {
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

    fn input(&self) -> RmdLayoutInput {
        RmdLayoutInput {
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

    pub(in crate::tests) fn measure(&self) -> *mut RmdTableRow {
        let (status, row) = create_row(self.fonts.state(), Some(&self.input()));
        assert_eq!(status, RMD_OK);
        row
    }

    fn place(
        &self,
        row: *mut RmdTableRow,
        placement: &RmdRowPlacement,
    ) -> (RmdStatus, *mut RmdLayoutFragment) {
        place(
            self.fonts.state(),
            Some(&self.input()),
            row,
            Some(placement),
        )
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
    input: Option<&RmdLayoutInput>,
) -> (RmdStatus, *mut RmdTableRow) {
    let mut row = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: The element's arrays hold as many readable values as their counts say, unless they
    // are null.
    let status = unsafe { rmd_table_row_create(state, input, Some(&mut row)) };
    // SAFETY: `rmd_table_row_create` writes its output before anything else.
    (status, unsafe { row.assume_init() })
}

/// Calls `rmd_layout_fragment_create_row` with an output that holds a stale pointer.
fn place(
    state: Option<&RmdFontState>,
    input: Option<&RmdLayoutInput>,
    row: *mut RmdTableRow,
    placement: Option<&RmdRowPlacement>,
) -> (RmdStatus, *mut RmdLayoutFragment) {
    let mut fragment = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: The arrays hold as many readable values as their counts say, unless they are null. The
    // row is null or came from `rmd_table_row_create` and has not been freed.
    let status = unsafe {
        rmd_layout_fragment_create_row(state, input, row.as_ref(), placement, Some(&mut fragment))
    };
    // SAFETY: `rmd_layout_fragment_create_row` writes its output before anything else.
    (status, unsafe { fragment.assume_init() })
}

/// Returns the widths of the text, the word and the piece of each cell.
fn widths(row: *mut RmdTableRow) -> Vec<[f32; 3]> {
    // SAFETY: The row came from `rmd_table_row_create` and has not been freed.
    let widths = unsafe { row.as_ref() }.map(RmdTableRow::widths);
    let cells = widths.map_or_default(|widths| widths.cells);
    cells
        .iter()
        .map(|cell| [cell.text, cell.word, cell.piece])
        .collect()
}

pub(in crate::tests) fn free_row(mut row: *mut RmdTableRow) {
    // SAFETY: The row came from `rmd_table_row_create`, and nothing reads it any more.
    let status = unsafe { rmd_table_row_free(Some(&mut row)) };
    assert_eq!((status, row), (RMD_OK, ptr::null_mut()));
}

/// Returns the left edge, the baseline and the first offset of each line, and the height.
fn lines(fragment: *mut RmdLayoutFragment) -> (Vec<(f64, f64, u32)>, f64) {
    let (status, contents) = contents(fragment);
    assert_eq!(status, RMD_OK);
    // SAFETY: The fragment has not been freed, and it holds `line_count` lines.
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
    assert_eq!(widths(row), [[25.0, 10.0, 0.0], [5.0, 5.0, 0.0], [0.0; 3]]);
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
            let (status, fragment) = test.place(known, &placement(places));
            assert_eq!(status, RMD_OK);
            assert_eq!(lines(fragment), expected);
            assert_eq!(paragraph(fragment, 0), (RMD_OK, Some((0, 5, 1))));
            assert_eq!(paragraph(fragment, 1), (RMD_OK, Some((6, 1, 1))));
            assert_eq!(paragraph(fragment, 2), (RMD_OK, Some((8, 0, 1))));
            free(fragment);
        }
        let estimate = |least_wrapping_width| RmdRowPlacement {
            least_wrapping_width,
            ..placement(&narrow)
        };
        let (status, fragment) = test.place(known, &estimate(10.0));
        assert_eq!((status, lines(fragment).1), (RMD_OK, 25.0));
        free(fragment);
        let too_narrow = test.place(known, &estimate(10.5));
        assert_eq!(too_narrow, (RMD_OK, ptr::null_mut()));
    }
    free_row(row);
}

#[test]
fn a_cell_without_text_has_no_width_in_plain_text() {
    let _exclusive = exclusive();
    let test = TestRow::new();
    let input = RmdLayoutInput {
        is_plain_text: true,
        ..test.input()
    };
    let (status, row) = create_row(test.fonts.state(), Some(&input));
    assert_eq!(status, RMD_OK);
    assert_eq!(widths(row)[2], [0.0; 3]);
    free_row(row);
}

#[test]
fn a_layout_of_a_row_outlives_the_measured_row_and_the_font_state() {
    let _exclusive = exclusive();
    let test = TestRow::new();
    let row = test.measure();
    let (_, fragment) = test.place(row, &placement(&PLACES));
    free_row(row);
    drop(test);
    assert_eq!(lines(fragment).0.len(), 3);
    assert_eq!(paragraph(fragment, 1), (RMD_OK, Some((6, 1, 1))));
    free(fragment);
}

#[test]
fn a_row_with_an_invalid_argument_returns_nothing() {
    let _exclusive = exclusive();
    let test = TestRow::new();
    let state = test.fonts.state();
    let input = test.input();
    assert_eq!(
        create(state, Some(&input)),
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
    let with_cells = |cells: &[RmdCellText]| RmdLayoutInput {
        cells: cells.as_ptr(),
        cell_count: cells.len(),
        ..test.input()
    };
    let nothing = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    let row = test.measure();
    for input in [
        with_cells(&[]),
        with_cells(&overlapping),
        with_cells(&past_the_end),
        with_cells(&misaligned),
        with_cells(&without_font),
        RmdLayoutInput {
            formulas: &raw const formula,
            formula_count: 1,
            ..test.input()
        },
        RmdLayoutInput {
            attachments: &raw const attachment,
            attachment_count: 1,
            ..test.input()
        },
        RmdLayoutInput {
            styled_paragraph_count: 0,
            ..test.input()
        },
        RmdLayoutInput {
            text: unpaired_surrogate.as_ptr(),
            ..test.input()
        },
    ] {
        assert_eq!(create_row(state, Some(&input)), nothing);
        let placed = place(state, Some(&input), row, Some(&placement(&PLACES)));
        assert_eq!(placed, (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    }
    assert_eq!(create_row(None, Some(&input)), nothing);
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
        let placed = place(state, Some(&input), row, placement.as_ref());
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
    let input = test.input();
    let row = test.measure();
    // SAFETY: The row has not been freed, and each output can be null.
    unsafe {
        let row = row.as_ref();
        assert_eq!(rmd_table_row_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_table_row_free(Some(&mut ptr::null_mut())), RMD_OK);
        let status = rmd_table_row_create(state, Some(&input), None);
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        let columns = placement(&PLACES);
        let status = rmd_layout_fragment_create_row(state, Some(&input), row, Some(&columns), None);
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
    let input = test.input();
    let outcome = inject(Function::TableRowCreate, || create_row(state, Some(&input)));
    assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    let mut row = test.measure();
    let outcome = inject(Function::LayoutFragmentCreateRow, || {
        test.place(row, &placement(&PLACES))
    });
    assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    // SAFETY: The row came from `rmd_table_row_create`, and nothing reads it any more.
    let status = inject(Function::TableRowFree, || unsafe {
        rmd_table_row_free(Some(&mut row))
    });
    assert_eq!((status, row), (RMD_PANIC, ptr::null_mut()));
}
