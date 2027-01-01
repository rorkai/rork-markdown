//! Rows whose bodies open below their titles and close again, and items that change their heights.

use super::super::{
    CollectionLayout, CollectionLayoutChange, CollectionPosition, CollectionUpdate, ContentChange,
    Extent, Item, ItemPosition, ItemSize, Section, Viewport,
};
use super::{SCREEN, assert_near, size};

const FRAME: f64 = 1.0 / 60.0;
const TITLE: f64 = 40.0;
const TEXT: f64 = 200.0;

/// The id of the body of a row, whose title and section have the id of the row.
fn body(row: u64) -> u64 {
    100 + row
}

/// A view with rows whose titles are 40 points high, and a text of 200 points below each.
struct Rows {
    layout: CollectionLayout,
    offset: f64,
    height: f64,
    /// The space above and below a body.
    margin: f64,
    count: u64,
}

impl Rows {
    fn new(count: u64, offset: f64) -> Self {
        let mut rows = Self {
            layout: CollectionLayout::new(),
            offset: 0.0,
            height: 150.0,
            margin: 0.0,
            count,
        };
        let _ = rows.layout.set_viewport(SCREEN);
        rows.update(&[], None, false);
        for row in 1..=count {
            let _ = rows
                .layout
                .set_size(200 + row, size(TEXT, ContentChange::Scaled));
        }
        rows.layout.scroll(offset);
        rows.offset = rows.layout.offset();
        rows
    }

    /// Shows the bodies of some rows.
    fn update(&mut self, open: &[u64], anchor: Option<u64>, is_animated: bool) {
        let item = |id, estimated_height| Item {
            id,
            estimated_height,
            ..Item::default()
        };
        let items: Vec<[Item; 2]> = (1..=self.count)
            .map(|row| {
                let mut body = item(body(row), self.height);
                body.margins.top = self.margin;
                body.margins.bottom = self.margin;
                [item(row, TITLE), body]
            })
            .collect();
        let texts: Vec<[Item; 1]> = (1..=self.count)
            .map(|row| [item(200 + row, TEXT)])
            .collect();
        let sections = (1..=self.count).zip(&items).zip(&texts);
        let sections = sections.flat_map(|((row, items), text)| {
            let shown = if open.contains(&row) { 2 } else { 1 };
            [(row, &items[..shown]), (200 + row, &text[..])]
        });
        let sections = sections.map(|(id, items)| Section {
            id,
            items,
            ..Section::default()
        });
        let update = CollectionUpdate {
            anchor,
            is_animated,
            ..CollectionUpdate::default()
        };
        let change = self.layout.update_sections(sections, update);
        self.follow(change);
    }

    /// Gives an item another height that the items below follow.
    fn set_height(&mut self, id: u64, height: f64) {
        self.set_height_around(id, height, None);
    }

    /// Gives an item another height that changes what lies below the reader's place.
    fn change_below(&mut self, id: u64, height: f64) {
        let update = CollectionUpdate {
            is_animated: true,
            ..CollectionUpdate::default()
        };
        let size = size(height, ContentChange::Moved(0.0));
        let change = self.layout.update_sizes([(id, size)], update);
        self.follow(change);
    }

    fn set_height_around(&mut self, id: u64, height: f64, anchor: Option<u64>) {
        let update = CollectionUpdate {
            anchor,
            is_animated: true,
            ..CollectionUpdate::default()
        };
        let size = size(height, ContentChange::Scaled);
        let change = self.layout.update_sizes([(id, size)], update);
        self.follow(change);
    }

    fn follow(&mut self, change: CollectionLayoutChange) {
        self.offset += change.offset_shift;
        assert_near(self.offset, self.layout.offset());
    }

    fn show_frame(&mut self) {
        let change = self.layout.advance_animation(FRAME);
        self.follow(change);
    }

    /// Shows frames until nothing opens or closes, and returns where an item was in the view in each.
    fn rest(&mut self, id: u64) -> Vec<f64> {
        let mut tops = vec![self.top(id)];
        while self.layout.is_animating() {
            self.show_frame();
            tops.push(self.top(id));
            assert!(tops.len() < 100, "The rows never come to rest.");
        }
        tops
    }

    /// Returns where an item starts in the view.
    fn top(&self, id: u64) -> f64 {
        let place = self.layout.place(id);
        place.map_or(f64::NAN, |place| place.top - self.offset)
    }

    fn shown_height(&self, id: u64) -> Option<f64> {
        self.layout.place(id).map(|place| place.shown_height)
    }
}

/// Asserts that something goes one way, and never far from one frame to the next.
pub(super) fn assert_moves_evenly(tops: &[f64], distance: f64) {
    let moves: Vec<f64> = tops.windows(2).map(|tops| tops[1] - tops[0]).collect();
    assert_near(tops[tops.len() - 1] - tops[0], distance);
    for (index, step) in moves.iter().enumerate() {
        assert!(step * distance >= 0.0, "{index}: {step}");
        let earlier = index.checked_sub(1).map_or(0.0, |index| moves[index]);
        let change = (step - earlier).abs();
        assert!(change <= 0.08 * distance.abs() + 0.3, "{index}: {change}");
    }
}

