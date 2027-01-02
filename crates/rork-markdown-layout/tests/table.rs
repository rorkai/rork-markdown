//! Sets the widths of table columns, places them and finds the words and the rows that they depend
//! on.

use std::sync::Arc;

use rork_markdown_core::{MathDelimiters, Parser};
use rork_markdown_layout::analysis::{Analysis, Analyzer};
use rork_markdown_layout::content::DocumentContent;
use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::table::{
    AvailableTableWidth, CellMetrics, CellWidths, ColumnPlace, Error, MeasureCells, MeasuredWords,
    RowWidths, TableColumns, TableMeasures, TableMetrics, TableOptions, column_widths,
    row_direction, word_ranges,
};

const PHONE: TableMetrics = TableMetrics {
    width: 370.0,
    point_size: 17.0,
    cell_padding: 24.0,
    point_length: 1.0,
};

/// Returns the cells of rows that have a cell in every column, from the widths of the text and the
/// word of each cell.
fn cells(columns: usize, widths: &[(f32, f32)]) -> Vec<CellWidths> {
    let widths = widths.iter().enumerate();
    widths
        .map(|(index, &(text, word))| CellWidths {
            column: index % columns,
            text,
            word,
            piece: 0.0,
        })
        .collect()
}

fn analysis(text: &str) -> Analysis {
    let mut analysis = Analysis::new();
    assert_eq!(Analyzer::new().analyze(text, None, &mut analysis), Ok(()));
    analysis
}

fn words(text: &str) -> Vec<&str> {
    word_ranges(text, &analysis(text))
        .map(|range| &text[range])
        .collect()
}

#[test]
fn columns_take_the_width_of_their_text_when_the_table_fits() {
    let cells = cells(2, &[(40.0, 40.0), (60.5, 60.5), (81.0, 30.0), (0.0, 0.0)]);
    assert_eq!(column_widths(&cells, 2, &PHONE), Ok(vec![88.0, 64.0]));
    assert_eq!(
        column_widths(&cells[..3], 2, &PHONE),
        Ok(vec![88.0, 64.0]),
        "a row whose last cell has not arrived"
    );
}

#[test]
fn columns_grow_in_steps_of_8_points_in_any_unit() {
    let widths = [(40.0, 40.0), (60.5, 60.5), (81.0, 30.0), (0.0, 0.0)];
    let thirds = TableMetrics {
        width: 3.0 * PHONE.width,
        point_size: 3.0 * PHONE.point_size,
        cell_padding: 3.0 * PHONE.cell_padding,
        point_length: 3.0,
    };
    let cells = cells(2, &widths.map(|(text, word)| (3.0 * text, 3.0 * word)));
    assert_eq!(column_widths(&cells, 2, &thirds), Ok(vec![264.0, 192.0]));
}

#[test]
fn text_of_whole_steps_takes_no_other_step_in_a_unit_that_single_precision_rounds() {
    for (point_length, width) in [(1.8, 72.0), (2.8, 336.0)] {
        let metrics = TableMetrics {
            point_length,
            ..PHONE
        };
        let widths = column_widths(&cells(1, &[(width, width)]), 1, &metrics);
        assert_eq!(widths, Ok(vec![width]), "at {point_length}");
    }
}

#[test]
fn text_of_whole_steps_does_not_wrap_in_a_unit_that_rounds_the_steps_down() {
    let metrics = TableMetrics {
        width: 900.0,
        point_size: 36.0,
        cell_padding: 0.0,
        point_length: 2.3,
    };
    let rows = [(460.0, 460.0), (500.0, 500.0), (700.0, 700.0), (0.0, 0.0)];
    let widths = column_widths(&cells(2, &rows), 2, &metrics);
    assert_eq!(widths, Ok(vec![700.0, 515.2]));
}

#[test]
fn a_row_can_leave_out_cells() {
    let mut cells = cells(
        2,
        &[(40.0, 40.0), (40.0, 40.0), (81.0, 30.0), (100.0, 30.0)],
    );
    cells.remove(2);
    assert_eq!(column_widths(&cells, 2, &PHONE), Ok(vec![40.0, 104.0]));
}

