mod selection;

use super::{
    CollectionLayout, CollectionLayoutChange, ContentChange, Extent, HorizontalAlignment, Item,
    ItemSize, Margins, ScrollPosition, Section, Viewport,
};

const SPACE: f64 = 10.0;
const SCREEN: Viewport = Viewport {
    width: 400.0,
    height: 300.0,
    top_inset: 0.0,
    bottom_inset: 0.0,
    is_right_to_left: false,
};

fn item(id: u64) -> Item {
    Item {
        id,
        margins: Margins {
            top: SPACE,
            ..Margins::default()
        },
        estimated_height: 100.0,
    }
}

fn set_items(
    layout: &mut CollectionLayout,
    ids: impl IntoIterator<Item = u64>,
) -> CollectionLayoutChange {
    let items: Vec<Item> = ids.into_iter().map(item).collect();
    layout.set_sections([Section {
        items: &items,
        ..Section::default()
    }])
}

fn size(height: f64, content: ContentChange) -> ItemSize {
    ItemSize {
        height,
        content,
        extent: None,
    }
}

/// A scroll view that moves only as the layout says.
struct Screen {
    layout: CollectionLayout,
    offset: f64,
}

impl Screen {
    /// Shows items of 100 points at an offset.
    fn new(ids: impl IntoIterator<Item = u64>, offset: f64) -> Self {
        let mut layout = CollectionLayout::new();
        let _ = layout.set_viewport(SCREEN);
        let _ = set_items(&mut layout, ids);
        layout.scroll(offset);
        Self { layout, offset }
    }

    fn follow(&mut self, change: CollectionLayoutChange) {
        self.offset += change.offset_shift;
        assert_near(self.offset, self.layout.offset());
    }

    fn set_items(&mut self, ids: impl IntoIterator<Item = u64>) {
        let change = set_items(&mut self.layout, ids);
        self.follow(change);
    }

    fn set_height(&mut self, id: u64, height: f64, content: ContentChange) {
        let change = self.layout.set_size(id, size(height, content));
        self.follow(change);
    }

    fn set_viewport(&mut self, viewport: Viewport) {
        let change = self.layout.set_viewport(viewport);
        self.follow(change);
    }

    fn scroll(&mut self, offset: f64) {
        self.layout.scroll(offset);
        self.offset = offset;
    }

    /// Returns where the top of an item is on the screen.
    fn top(&self, id: u64) -> f64 {
        self.layout
            .place(id)
            .map_or(f64::NAN, |place| place.top - self.offset)
    }

    /// Returns how far the end of the content is below the bottom of the screen.
    fn rest_below(&self) -> f64 {
        self.layout.height() - self.offset - SCREEN.height
    }
}

#[track_caller]
fn assert_near(value: f64, expected: f64) {
    assert!((value - expected).abs() < 1e-6, "{value} is not {expected}");
}

#[test]
fn items_that_change_above_the_reader_do_not_move_the_text() {
    let mut screen = Screen::new(1..=9, 370.0);
    let top = screen.top(4);
    screen.set_height(1, 250.0, ContentChange::Scaled);
    screen.set_height(2, 0.0, ContentChange::Scaled);
    assert_near(screen.top(4), top);
    screen.set_items(20..=25);
    screen.set_items((30..=39).chain(1..=9));
    assert_near(screen.layout.height(), 19.0 * 110.0);
}

#[test]
fn older_items_above_and_new_ones_below_leave_the_reader_in_place() {
    let mut screen = Screen::new(5..=9, 0.0);
    let top = screen.top(5);
    screen.set_items(1..=9);
    assert_near(screen.top(5), top);
    assert_near(screen.offset, 4.0 * 110.0);
    screen.set_items(1..=20);
    assert_near(screen.top(5), top);
    screen.set_height(20, 900.0, ContentChange::Scaled);
    assert_near(screen.top(5), top);
}

