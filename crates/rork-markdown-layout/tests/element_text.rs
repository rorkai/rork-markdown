//! Lays out the text of elements and of table rows in a font whose tables the tests write by hand.

mod written_font;

use rork_markdown_layout::attributed_text::{StyledParagraphs, TextShape};
use rork_markdown_layout::block_text::{Attachment, CellText};
use rork_markdown_layout::font_state::{
    CellPlacement, ElementLayout, ElementText, Error, FontState, Host, MeasuredRow, RowPlacement,
    TextFormula,
};
use rork_markdown_layout::fragment::{RowMetrics, Shape, TextRun};
use rork_markdown_layout::table::{CellAlignment, MeasuredWords};
use rork_markdown_layout::typesetter::ParagraphStyle;

use written_font::{Result, font_with};

/// Answers of a platform that has no other fonts.
struct NoOtherFonts;

impl Host for NoOtherFonts {
    fn sized_font(&self, _: u16, _: f32) -> Option<u16> {
        None
    }

    fn splits_ligature(&self, _: u16, _: &[u16], _: usize) -> bool {
        false
    }
}

/// Returns a state with the font of [`written_font`].
fn fonts() -> Result<FontState> {
    let state = FontState::new();
    state.add_font(font_with(None)?);
    Ok(state)
}

/// A run of plain text up to an offset.
fn plain(end: u32) -> TextRun {
    TextRun {
        end,
        ..TextRun::default()
    }
}

/// Lines that are 100 points wide up to an offset.
fn paragraphs(end: u32) -> StyledParagraphs<'static> {
    StyledParagraphs {
        style: ParagraphStyle {
            width: 100.0,
            ..ParagraphStyle::default()
        },
        end,
    }
}

const SHAPE: Shape = Shape {
    ascent: 6.0,
    height: 4.0,
    is_aligned: false,
};

fn shape(range: std::ops::Range<u32>) -> TextShape {
    TextShape {
        range,
        shape: SHAPE,
    }
}

/// A formula without fonts, which shows its source.
fn formula(range: std::ops::Range<u32>) -> TextFormula {
    TextFormula {
        range,
        identity: 7,
        fonts: None,
        source_font: 0,
        is_closed: true,
        is_display: false,
        shows_source: false,
    }
}

#[test]
fn overlapping_shapes_keep_their_extents_and_a_formula_without_fonts_shows_its_source() -> Result {
    let text: Vec<u16> = "ap\npa".encode_utf16().collect();
    let layout = fonts()?.layout_element(
        &ElementText {
            text: &text,
            runs: &[plain(5)],
            styles: &[paragraphs(5)],
            shapes: &[shape(0..1), shape(0..2), shape(3..4)],
            formulas: &[formula(3..5)],
            ..ElementText::default()
        },
        &NoOtherFonts,
    )?;
    let extents: Vec<_> = layout
        .shapes()
        .iter()
        .map(|extent| (extent.source, extent.line, extent.left, extent.right))
        .collect();
    assert_eq!(
        extents,
        [(0, 0, 0.0, 5.0), (1, 0, 0.0, 10.0), (2, 1, 0.0, 5.0)]
    );
    assert_eq!(layout.formulas_shown_as_source, [7]);
    Ok(())
}