#[test]
fn wide_columns_share_what_narrow_ones_leave() {
    let wide = TableMetrics {
        width: 700.0,
        ..PHONE
    };
    let header = [(30.0, 30.0), (50.0, 50.0), (70.0, 70.0)];
    let row = [(48.0, 48.0), (900.0, 40.0), (400.0, 40.0)];
    assert_eq!(
        column_widths(&cells(3, &[header, row].concat()), 3, &wide),
        Ok(vec![48.0, 290.0, 290.0])
    );
    let row = [(400.0, 40.0), (180.0, 40.0), (900.0, 40.0)];
    assert_eq!(
        column_widths(&cells(3, &[header, row].concat()), 3, &wide),
        Ok(vec![222.0, 184.0, 222.0]),
        "a column with less text than an equal share keeps its width"
    );
}

#[test]
fn a_table_with_too_many_columns_is_wider_than_the_document() {
    let cells = cells(
        4,
        &[(300.0, 40.0), (320.0, 290.0), (250.0, 40.0), (20.0, 20.0)],
    );
    assert_eq!(
        column_widths(&cells, 4, &PHONE),
        Ok(vec![272.0, 290.0, 256.0, 24.0])
    );
}

#[test]
fn a_wide_column_leaves_a_part_of_the_next_one_in_view() {
    let cells = cells(3, &[(900.0, 40.0); 3]);
    for (point_size, width) in [(17.0, 272.0), (23.0, 277.0), (27.0, 265.0), (40.0, 320.0)] {
        let metrics = TableMetrics {
            point_size,
            ..PHONE
        };
        assert_eq!(
            column_widths(&cells, 3, &metrics),
            Ok(vec![width; 3]),
            "at {point_size} points"
        );
    }
}

#[test]
fn two_columns_fit_side_by_side_in_larger_text() {
    let cells = cells(2, &[(900.0, 40.0); 4]);
    for (point_size, width) in [(17.0, 161.0), (23.0, 161.0), (26.0, 161.0)] {
        let metrics = TableMetrics {
            point_size,
            ..PHONE
        };
        assert_eq!(
            column_widths(&cells, 2, &metrics),
            Ok(vec![width, width]),
            "at {point_size} points"
        );
    }
}

#[test]
fn a_word_that_fits_half_the_document_does_not_widen_its_column() {
    for (point_size, words) in [(23.0, [153.0, 40.0]), (17.0, [153.0, 153.0])] {
        let metrics = TableMetrics {
            width: 360.0,
            point_size,
            ..PHONE
        };
        let header = words.map(|word| (500.0, word));
        assert_eq!(
            column_widths(&cells(2, &header), 2, &metrics),
            Ok(vec![156.0, 156.0]),
            "at {point_size} points"
        );
    }
}

#[test]
fn whole_steps_do_not_make_a_table_wrap_that_fits() {
    let header = [(74.0, 74.0), (245.0, 80.0)];
    assert_eq!(
        column_widths(&cells(2, &header), 2, &PHONE),
        Ok(vec![76.0, 246.0])
    );
}

#[test]
fn whole_steps_do_not_make_a_table_scroll_that_fits() {
    let header = [(26.0, 26.0), (500.0, 40.0), (500.0, 40.0)];
    assert_eq!(
        column_widths(&cells(3, &header), 3, &PHONE),
        Ok(vec![26.0, 136.0, 136.0])
    );
}

#[test]
fn a_table_that_fits_exactly_does_not_scroll() {
    let widths = [(64.3, 64.3), (191.9, 191.9), (65.0, 65.0), (257.0, 257.0)];
    assert_eq!(
        column_widths(&cells(2, &widths), 2, &PHONE),
        Ok(vec![65.0, 257.0])
    );
}

#[test]
fn text_that_fills_whole_steps_makes_no_width_negative() {
    let widths = [(12.1, 12.1), (12.1, 12.1), (72.0, 72.0), (15.999_999, 15.0)];
    assert_eq!(
        column_widths(&cells(2, &widths), 2, &PHONE),
        Ok(vec![72.0, 16.0])
    );
}