#[test]
fn a_body_opens_below_its_title_and_closes_again() {
    let mut rows = Rows::new(4, 200.0);
    let title = rows.top(2);
    rows.update(&[2], Some(2), true);
    assert_eq!(rows.shown_height(body(2)), Some(0.0));
    let tops = rows.rest(202);
    assert_moves_evenly(&tops, 150.0);
    assert!((20..40).contains(&tops.len()), "{}", tops.len());
    assert_near(rows.top(2), title);
    assert_eq!(rows.shown_height(body(2)), Some(150.0));

    rows.update(&[], Some(2), true);
    assert_eq!(rows.shown_height(body(2)), Some(150.0));
    assert_eq!(rows.layout.closed_items(), [] as [u64; 0]);
    let tops = rows.rest(202);
    assert_moves_evenly(&tops, -150.0);
    assert_near(rows.top(2), title);
    assert_eq!(rows.shown_height(body(2)), None);
    assert_eq!(rows.layout.closed_items(), [body(2)]);
    rows.show_frame();
    assert_eq!(rows.layout.closed_items(), [] as [u64; 0]);
}

#[test]
fn a_row_can_turn_around_on_its_way() {
    let mut rows = Rows::new(4, 100.0);
    rows.update(&[2], Some(2), true);
    let mut tops = vec![rows.top(202)];
    for frame in 0..16 {
        if frame == 8 {
            rows.update(&[], Some(2), true);
        }
        rows.show_frame();
        tops.push(rows.top(202));
    }
    let moves: Vec<f64> = tops.windows(2).map(|tops| tops[1] - tops[0]).collect();
    assert!(moves[7] > 5.0 && moves[15] < -1.0, "{moves:?}");
    for (index, pair) in moves.windows(2).enumerate() {
        assert!((pair[1] - pair[0]).abs() < 15.0, "{index}: {pair:?}");
    }
    rows.update(&[2], Some(2), true);
    let tops = rows.rest(202);
    assert!(tops[1] < tops[0], "{tops:?} after {moves:?}");
    assert_eq!(rows.shown_height(body(2)), Some(150.0));
    assert_eq!(rows.layout.closed_items(), [] as [u64; 0]);
}

#[test]
fn a_late_frame_delays_a_row() {
    let [late, punctual] = [0.5, 1.0 / 30.0].map(|seconds| {
        let mut rows = Rows::new(4, 100.0);
        rows.update(&[2], Some(2), true);
        let _ = rows.layout.advance_animation(seconds);
        rows.shown_height(body(2))
    });
    assert_eq!(late, punctual);
    assert!(late < Some(50.0));
}

#[test]
fn other_items_in_a_section_come_and_go_at_once() {
    let mut layout = CollectionLayout::new();
    let _ = layout.set_viewport(SCREEN);
    for id in [1, 2] {
        let item = Item {
            id,
            estimated_height: TEXT,
            ..Item::default()
        };
        let section = Section {
            id: 1,
            items: &[item],
            ..Section::default()
        };
        let update = CollectionUpdate {
            is_animated: true,
            ..CollectionUpdate::default()
        };
        let _ = layout.update_sections([section], update);
        assert!(!layout.is_animating());
        assert_near(layout.height(), TEXT);
    }
}

#[test]
fn a_long_body_opens_and_closes_as_fast_as_the_screen_shows() {
    let mut rows = Rows::new(4, 200.0);
    rows.height = 6_000.0;
    let space = SCREEN.height - rows.top(2) - TITLE;
    for (open, distance) in [(&[2_u64][..], space), (&[], -space)] {
        rows.update(open, Some(2), true);
        let mut edges = vec![rows.top(2) + TITLE + rows.shown_height(body(2)).unwrap_or(0.0)];
        edges[0] = edges[0].min(SCREEN.height);
        while rows.layout.is_animating() {
            rows.show_frame();
            let shown = rows.shown_height(body(2)).unwrap_or(0.0);
            edges.push((rows.top(2) + TITLE + shown).min(SCREEN.height));
        }
        assert_moves_evenly(&edges, distance);
        assert!((20..40).contains(&edges.len()), "{}", edges.len());
    }
}

#[test]
fn a_row_without_an_anchor_leaves_the_text_of_the_reader() {
    let mut rows = Rows::new(4, 500.0);
    let text = rows.top(203);
    rows.update(&[1], None, true);
    for top in rows.rest(203) {
        assert_near(top, text);
    }
    assert_eq!(rows.shown_height(body(1)), Some(150.0));
    rows.update(&[], None, true);
    for top in rows.rest(203) {
        assert_near(top, text);
    }
}

