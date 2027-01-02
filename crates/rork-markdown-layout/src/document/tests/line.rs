//! The line that the reader reads on from at a new width.

use std::fmt::Write;

use super::next::SCREEN;
use super::{LINE_HEIGHT, Lines, Page, assert_near, height, selection_of};
use crate::document::{CodeViewKind, FragmentId, FragmentPlace, KeptFragments, VisibleAreaOptions};
use crate::fragment::{FragmentLines, LineStart};

const WIDE: f64 = 300.0;
const NARROW: f64 = 150.0;

/// A width at which other lines start than at the wide one.
const MIDDLE: f64 = 200.0;

/// Text of 13 lines at the wide width and of 26 at the narrow one.
const LINES: &str = "Words that fill lines. Words that fill lines. ";

/// A line of a document, by the offset where it starts.
#[derive(Clone, Copy, Debug)]
struct Line {
    fragment: FragmentId,
    text_start: u32,
}

impl Page {
    /// Shows paragraphs whose heights are all known.
    fn of_paragraphs(count: usize) -> Self {
        let paragraph = LINES.repeat(10);
        let text = (0..count).fold(String::new(), |mut text, _| {
            let _ = write!(text, "{paragraph}\n\n");
            text
        });
        let mut page = Self::drawn(&text);
        page.finish_every_job();
        page
    }

    fn fragments(&self) -> impl Iterator<Item = FragmentPlace<'_, Lines>> {
        self.layout.fragments(f64::NEG_INFINITY..f64::INFINITY)
    }

    /// Moves the anchor to a distance below the top of a fragment.
    fn scroll(&mut self, fragment: usize, distance: f64) {
        let place = self.fragments().nth(fragment);
        let top = place.map_or(f64::NAN, |place| place.top);
        self.show(top + distance);
    }

    /// Returns the first line that starts at the anchor or below it, with its distance.
    fn first_line(&self) -> (Line, f64) {
        let anchor = self.layout.anchor();
        let first = self.fragments().find_map(|place| {
            let mut lines = place.fragment.value.as_ref()?.line_starts();
            let line = lines.find(|line| place.top + line.top >= anchor)?;
            let found = Line {
                fragment: place.id,
                text_start: line.text_start,
            };
            Some((found, place.top + line.top - anchor))
        });
        let Some(first) = first else {
            panic!("no line starts below {anchor}");
        };
        first
    }

    /// Returns how far below the anchor the line with some text starts.
    fn distance_to(&self, line: Line) -> f64 {
        let place = self.fragments().find(|place| place.id == line.fragment);
        let top = place.and_then(|place| {
            let mut lines = place.fragment.value.as_ref()?.0.iter();
            let line = lines.rfind(|other| other.text_start <= line.text_start)?;
            Some(place.top + line.top)
        });
        let Some(top) = top else {
            panic!("{line:?} has no layout");
        };
        top - self.layout.anchor()
    }

    fn set_width_alone(&mut self, width: f64) {
        self.set_width(width, KeptFragments::None);
    }

    /// Lays out what a view shows at the anchor, as in the next frame.
    fn show_at_anchor(&mut self) {
        self.show(self.layout.anchor());
    }

    fn turn(&mut self, width: f64) {
        self.set_width_alone(width);
        self.show_at_anchor();
    }
}

#[test]
fn a_new_width_keeps_the_first_line_below_the_anchor() {
    for distance in [-4.0, 0.0, 5.0, 125.0] {
        let mut page = Page::of_paragraphs(3);
        page.scroll(1, distance);
        let (line, expected) = page.first_line();
        page.turn(NARROW);
        assert_near(page.distance_to(line), expected);
        page.finish_every_job();
        assert_near(page.distance_to(line), expected);
    }
}