#[test]
fn a_long_word_makes_a_column_no_wider_than_the_document() {
    let long_word = [(30.0, 30.0), (30.0, 30.0), (30.0, 30.0), (2_000.0, 2_000.0)];
    assert_eq!(
        column_widths(&cells(2, &long_word), 2, &PHONE),
        Ok(vec![32.0, 346.0])
    );
    let narrow = TableMetrics {
        width: 28.0,
        ..PHONE
    };
    assert_eq!(
        column_widths(&cells(1, &long_word), 1, &narrow),
        Ok(vec![4.0])
    );
}

#[test]
fn a_long_word_counts_only_before_its_column_wraps() {
    let header = [(30.0, 30.0), (30.0, 30.0)];
    let long_word = [(180.0, 180.0), (30.0, 30.0)];
    let sentences = [(500.0, 30.0), (500.0, 30.0)];
    let before = cells(2, &[header, long_word, sentences].concat());
    assert_eq!(column_widths(&before, 2, &PHONE), Ok(vec![180.0, 142.0]));
    let after = cells(2, &[header, sentences, long_word].concat());
    assert_eq!(column_widths(&after, 2, &PHONE), Ok(vec![161.0, 161.0]));
}

#[test]
fn a_piece_of_a_formula_widens_its_column_even_after_a_cell_that_wraps() {
    let header = [(30.0, 30.0), (30.0, 30.0)];
    let sentences = [(500.0, 30.0), (500.0, 30.0)];
    let mut cells = cells(2, &[header, sentences].concat());
    assert_eq!(column_widths(&cells, 2, &PHONE), Ok(vec![161.0, 161.0]));
    cells.push(CellWidths {
        column: 0,
        text: 220.0,
        word: 0.0,
        piece: 180.0,
    });
    assert_eq!(column_widths(&cells, 2, &PHONE), Ok(vec![180.0, 142.0]));
}

#[test]
fn a_piece_of_a_formula_wider_than_the_document_makes_the_table_scroll() {
    let header = [(30.0, 30.0), (60.0, 60.0)];
    let mut cells = cells(2, &[header, [(500.0, 40.0), (20.0, 20.0)]].concat());
    cells.push(CellWidths {
        column: 1,
        text: 420.0,
        word: 0.0,
        piece: 401.0,
    });
    assert_eq!(column_widths(&cells, 2, &PHONE), Ok(vec![272.0, 401.0]));
    cells.push(CellWidths {
        column: 0,
        text: 450.0,
        word: 0.0,
        piece: 450.0,
    });
    assert_eq!(column_widths(&cells, 2, &PHONE), Ok(vec![450.0, 401.0]));
}

#[test]
fn a_long_word_counts_again_after_a_piece_of_a_formula_puts_each_cell_on_one_line() {
    let header = [(30.0, 30.0), (30.0, 30.0)];
    let sentences = [(165.0, 30.0), (500.0, 30.0)];
    let long_word = [(163.0, 163.0), (30.0, 30.0)];
    let mut cells = cells(2, &[header, sentences, long_word].concat());
    assert_eq!(column_widths(&cells, 2, &PHONE), Ok(vec![161.0, 161.0]));
    cells.push(CellWidths {
        column: 0,
        text: 170.0,
        word: 0.0,
        piece: 170.0,
    });
    assert_eq!(column_widths(&cells, 2, &PHONE), Ok(vec![170.0, 152.0]));
    cells.push(CellWidths {
        column: 0,
        text: 180.0,
        word: 180.0,
        piece: 0.0,
    });
    assert_eq!(column_widths(&cells, 2, &PHONE), Ok(vec![180.0, 142.0]));
}