#[test]
fn a_reader_at_the_end_follows_it_until_they_scroll_away() {
    let mut screen = Screen::new(1..=9, 9.0 * 110.0 - 300.0);
    screen.set_items(1..=10);
    assert_near(screen.rest_below(), 0.0);
    screen.set_height(10, 450.0, ContentChange::Moved(0.0));
    screen.set_height(2, 20.0, ContentChange::Moved(0.0));
    assert_near(screen.rest_below(), 0.0);
    screen.scroll(screen.offset - 2.0);
    let top = screen.top(9);
    screen.set_height(10, 800.0, ContentChange::Moved(0.0));
    assert_near(screen.top(9), top);
}

#[test]
fn the_reader_sees_the_text_move_with_the_edges_of_the_view() {
    let turned = Viewport {
        width: 200.0,
        height: 500.0,
        top_inset: 40.0,
        bottom_inset: 30.0,
        ..SCREEN
    };
    let distance_from = |offset| {
        let mut screen = Screen::new(1..=10, offset);
        let earlier = screen.layout.place_in_view();
        screen.set_viewport(turned);
        screen.layout.distance_moved_since(earlier)
    };
    let (top_inset, lower_edge) = (40.0, 170.0);
    let (middle, end) = (330.0, 800.0);
    assert_near(distance_from(middle), top_inset);
    assert_near(distance_from(end), lower_edge);
    let above_the_end = 20.0;
    assert_near(
        distance_from(end - above_the_end),
        lower_edge - above_the_end,
    );
}

#[test]
fn content_that_fits_moves_with_its_top() {
    let mut screen = Screen::new(1..=2, 0.0);
    let earlier = screen.layout.place_in_view();
    screen.set_viewport(Viewport {
        top_inset: 40.0,
        ..SCREEN
    });
    screen.set_height(1, 60.0, ContentChange::Scaled);
    assert_near(screen.layout.distance_moved_since(earlier), 40.0);
    screen.set_height(1, 400.0, ContentChange::Scaled);
    assert_near(screen.layout.distance_moved_since(earlier), 80.0);
}

#[test]
fn the_reader_has_seen_all_until_the_content_grows_past_the_view() {
    let mut screen = Screen::new(1..=2, 0.0);
    let has_shown_all = |screen: &Screen| screen.layout.place_in_view().has_shown_all;
    assert!(has_shown_all(&screen));
    screen.set_height(1, 400.0, ContentChange::Scaled);
    assert!(!has_shown_all(&screen));
    screen.set_height(1, 100.0, ContentChange::Scaled);
    assert!(screen.layout.place_in_view().shows_all);
    assert!(!has_shown_all(&screen));
    screen.scroll(0.0);
    assert!(has_shown_all(&screen));
}

#[test]
fn a_finger_at_the_end_keeps_the_text_in_place() {
    let mut screen = Screen::new(1..=9, 9.0 * 110.0 - 300.0);
    screen.layout.set_follows_end(false);
    let top = screen.top(9);
    screen.set_height(9, 700.0, ContentChange::Moved(0.0));
    assert_near(screen.top(9), top);
    screen.layout.set_follows_end(true);
    screen.set_items(1..=12);
    assert_near(screen.top(9), top);
}

#[test]
fn a_bounce_past_the_end_does_not_move_the_text() {
    let end = 9.0 * 110.0 - 300.0;
    let mut screen = Screen::new(1..=9, end);
    screen.layout.set_follows_end(false);
    screen.layout.scroll(end + 50.0);
    let change = screen
        .layout
        .set_size(9, size(200.0, ContentChange::Moved(0.0)));
    assert_near(change.offset_shift, 0.0);
    screen.layout.scroll(-50.0);
    let change = screen
        .layout
        .set_size(1, size(200.0, ContentChange::Moved(0.0)));
    assert_near(change.offset_shift, 0.0);

    let mut short = Screen::new([1], 0.0);
    short.layout.scroll(-20.0);
    short.set_height(1, 500.0, ContentChange::Moved(0.0));
    assert_near(short.rest_below(), 0.0);
}