#[test]
fn a_new_width_right_after_a_scroll_leaves_a_reader_at_the_start_of_a_list_there() {
    let item = format!("- {}\n", LINES.repeat(2));
    let mut page = Page::of(&item.repeat(200));
    page.show(page.layout.height() / 2.0);
    page.layout.did_draw();
    page.layout.set_visible_area(10.0, SCREEN);
    page.turn(NARROW);
    assert_near(page.layout.anchor(), 10.0);
}

#[test]
fn a_scroll_in_an_area_without_a_height_keeps_the_items_below_the_anchor() {
    let mut page = Page::of(&"- Item\n".repeat(400));
    page.show(page.layout.height() / 2.0);
    let first = page.fragments().next().map(|place| (place.id, place.top));
    let Some((first, top)) = first else {
        panic!("The list has no layout.");
    };
    page.layout.set_visible_area(top - 5.0, 0.0);
    let area = top - 5.0..top + SCREEN;
    let options = VisibleAreaOptions::default();
    let change = page.layout.layout_visible(area, options, &mut page.app);
    let shift = change.anchor_shift.unwrap_or(0.0);
    let moved = page
        .layout
        .fragment(first)
        .map_or(f64::NAN, |place| place.top);
    assert_near(moved - shift, top);
    assert_near(page.layout.anchor(), moved - 5.0);
}

#[test]
fn a_new_width_keeps_the_end_of_a_paragraph_below_its_last_line() {
    let mut page = Page::of_paragraphs(3);
    let height = page.blocks()[1].height;
    page.scroll(1, height - 7.0);
    let (next, expected) = page.first_line();
    page.turn(NARROW);
    assert_near(page.distance_to(next), expected);
}

#[test]
fn text_that_a_document_keeps_at_a_new_width_stays_until_its_new_layout_is_there() {
    let mut page = Page::of_paragraphs(3);
    page.scroll(1, 125.0);
    let (line, expected) = page.first_line();
    page.layout.set_selection(Some(selection_of(line.fragment)));
    let earlier = page.blocks()[1].height;
    page.set_width(NARROW, KeptFragments::SelectedOrLong);
    assert_near(page.blocks()[1].height, earlier);
    assert_near(page.distance_to(line), expected);
    page.finish_every_job();
    assert!(page.blocks()[1].height > earlier);
    assert_near(page.distance_to(line), expected);
}

#[test]
fn text_of_a_document_that_keeps_every_layout_stays_at_a_new_width_too() {
    for distance in [5.0, 125.0, 233.0] {
        let mut page = Page::of_paragraphs(3);
        page.scroll(1, distance);
        let anchor = page.layout.anchor();
        let (line, expected) = page.first_line();
        page.set_width(NARROW, KeptFragments::All);
        assert_near(page.layout.anchor(), anchor);
        page.finish_every_job();
        assert_near(page.distance_to(line), expected);
        page.set_width(WIDE, KeptFragments::All);
        page.finish_every_job();
        assert_near(page.layout.anchor(), anchor);
    }
}

#[test]
fn a_reader_keeps_their_line_while_the_anchor_is_in_the_paragraph_above() {
    let mut page = Page::of_paragraphs(3);
    page.set_width(NARROW, KeptFragments::All);
    page.finish_every_job();
    page.scroll(1, 1.0);
    let anchor = page.layout.anchor();
    let (line, expected) = page.first_line();
    page.set_width(WIDE, KeptFragments::All);
    page.finish_every_job();
    assert_near(page.distance_to(line), expected);
    let [above, ..] = page.blocks()[..] else {
        panic!("the document has no blocks");
    };
    assert!(page.layout.anchor() < above.top + above.height);
    page.set_width(NARROW, KeptFragments::All);
    page.finish_every_job();
    assert_near(page.distance_to(line), expected);
    assert_near(page.layout.anchor(), anchor);
}