#[test]
fn the_last_item_can_stay_for_a_reader_at_the_end() {
    let mut rows = Rows::new(4, f64::INFINITY);
    let _ = rows
        .layout
        .set_size(204, size(100.0, ContentChange::Scaled));
    rows.layout.scroll(10_000.0);
    rows.offset = rows.layout.offset();
    let (text, title) = (rows.top(204), rows.top(4));
    assert_near(rows.layout.distance_to_end(rows.offset).height, 0.0);
    rows.update(&[4], Some(204), true);
    while rows.layout.is_animating() {
        rows.show_frame();
        assert_near(rows.top(204), text);
        assert_near(rows.layout.distance_to_end(rows.offset).height, 0.0);
    }
    assert_near(rows.top(4), title - 150.0);
}

#[test]
fn a_row_that_opens_at_the_end_tells_how_far_the_end_goes() {
    let mut rows = Rows::new(4, f64::INFINITY);
    rows.layout.scroll(10_000.0);
    rows.offset = rows.layout.offset();
    rows.update(&[4], Some(4), true);
    while rows.layout.is_animating() {
        assert_near(rows.layout.distance_to_end(rows.offset).height, 150.0);
        rows.show_frame();
    }
    assert_near(rows.layout.distance_to_end(rows.offset).height, 150.0);
    rows.update(&[], Some(4), true);
    while rows.layout.is_animating() {
        assert_near(rows.layout.distance_to_end(rows.offset).height, 0.0);
        rows.show_frame();
    }
}

#[test]
fn a_body_that_closes_at_the_end_takes_the_content_down_with_it() {
    let mut rows = Rows::new(4, 0.0);
    rows.update(&[4], None, false);
    rows.layout.scroll(10_000.0);
    rows.offset = rows.layout.offset();
    rows.update(&[], Some(4), true);
    let tops = rows.rest(4);
    assert_moves_evenly(&tops, 150.0);
}

#[test]
fn a_body_that_closes_around_the_reader_ends_at_its_title() {
    for depth in [0.0, 30.0, 700.0, 900.0, 960.0, 990.0] {
        let mut rows = Rows::new(4, 0.0);
        rows.height = 1_000.0;
        rows.margin = 20.0;
        rows.update(&[2], None, false);
        let place = rows.layout.place(body(2)).map_or(0.0, |place| place.top);
        rows.layout.scroll(place + depth);
        rows.offset = rows.layout.offset();
        let text = rows.top(202).min(SCREEN.height);
        rows.update(&[], None, true);
        let tops = rows.rest(202);
        assert_near(tops[0], text);
        assert_moves_evenly(&tops, TITLE - text);
        assert_near(rows.top(2), 0.0);
    }
}

#[test]
fn a_long_body_that_closes_around_the_reader_goes_evenly_to_its_title() {
    let inset = 100.0;
    let mut rows = Rows::new(4, 0.0);
    rows.height = 6_000.0;
    rows.margin = 12.0;
    let change = rows.layout.set_viewport(Viewport {
        top_inset: inset,
        ..SCREEN
    });
    rows.follow(change);
    rows.update(&[1], None, false);
    rows.layout.scroll(400.0);
    rows.offset = rows.layout.offset();
    let title = rows.top(1);
    rows.update(&[], None, true);
    assert_near(rows.top(1), title);
    while rows.layout.is_animating() {
        rows.show_frame();
        let left = (inset - rows.top(1)) / (inset - title);
        let end = inset + TITLE;
        assert_near(rows.top(201), end + (SCREEN.height - end) * left);
        assert!((0.0..=1.0).contains(&left), "{left}");
    }
    assert_near(rows.top(1), inset);
}

#[test]
fn a_body_that_is_closed_first_leaves_the_reader_in_the_other_one() {
    let mut rows = Rows::new(6, 0.0);
    rows.height = 400.0;
    rows.update(&[1, 2], None, false);
    rows.layout.scroll(TITLE + 380.0);
    rows.offset = rows.layout.offset();
    rows.update(&[1], None, true);
    for _ in 0..10 {
        rows.show_frame();
    }
    rows.update(&[], None, true);
    let is_closed = (0..60).any(|_| {
        rows.show_frame();
        rows.layout.closed_items() == [body(2)]
    });
    assert!(is_closed);
    assert!(rows.layout.is_animating());
    let _ = rows.rest(1);
    assert_near(rows.top(1), 0.0);
}

#[test]
fn only_the_items_in_the_view_open_and_close_over_some_frames() {
    for (offset, anchor) in [(500.0, 3), (440.0, 4)] {
        let mut rows = Rows::new(6, offset);
        let title = rows.top(anchor);
        rows.update(&[1, 2, 3, 4, 5], Some(anchor), true);
        let is_moving = |row: &u64| rows.shown_height(body(*row)) < Some(150.0);
        assert_eq!((1..=5).filter(is_moving).collect::<Vec<_>>(), [3]);
        assert_near(rows.top(anchor), title);
        for top in rows.rest(anchor) {
            assert_near(top, title);
        }
        rows.update(&[], Some(anchor), true);
        let is_there = |row: &u64| rows.shown_height(body(*row)).is_some();
        assert_eq!((1..=5).filter(is_there).collect::<Vec<_>>(), [3]);
        assert_near(rows.top(anchor), title);
    }
}