#[test]
fn text_moves_inside_the_document_at_the_place() {
    let mut screen = Screen::new(1..=9, 260.0);
    let top = screen.top(3);
    screen.set_height(3, 400.0, ContentChange::Moved(120.0));
    assert_near(screen.top(3), top - 120.0);
    assert_near(screen.offset, 380.0);
}

#[test]
fn a_view_at_the_place_keeps_the_part_above_it() {
    let mut screen = Screen::new(1..=9, 260.0);
    assert_near(screen.top(3), -30.0);
    screen.set_height(3, 200.0, ContentChange::Scaled);
    assert_near(screen.top(3), -60.0);
    for height in [150.0, 333.0, 80.0, 100.0] {
        screen.set_height(3, height, ContentChange::Scaled);
    }
    assert_near(screen.top(3), -30.0);
}

#[test]
fn new_heights_of_every_item_leave_the_reader_at_the_same_line() {
    let mut screen = Screen::new(1..=9, 370.0);
    let top = screen.top(4);
    let heights = (1..=9_u32)
        .map(|id| {
            (
                u64::from(id),
                40.0 * f64::from(id),
                ContentChange::Moved(0.0),
            )
        })
        .collect::<Vec<_>>();
    let sizes = heights
        .iter()
        .map(|&(id, height, content)| (id, size(height, content)));
    let change = screen.layout.set_sizes(sizes);
    screen.follow(change);
    assert_near(screen.top(4), top);
    let mut one_by_one = Screen::new(1..=9, 370.0);
    for (id, height, content) in heights {
        one_by_one.set_height(id, height, content);
    }
    assert_near(one_by_one.offset, screen.offset);
    assert_near(one_by_one.layout.height(), screen.layout.height());
}

#[test]
fn the_reader_goes_on_below_an_item_that_goes_away() {
    let mut screen = Screen::new(1..=9, 260.0);
    screen.set_items([1, 2, 5, 6, 7, 8, 9]);
    assert_near(screen.top(5), 0.0);
    screen.set_items([1, 2]);
    assert_near(screen.offset, 0.0);
    screen.set_items([]);
    assert_near(screen.offset, 0.0);
}

#[test]
fn the_reader_stays_at_the_end_after_the_last_items_go_away() {
    for follows_end in [false, true] {
        let mut screen = Screen::new(1..=10, 550.0);
        screen.layout.set_follows_end(follows_end);
        screen.set_items(1..=4);
        assert_near(screen.offset, 140.0);
        screen.set_items(1..=7);
        assert_near(screen.offset, if follows_end { 470.0 } else { 140.0 });
    }
}

#[test]
fn a_content_that_is_shorter_for_a_moment_brings_the_reader_back() {
    let mut screen = Screen::new(1..=5, 200.0);
    let top = screen.top(2);
    screen.set_height(5, 0.0, ContentChange::Moved(0.0));
    assert_near(screen.offset, 150.0);
    screen.layout.set_follows_end(true);
    screen.layout.set_follows_end(false);
    screen.set_height(5, 100.0, ContentChange::Moved(0.0));
    assert_near(screen.top(2), top);
}

#[test]
fn a_reader_at_the_top_stays_there_when_items_get_their_first_heights() {
    let mut layout = CollectionLayout::new();
    let _ = layout.set_viewport(SCREEN);
    layout.set_follows_end(false);
    let items = [1, 2, 3].map(|id| Item {
        id,
        ..Item::default()
    });
    let _ = layout.set_sections([Section {
        items: &items,
        ..Section::default()
    }]);
    for id in 1..=3 {
        let _ = layout.set_size(id, size(400.0, ContentChange::Moved(0.0)));
    }
    assert_near(layout.offset(), 0.0);
}