#[test]
fn a_cell_that_fits_a_column_narrower_than_its_steps_does_not_wrap() {
    let metrics = TableMetrics {
        width: 380.0,
        ..PHONE
    };
    let header = [(161.0, 40.0), (450.0, 30.0)];
    assert_eq!(
        column_widths(&cells(2, &header), 2, &metrics),
        Ok(vec![166.0, 166.0])
    );
    let long_word = [(180.0, 180.0), (30.0, 30.0)];
    assert_eq!(
        column_widths(&cells(2, &[header, long_word].concat()), 2, &metrics),
        Ok(vec![180.0, 152.0])
    );
}

#[test]
fn equal_columns_take_the_same_long_word_around_the_start_of_a_scroll() {
    let widths = |header: [(f32, f32); 3], words: &[f32]| {
        let words = words.iter().map(|&width| (width, width));
        let cells = cells(3, &header.into_iter().chain(words).collect::<Vec<_>>());
        column_widths(&cells, 3, &PHONE).unwrap_or_default()
    };
    let (long, short) = ((200.0, 40.0), (10.0, 10.0));
    let before = widths([long, short, long], &[320.0, 50.0, 320.0]);
    assert_eq!(before, [320.0, 56.0, 320.0]);
    let after = widths([long, long, short], &[137.0, 136.0, 50.0, 320.0, 320.0]);
    assert_eq!(after, [320.0, 320.0, 56.0]);
}

#[test]
fn columns_change_once_when_the_table_starts_to_scroll() {
    let mut state = 7_u32;
    let mut random = move |below: u16| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [_, _, low, high] = state.to_le_bytes();
        f32::from(u16::from_le_bytes([low, high]) % below)
    };
    let mut wrapped = 0;
    let mut started_to_scroll = 0;
    for table in 0..150 {
        let columns = 1 + table % 6;
        let longest = [60, 200, 900][table % 3];
        let metrics = TableMetrics {
            width: 300.0 + random(500),
            point_size: 12.0 + random(20),
            ..PHONE
        };
        let header: Vec<_> = (0..columns)
            .map(|_| {
                let word = random(120);
                (word + random(60), word)
            })
            .collect();
        let mut cells = cells(columns, &header);
        let scrolls = |widths: &[f32]| {
            let padding = widths.iter().map(|_| metrics.cell_padding);
            widths.iter().copied().chain(padding).sum::<f32>() > metrics.width + 0.01
        };
        let em = metrics.point_size;
        let limit = (16.0 * em).min(metrics.width - metrics.cell_padding - 3.0 * em);
        let mut widths = column_widths(&cells, columns, &metrics).unwrap_or_default();
        for index in columns..columns * 8 {
            let text = random(longest);
            let word = text.min(random(300));
            let column = index % columns;
            cells.push(CellWidths {
                column,
                ..CellWidths::default()
            });
            for arrived in 1_u16..=24 {
                let shown = cells.clone();
                let text = text * f32::from(arrived) / 24.0;
                let word = text.min(word);
                cells[index] = CellWidths {
                    column,
                    text,
                    word,
                    piece: 0.0,
                };
                let next = column_widths(&cells, columns, &metrics).unwrap_or_default();
                started_to_scroll += usize::from(!scrolls(&widths) && scrolls(&next));
                for column in 0..columns {
                    let mut shown = shown.iter().filter(|cell| cell.column == column);
                    if shown.any(|cell| cell.text > widths[column]) {
                        wrapped += 1;
                        assert!(
                            next[column] <= widths[column] + 0.01
                                || !scrolls(&widths) && scrolls(&next),
                            "column {column} of table {table} went from {widths:?} to {next:?}"
                        );
                    }
                    if scrolls(&widths) {
                        assert!(
                            next[column] >= widths[column],
                            "column {column} of table {table} went from {widths:?} to {next:?}"
                        );
                    }
                    let mut arrived = cells.iter().filter(|cell| cell.column == column);
                    if scrolls(&next) && arrived.any(|cell| cell.text > next[column]) {
                        assert!(
                            next[column] >= limit - 0.01,
                            "column {column} of table {table} went from {widths:?} to {next:?}"
                        );
                    }
                }
                widths = next;
            }
        }
    }
    assert!(wrapped > 10_000, "only {wrapped} columns wrapped");
    assert!(
        started_to_scroll > 20,
        "only {started_to_scroll} tables started to scroll"
    );
}

