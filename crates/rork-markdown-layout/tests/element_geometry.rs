//! Finds the carets, the characters and the selection of elements in a font whose tables the tests
//! write by hand.

mod written_font;
mod written_platform;

use std::ops::Range;

use rork_markdown_layout::document::Frame;
use rork_markdown_layout::element_geometry::{ElementGeometry, SelectionArea};
use rork_markdown_layout::font_state::CellPlacement;
use rork_markdown_layout::geometry::{Affinity, Position};

use written_font::Result;
use written_platform::lay_out;

/// Answers questions about the first element of a document that is 100 points wide.
fn with_element<T>(
    markdown: &str,
    cells: Option<&[CellPlacement]>,
    ask: impl FnOnce(&ElementGeometry<'_>) -> T,
) -> Result<T> {
    let layout = lay_out(markdown, true, cells)?;
    let fragment = layout.fragments(0.0..1000.0).next().ok_or("no element")?;
    let element = fragment.fragment.value.as_ref();
    let element = element
        .and_then(|shown| shown.0.as_ref())
        .ok_or("no layout")?;
    Ok(ask(&ElementGeometry::new(element, 100.0)))
}

fn after(offset: u32) -> Position {
    Position {
        offset,
        affinity: Affinity::Downstream,
    }
}

fn before(offset: u32) -> Position {
    Position {
        offset,
        affinity: Affinity::Upstream,
    }
}

fn frame((left, top, right, bottom): (f64, f64, f64, f64)) -> Frame {
    Frame {
        left,
        top,
        right,
        bottom,
    }
}

/// Returns the edges of the areas of a selection.
fn areas(geometry: &ElementGeometry<'_>, range: Range<u32>) -> Vec<(f64, f64, f64, f64)> {
    geometry
        .selection_areas(&range, &(0.0..1000.0))
        .into_iter()
        .map(|area| {
            (
                area.frame.left,
                area.frame.top,
                area.frame.right,
                area.frame.bottom,
            )
        })
        .collect()
}

/// The first line holds 20 characters with the space at its end, and the second one 3.
#[test]
fn the_end_of_a_wrapped_line_and_the_start_of_the_next_are_two_places() -> Result {
    with_element("aaaaaaaaa aaaaaaaaa aaa", None, |geometry| {
        assert_eq!(geometry.position_at(99.0, 5.0), before(20));
        assert_eq!(geometry.position_at(-9.0, 15.0), after(20));
        let carets = [before(20), after(20)].map(|position| geometry.caret_frame(position));
        let expected = [(100.0, 0.0, 100.0, 10.0), (0.0, 10.0, 0.0, 20.0)];
        assert_eq!(carets, expected.map(|edges| Some(frame(edges))));
        assert_eq!(geometry.line_of(before(20)), Some(0));
        assert_eq!(geometry.line_of(after(20)), Some(1));

        let wrapped = areas(geometry, 5..22);
        assert_eq!(wrapped, [(25.0, 0.0, 100.0, 10.0), (0.0, 10.0, 10.0, 20.0)]);
        assert_eq!(areas(geometry, 5..20), [(25.0, 0.0, 100.0, 10.0)]);
        assert_eq!(areas(geometry, 5..5), []);
    })
}

/// The text has two lines of 20 characters and one of 3, and both ends are on lines of their own.
#[test]
fn a_selection_has_areas_only_on_the_lines_that_show() -> Result {
    with_element(
        "aaaaaaaaa aaaaaaaaa aaaaaaaaa aaaaaaaaa aaa",
        None,
        |geometry| {
            let shown = |heights: Range<f64>| -> Vec<_> {
                let areas = geometry.selection_areas(&(5..42), &heights);
                let ends =
                    |area: &SelectionArea| (area.line, area.contains_start, area.contains_end);
                areas.iter().map(ends).collect()
            };
            assert_eq!(shown(2.0..8.0), [(0, true, false)]);
            assert_eq!(shown(12.0..18.0), [(1, false, false)]);
            assert_eq!(shown(22.0..28.0), [(2, false, true)]);
        },
    )
}

/// The first line ends inside the formula, which lies between the offsets 16 and 25.
#[test]
fn a_line_holds_all_of_a_formula_that_wraps() -> Result {
    with_element("aaaaaaaaa aaaaa $aa + aa$ aa", None, |geometry| {
        assert_eq!(geometry.line_range(0), Some(0..25));
        assert_eq!(geometry.line_range(1), Some(16..28));
    })
}

#[test]
fn a_point_beside_the_text_finds_the_closest_line() -> Result {
    with_element("aaa\\\naa", None, |geometry| {
        assert_eq!(geometry.position_at(2.0, -50.0), after(0));
        assert_eq!(geometry.position_at(50.0, 50.0), after(6));
        assert_eq!(geometry.character_at(50.0, 5.0), Some(2..3));
        assert_eq!(geometry.character_at(6.0, 50.0), Some(5..6));
    })?;
    with_element("---", None, |geometry| {
        assert_eq!(geometry.position_at(5.0, 5.0), after(0));
    })
}

/// The letters lie at 95, 90, 80, 75 and 65 points from right to left, apart from the two Latin ones
/// in the middle, which run from 75 to 85.
#[test]
fn a_point_finds_the_letter_under_it_in_text_of_both_directions() -> Result {
    with_element("\u{5D0}\u{5D0} aa \u{5D0}", None, |geometry| {
        let letters = [99.0, 92.0, 82.0, 77.0, 66.0].map(|x| geometry.character_at(x, 5.0));
        assert_eq!(letters, [0..1, 1..2, 4..5, 3..4, 6..7].map(Some));
        assert_eq!(geometry.character_at(10.0, 5.0), Some(6..7));
        assert_eq!(geometry.position_at(10.0, 5.0), after(7));
        let selected = areas(geometry, 0..5);
        assert_eq!(
            selected,
            [(75.0, 0.0, 85.0, 10.0), (85.0, 0.0, 100.0, 10.0)]
        );
        let ends = geometry.selection_areas(&(0..5), &(0.0..10.0));
        let ends: Vec<_> = ends
            .iter()
            .map(|area| {
                (
                    area.contains_start,
                    area.contains_end,
                    area.is_right_to_left,
                )
            })
            .collect();
        assert_eq!(ends, [(false, true, false), (true, false, true)]);
    })
}

#[test]
fn a_formula_is_one_character_with_a_caret_on_each_side() -> Result {
    with_element("a $aaaa$ a", None, |geometry| {
        assert_eq!(geometry.character_at(11.0, 5.0), Some(2..8));
        assert_eq!(geometry.character_at(29.0, 5.0), Some(2..8));
        assert_eq!(geometry.position_at(17.0, 5.0), after(2));
        assert_eq!(geometry.position_at(23.0, 5.0), before(8));
        assert_eq!(geometry.character_at(32.0, 5.0), Some(8..9));
        assert_eq!(areas(geometry, 2..8), [(10.0, 0.0, 30.0, 10.0)]);
    })
}

#[test]
fn a_selection_that_goes_on_covers_the_indent_and_the_rest_of_the_line() -> Result {
    with_element("> aa\n>\n> aa", None, |geometry| {
        let expected = [(15.0, 0.0, 100.0, 10.0), (0.0, 16.0, 20.0, 26.0)];
        assert_eq!(areas(geometry, 1..5), expected);
        let shown = geometry.selection_areas(&(1..5), &(10.0..20.0));
        assert_eq!(shown.len(), 1);
        assert!(!shown[0].contains_start && shown[0].contains_end);
    })?;
    with_element("> \u{5D0}\u{5D0}\n>\n> \u{5D0}\u{5D0}", None, |geometry| {
        let expected = [(0.0, 0.0, 85.0, 10.0), (80.0, 16.0, 100.0, 26.0)];
        assert_eq!(areas(geometry, 1..5), expected);
    })
}

const COLUMNS: [CellPlacement; 2] = [
    CellPlacement {
        left: 10.0,
        width: 30.0,
        text_width: f64::INFINITY,
    },
    CellPlacement {
        left: 50.0,
        width: 40.0,
        text_width: f64::INFINITY,
    },
];

/// The first cell wraps after 4 characters, and the second one holds 2 letters from right to left.
#[test]
fn a_selection_in_a_table_stays_in_the_columns() -> Result {
    let row = "| aaa aaaa | \u{5D0}\u{5D0} |\n| - | -: |";
    with_element(row, Some(&COLUMNS), |geometry| {
        let cells = areas(geometry, 1..10);
        let expected = [
            (15.0, 3.0, 40.0, 13.0),
            (10.0, 13.0, 30.0, 23.0),
            (85.0, 3.0, 90.0, 13.0),
        ];
        assert_eq!(cells, expected);
        assert_eq!(geometry.position_at(44.0, 6.0), before(4));
        assert_eq!(geometry.position_at(46.0, 6.0), after(11));
        assert_eq!(geometry.character_at(44.0, 16.0), Some(7..8));

        assert_eq!(geometry.line_beside(0, true), Some(1));
        assert_eq!(geometry.line_beside(1, true), None);
        assert_eq!(geometry.line_beside(2, false), None);
        let entered = [(true, 0.0), (false, 0.0), (true, 99.0)];
        let lines = entered.map(|(is_from_above, x)| geometry.line_entered(is_from_above, x));
        assert_eq!(lines, [Some(0), Some(1), Some(2)]);
        assert_eq!(geometry.position_on_line(1, 12.0), after(4));
    })
}

/// The first line ends with 9 spaces, and the edge of the column lies between two of them.
#[test]
fn a_point_at_the_edge_of_a_column_finds_the_end_of_a_line_before_a_break() -> Result {
    let column = CellPlacement {
        left: 10.0,
        width: 27.0,
        text_width: f64::INFINITY,
    };
    with_element(
        "| `a         `<br>b |\n| :-: |",
        Some(&[column]),
        |geometry| {
            assert_eq!(geometry.position_on_line(0, 37.0), before(10));
            assert_eq!(geometry.position_on_line(0, 30.0), after(2));
        },
    )
}

/// The cell is 6 characters wide, so its first line ends inside the formula.
#[test]
fn a_formula_that_wraps_in_a_cell_has_a_caret_only_at_its_ends() -> Result {
    with_element("| $aaa + aaa$ |\n| - |", Some(&COLUMNS[..1]), |geometry| {
        let found =
            [0, 1].map(|line| [0.0, 39.0, 60.0].map(|x| geometry.position_on_line(line, x).offset));
        assert_eq!(found, [[0, 11, 11], [11, 11, 11]]);
    })
}