#[test]
fn every_body_opens_over_some_frames_in_a_list_that_fits_into_the_view() {
    let mut rows = Rows::new(3, 0.0);
    let _ = rows.layout.set_viewport(Viewport {
        height: 2_000.0,
        ..SCREEN
    });
    rows.update(&[1, 2], Some(3), true);
    for row in [1, 2] {
        assert_eq!(rows.shown_height(body(row)), Some(0.0));
    }
}

#[test]
fn a_body_opens_over_some_frames_below_one_that_closes_around_the_reader() {
    let mut rows = Rows::new(6, 0.0);
    rows.height = 1_000.0;
    rows.update(&[1], None, false);
    rows.layout.scroll(900.0);
    rows.offset = rows.layout.offset();
    rows.height = 100.0;
    rows.update(&[2], None, true);
    assert_eq!(rows.shown_height(body(2)), Some(0.0));
    let _ = rows.rest(1);
    assert_near(rows.top(1), 0.0);
}

#[test]
fn a_title_whose_body_opens_off_the_screen_does_not_stay_in_later_updates() {
    let title = SCREEN.height - 10.0;
    let mut rows = Rows::new(6, 2.0 * (TITLE + TEXT) - title);
    assert_near(rows.top(3), title);
    rows.update(&[3], Some(3), true);
    assert!(!rows.layout.is_animating());
    rows.update(&[2, 3], None, false);
    assert_near(rows.top(3), title + 150.0);
}

#[test]
fn a_body_that_opens_again_around_the_reader_goes_on_from_where_it_is() {
    let mut rows = Rows::new(4, 0.0);
    rows.height = 6_000.0;
    rows.update(&[1], None, false);
    rows.layout.scroll(700.0);
    rows.offset = rows.layout.offset();
    rows.update(&[], None, true);
    for _ in 0..8 {
        rows.show_frame();
    }
    let (title, end) = (rows.top(1), rows.top(201));
    assert!(title < -100.0 && end < 200.0, "{title} {end}");
    rows.update(&[1], None, true);
    assert_near(rows.top(1), title);
    assert_near(rows.top(201), end);
    let mut earlier = end;
    while rows.layout.is_animating() {
        rows.show_frame();
        assert_near(rows.top(1), title);
        let next = rows.top(201).min(SCREEN.height);
        assert!((next - earlier).abs() < 40.0, "{next} after {earlier}");
        earlier = next;
    }
}

#[test]
fn a_body_that_closes_before_it_is_open_takes_the_reader_along() {
    for (frames, depth) in [(1, 0.0), (8, 60.0)] {
        let mut rows = Rows::new(4, 0.0);
        rows.height = 400.0;
        rows.margin = 10.0;
        rows.update(&[1], None, true);
        for _ in 0..frames {
            rows.show_frame();
        }
        rows.layout.scroll(TITLE + depth);
        rows.offset = rows.layout.offset();
        let (title, end) = (rows.top(1), rows.top(201));
        rows.update(&[], None, true);
        assert_near(rows.top(1), title);
        assert_near(rows.top(201), end);
        let mut earlier = end;
        while rows.layout.is_animating() {
            rows.show_frame();
            let next = rows.top(201);
            assert!((next - earlier).abs() < 25.0, "{next} after {earlier}");
            assert!(next > -1e-6, "{next}");
            earlier = next;
        }
        assert_near(rows.top(1), 0.0);
    }
}

#[test]
fn a_scroll_lets_go_of_a_title_that_leaves_the_view() {
    let mut rows = Rows::new(6, 0.0);
    rows.update(&[1], Some(1), true);
    rows.show_frame();
    rows.layout.scroll(80.0);
    rows.offset = rows.layout.offset();
    let text = rows.top(201);
    assert!(rows.top(1) + TITLE < 0.0 && text < 0.0);
    while rows.layout.is_animating() {
        rows.show_frame();
        assert_near(rows.top(201), text);
    }
}

#[test]
fn a_body_without_a_known_height_opens_once_it_has_one() {
    let mut rows = Rows::new(4, 200.0);
    rows.height = 0.0;
    rows.update(&[2], None, true);
    let _ = rows.layout.advance_animation(0.0);
    let change = rows
        .layout
        .set_size(body(2), size(150.0, ContentChange::Scaled));
    rows.follow(change);
    assert_eq!(rows.shown_height(body(2)), Some(0.0));
    let tops = rows.rest(202);
    assert_moves_evenly(&tops, rows.top(2) + TITLE + 150.0 - tops[0]);
}