#[test]
fn a_measure_that_is_no_length_and_a_column_past_the_table_are_errors() {
    for measure in [-1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            column_widths(&cells(1, &[(measure, 0.0)]), 1, &PHONE),
            Err(Error::InvalidMeasure)
        );
        let formula = CellWidths {
            piece: measure,
            ..CellWidths::default()
        };
        assert_eq!(
            column_widths(&[formula], 1, &PHONE),
            Err(Error::InvalidMeasure)
        );
        let metrics = TableMetrics {
            width: measure,
            ..PHONE
        };
        assert_eq!(column_widths(&[], 1, &metrics), Err(Error::InvalidMeasure));
    }
    let metrics = TableMetrics {
        point_length: 0.0,
        ..PHONE
    };
    assert_eq!(column_widths(&[], 1, &metrics), Err(Error::InvalidMeasure));
    let cells = cells(2, &[(1.0, 1.0); 2]);
    assert_eq!(column_widths(&cells, 1, &PHONE), Err(Error::InvalidColumn));
    assert_eq!(column_widths(&cells, 0, &PHONE), Err(Error::InvalidColumn));
    assert_eq!(column_widths(&[], 0, &PHONE), Ok(vec![]));
}

#[test]
fn words_end_where_a_line_can_end() {
    assert_eq!(
        words(" one  two-three\nfour "),
        ["one", "two-", "three", "four"]
    );
    assert_eq!(
        words("https://example.com/docs/a.html"),
        ["https://", "example.com/", "docs/", "a.html"]
    );
    assert_eq!(words("你好。OK"), ["你", "好。", "OK"]);
    assert_eq!(words("a\tb 10\u{a0}km"), ["a", "b", "10\u{a0}km"]);
    assert_eq!(words(" \n"), Vec::<&str>::new());
}

#[test]
fn thai_words_end_between_any_two_clusters() {
    assert_eq!(words("กำแฟ ok"), ["กำ", "แ", "ฟ", "ok"]);
    assert_eq!(words("ก\u{301}ข"), ["ก\u{301}", "ข"]);
}

#[test]
fn a_word_holds_whole_clusters_and_its_soft_hyphens() {
    assert_eq!(words("a\u{600} b"), ["a\u{600} ", "b"]);
    assert_eq!(words("a \u{301}b"), ["a \u{301}b"]);
    assert_eq!(words("ta\u{ad}ble cell"), ["ta\u{ad}ble", "cell"]);
}

#[test]
fn a_word_ends_before_white_space_and_starts_with_no_break_spaces() {
    assert_eq!(words("\u{a0}name\u{a0} "), ["\u{a0}name"]);
    assert_eq!(words("\u{200b}name\u{200b}\u{200e}"), ["name"]);
    assert_eq!(words("\u{34f} name"), ["name"]);
}

#[test]
fn measured_words_count_utf16_code_units() {
    let text = " \u{1F469}\u{200D}\u{1F680} e\u{301} \u{901F}\u{5EA6}";
    let analysis = analysis(text);
    let every = MeasuredWords::Every.ranges(text, &analysis);
    assert_eq!(every, [1..6, 7..9, 10..11, 11..12]);
    assert_eq!(MeasuredWords::First.ranges(text, &analysis), every[..1]);
}

/// Fits columns to one row, in a table that takes its side from its own direction.
fn columns(
    row: &[(f32, f32)],
    is_right_to_left: bool,
    (point_size, padding): (f64, f64),
    width: f64,
) -> TableColumns {
    let metrics = CellMetrics {
        point_size,
        left_padding: padding,
        right_padding: padding,
        point_length: 1.0,
    };
    let room = AvailableTableWidth {
        left: 0.0,
        right: width,
        direction: None,
    };
    let cells = cells(row.len(), row);
    TableColumns::new(&cells, row.len(), is_right_to_left, &metrics, &room)
}