#[test]
fn bars_and_the_keyboard_leave_the_reader_in_place() {
    let bars = Viewport {
        top_inset: 50.0,
        bottom_inset: 20.0,
        ..SCREEN
    };
    let mut screen = Screen::new(1..=9, 260.0);
    screen.set_viewport(bars);
    assert_near(screen.top(3), 20.0);
    let keyboard = Viewport {
        bottom_inset: 200.0,
        ..bars
    };
    screen.set_viewport(keyboard);
    assert_near(screen.top(3), 20.0);
    screen.scroll(9.0 * 110.0 + 200.0 - 300.0);
    screen.set_viewport(bars);
    assert_near(screen.rest_below(), -20.0);
}

#[test]
fn a_scroll_to_an_item_stops_at_the_ends() {
    let screen = Screen::new(1..=9, 0.0);
    let offset = |id, position| screen.layout.offset_of(id, position);
    assert_eq!(offset(5, ScrollPosition::Top), Some(440.0));
    assert_eq!(offset(5, ScrollPosition::Center), Some(345.0));
    assert_eq!(offset(5, ScrollPosition::Bottom), Some(250.0));
    assert_eq!(offset(1, ScrollPosition::Bottom), Some(0.0));
    assert_eq!(offset(9, ScrollPosition::Top), Some(690.0));
    assert_eq!(offset(10, ScrollPosition::Top), None);
}

#[test]
fn items_on_the_screen_get_their_layout_first() {
    let mut screen = Screen::new(1..=20, 0.0);
    screen.scroll(1_100.0);
    let mut order = Vec::new();
    while let Some(place) = screen.layout.next_item(500.0) {
        order.push(place.id);
        screen.layout.set_needs_layout(place.id, false);
    }
    assert_eq!(order, [11, 12, 13, 10, 14, 15, 9, 16, 17, 8, 18, 7, 6]);
    screen.scroll(1_000.0);
    screen.layout.set_needs_layout(9, true);
    screen.layout.set_needs_layout(14, true);
    let next = screen.layout.next_item(500.0).map(|place| place.id);
    assert_eq!(next, Some(9));
    let far: Vec<u64> = screen
        .layout
        .far_items(250.0)
        .map(|place| place.id)
        .collect();
    assert_eq!(far, [6, 16, 17, 18]);
}

#[test]
fn wrong_numbers_and_unknown_items_change_nothing() {
    let mut screen = Screen::new([1, 2, 2, 3, 1, 4, 5], 150.0);
    assert_eq!(screen.layout.len(), 5);
    let none = CollectionLayoutChange::default();
    for height in [f64::NAN, f64::INFINITY, -1.0] {
        let size = size(height, ContentChange::Scaled);
        assert_eq!(screen.layout.set_size(1, size), none);
    }
    let unknown = screen.layout.set_size(9, size(10.0, ContentChange::Scaled));
    assert_eq!(unknown, none);
    assert_eq!(set_items(&mut screen.layout, 1..=5), none);
    let items = [1, 2, 3, 4, 5].map(item);
    let nowhere = Item {
        id: 6,
        margins: Margins {
            top: f64::NAN,
            leading: -1.0,
            bottom: f64::INFINITY,
            trailing: f64::NAN,
        },
        estimated_height: f64::NAN,
    };
    let first = Section {
        id: 1,
        maximum_width: Some(f64::NAN),
        items: &items,
        ..Section::default()
    };
    let second = Section {
        id: 2,
        margins: nowhere.margins,
        items: &[nowhere, item(1)],
        ..first
    };
    let empty = Section {
        id: 3,
        margins: Margins {
            top: 50.0,
            ..Margins::default()
        },
        items: &[],
        ..first
    };
    let change = screen.layout.set_sections([first, second, empty, first]);
    assert_near(change.offset_shift, 0.0);
    assert_near(screen.layout.height(), 550.0);
    let ids: Vec<u64> = screen
        .layout
        .sections_in(0.0..f64::INFINITY)
        .map(|place| place.id)
        .collect();
    assert_eq!(ids, [1, 2]);
    let last = screen.layout.place(6).map(|place| place.width);
    assert_eq!(last, Some(400.0));
    screen.layout.scroll(f64::NAN);
    let nowhere = size(100.0, ContentChange::Moved(f64::NAN));
    let _ = screen.layout.set_size(2, nowhere);
    assert_near(screen.layout.offset(), 150.0);
    screen.set_viewport(Viewport {
        top_inset: f64::NAN,
        bottom_inset: -5.0,
        ..SCREEN
    });
    assert_near(screen.offset, 150.0);
}