#[test]
fn a_section_gets_narrow_again_without_the_body_that_closed() {
    let mut layout = CollectionLayout::new();
    let _ = layout.set_viewport(SCREEN);
    let [title, body] = [1, 2].map(|id| Item {
        id,
        ..Item::default()
    });
    let show = |layout: &mut CollectionLayout, items: &[Item]| {
        let section = Section {
            id: 1,
            hugs_content: true,
            items,
            ..Section::default()
        };
        let update = CollectionUpdate {
            anchor: Some(1),
            is_animated: true,
            ..CollectionUpdate::default()
        };
        let _ = layout.update_sections([section], update);
    };
    let set_width = |layout: &mut CollectionLayout, id, right| {
        let size = ItemSize {
            extent: Some(Extent { left: 0.0, right }),
            ..size(40.0, ContentChange::Scaled)
        };
        let _ = layout.set_size(id, size);
    };
    show(&mut layout, &[title]);
    set_width(&mut layout, 1, 80.0);
    show(&mut layout, &[title, body]);
    set_width(&mut layout, 2, 300.0);
    show(&mut layout, &[title]);
    while layout.is_animating() {
        let _ = layout.advance_animation(FRAME);
    }
    let widths = layout.sections_in(0.0..100.0).map(|place| place.width);
    assert_eq!(widths.collect::<Vec<_>>(), [80.0]);
}

#[test]
fn an_open_body_grows_while_its_row_moves() {
    let mut rows = Rows::new(4, 100.0);
    rows.height = 40.0;
    rows.update(&[2], Some(2), true);
    let title = rows.top(2);
    for height in [60.0, 80.0, 100.0] {
        rows.show_frame();
        let grown = size(height, ContentChange::Moved(0.0));
        let change = rows.layout.set_size(body(2), grown);
        rows.follow(change);
    }
    let _ = rows.rest(202);
    assert_near(rows.top(2), title);
    assert_eq!(rows.shown_height(body(2)), Some(100.0));

    let place = rows.layout.place(body(2)).map_or(0.0, |place| place.top);
    rows.layout.scroll(place + 50.0);
    rows.offset = rows.layout.offset();
    let change = rows
        .layout
        .set_size(body(2), size(400.0, ContentChange::Moved(0.0)));
    rows.follow(change);
    assert_near(rows.top(body(2)), -50.0);
}

#[test]
fn a_row_moves_on_in_a_view_of_another_size() {
    let mut rows = Rows::new(4, 100.0);
    rows.update(&[2], Some(2), true);
    for _ in 0..8 {
        rows.show_frame();
    }
    let title = rows.top(2);
    let viewport = super::Viewport {
        height: 200.0,
        ..SCREEN
    };
    let change = rows.layout.set_viewport(viewport);
    rows.follow(change);
    let _ = rows.rest(202);
    assert_near(rows.top(2), title);
    assert_eq!(rows.shown_height(body(2)), Some(150.0));
}

#[test]
fn a_selection_loses_the_body_that_closes() {
    let mut rows = Rows::new(4, 100.0);
    rows.update(&[2], None, false);
    let at = |item, position| CollectionPosition { item, position };
    let start = at(2, ItemPosition::Start);
    let _ = rows
        .layout
        .select(start, at(body(2), ItemPosition::End), |_, _| None);
    rows.update(&[], Some(2), true);
    let ends = rows
        .layout
        .selection()
        .map(|selection| (selection.start, selection.end));
    assert_eq!(ends, Some((start, at(2, ItemPosition::End))));

    rows.update(&[2], None, false);
    let _ = rows
        .layout
        .select(start, at(202, ItemPosition::End), |_, _| None);
    rows.update(&[], Some(2), true);
    let selected = rows.layout.selected_items().map(|(place, _)| place.id);
    assert_eq!(selected.collect::<Vec<_>>(), [2, 202]);
    assert_eq!(rows.layout.selection_in(body(2)), None);
}

#[test]
fn an_update_without_an_animation_leaves_the_rows_that_move() {
    let mut rows = Rows::new(8, 0.0);
    rows.height = 50.0;
    for row in 1..=8 {
        let text = size(20.0, ContentChange::Scaled);
        let _ = rows.layout.set_size(200 + row, text);
    }
    rows.layout.scroll(100.0);
    rows.offset = rows.layout.offset();
    rows.update(&[3, 5], Some(4), true);
    rows.rest(4);
    let title = rows.top(4);
    rows.update(&[4, 5], Some(4), true);
    rows.show_frame();
    rows.show_frame();
    let shown = |rows: &Rows| [3, 4, 5, 6].map(|row| rows.shown_height(body(row)));
    let [closing, opening, ..] = shown(&rows);
    assert!(closing < Some(50.0) && opening > Some(0.0));
    rows.update(&[4, 6], None, false);
    assert_eq!(shown(&rows), [closing, opening, None, Some(50.0)]);
    for top in rows.rest(4) {
        assert_near(top, title);
    }
    assert_eq!(shown(&rows), [None, Some(50.0), None, Some(50.0)]);
}