#[test]
fn a_text_with_something_out_of_place_is_refused() -> Result {
    let text: Vec<u16> = "ap\npa".encode_utf16().collect();
    let emoji: Vec<u16> = "\u{1F600}".encode_utf16().collect();
    let lone_surrogate = [0xD800, 0x20, 0x20, 0x20, 0x20];
    let valid = ElementText {
        text: &text,
        runs: &[plain(3), plain(5)],
        styles: &[paragraphs(5)],
        ..ElementText::default()
    };
    let nowhere = TextShape {
        range: 0..1,
        shape: Shape {
            ascent: f64::NAN,
            ..SHAPE
        },
    };
    let attachment = Attachment {
        offset: 5,
        identity: 0,
        width: 1.0,
        height: 1.0,
        depth: 0.0,
    };
    let with_fonts = TextFormula {
        fonts: Some(0),
        ..formula(0..2)
    };
    let without_font = TextFormula {
        source_font: 1,
        ..formula(0..2)
    };
    let missing_font = TextRun {
        font: 1,
        ..plain(5)
    };
    let fonts = fonts()?;
    let refuses = |text: &ElementText<'_>| {
        let result = fonts.layout_element(text, &NoOtherFonts);
        assert_eq!(result.err(), Some(Error::InvalidText), "{text:?}");
    };
    assert!(fonts.layout_element(&valid, &NoOtherFonts).is_ok());
    refuses(&ElementText {
        text: &lone_surrogate,
        ..valid
    });
    refuses(&ElementText {
        text: &emoji,
        runs: &[plain(1), plain(2)],
        styles: &[paragraphs(2)],
        ..valid
    });
    refuses(&ElementText {
        text: &emoji[..1],
        runs: &[plain(1)],
        styles: &[paragraphs(1)],
        is_plain_text: true,
        ..valid
    });
    refuses(&ElementText {
        styles: &[paragraphs(4)],
        ..valid
    });
    for runs in [
        &[plain(3)][..],
        &[plain(5), plain(3), plain(5)],
        &[plain(3), missing_font],
    ] {
        refuses(&ElementText { runs, ..valid });
    }
    for shape in [nowhere, shape(0..0), shape(0..6)] {
        refuses(&ElementText {
            shapes: &[shape],
            ..valid
        });
    }
    for formula in [with_fonts, formula(0..4), formula(5..6), without_font] {
        refuses(&ElementText {
            formulas: &[formula],
            ..valid
        });
    }
    refuses(&ElementText {
        attachments: &[attachment],
        ..valid
    });
    Ok(())
}

/// The text of a row of three cells, of which the last has no text.
const ROW: &str = "ap pa\ta\t";

/// The columns of the row, in which every cell has just the room that it needs.
const PLACES: [CellPlacement; 3] = [
    CellPlacement {
        left: 10.0,
        width: 25.0,
        text_width: f64::INFINITY,
    },
    CellPlacement {
        left: 50.0,
        width: 20.0,
        text_width: 5.0,
    },
    CellPlacement {
        left: 90.0,
        width: 5.0,
        text_width: 0.0,
    },
];

fn cells() -> [CellText; 3] {
    let cell = |range, alignment| CellText {
        range,
        run: plain(0),
        alignment,
        measured_words: MeasuredWords::First,
    };
    [
        cell(0..5, CellAlignment::Start),
        cell(6..7, CellAlignment::Right),
        cell(8..8, CellAlignment::Center),
    ]
}

/// Passes the text of the row to a closure, with its cells on lines that do not wrap.
fn with_row(body: impl FnOnce(&FontState, &ElementText<'_>, &MeasuredRow) -> Result) -> Result {
    let fonts = fonts()?;
    let text: Vec<u16> = ROW.encode_utf16().collect();
    let style = StyledParagraphs {
        style: ParagraphStyle {
            width: f64::INFINITY,
            ..ParagraphStyle::default()
        },
        end: 8,
    };
    let row = ElementText {
        text: &text,
        runs: &[plain(8)],
        styles: &[style],
        cells: &cells(),
        ..ElementText::default()
    };
    let measured = fonts.measure_row(&row, &NoOtherFonts)?;
    body(&fonts, &row, &measured)
}

/// Returns a placement in some columns with a line of 1 point above the row.
const fn placement(cells: &[CellPlacement]) -> RowPlacement<'_> {
    RowPlacement {
        cells,
        metrics: RowMetrics {
            top_padding: 2.0,
            bottom_padding: 3.0,
            border_width: 1.0,
            is_right_to_left: false,
            drawing_shift: 0.5,
        },
        least_wrapping_width: 0.0,
    }
}

/// Returns the left edge, the baseline and the first offset of each line, and the height.
fn lines(layout: &ElementLayout) -> (Vec<(f64, f64, u32)>, f64) {
    let lines = layout.fragment.lines.iter();
    let places = lines.map(|line| (line.left, line.baseline, line.text_start));
    (places.collect(), layout.fragment.height)
}