#[test]
fn a_reader_does_not_follow_a_line_below_text_without_a_layout() {
    let text = format!("{LINES}\n\n- {}\n- Second item\n", LINES.repeat(3));
    let mut page = Page::of(&text);
    let list = page.blocks()[1];
    let end = list.top + list.height;
    page.show_area(end - 5.0..end);
    page.layout.did_draw();
    let [paragraph, list] = page.blocks()[..] else {
        panic!("the document has other blocks");
    };
    assert_eq!((paragraph.fragment_count, list.fragment_count), (0, 1));
    page.layout.set_visible_area(paragraph.height - 4.0, SCREEN);
    page.set_width(NARROW, KeptFragments::All);
    page.install(0, &height(60.0));
    let anchor = page.layout.anchor();
    assert!((0.0..60.0).contains(&anchor), "{anchor}");
    page.install(1, &height(40.0));
    assert_near(page.layout.anchor(), anchor);
}

#[test]
fn the_line_of_an_earlier_layout_does_not_move_text_that_gets_its_lines_back() {
    let mut page = Page::of_paragraphs(3);
    page.scroll(1, 125.0);
    page.layout.discard_lines();
    page.turn(NARROW);
    page.finish_every_job();
    page.scroll(1, 125.0);
    let anchor = page.layout.anchor();
    page.show(page.layout.height());
    page.layout.discard_lines();
    page.layout.set_visible_area(anchor, SCREEN);
    page.set_width(WIDE, KeptFragments::All);
    page.show_at_anchor();
    assert_near(page.layout.anchor(), anchor);
}

#[test]
fn a_small_scroll_of_text_without_lines_counts() {
    for kept in [KeptFragments::None, KeptFragments::All] {
        let mut page = Page::of_paragraphs(3);
        page.scroll(1, 125.0);
        let (line, expected) = page.first_line();
        page.layout.discard_lines();
        page.layout
            .set_visible_area(page.layout.anchor() + 0.75, SCREEN);
        page.set_width(NARROW, kept);
        page.show_at_anchor();
        page.finish_every_job();
        let distance = page.distance_to(line) - (expected - 0.75);
        assert!(distance.abs() <= 0.5, "{distance}");
    }
}

#[test]
fn an_estimated_paragraph_keeps_its_part_above_the_anchor() {
    for distance in [-4.0, 125.0] {
        let mut page = Page::of_paragraphs(3);
        page.scroll(1, distance);
        let earlier = page.blocks()[1].height;
        let (line, expected) = page.first_line();
        page.set_width_alone(NARROW);
        let estimated = page.blocks()[1];
        assert_eq!(estimated.fragment_count, 0);
        assert!(estimated.height > earlier);
        let scale = if distance > 0.0 {
            estimated.height / earlier
        } else {
            1.0
        };
        let moved = page.layout.anchor() - estimated.top;
        assert!((moved - distance * scale).abs() <= 0.5, "{moved}");
        page.show_at_anchor();
        assert_near(page.distance_to(line), expected);
    }
}

#[test]
fn a_reader_above_a_paragraph_follows_it_and_not_selected_text_below() {
    let mut page = Page::of_paragraphs(3);
    page.scroll(1, -4.0);
    let (line, expected) = page.first_line();
    let selected = page.fragments().nth(2).map(|place| selection_of(place.id));
    page.layout.set_selection(selected);
    page.set_width(230.0, KeptFragments::SelectedOrLong);
    assert_eq!(page.blocks()[2].fragment_count, 1);
    let estimate = page.blocks()[1].height;
    page.finish_every_job();
    assert!((page.blocks()[1].height - estimate).abs() > 1.0);
    assert_near(page.distance_to(line), expected);
}

#[test]
fn a_width_that_comes_back_brings_the_anchor_back() {
    for shows_middle in [true, false] {
        for distance in [-4.0, 5.0, 125.0, 233.0] {
            let mut page = Page::of_paragraphs(3);
            page.scroll(1, distance);
            let anchor = page.layout.anchor();
            page.set_width_alone(MIDDLE);
            if shows_middle {
                page.show_at_anchor();
            }
            page.turn(WIDE);
            page.finish_every_job();
            assert_near(page.layout.anchor(), anchor);
        }
    }
}