/// A text with 12 points on both sides, in a section with 16 points between it and the view.
fn text(id: u64) -> Item {
    Item {
        id,
        margins: Margins {
            top: 8.0,
            leading: 12.0,
            bottom: 8.0,
            trailing: 12.0,
        },
        estimated_height: 20.0,
    }
}

const SIDES: Margins = Margins {
    top: 4.0,
    leading: 16.0,
    bottom: 4.0,
    trailing: 16.0,
};

fn reaching(height: f64, left: f64, right: f64) -> ItemSize {
    ItemSize {
        height,
        content: ContentChange::Moved(0.0),
        extent: Some(Extent { left, right }),
    }
}

/// Returns the left edge and the width of the box of a section.
fn sides(layout: &CollectionLayout, id: u64) -> Option<(f64, f64)> {
    layout
        .sections_in(f64::NEG_INFINITY..f64::INFINITY)
        .find(|place| place.id == id)
        .map(|place| (place.left, place.width))
}

#[test]
fn a_box_lies_around_its_items() {
    let photo = Item {
        id: 1,
        estimated_height: 180.0,
        ..Item::default()
    };
    let items = [photo, text(2)];
    let mut screen = Screen::new([], 0.0);
    let sections = [1, 2].map(|id| Section {
        id,
        margins: SIDES,
        items: if id == 1 { &items } else { &[] },
        ..Section::default()
    });
    let plain = Section {
        id: 3,
        items: &[item(3)],
        ..Section::default()
    };
    let _ = screen
        .layout
        .set_sections(sections.into_iter().chain([plain]));
    let boxes: Vec<_> = screen
        .layout
        .sections_in(0.0..300.0)
        .map(|place| (place.id, place.index, place.items, place.top, place.height))
        .collect();
    assert_eq!(
        boxes,
        [(1, 0, 0..2, 4.0, 216.0), (3, 1, 2..3, 224.0, 110.0)]
    );
    let places: Vec<_> = screen
        .layout
        .items_in(0.0..300.0)
        .map(|place| (place.section_id, place.left, place.top, place.width))
        .collect();
    assert_eq!(
        places,
        [
            (1, 16.0, 4.0, 368.0),
            (1, 28.0, 192.0, 344.0),
            (3, 0.0, 234.0, 400.0)
        ]
    );
    assert_near(screen.layout.height(), 334.0);
    for heights in [220.0..224.0, 50.0..50.0, 60.0..40.0] {
        assert_eq!(screen.layout.sections_in(heights.clone()).count(), 0);
        assert_eq!(screen.layout.items_in(heights).count(), 0);
    }
}