#[test]
fn a_row_lies_in_its_columns_with_and_without_its_measured_cells() -> Result {
    with_row(|fonts, row, measured| {
        let widths = measured.widths().cells;
        let widths: Vec<_> = widths
            .iter()
            .map(|cell| [cell.text, cell.word, cell.piece])
            .collect();
        assert_eq!(widths, [[25.0, 10.0, 0.0], [5.0, 5.0, 0.0], [0.0; 3]]);
        let mut narrow = PLACES;
        narrow[0].width = 10.0;
        for known in [Some(measured), None] {
            let place = |placement: &RowPlacement<'_>| {
                fonts.layout_row(row, known, placement, &NoOtherFonts)
            };
            let wide = place(&placement(&PLACES))?.ok_or("no room")?;
            let first_lines = [(10.0, 10.0, 0), (65.0, 10.0, 6), (92.5, 10.0, 8)];
            assert_eq!(lines(&wide), (first_lines.to_vec(), 15.0));
            let ranges = wide
                .paragraphs
                .iter()
                .map(|paragraph| paragraph.range.clone());
            assert_eq!(ranges.collect::<Vec<_>>(), [0..5, 6..7, 8..8]);
            let wrapped = place(&placement(&narrow))?.ok_or("no room")?;
            let [first, second, third] = first_lines;
            let expected = vec![first, (10.0, 20.0, 3), second, third];
            assert_eq!(lines(&wrapped), (expected, 25.0));
            for (least_wrapping_width, has_room) in [(10.0, true), (10.5, false)] {
                let estimate = RowPlacement {
                    least_wrapping_width,
                    ..placement(&narrow)
                };
                assert_eq!(place(&estimate)?.is_some(), has_room);
            }
        }
        Ok(())
    })
}

#[test]
fn a_cell_without_text_has_no_width_in_plain_text() -> Result {
    with_row(|fonts, row, _| {
        let plain = ElementText {
            is_plain_text: true,
            ..*row
        };
        let widths = fonts.measure_row(&plain, &NoOtherFonts)?.widths();
        let last = widths.cells.last().ok_or("no cell")?;
        assert_eq!([last.text, last.word, last.piece], [0.0; 3]);
        Ok(())
    })
}

#[test]
fn a_row_with_something_out_of_place_is_refused() -> Result {
    with_row(|fonts, row, measured| {
        let refuses = |row: &ElementText<'_>| {
            let result = fonts.measure_row(row, &NoOtherFonts);
            assert_eq!(result.err(), Some(Error::InvalidText), "{row:?}");
            let placed = fonts.layout_row(row, Some(measured), &placement(&PLACES), &NoOtherFonts);
            assert_eq!(placed.err(), Some(Error::InvalidText), "{row:?}");
        };
        let [first, second, third] = cells();
        let overlapping = CellText {
            range: 4..7,
            ..second.clone()
        };
        let past_the_end = CellText {
            range: 9..9,
            ..third.clone()
        };
        let mut without_font = third.clone();
        without_font.run.font = 1;
        for cells in [
            &[][..],
            &[first.clone(), overlapping, third.clone()],
            &[first.clone(), second.clone(), past_the_end],
            &[first.clone(), second.clone(), without_font],
        ] {
            refuses(&ElementText { cells, ..*row });
        }
        refuses(&ElementText {
            formulas: &[formula(4..7)],
            ..*row
        });
        refuses(&ElementText {
            attachments: &[Attachment {
                offset: 5,
                identity: 0,
                width: 1.0,
                height: 1.0,
                depth: 0.0,
            }],
            ..*row
        });
        refuses(&ElementText {
            styles: &[],
            ..*row
        });
        Ok(())
    })
}

#[test]
fn a_row_in_places_that_do_not_fit_its_cells_is_refused() -> Result {
    with_row(|fonts, row, measured| {
        let place = |row: &ElementText<'_>, known: &MeasuredRow, places: &[CellPlacement]| {
            fonts
                .layout_row(row, Some(known), &placement(places), &NoOtherFonts)
                .err()
        };
        let [mut nowhere, mut negative] = [PLACES; 2];
        nowhere[0].left = f64::NAN;
        negative[0].width = -1.0;
        for places in [&PLACES[..2], &nowhere, &negative] {
            let error = place(row, measured, places);
            assert_eq!(error, Some(Error::InvalidPlacement), "{places:?}");
        }
        let one_cell = &cells()[..1];
        let short = ElementText {
            cells: one_cell,
            ..*row
        };
        let short = fonts.measure_row(&short, &NoOtherFonts)?;
        assert_eq!(place(row, &short, &PLACES), Some(Error::InvalidText));
        Ok(())
    })
}