#[test]
fn many_new_widths_do_not_add_up_to_a_move() {
    let mut page = Page::new();
    page.app.line_height = 25.5;
    page.push(&format!("{}\n\n", LINES.repeat(10)).repeat(3));
    page.show(0.0);
    page.finish_every_job();
    page.layout.did_draw();
    page.scroll(1, 125.0);
    let anchor = page.layout.anchor();
    for _ in 0..10 {
        page.turn(NARROW);
        page.turn(WIDE);
        page.finish_every_job();
        let distance = page.layout.anchor() - anchor;
        assert!(distance.abs() <= 0.5, "{distance}");
    }
}

#[test]
fn a_scroll_between_two_new_widths_chooses_another_line() {
    let mut page = Page::of_paragraphs(3);
    page.scroll(1, 125.0);
    page.turn(NARROW);
    page.show(page.layout.anchor() + 20.0);
    let (line, expected) = page.first_line();
    page.turn(WIDE);
    assert_near(page.distance_to(line), expected);
}

#[test]
fn a_slow_scroll_chooses_another_line_too() {
    let mut page = Page::of_paragraphs(3);
    page.scroll(1, 125.0);
    page.turn(NARROW);
    for _ in 0..40 {
        page.show(page.layout.anchor() + 0.75);
        page.push(LINES);
    }
    let (line, expected) = page.first_line();
    page.turn(WIDE);
    assert!((page.distance_to(line) - expected).abs() <= 0.5);
}

#[test]
fn a_rounded_anchor_keeps_the_line() {
    let third = 1.0 / 3.0;
    for distance in [120.0 - 2.0 * third, 120.0 + third] {
        let mut page = Page::of_paragraphs(3);
        page.scroll(1, 120.0);
        let line = page.first_line().0;
        page.scroll(1, distance);
        page.set_width_alone(NARROW);
        page.show(page.layout.anchor() + third);
        assert!(page.distance_to(line).abs() < 1.0);
        page.show(page.layout.anchor() - third);
        page.turn(WIDE);
        assert!(page.distance_to(line).abs() < 1.0);
    }
}

#[test]
fn small_scrolls_between_several_new_widths_add_up() {
    let mut page = Page::of_paragraphs(3);
    page.scroll(1, 125.0);
    for width in [NARROW, MIDDLE].repeat(20) {
        page.turn(width);
        page.show(page.layout.anchor() + 0.75);
    }
    let (line, expected) = page.first_line();
    page.turn(WIDE);
    assert!((page.distance_to(line) - expected).abs() <= 0.5);
}

#[test]
fn an_anchor_that_a_list_moves_away_and_back_keeps_the_line() {
    let mut page = Page::of_paragraphs(3);
    page.scroll(1, 125.0);
    let anchor = page.layout.anchor();
    page.turn(MIDDLE);
    let moved = page.layout.anchor();
    page.layout.set_visible_area(moved + SCREEN, SCREEN);
    page.layout.set_visible_area(moved, SCREEN);
    page.turn(WIDE);
    page.finish_every_job();
    assert_near(page.layout.anchor(), anchor);
}

/// A list moves its offset for the new height of a row before it moves the rows below, and the
/// document can change in between.
#[test]
fn a_change_while_a_list_has_moved_the_anchor_away_keeps_the_line() {
    let mut page = Page::of_paragraphs(3);
    page.scroll(1, 125.0);
    let anchor = page.layout.anchor();
    page.turn(MIDDLE);
    let moved = page.layout.anchor();
    page.layout.set_visible_area(moved + SCREEN, SCREEN);
    page.push(LINES);
    page.layout.set_visible_area(moved, SCREEN);
    page.turn(WIDE);
    page.finish_every_job();
    assert_near(page.layout.anchor(), anchor);
}