#[test]
fn a_table_whose_text_fits_beside_its_padding_does_not_wrap_it_or_get_wider_than_its_text() {
    let samples: [(&[f32], f64, f64); 5] = [
        (&[110.0, 150.0], 12.0, 310.0),
        (&[100.0, 100.0, 100.0], 10.0 / 3.0, 320.0),
        (&[100.0, 100.0, 100.0], 4.0 / 3.0, 308.0),
        (&[64.0, 64.0], 0.0, 311.5),
        (&[64.0, 64.0], 1.0 / 3.0, 311.5),
    ];
    for (texts, padding, width) in samples {
        let row: Vec<_> = texts.iter().map(|&text| (text, text)).collect();
        for is_right_to_left in [false, true] {
            let table = columns(&row, is_right_to_left, (53.0, padding), width);
            assert!(table.left >= 0.0 && table.right <= width, "{table:?}");
            for (column, &text) in table.columns.iter().zip(texts) {
                assert!(column.width >= f64::from(text) - 0.01, "{table:?}");
            }
        }
    }
}

#[test]
fn columns_at_fractions_of_a_point_keep_their_text_apart_and_off_the_line_at_the_edge() {
    let samples: [(&[f32], f64, f64, f64); 4] = [
        (&[900.0, 900.0], 1.0, 17.0, 311.0),
        (&[900.0, 900.0], 0.0, 17.0, 311.0),
        (&[900.0, 900.0], 11.0 / 3.0, 24.0, 908.0 / 3.0),
        (&[58.0], 1.0, 17.0, 311.5),
    ];
    for (texts, padding, point_size, width) in samples {
        let row: Vec<_> = texts.iter().map(|&text| (text, 40.0)).collect();
        for is_right_to_left in [false, true] {
            let table = columns(&row, is_right_to_left, (point_size, padding), width);
            assert!(!table.scrolls);
            let mut places = table.columns.to_vec();
            if is_right_to_left {
                places.reverse();
            }
            let mut left = table.left + padding;
            for column in places {
                assert!(column.left >= left, "{table:?}");
                left = column.left + column.width;
            }
            assert!(left <= table.right - padding + 0.01, "{table:?}");
        }
    }
}

/// Places columns with texts of these widths and 5 points of padding beside them in a room of 100
/// points.
fn placed(widths: &[f64], is_right_to_left: bool) -> TableColumns {
    let mut edge = 0.0;
    let places = widths.iter().map(|&width| {
        let start = edge + 5.0;
        edge = start + width + 5.0;
        let left = if is_right_to_left {
            100.0 - start - width
        } else {
            start
        };
        ColumnPlace { left, width }
    });
    let columns = places.collect();
    TableColumns {
        columns,
        left: if is_right_to_left { 100.0 - edge } else { 0.0 },
        right: if is_right_to_left { 100.0 } else { edge },
        scrolls: edge > 100.0,
        is_right_to_left,
    }
}

#[test]
fn the_first_column_that_shows_half_of_its_width_keeps_its_place() {
    let samples = [
        (0.0, [84.0, 60.0, 80.0], 0.0),
        (25.0, [84.0, 60.0, 80.0], 25.0),
        (26.0, [84.0, 60.0, 80.0], 70.0),
        (55.0, [84.0, 60.0, 80.0], 99.0),
        (55.0, [30.0, 60.0, 80.0], 45.0),
        (70.0, [40.0, 90.0, 80.0], 70.0),
        (90.0, [40.0, 90.0, 80.0], 120.0),
        (90.0, [84.0, 40.0, 80.0], 114.0),
        (130.0, [50.0, 84.0, 99.0], 164.0),
    ];
    for is_right_to_left in [false, true] {
        let earlier = placed(&[40.0, 60.0, 80.0], is_right_to_left);
        let sign = if is_right_to_left { -1.0 } else { 1.0 };
        for (offset, widths, expected) in samples {
            let latest = placed(&widths, is_right_to_left);
            let adjusted = latest.adjusted_offset(offset * sign, 100.0, &earlier) * sign;
            assert!(
                (adjusted - expected).abs() < 0.01,
                "{offset} {widths:?}: {adjusted}"
            );
        }
    }
}