#[test]
fn a_row_that_closes_is_open_at_once_after_an_update_without_an_animation() {
    let mut rows = Rows::new(4, 100.0);
    rows.update(&[2], Some(2), true);
    rows.rest(2);
    rows.update(&[], Some(2), true);
    rows.show_frame();
    rows.show_frame();
    rows.update(&[2], None, false);
    assert!(!rows.layout.is_animating());
    assert_eq!(rows.shown_height(body(2)), Some(150.0));
    assert_eq!(
        rows.layout.advance_animation(FRAME),
        CollectionLayoutChange::default()
    );
}

#[test]
fn the_items_below_follow_one_that_changes_its_height() {
    let mut rows = Rows::new(4, 200.0);
    rows.update(&[2], None, false);
    let title = rows.top(2);
    for (height, distance) in [(200.0, 50.0), (0.0, -200.0), (150.0, 150.0)] {
        let shown = rows.shown_height(body(2)).unwrap_or_default();
        rows.set_height(body(2), height);
        assert_eq!(rows.shown_height(body(2)), Some(shown));
        let tops = rows.rest(202);
        assert_moves_evenly(&tops, distance);
        assert!((15..40).contains(&tops.len()), "{}", tops.len());
        assert_near(rows.top(2), title);
        assert_eq!(rows.shown_height(body(2)), Some(height));
    }
}

#[test]
fn an_item_changes_its_height_again_on_its_way() {
    let mut rows = Rows::new(4, 200.0);
    rows.update(&[2], None, false);
    let mut step = 0.0;
    for height in [170.0, 190.0, 210.0] {
        let top = rows.top(202);
        rows.set_height(body(2), height);
        assert_near(rows.top(202), top);
        rows.show_frame();
        assert!(rows.top(202) - top > step, "{height}");
        for _ in 0..3 {
            let top = rows.top(202);
            rows.show_frame();
            step = rows.top(202) - top;
        }
    }
    rows.set_height(body(2), 130.0);
    let _ = rows.rest(202);
    assert_near(rows.top(202), rows.top(2) + TITLE + 130.0);
}

#[test]
fn an_item_that_stops_on_its_way_starts_slowly_again() {
    let mut rows = Rows::new(4, 200.0);
    rows.update(&[2], None, false);
    let mut steps = [0.0; 2];
    for step in &mut steps {
        let top = rows.top(202);
        let shown = top - rows.top(2) - TITLE;
        rows.set_height(body(2), shown + 50.0);
        rows.show_frame();
        *step = rows.top(202) - top;
        rows.set_height(body(2), shown + *step);
        rows.show_frame();
        assert_near(rows.top(202) - top, *step);
        assert!(!rows.layout.is_animating());
    }
    assert!(steps[0] > 0.0);
    assert_near(steps[0], steps[1]);
}

#[test]
fn an_item_that_gets_lower_at_once_ends_the_motion_of_an_earlier_change() {
    let mut rows = Rows::new(4, 200.0);
    rows.update(&[2], None, false);
    rows.set_height(body(2), 200.0);
    rows.show_frame();
    for height in [50.0, 120.0, 600.0] {
        rows.set_height(body(2), 900.0);
        rows.show_frame();
        let change = rows
            .layout
            .set_size(body(2), size(height, ContentChange::Scaled));
        rows.follow(change);
        assert_eq!(rows.shown_height(body(2)), Some(height));
        assert_near(rows.top(202), rows.top(2) + TITLE + height);
    }
}

#[test]
fn a_text_that_grows_leaves_the_motion_of_an_earlier_change_as_it_is() {
    for height in [100.0, 170.0] {
        let mut rows = Rows::new(4, 200.0);
        rows.update(&[2], None, false);
        rows.set_height(body(2), height);
        for _ in 0..8 {
            rows.show_frame();
        }
        let top = rows.top(202);
        let change = rows
            .layout
            .set_size(body(2), size(height + 20.0, ContentChange::Moved(0.0)));
        rows.follow(change);
        assert_near(rows.top(202), top + 20.0);
        let _ = rows.rest(2);
        assert_near(rows.top(202), rows.top(2) + TITLE + height + 20.0);
    }
}

#[test]
fn a_text_that_grows_past_the_screen_takes_the_next_row_there_at_once() {
    let mut rows = Rows::new(4, 200.0);
    rows.update(&[2], None, false);
    rows.set_height(body(2), 190.0);
    let change = rows
        .layout
        .set_size(body(2), size(900.0, ContentChange::Moved(0.0)));
    rows.follow(change);
    assert_near(rows.top(202), rows.top(2) + TITLE + 900.0);
}