#[test]
fn a_box_lies_at_its_side_in_both_directions() {
    let boxes = |alignment, is_right_to_left| {
        let mut layout = CollectionLayout::new();
        let _ = layout.set_viewport(Viewport {
            is_right_to_left,
            ..SCREEN
        });
        let section = Section {
            margins: Margins {
                leading: 100.0,
                ..SIDES
            },
            maximum_width: Some(200.0),
            alignment,
            items: &[text(1)],
            ..Section::default()
        };
        let _ = layout.set_sections([section]);
        sides(&layout, 0)
    };
    assert_eq!(
        boxes(HorizontalAlignment::Leading, false),
        Some((100.0, 200.0))
    );
    assert_eq!(
        boxes(HorizontalAlignment::Center, false),
        Some((142.0, 200.0))
    );
    assert_eq!(
        boxes(HorizontalAlignment::Trailing, false),
        Some((184.0, 200.0))
    );
    assert_eq!(
        boxes(HorizontalAlignment::Leading, true),
        Some((100.0, 200.0))
    );
    assert_eq!(
        boxes(HorizontalAlignment::Center, true),
        Some((58.0, 200.0))
    );
    assert_eq!(
        boxes(HorizontalAlignment::Trailing, true),
        Some((16.0, 200.0))
    );
}

/// Returns a layout with one section at the trailing side that hugs some texts.
fn hugging(items: &[Item]) -> CollectionLayout {
    let mut layout = CollectionLayout::new();
    let _ = layout.set_viewport(SCREEN);
    let _ = layout.set_sections([Section {
        margins: SIDES,
        maximum_width: Some(300.0),
        alignment: HorizontalAlignment::Trailing,
        hugs_content: true,
        items,
        ..Section::default()
    }]);
    layout
}

#[test]
fn a_box_is_as_wide_as_its_widest_item() {
    let mut layout = hugging(&[text(1), text(2), text(3)]);
    assert_eq!(sides(&layout, 0), Some((84.0, 300.0)));
    let _ = layout.set_size(1, reaching(20.0, 0.0, 100.0));
    let _ = layout.set_size(2, reaching(20.0, 116.0, 276.0));
    assert_eq!(sides(&layout, 0), Some((84.0, 300.0)));
    let _ = layout.set_size(3, reaching(20.0, 118.0, 158.0));
    assert_eq!(sides(&layout, 0), Some((200.0, 184.0)));

    let left = |id| {
        let place = layout.place(id);
        place.map(|place| {
            (
                place.left,
                place.width,
                place.content_left,
                place.content_width,
            )
        })
    };
    assert_eq!(left(1), Some((212.0, 160.0, 212.0, 276.0)));
    assert_eq!(left(2), Some((212.0, 160.0, 96.0, 276.0)));
    assert_eq!(left(3), Some((212.0, 160.0, 154.0, 276.0)));
}

#[test]
fn an_extent_past_the_width_stops_at_its_edges() {
    let mut layout = hugging(&[text(1)]);
    let _ = layout.set_size(1, reaching(20.0, -5.0, 300.0));
    assert_eq!(sides(&layout, 0), Some((84.0, 300.0)));
    let _ = layout.set_size(1, reaching(20.0, 0.0, 50.0));
    assert_eq!(sides(&layout, 0), Some((310.0, 74.0)));
    for (left, right) in [(50.0, 0.0), (f64::NAN, 50.0), (0.0, f64::INFINITY)] {
        let _ = layout.set_size(1, reaching(20.0, left, right));
        assert_eq!(sides(&layout, 0), Some((84.0, 300.0)));
    }
}

/// Breaks words into lines, and returns the height of the text and the width of its longest line.
fn break_lines(words: &[f64], width: f64) -> (f64, f64) {
    let (mut lines, mut line, mut longest) = (1.0, 0.0, 0.0_f64);
    for word in words {
        if line > 0.0 && line + 5.0 + word > width {
            lines += 1.0;
            line = 0.0;
        }
        line += word + if line > 0.0 { 5.0 } else { 0.0 };
        longest = longest.max(line);
    }
    (20.0 * lines, longest)
}