#[test]
fn a_column_that_covers_the_view_keeps_its_place() {
    let earlier = placed(&[40.0, 400.0, 80.0], false);
    let latest = placed(&[84.0, 500.0, 80.0], false);
    let adjusted = latest.adjusted_offset(300.0, 100.0, &earlier);
    assert!((adjusted - 344.0).abs() < 0.01, "{adjusted}");
}

#[test]
fn the_first_letter_outside_isolates_gives_a_row_its_direction() {
    let direction = |cells: [&str; 2]| {
        let cells = cells.map(|cell| cell.encode_utf16().collect::<Vec<_>>());
        row_direction(cells.iter().map(Vec::as_slice))
    };
    assert_eq!(direction(["12", "…"]), None);
    assert_eq!(
        direction(["1 \u{2067}\u{5D0}\u{2069}", "a \u{5D0}"]),
        Some(WritingDirection::LeftToRight)
    );
    assert_eq!(
        direction(["\u{1F1F8}\u{1F1E6} \u{627}", "a"]),
        Some(WritingDirection::RightToLeft)
    );
}

/// Gives every row of two cells the same widths and remembers the rows that were measured whole.
#[derive(Default)]
struct Rows(Vec<usize>);

impl Rows {
    fn cells() -> Vec<CellWidths> {
        cells(2, &[(100.0, 10.0), (50.0, 10.0)])
    }
}

impl MeasureCells for Rows {
    fn row(&mut self, row: usize) -> Option<RowWidths> {
        self.0.push(row);
        Some(RowWidths {
            cells: Self::cells(),
            direction: None,
        })
    }

    fn cell(&mut self, _: usize, column: usize) -> Option<CellWidths> {
        Self::cells().into_iter().nth(column)
    }

    fn should_continue(&mut self) -> bool {
        true
    }
}

#[test]
fn a_table_measures_the_rows_that_changed_and_those_that_an_estimate_passed_over() {
    let markdown = format!("|a|b|\n|-|-|\n{}", "|c|d|\n".repeat(200));
    let mut parser = Parser::with_math(MathDelimiters::ALL);
    let _ = parser.push(markdown.as_bytes());
    let mut content = DocumentContent::new();
    content.update(&mut parser);
    let elements = content
        .part(0)
        .map_or_default(|(_, elements)| elements.elements().to_vec());
    let elements: Vec<_> = elements.iter().map(Arc::as_ref).collect();
    let measure = |rows: usize, earlier: Option<&Arc<TableMeasures>>, unchanged, is_frame: bool| {
        let options = TableOptions {
            earlier,
            changed_rows: Some(unchanged..usize::MAX),
            room: AvailableTableWidth {
                left: 0.0,
                right: 370.0,
                direction: None,
            },
            metrics: CellMetrics {
                point_size: 17.0,
                left_padding: 12.0,
                right_padding: 12.0,
                point_length: 1.0,
            },
            longest_row: is_frame.then_some(100),
            shown_rows: is_frame.then_some(&[100][..]),
        };
        let mut measured = Rows::default();
        let table = TableMeasures::new(&elements[..rows], &options, &mut measured);
        (table, measured.0)
    };

    let (first, rows) = measure(10, None, 0, false);
    assert_eq!(rows, (0..10).collect::<Vec<_>>());
    let (estimate, rows) = measure(201, first.as_ref(), 8, true);
    assert_eq!(rows, [100]);
    let estimated = estimate.as_deref().map(|table| {
        let rows = [7, 8, 9, 100].map(|row| table.cells(row).is_some());
        (table.is_estimate(), rows)
    });
    assert_eq!(estimated, Some((true, [true, false, false, false])));
    let (kept, rows) = measure(201, estimate.as_ref(), 5, true);
    assert!(rows.is_empty() && kept.as_deref().is_some_and(TableMeasures::is_estimate));
    let (whole, rows) = measure(201, kept.as_ref(), 201, false);
    assert_eq!(rows, (5..201).collect::<Vec<_>>());
    assert!(whole.is_some_and(|table| !table.is_estimate() && table.cells(200).is_some()));
}