/// The paragraph above the line gets its exact height while the anchor is away, and the line moves with it.
#[test]
fn a_new_height_above_while_a_list_has_moved_the_anchor_away_keeps_the_line() {
    let mut page = Page::of_paragraphs(4);
    page.scroll(2, 125.0);
    let anchor = page.layout.anchor();
    page.set_width_alone(MIDDLE);
    page.show_at_anchor();
    let estimated = page.layout.anchor();
    page.layout.set_visible_area(estimated + SCREEN, SCREEN);
    page.finish_every_job();
    let moved = page.layout.anchor() - SCREEN;
    assert!((moved - estimated).abs() > 1.0, "{moved}");
    page.layout.set_visible_area(moved, SCREEN);
    page.turn(WIDE);
    page.finish_every_job();
    assert_near(page.layout.anchor(), anchor);
}

#[test]
fn a_new_style_after_a_new_width_chooses_another_line() {
    let mut page = Page::of_paragraphs(3);
    page.scroll(1, 125.0);
    page.turn(NARROW);
    page.app.line_height = 2.0 * LINE_HEIGHT;
    page.change_style(KeptFragments::All, |style| style.body.line_height *= 2.0);
    page.finish_every_job();
    let (line, expected) = page.first_line();
    page.turn(WIDE);
    assert_near(page.distance_to(line), expected);
}

#[test]
fn a_view_that_takes_the_place_of_code_leaves_a_reader_above_it_in_place() {
    let mut page = Page::new();
    page.change_style(KeptFragments::All, |style| {
        style.padding.code.top = 40.0;
    });
    page.app.view = Some(CodeViewKind::WhenClosed);
    page.push("```\ncode\n```\n\nText\n");
    page.finish_every_job();
    page.layout.did_draw();
    page.show(10.0);
    page.turn(NARROW);
    page.finish_every_job();
    assert_near(page.layout.anchor(), 10.0);
    let block = page.blocks()[0].id;
    page.layout
        .set_view_heights(&[(block, 64.0)], &mut page.app);
    assert_near(page.layout.anchor(), 10.0);
}

#[test]
fn a_paragraph_above_the_line_can_take_its_new_height_later() {
    let mut page = Page::of_paragraphs(3);
    page.scroll(1, 1.0);
    let (line, expected) = page.first_line();
    let selected = page.fragments().next().map(|place| selection_of(place.id));
    page.layout.set_selection(selected);
    let height = page.blocks()[0].height;
    page.set_width(2.0 * WIDE, KeptFragments::SelectedOrLong);
    page.show_at_anchor();
    assert_near(page.distance_to(line), expected);
    assert!(page.layout.anchor() < height);
    page.finish_every_job();
    assert!(page.blocks()[0].height < height);
    assert_near(page.distance_to(line), expected);
}

#[test]
fn a_reader_near_the_end_keeps_their_line_while_the_text_above_keeps_its_height() {
    let mut page = Page::of_paragraphs(40);
    page.layout.keep_heights_off_screen();
    page.scroll(38, 125.0);
    let (line, expected) = page.first_line();
    page.turn(NARROW);
    page.finish_every_job();
    assert_near(page.distance_to(line), expected);
    let earlier = page.layout.anchor();
    page.layout.update_heights_off_screen(&mut page.app);
    page.finish_every_job();
    assert!(page.layout.anchor() > earlier + SCREEN);
    assert_near(page.distance_to(line), expected);
}

#[test]
fn an_anchor_that_leaves_the_document_comes_back() {
    let mut page = Page::of_paragraphs(3);
    page.turn(NARROW);
    page.scroll(0, 1.0);
    let anchor = page.layout.anchor();
    page.turn(WIDE);
    assert!(page.layout.anchor() < 0.0);
    page.turn(NARROW);
    assert_near(page.layout.anchor(), anchor);
}