#[test]
fn a_reader_in_an_item_that_gets_higher_keeps_their_place_in_it() {
    let mut rows = Rows::new(4, 100.0);
    let top = rows.top(201);
    let below = rows.top(2);
    rows.change_below(201, 1_000.0);
    assert_near(rows.top(2), below);
    let end = rows.layout.distance_to_end(rows.offset).height;
    while rows.layout.is_animating() {
        assert_near(rows.top(201), top);
        assert_near(rows.layout.distance_to_end(rows.offset).height, end);
        rows.show_frame();
    }
    assert_near(rows.top(2), top + 1_000.0);
}

#[test]
fn a_reader_in_an_item_that_gets_much_lower_ends_below_it() {
    let mut rows = Rows::new(4, 0.0);
    rows.change_below(201, 1_000.0);
    let _ = rows.rest(2);
    rows.layout.scroll(TITLE + 600.0);
    rows.offset = rows.layout.offset();
    rows.change_below(201, 200.0);
    let mut latest = rows.top(2);
    for top in rows.rest(2) {
        assert!(top <= latest + 0.001 && top >= 0.0, "{top} after {latest}");
        latest = top;
    }
    assert_near(rows.top(2), 0.0);
    assert!(!rows.layout.is_animating());
}

#[test]
fn a_reader_in_an_item_that_gets_much_lower_at_once_is_below_it() {
    let mut rows = Rows::new(4, 0.0);
    rows.change_below(201, 1_000.0);
    let _ = rows.rest(2);
    rows.layout.scroll(TITLE + 600.0);
    rows.offset = rows.layout.offset();
    let change = rows
        .layout
        .set_size(201, size(200.0, ContentChange::Moved(0.0)));
    rows.follow(change);
    assert_near(rows.top(2), 0.0);
}

#[test]
fn a_large_change_above_an_item_that_stays_ends_without_a_jump() {
    let mut rows = Rows::new(4, f64::INFINITY);
    rows.layout.scroll(10_000.0);
    rows.offset = rows.layout.offset();
    let title = rows.top(4);
    rows.set_height_around(4, 2_000.0, Some(204));
    let tops = rows.rest(4);
    assert!(tops.len() < 45, "{}", tops.len());
    assert_moves_evenly(&tops, title - 1_960.0 - tops[0]);
}

#[test]
fn a_scroll_shows_more_of_an_item_that_gets_higher() {
    let mut rows = Rows::new(4, 200.0);
    rows.update(&[2], None, false);
    rows.change_below(body(2), 2_000.0);
    for _ in 0..3 {
        rows.show_frame();
    }
    rows.layout.scroll(rows.offset + 60.0);
    rows.offset = rows.layout.offset();
    let tops = rows.rest(202);
    let last = tops.iter().rfind(|&&top| top < SCREEN.height);
    assert!(last > Some(&(SCREEN.height - 20.0)), "{last:?}");
}

#[test]
fn an_item_that_gets_higher_again_stays_in_place_of_the_next_one() {
    let mut rows = Rows::new(6, 0.0);
    rows.change_below(201, 500.0);
    let _ = rows.rest(2);
    rows.layout.scroll(TITLE + 350.0);
    rows.offset = rows.layout.offset();
    let next = rows.top(2);
    rows.set_height_around(201, 80.0, Some(2));
    for _ in 0..4 {
        rows.show_frame();
        assert_near(rows.top(2), next);
    }
    let top = rows.top(201);
    rows.set_height_around(201, 700.0, Some(201));
    for shown in rows.rest(201) {
        assert_near(shown, top);
    }
}

#[test]
fn an_item_that_came_with_a_size_does_not_stay_in_an_update_of_the_sections() {
    let mut rows = Rows::new(6, 0.0);
    let text = rows.top(1);
    rows.set_height_around(2, 200.0, Some(2));
    rows.show_frame();
    rows.update(&[1], None, true);
    for top in rows.rest(1) {
        assert_near(top, text);
    }

    let mut rows = Rows::new(6, TITLE + 80.0);
    rows.height = 100.0;
    rows.update(&[1], None, false);
    rows.layout.scroll(TITLE + 50.0);
    rows.offset = rows.layout.offset();
    rows.set_height_around(body(1), 150.0, Some(body(1)));
    let _ = rows.rest(1);
    rows.set_height_around(body(1), 160.0, Some(body(1)));
    rows.update(&[], None, true);
    let _ = rows.rest(1);
    assert_near(rows.top(1), 0.0);
}

#[test]
fn an_item_that_gets_lower_and_closes_does_so_over_some_frames() {
    let mut rows = Rows::new(4, 200.0);
    rows.update(&[2], None, false);
    rows.set_height(body(2), 0.0);
    rows.update(&[], Some(2), true);
    let tops = rows.rest(202);
    assert!(tops.len() > 10, "{}", tops.len());
    assert!(tops[0] > rows.top(2) + TITLE + 100.0);
    assert_near(rows.top(202), rows.top(2) + TITLE);
}