/// Types a text letter by letter. A word that no longer fits goes to the next line, which can make
/// the longest line shorter for a while, and the box must not follow that.
#[test]
fn a_box_does_not_get_narrower_while_its_text_grows() {
    let mut layout = hugging(&[text(1)]);
    let mut words = Vec::new();
    let (mut earlier_line, mut earlier_width, mut shorter_lines) = (0.0, 0.0, 0);
    for letters in [3, 7, 12, 5, 9, 2, 11, 6, 12, 4, 8, 10, 3, 12, 12, 1] {
        words.push(0.0);
        for letter in 1..=letters {
            words.pop();
            words.push(9.0 * f64::from(letter));
            let (height, line) = break_lines(&words, 276.0);
            let _ = layout.set_size(1, reaching(height, 0.0, line));
            let width = sides(&layout, 0).map_or(0.0, |(_, width)| width);
            assert!(width >= earlier_width, "{width} after {earlier_width}");
            assert!(width >= line + 24.0, "{width} around {line}");
            shorter_lines += i32::from(line < earlier_line);
            (earlier_line, earlier_width) = (line, width);
        }
    }
    assert!(shorter_lines > 1, "{shorter_lines}");
}

#[test]
fn a_shorter_text_and_a_new_width_make_the_box_narrow_again() {
    let mut layout = hugging(&[text(1)]);
    let _ = layout.set_size(1, reaching(20.0, 0.0, 250.0));
    let _ = layout.set_size(1, reaching(20.0, 0.0, 240.0));
    assert_eq!(sides(&layout, 0), Some((120.0, 264.0)));
    let _ = layout.set_size(1, reaching(40.0, 0.0, 200.0));
    let _ = layout.set_size(1, reaching(40.0, 0.0, 210.0));
    assert_eq!(sides(&layout, 0), Some((120.0, 264.0)));
    let _ = layout.set_size(1, reaching(20.0, 0.0, 60.0));
    assert_eq!(sides(&layout, 0), Some((300.0, 84.0)));

    let _ = layout.set_size(1, reaching(40.0, 0.0, 50.0));
    layout.set_needs_layout(1, false);
    let keyboard = Viewport {
        bottom_inset: 200.0,
        ..SCREEN
    };
    let _ = layout.set_viewport(keyboard);
    assert_eq!(sides(&layout, 0), Some((300.0, 84.0)));
    assert_eq!(layout.next_item(0.0), None);
    let _ = layout.set_viewport(Viewport {
        width: 250.0,
        ..SCREEN
    });
    assert_eq!(sides(&layout, 0), Some((16.0, 218.0)));
    let next = layout.next_item(0.0);
    assert_eq!(next.map(|place| place.content_width), Some(194.0));
    let _ = layout.set_size(1, reaching(40.0, 0.0, 50.0));
    assert_eq!(sides(&layout, 0), Some((160.0, 74.0)));

    let _ = layout.set_size(1, reaching(40.0, 0.0, 150.0));
    let other_document = ItemSize {
        content: ContentChange::Scaled,
        ..reaching(60.0, 0.0, 50.0)
    };
    let _ = layout.set_size(1, other_document);
    assert_eq!(sides(&layout, 0), Some((160.0, 74.0)));
}

#[test]
fn an_item_keeps_its_size_in_another_section_of_the_same_width() {
    let mut layout = hugging(&[text(1), text(2)]);
    for id in [1, 2] {
        let _ = layout.set_size(id, reaching(50.0, 0.0, 100.0));
        layout.set_needs_layout(id, false);
    }
    let hugging = Section {
        id: 1,
        margins: SIDES,
        maximum_width: Some(300.0),
        hugs_content: true,
        items: &[text(1)],
        ..Section::default()
    };
    let plain = Section {
        id: 2,
        items: &[text(2)],
        ..Section::default()
    };
    let _ = layout.set_sections([hugging, plain]);
    assert_eq!(sides(&layout, 1), Some((16.0, 124.0)));
    let height = |id| layout.place(id).map(|place| place.height);
    assert_eq!((height(1), height(2)), (Some(50.0), Some(50.0)));
    assert_eq!(layout.next_item(1_000.0).map(|place| place.id), Some(2));
}