#[test]
fn a_table_row_keeps_the_first_line_in_the_order_of_its_text() {
    let mut page = Page::new();
    page.app.row_lines = Some(|width| {
        let lines = if width > NARROW {
            [(0.0, 0), (20.0, 10), (0.0, 20), (0.0, 20)]
        } else {
            [(0.0, 0), (20.0, 5), (40.0, 10), (0.0, 20)]
        };
        Lines(
            lines
                .map(|(top, text_start)| LineStart { top, text_start })
                .into(),
        )
    });
    page.push("| a | b |\n|---|---|\n| a cell of two lines | d |\n| e | f |\n\nEnd\n");
    page.finish_every_job();
    page.layout.did_draw();
    page.scroll(1, 5.0);
    let (line, expected) = page.first_line();
    assert_eq!(line.text_start, 10);
    page.turn(NARROW);
    assert_near(page.distance_to(line), expected);
}

#[test]
fn an_element_without_lines_keeps_its_part_above_the_anchor() {
    let mut page = Page::new();
    page.app.has_lines = false;
    page.push(&format!("{}\n\nEnd\n", LINES.repeat(10)));
    page.show(0.0);
    page.finish_every_job();
    page.layout.did_draw();
    let height = page.blocks()[0].height;
    page.scroll(0, height / 4.0);
    page.turn(NARROW);
    let image = page.blocks()[0];
    assert!(image.height > height);
    assert!((page.layout.anchor() - image.top - image.height / 4.0).abs() <= 0.5);
}

#[test]
fn text_that_arrives_below_the_line_leaves_it_in_place() {
    let mut page = Page::drawn(&LINES.repeat(10));
    page.finish_every_job();
    page.scroll(0, 125.0);
    let (line, expected) = page.first_line();
    page.set_width_alone(NARROW);
    page.push(LINES);
    page.show_at_anchor();
    assert_near(page.distance_to(line), expected);
    page.push(LINES);
    page.finish_every_job();
    assert_near(page.distance_to(line), expected);
}

#[test]
fn text_that_arrives_after_the_last_line_leaves_a_reader_there_in_place() {
    let mut page = Page::drawn(&LINES.repeat(10));
    page.finish_every_job();
    let height = page.blocks()[0].height;
    page.scroll(0, height - 7.0);
    page.turn(NARROW);
    let anchor = page.layout.anchor();
    page.push(&LINES.repeat(10));
    page.finish_every_job();
    assert_near(page.layout.anchor(), anchor);
    let (line, expected) = page.first_line();
    page.turn(WIDE);
    assert_near(page.distance_to(line), expected);
}

#[test]
fn lines_in_the_wrong_order_and_at_wrong_places_only_misplace_the_text() {
    let wrong: [fn(f64) -> Lines; 4] = [
        |width| {
            let top = if width > NARROW { f64::MAX } else { f64::MIN };
            Lines(vec![line(top, 0), line(top, 4)])
        },
        |_| {
            Lines(
                [40, 20, 0]
                    .map(|start| line(f64::from(start), start))
                    .into(),
            )
        },
        |_| {
            Lines(vec![
                line(f64::NAN, 0),
                line(20.0, 4),
                line(f64::INFINITY, 4),
            ])
        },
        |width| {
            Lines(if width > NARROW {
                vec![line(20.0, u32::MAX)]
            } else {
                Vec::new()
            })
        },
    ];
    for lines in wrong {
        let mut page = Page::new();
        page.app.row_lines = Some(lines);
        page.push("| a | b |\n|---|---|\n| c | d |\n| e | f |\n\nEnd\n");
        page.finish_every_job();
        page.layout.did_draw();
        page.scroll(1, 5.0);
        for width in [NARROW, WIDE, NARROW] {
            page.turn(width);
            page.finish_every_job();
            let distance = page.layout.anchor() - page.blocks()[0].top;
            assert!(distance.abs() < 10.0 * LINE_HEIGHT, "{distance}");
        }
    }
}

const fn line(top: f64, text_start: u32) -> LineStart {
    LineStart { top, text_start }
}