#[test]
fn a_large_change_takes_as_long_as_the_screen_shows() {
    let mut rows = Rows::new(4, 200.0);
    rows.update(&[2], None, false);
    for (height, distance) in [(5_000.0, 70.0), (150.0, -70.0)] {
        let start = rows.top(202).min(SCREEN.height);
        rows.set_height(body(2), height);
        let tops = rows.rest(202);
        let tops: Vec<f64> = tops.iter().map(|top| top.min(SCREEN.height)).collect();
        assert_near(tops[0], start);
        assert_moves_evenly(&tops, distance);
    }
}

#[test]
fn a_reader_below_an_item_that_changes_its_height_keeps_their_text() {
    let mut rows = Rows::new(4, 0.0);
    rows.update(&[1], None, false);
    rows.layout.scroll(300.0);
    rows.offset = rows.layout.offset();
    let text = rows.top(201);
    rows.set_height(body(1), 400.0);
    for top in rows.rest(201) {
        assert_near(top, text);
    }
}

#[test]
fn the_last_item_can_stay_below_one_that_changes_its_height() {
    let mut rows = Rows::new(4, f64::INFINITY);
    rows.layout.scroll(10_000.0);
    rows.offset = rows.layout.offset();
    let (title, last) = (rows.top(4), rows.top(204));
    rows.set_height_around(4, 100.0, Some(204));
    assert_near(rows.layout.distance_to_end(rows.offset).height, 0.0);
    for top in rows.rest(204) {
        assert_near(top, last);
    }
    assert_near(rows.top(4), title - 60.0);
    let update = CollectionUpdate {
        anchor: Some(204),
        is_animated: false,
        ..CollectionUpdate::default()
    };
    let higher = size(130.0, ContentChange::Scaled);
    let change = rows.layout.update_sizes([(4, higher)], update);
    rows.follow(change);
    assert_near(rows.top(204), last);
    assert!(!rows.layout.is_animating());
    let change = rows
        .layout
        .set_size(4, size(150.0, ContentChange::Moved(0.0)));
    rows.follow(change);
    assert_near(rows.top(204), last + 20.0);
}

#[test]
fn a_text_that_grows_above_the_last_item_moves_only_what_is_below_it() {
    let mut rows = Rows::new(4, f64::INFINITY);
    rows.layout.scroll(10_000.0);
    rows.offset = rows.layout.offset();
    rows.set_height_around(203, 260.0, Some(204));
    for _ in 0..5 {
        rows.show_frame();
    }
    let (above, last) = (rows.top(203), rows.top(204));
    let change = rows
        .layout
        .set_size(4, size(TITLE + 20.0, ContentChange::Moved(0.0)));
    rows.follow(change);
    assert_near(rows.top(203), above);
    assert_near(rows.top(204), last + 20.0);
    assert_near(rows.layout.distance_to_end(rows.offset).height, 20.0);
    for top in rows.rest(204) {
        assert_near(top, last + 20.0);
    }
}

#[test]
fn an_item_does_not_stay_after_a_change_that_ends_at_once() {
    let mut rows = Rows::new(6, 300.0);
    let title = rows.top(3);
    for (height, anchor, top) in [(220.0, Some(3), title), (230.0, None, title + 10.0)] {
        let update = CollectionUpdate {
            anchor,
            is_animated: false,
            ..CollectionUpdate::default()
        };
        let size = size(height, ContentChange::Moved(0.0));
        let change = rows.layout.update_sizes([(202, size)], update);
        rows.follow(change);
        assert_near(rows.top(3), top);
    }
}

#[test]
fn an_item_that_changes_its_height_leaves_the_title_of_a_row_that_opens() {
    let mut rows = Rows::new(6, 300.0);
    let title = rows.top(3);
    rows.update(&[3], Some(3), true);
    rows.show_frame();
    rows.set_height_around(2, 90.0, Some(206));
    for top in rows.rest(3) {
        assert_near(top, title);
    }
}

#[test]
fn a_text_that_grows_leaves_the_title_of_a_row_that_opens() {
    let mut rows = Rows::new(6, 300.0);
    let title = rows.top(3);
    rows.update(&[3], Some(3), true);
    for lines in 1..=5 {
        let height = TEXT + 20.0 * f64::from(lines);
        let change = rows
            .layout
            .set_size(202, size(height, ContentChange::Moved(0.0)));
        rows.follow(change);
        assert_near(rows.top(3), title);
        rows.show_frame();
    }
    for top in rows.rest(3) {
        assert_near(top, title);
    }
}

#[test]
fn the_end_counts_the_height_that_comes() {
    let mut rows = Rows::new(4, f64::INFINITY);
    rows.layout.scroll(10_000.0);
    rows.offset = rows.layout.offset();
    rows.set_height(4, 100.0);
    assert!(rows.layout.is_animating());
    assert_near(rows.layout.distance_to_end(rows.offset).height, 60.0);
    while rows.layout.is_animating() {
        assert_near(rows.layout.distance_to_end(rows.offset).height, 60.0);
        rows.show_frame();
    }
    assert_near(rows.layout.distance_to_end(rows.offset).height, 60.0);
}