/// Puts items into sections of different looks. An item whose id divides by 3 starts one.
fn set_sections(
    layout: &mut CollectionLayout,
    ids: impl IntoIterator<Item = u64>,
) -> CollectionLayoutChange {
    let items: Vec<Item> = ids
        .into_iter()
        .map(|id| if id % 2 == 0 { text(id) } else { item(id) })
        .collect();
    let sections = items.chunk_by(|_, next| next.id % 3 != 0);
    layout.set_sections(sections.map(|items| Section {
        id: items[0].id,
        margins: SIDES,
        hugs_content: items.len() > 2,
        items,
        ..Section::default()
    }))
}

/// Checks that a layout has the places of one that got its items and their sizes at once.
fn assert_has_places_of_a_new_layout(layout: &CollectionLayout) {
    let places: Vec<_> = layout.items_in(f64::NEG_INFINITY..f64::INFINITY).collect();
    let mut new_layout = CollectionLayout::new();
    let _ = new_layout.set_viewport(SCREEN);
    let _ = set_sections(&mut new_layout, places.iter().map(|place| place.id));
    let heights = places.iter().map(|place| (place.id, place.height));
    let _ =
        new_layout.set_sizes(heights.map(|(id, height)| (id, size(height, ContentChange::Scaled))));
    assert_near(new_layout.height(), layout.height());
    for place in places {
        let expected = new_layout.place(place.id);
        let expected = expected.map(|place| (place.section_id, place.top, place.left));
        assert_eq!(Some((place.section_id, place.top, place.left)), expected);
    }
}

/// Changes a collection in many ways one after the other, where the item at the top of the screen
/// may move only when it changes itself.
#[test]
fn a_long_run_of_changes_keeps_the_text_at_the_place() {
    let mut state = 7_u64;
    let mut random = |count: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let number = u32::try_from(state >> 33).unwrap_or(0);
        number % u32::try_from(count).unwrap_or(1)
    };
    let mut ids: Vec<u64> = (1_000..1_040).collect();
    let mut screen = Screen::new([], 0.0);
    let _ = set_sections(&mut screen.layout, ids.iter().copied());
    screen.scroll(1_000.0);
    let mut next_id = 2_000;
    for step in 0..5_000 {
        if step % 100 == 0 {
            assert_has_places_of_a_new_layout(&screen.layout);
        }
        let visible = screen.layout.items_in(screen.offset..f64::INFINITY).next();
        let Some(shown) = visible else {
            panic!("no item is below {}", screen.offset);
        };
        let top = screen.top(shown.id);
        let is_free = screen.offset > 0.0 && screen.rest_below() > 1.0;
        let mut changed = None;
        match random(6) {
            0 | 1 => {
                let id = ids[index(random(ids.len()))];
                changed = Some(id);
                let height = f64::from(random(400));
                screen.set_height(id, height, ContentChange::Scaled);
            }
            2 => {
                ids.insert(index(random(ids.len() + 1)), next_id);
                next_id += 1;
                let change = set_sections(&mut screen.layout, ids.iter().copied());
                screen.follow(change);
            }
            3 if ids.len() > 20 => {
                changed = Some(ids.remove(index(random(ids.len()))));
                let change = set_sections(&mut screen.layout, ids.iter().copied());
                screen.follow(change);
            }
            4 => {
                let end = (screen.layout.height() - SCREEN.height).max(0.0);
                screen.scroll((f64::from(random(1_000)) / 1_000.0 * end).round());
                continue;
            }
            _ => screen.set_viewport(Viewport {
                bottom_inset: f64::from(random(150)),
                ..SCREEN
            }),
        }
        let stays = screen.offset > 0.0 && screen.rest_below() > 1.0;
        if is_free && stays && changed != Some(shown.id) {
            assert_near(screen.top(shown.id), top);
        }
    }
}

fn index(value: u32) -> usize {
    usize::try_from(value).unwrap_or(0)
}
