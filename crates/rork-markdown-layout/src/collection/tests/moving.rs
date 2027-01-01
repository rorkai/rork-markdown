//! Rows that come, go and change their places over some frames.

use std::collections::HashMap;

use super::super::{
    CollectionLayout, CollectionLayoutChange, CollectionUpdate, ContentChange, Extent,
    HorizontalAlignment, Item, ItemSize, Margins, Section,
};
use super::opening::assert_moves_evenly;
use super::{SCREEN, assert_near, size};

const FRAME: f64 = 1.0 / 120.0;

/// The space above and below each section.
const SPACE: f64 = 8.0;

/// A view with sections of items, whose heights follow from their ids. An id from 5,000 on is its own
/// height.
struct List {
    layout: CollectionLayout,
    offset: f64,
}

/// The id of a section with the ids of its items.
type Row = (u64, Vec<u64>);

fn height_of(id: u64) -> f64 {
    let height = if id < 5_000 { 40 + id * 37 % 80 } else { id };
    f64::from(u32::try_from(height).unwrap_or(0))
}

/// Returns sections of one item each, with the same ids as the items.
fn rows(ids: impl IntoIterator<Item = u64>) -> Vec<Row> {
    ids.into_iter().map(|id| (id, vec![id])).collect()
}

impl List {
    fn new(rows: &[Row], offset: f64) -> Self {
        let mut list = Self {
            layout: CollectionLayout::new(),
            offset: 0.0,
        };
        let _ = list.layout.set_viewport(SCREEN);
        list.update_with(rows, CollectionUpdate::default());
        list.scroll(offset);
        list
    }

    fn update_with(&mut self, rows: &[Row], update: CollectionUpdate) {
        let items: Vec<Vec<Item>> = rows
            .iter()
            .map(|(_, ids)| {
                let item = |&id| Item {
                    id,
                    estimated_height: height_of(id),
                    ..Item::default()
                };
                ids.iter().map(item).collect()
            })
            .collect();
        let sections = rows.iter().zip(&items).map(|((id, _), items)| Section {
            id: *id,
            margins: Margins {
                top: SPACE,
                bottom: SPACE,
                ..Margins::default()
            },
            items,
            ..Section::default()
        });
        let change = self.layout.update_sections(sections, update);
        self.follow(change);
        let ids = rows.iter().flat_map(|(_, ids)| ids);
        let sizes = ids.map(|&id| (id, size(height_of(id), ContentChange::Moved(0.0))));
        let change = self.layout.set_sizes(sizes);
        self.follow(change);
    }

    /// Shows other rows over some frames.
    fn show(&mut self, rows: &[Row]) {
        let update = CollectionUpdate {
            is_animated: true,
            ..CollectionUpdate::default()
        };
        self.update_with(rows, update);
    }

    fn follow(&mut self, change: CollectionLayoutChange) {
        self.offset += change.offset_shift;
        assert_near(self.offset, self.layout.offset());
    }

    fn scroll(&mut self, offset: f64) {
        self.layout.scroll(offset);
        self.offset = self.layout.offset();
    }

    fn show_frame(&mut self) {
        let change = self.layout.advance_animation(FRAME);
        self.follow(change);
    }

    /// Returns where an item shows in the view.
    fn top(&self, id: u64) -> f64 {
        let place = self.layout.place(id);
        place.map_or(f64::NAN, |place| {
            place.top + place.translation_y - self.offset
        })
    }

    /// Returns where the items in the view show.
    fn tops(&self) -> HashMap<u64, f64> {
        let view = self.offset..self.offset + SCREEN.height;
        self.layout
            .items_in(view.clone())
            .filter(|place| {
                let top = place.top + place.translation_y;
                place.shown_height > 0.0
                    && top < view.end - 1.0
                    && top + place.shown_height > view.start + 1.0
            })
            .map(|place| (place.id, self.top(place.id)))
            .collect()
    }

    /// Returns where the edges of the boxes show that are in the view.
    fn edges(&self) -> HashMap<(u64, bool), f64> {
        let view = self.offset..self.offset + SCREEN.height;
        self.layout
            .sections_in(view)
            .filter(|place| place.height > 0.01)
            .flat_map(|place| {
                let top = place.top - self.offset;
                [
                    ((place.id, false), top),
                    ((place.id, true), top + place.height),
                ]
            })
            .filter(|(_, edge)| (1.0..SCREEN.height - 1.0).contains(edge))
            .collect()
    }

    /// Shows frames until nothing moves, and returns where some items showed in each.
    fn rest<const COUNT: usize>(&mut self, ids: [u64; COUNT]) -> [Vec<f64>; COUNT] {
        let mut tops = ids.map(|id| vec![self.top(id)]);
        let mut count = 0;
        while self.layout.is_animating() {
            self.show_frame();
            for (tops, id) in tops.iter_mut().zip(ids) {
                tops.push(self.top(id));
            }
            count += 1;
            assert!(count < 200, "The rows never come to rest.");
        }
        tops
    }
}

fn assert_goes(tops: &[f64], from: f64, to: f64) {
    assert_near(tops[0], from);
    assert_moves_evenly(tops, to - from);
}

#[test]
fn a_new_row_opens_between_the_others() {
    let mut list = List::new(&rows([1, 2, 3, 4, 5, 6]), 0.0);
    let (second, third) = (list.top(2), list.top(3));
    list.show(&rows([1, 2, 7, 3, 4, 5, 6]));
    assert!(
        list.layout
            .place(7)
            .is_some_and(|place| place.opacity <= 0.0)
    );
    let [second_tops, third_tops] = list.rest([2, 3]);
    assert!(second_tops.iter().all(|top| (top - second).abs() < 0.001));
    assert_goes(&third_tops, third, third + height_of(7) + 2.0 * SPACE);
    assert!(
        list.layout
            .place(7)
            .is_some_and(|place| place.opacity >= 1.0)
    );
}

#[test]
fn a_row_that_goes_closes_between_the_others() {
    let mut list = List::new(&rows([1, 2, 3, 4, 5, 6]), 0.0);
    let (first, third) = (list.top(1), list.top(3));
    list.show(&rows([1, 3, 4, 5, 6]));
    let mut opacities = Vec::new();
    while let Some(place) = list.layout.place(2) {
        opacities.push(place.opacity);
        list.show_frame();
        assert_near(list.top(1), first);
    }
    assert!(opacities.is_sorted_by(|one, next| one >= next));
    assert_near(opacities[0], 1.0);
    let _ = list.rest([]);
    assert_near(list.top(3), third - height_of(2) - 2.0 * SPACE);
    assert_eq!(list.layout.sections_in(0.0..1e6).count(), 5);
}

#[test]
fn two_rows_change_their_places() {
    let mut list = List::new(&rows([1, 2, 3, 4, 5]), 0.0);
    let earlier = [1, 2, 3].map(|id| list.top(id));
    list.show(&rows([3, 2, 1, 4, 5]));
    let tops = list.rest([1, 2, 3]);
    assert_near(list.offset, 0.0);
    let difference = height_of(3) - height_of(1);
    let places = [earlier[2] + difference, earlier[1] + difference, earlier[0]];
    for ((tops, from), to) in tops.iter().zip(earlier).zip(places) {
        assert_goes(tops, from, to);
    }
}

#[test]
fn a_reader_stays_with_the_closest_row_when_their_own_one_moves() {
    for (order, stays) in [
        ([1, 2, 4, 5, 6, 3, 7, 8], 4),
        ([1, 2, 4, 3, 5, 6, 7, 8], 5),
        ([3, 1, 2, 4, 5, 6, 7, 8], 4),
        ([1, 2, 3, 6, 5, 4, 7, 8], 3),
    ] {
        let mut list = List::new(&rows(1..=8), 0.0);
        let offset = list.top(3) + 20.0;
        list.scroll(offset);
        let top = list.top(stays);
        list.show(&rows(order));
        let [tops] = list.rest([stays]);
        assert!(
            tops.iter().all(|now| (now - top).abs() < 0.001),
            "{order:?}: {tops:?}"
        );
    }
}

#[test]
fn the_rows_on_the_screen_stay_there_in_the_reverse_order() {
    for offset in [0.0, 5_000.0, 1e6] {
        let mut list = List::new(&rows(1..=200), offset);
        let mut earlier: Vec<u64> = list.tops().into_keys().collect();
        earlier.sort_unstable();
        list.show(&rows((1..=200).rev()));
        let _ = list.rest([]);
        let now = list.tops();
        let left = earlier.iter().filter(|id| now.contains_key(id)).count();
        assert!(left + 1 >= earlier.len(), "{offset}: {earlier:?}, {now:?}");
    }
}

#[test]
fn a_reader_who_follows_the_end_stays_there_in_the_reverse_order() {
    let mut list = List::new(&rows(1..=200), 1e6);
    let (top, offset) = (list.top(198), list.offset);
    let update = CollectionUpdate {
        is_animated: true,
        follows_end: true,
        ..CollectionUpdate::default()
    };
    list.update_with(&rows((1..=200).rev()), update);
    assert_near(list.top(198), top);
    let _ = list.rest([]);
    assert_near(list.offset, offset);
}

#[test]
fn a_row_from_far_away_comes_in_from_the_edge() {
    let mut list = List::new(&rows(1..=40), 1_000.0);
    let stays = *list
        .tops()
        .iter()
        .min_by(|a, b| a.1.total_cmp(b.1))
        .unwrap_or((&0, &0.0))
        .0;
    let order: Vec<u64> = (1..40).collect();
    let (above, below) = order.split_at(usize::try_from(stays).unwrap_or(0) + 1);
    let top = list.top(stays);
    list.show(&rows(
        above
            .iter()
            .copied()
            .chain([40])
            .chain(below.iter().copied()),
    ));
    assert_near(list.top(40), SCREEN.height);
    let [stays_tops, tops] = list.rest([stays, 40]);
    assert!(stays_tops.iter().all(|now| (now - top).abs() < 0.001));
    let place = tops[tops.len() - 1];
    assert!((0.0..SCREEN.height).contains(&place));
    assert_goes(&tops, SCREEN.height, place);
}

#[test]
fn a_change_goes_on_from_what_shows_in_the_middle_of_another_one() {
    let orders: [&[u64]; 5] = [
        &[1, 2, 3, 4, 5, 6],
        &[3, 2, 1, 7, 4, 5, 6],
        &[1, 7, 3, 4, 5, 6],
        &[7, 1, 8, 2, 3, 4, 5, 6],
        &[6, 5, 4, 3, 2, 1],
    ];
    let mut list = List::new(&rows(orders[0].iter().copied()), 0.0);
    for order in orders.iter().cycle().skip(1).take(24) {
        let (tops, edges) = (list.tops(), list.edges());
        list.show(&rows(order.iter().copied()));
        for (id, top) in tops {
            assert_near(list.top(id), top);
        }
        let now = list.edges();
        for (edge, earlier) in edges {
            assert_near(now.get(&edge).copied().unwrap_or(f64::NAN), earlier);
        }
        let mut steps: HashMap<u64, f64> = HashMap::new();
        for _ in 0..10 {
            let earlier = list.tops();
            list.show_frame();
            let now = list.tops();
            for (id, top) in earlier {
                let Some(step) = now.get(&id).map(|now| now - top) else {
                    steps.remove(&id);
                    continue;
                };
                if let Some(last) = steps.insert(id, step) {
                    assert!((step - last).abs() < 12.0, "{id}: {last}, {step}");
                }
            }
        }
    }
    let _ = list.rest([]);
    let mut other = List::new(&rows([6, 5, 4, 3, 2, 1]), 0.0);
    other.show(&rows(orders[24 % 5].iter().copied()));
    let _ = other.rest([]);
    for id in orders[24 % 5] {
        let place = |list: &List| list.layout.place(*id).map(|place| place.top);
        assert_eq!(place(&list), place(&other));
    }
}

#[test]
fn the_rows_go_on_to_their_places_while_the_reader_scrolls() {
    let mut list = List::new(&rows(1..=20), 400.0);
    list.show(&rows((1..=4).chain([9, 5, 6, 7, 8]).chain(10..=20)));
    for _ in 0..60 {
        let earlier = list.tops();
        let offset = list.offset;
        list.scroll(offset + 3.0);
        for (id, top) in earlier {
            assert_near(list.top(id), top - 3.0);
        }
        list.show_frame();
    }
    assert!(!list.layout.is_animating());
}

#[test]
fn a_row_moves_to_another_section_and_the_boxes_follow() {
    let mut list = List::new(&[(1, vec![1, 2]), (2, vec![3]), (3, vec![4])], 0.0);
    let (tops, edges) = (list.tops(), list.edges());
    list.show(&[(1, vec![1]), (2, vec![3, 2]), (3, vec![4])]);
    for (id, top) in tops {
        assert_near(list.top(id), top);
    }
    assert_eq!(edges.len(), list.edges().len());
    for (edge, now) in list.edges() {
        assert_near(now, edges[&edge]);
    }
    let _ = list.rest([]);
    for place in list.layout.sections_in(0.0..1e6) {
        let items: f64 = place
            .items
            .filter_map(|index| list.layout.items_in(0.0..1e6).nth(index))
            .map(|item| item.height)
            .sum();
        assert_near(place.height, items);
    }
}

#[test]
fn other_rows_come_at_once_when_none_is_left() {
    let mut list = List::new(&rows(1..=8), 300.0);
    list.show(&rows(11..=18));
    assert!(!list.layout.is_animating());
    assert_eq!(list.layout.len(), 8);
}

#[test]
fn an_update_without_an_animation_lets_the_rows_go_on() {
    let mut list = List::new(&rows(1..=5), 0.0);
    list.show(&rows([3, 2, 1, 4, 5]));
    for _ in 0..4 {
        list.show_frame();
    }
    let (tops, edges) = (list.tops(), list.edges());
    list.update_with(&rows([3, 2, 1, 4, 5]), CollectionUpdate::default());
    assert_goes_on(&list, &tops, &edges);
    assert!(list.layout.is_animating());
    let _ = list.rest([]);
    assert_near(list.top(3), SPACE);
}

#[test]
fn a_section_that_loses_its_items_shows_each_of_them_once() {
    let mut list = List::new(&rows(1..=4), 0.0);
    let second = list.top(2);
    list.show(&[(1, vec![]), (2, vec![2]), (3, vec![3]), (4, vec![4])]);
    assert_eq!(list.layout.len(), 4);
    assert_near(list.top(2), second);
    while list.layout.is_animating() {
        assert_eq!(list.layout.closed_items(), []);
        list.show_frame();
    }
    assert_eq!(list.layout.closed_items(), [1]);
    assert_near(list.top(2), SPACE);
}

#[test]
fn a_row_without_a_known_height_closes_on_its_way() {
    let mut layout = CollectionLayout::new();
    let _ = layout.set_viewport(SCREEN);
    let items = [1, 2, 3].map(|id| Item {
        id,
        estimated_height: 60.0,
        ..Item::default()
    });
    let mut show = |order: &[usize]| {
        let sections = order.iter().map(|&index| Section {
            id: items[index].id,
            items: std::slice::from_ref(&items[index]),
            ..Section::default()
        });
        let update = CollectionUpdate {
            is_animated: true,
            ..CollectionUpdate::default()
        };
        let _ = layout.update_sections(sections, update);
        let _ = layout.advance_animation(f64::NAN);
        let _ = layout.advance_animation(FRAME);
        layout.is_animating()
    };
    assert!(!show(&[0, 1, 2]));
    assert!(show(&[2, 1, 0]));
    assert!(show(&[2, 1]));
    for _ in 0..100 {
        let _ = layout.advance_animation(FRAME);
    }
    assert!(!layout.is_animating());
    assert_eq!(layout.len(), 2);
}

#[test]
fn a_row_on_its_way_out_of_the_view_keeps_its_layout() {
    let mut list = List::new(&rows(1..=40), 0.0);
    for id in 1..=40 {
        list.layout.set_needs_layout(id, false);
    }
    let is_far = |list: &List| list.layout.far_items(300.0).any(|place| place.id == 2);
    list.show(&rows([1].into_iter().chain(3..=40).chain([2])));
    assert!(!is_far(&list));
    let _ = list.rest([]);
    assert!(is_far(&list));
}

#[test]
fn a_new_section_that_reaches_below_the_view_opens_with_its_space() {
    let mut list = List::new(&rows(1..=6), 0.0);
    let (third, edges) = (list.top(3), list.edges());
    list.show(&[
        (1, vec![1]),
        (2, vec![2]),
        (9, vec![20, 21, 22, 23]),
        (3, vec![3]),
    ]);
    let section = list
        .layout
        .sections_in(0.0..1e6)
        .find(|place| place.id == 9);
    assert_near(section.map_or(f64::NAN, |place| place.opacity), 0.0);
    assert_near(list.top(20), third - SPACE);
    assert_near(list.edges()[&(2, true)], edges[&(2, true)]);
    let [tops] = list.rest([20]);
    assert_goes(&tops, third - SPACE, third);
    assert_eq!(list.layout.len(), 7);
    let items = vec![20, 24, 21, 22, 23];
    list.show(&[(1, vec![1]), (2, vec![2]), (9, items), (3, vec![3])]);
    let opacity = list.layout.place(20).map(|place| place.opacity);
    assert_near(opacity.unwrap_or(f64::NAN), 1.0);
}

#[test]
fn the_end_counts_the_space_around_a_row_that_goes() {
    let mut list = List::new(&rows(1..=8), 0.0);
    let earlier = list.layout.distance_to_end(list.offset).height;
    list.show(&rows((1..=8).filter(|id| *id != 2)));
    let coming = list.layout.distance_to_end(list.offset).height;
    assert_near(coming, earlier - height_of(2) - 2.0 * SPACE);
}

#[test]
fn another_row_in_the_only_section_is_there_at_once() {
    let mut list = List::new(&[(1, vec![1])], 0.0);
    list.show(&[(1, vec![2])]);
    assert!(!list.layout.is_animating());
    let heights = list.layout.sections_in(0.0..1e6).map(|place| place.height);
    assert_near(heights.sum(), height_of(2));
}

#[test]
fn a_section_that_closes_goes_on_after_another_update() {
    let closing = [(1, vec![1]), (2, vec![]), (3, vec![3])];
    for is_animated in [false, true] {
        let mut list = List::new(&rows(1..=3), 0.0);
        let opacity = |list: &List| {
            let place = list
                .layout
                .sections_in(0.0..1e6)
                .find(|place| place.id == 2);
            place.map(|place| place.opacity)
        };
        list.show(&closing);
        for _ in 0..12 {
            list.show_frame();
        }
        let earlier = opacity(&list);
        assert!(earlier.is_some_and(|opacity| (0.2..0.8).contains(&opacity)));
        let update = CollectionUpdate {
            is_animated,
            ..CollectionUpdate::default()
        };
        let tops = list.tops();
        list.update_with(&closing, update);
        assert_eq!(opacity(&list), earlier);
        assert_goes_on(&list, &tops, &HashMap::new());
        list.update_with(&rows(1..=3), update);
        assert_eq!(opacity(&list), earlier);
        list.update_with(&closing, update);
        let _ = list.rest([]);
        assert_eq!(opacity(&list), None);
        assert_near(list.top(3), height_of(1) + 3.0 * SPACE);
    }
}

#[test]
fn sections_off_the_screen_are_there_at_once() {
    let mut list = List::new(&rows(1..=20), 0.0);
    list.show(&rows(1..=2_000));
    assert!(!list.layout.is_animating());
    let sections = list.layout.sections_in(0.0..1e6);
    assert_near(sections.map(|place| place.opacity).sum(), 2_000.0);
}

#[test]
fn an_item_that_goes_to_a_section_that_opens_still_shows() {
    let mut list = List::new(&[(1, vec![1, 2]), (3, vec![3])], 0.0);
    list.show(&[(1, vec![1, 2]), (4, vec![4]), (3, vec![3])]);
    let tops = list.tops();
    list.show(&[(1, vec![1]), (4, vec![2, 4]), (3, vec![3])]);
    assert_goes_on(&list, &tops, &HashMap::new());
    let opacity = |list: &List, id| list.layout.place(id).map(|place| place.opacity);
    assert_eq!(opacity(&list, 2), Some(1.0));
    list.show(&[(1, vec![1]), (4, vec![2, 4]), (5, vec![5]), (3, vec![3])]);
    for _ in 0..12 {
        list.show_frame();
    }
    let earlier = opacity(&list, 5);
    assert!(earlier.is_some_and(|opacity| (0.2..0.8).contains(&opacity)));
    list.show(&[(1, vec![1]), (4, vec![2, 4]), (6, vec![5]), (3, vec![3])]);
    assert_eq!(opacity(&list, 5), earlier);
}

#[test]
fn the_end_is_known_while_the_section_of_the_reader_closes() {
    let mut list = List::new(&rows(1..=8), 0.0);
    list.scroll(list.top(3) + 10.0);
    list.show(&rows((1..=8).filter(|id| *id != 3)));
    let coming = list.layout.distance_to_end(list.offset).height;
    while list.layout.is_animating() {
        list.show_frame();
        assert_near(list.layout.distance_to_end(list.offset).height, coming);
    }
}

#[test]
fn the_end_is_known_while_the_section_of_the_reader_opens() {
    let mut list = List::new(&rows(1..=8), 0.0);
    list.show(&rows([1, 9, 2, 3, 4, 5, 6, 7, 8]));
    list.show_frame();
    list.scroll(list.top(9) + 1.0);
    let coming = list.layout.distance_to_end(list.offset).height;
    while list.layout.is_animating() {
        list.show_frame();
        assert_near(list.layout.distance_to_end(list.offset).height, coming);
    }
}

#[test]
fn a_reader_of_a_removed_row_stays_when_the_row_above_it_moves_away() {
    let rest = |moved: u64| {
        let mut ids: Vec<u64> = (1..=60).filter(|id| ![moved, 21].contains(id)).collect();
        ids.insert(50, moved);
        ids
    };
    for moved in [20, 22] {
        let mut list = List::new(&rows(1..=60), 0.0);
        list.scroll(list.top(21) + 20.0);
        let below = if moved == 20 { 22 } else { 23 };
        let tops = list.tops();
        list.show(&rows(rest(moved)));
        assert_goes_on(&list, &tops, &HashMap::new());
        let _ = list.rest([]);
        assert!(list.top(below).abs() < SPACE + 1.0, "{}", list.top(below));
    }
    let item_rows = |ids: Vec<u64>| [(1, ids)];
    let mut list = List::new(&item_rows((1..=60).collect()), 0.0);
    list.scroll(list.top(21) + 20.0);
    list.show(&item_rows(rest(20)));
    let _ = list.rest([]);
    assert!(list.top(22).abs() < SPACE + 1.0, "{}", list.top(22));
}

#[test]
fn a_reader_of_a_removed_row_stays_when_all_rows_above_it_change_places() {
    let pairs = (3..=100).step_by(2).flat_map(|id| [id + 1, id]);
    let pairs: Vec<u64> = [1, 2].into_iter().chain(pairs).collect();
    let reversed: Vec<u64> = [1].into_iter().chain((2..=100).rev()).collect();
    for above in [pairs, reversed] {
        let mut list = List::new(&rows(1..=120), 0.0);
        list.scroll(list.top(101) + 20.0);
        let tops = list.tops();
        list.show(&rows(above.into_iter().chain(102..=120)));
        assert_goes_on(&list, &tops, &HashMap::new());
        let _ = list.rest([]);
        let top = list.top(102);
        assert!((-SPACE..SCREEN.height).contains(&top), "{top}");
    }
}

#[test]
fn a_reader_of_a_tall_removed_row_stays_when_rows_far_away_change_places() {
    for down in [100.0, 2_000.0, 4_200.0] {
        let order = |ids: [u64; 2]| rows((1..=20).chain(ids).chain(21..=40).collect::<Vec<u64>>());
        let mut list = List::new(&order([5_000, 41]), 0.0);
        list.scroll(list.top(5_000) + down);
        let tops = list.tops();
        let mut ids: Vec<u64> = (1..=20).chain([41]).chain(21..=40).collect();
        ids.swap(2, 3);
        list.show(&rows(ids));
        assert_goes_on(&list, &tops, &HashMap::new());
        let _ = list.rest([]);
        let top = list.top(41);
        assert!((-SPACE..=SCREEN.height).contains(&top), "{down}: {top}");
    }
}

#[test]
fn a_reader_who_scrolls_while_a_tall_row_closes_sees_the_rows_around_it() {
    let mut ids: Vec<u64> = (1..=20).chain([5_000]).chain(21..=40).collect();
    for down in [100.0, 2_000.0, 4_900.0] {
        let mut list = List::new(&rows(ids.clone()), 0.0);
        list.scroll(list.top(5_000) + down);
        ids.retain(|id| *id != 5_000);
        list.show(&rows(ids.clone()));
        ids.insert(20, 5_000);
        for _ in 0..8 {
            list.show_frame();
            let (top, offset) = (list.top(5_000), list.offset);
            list.scroll(offset + 1.0);
            assert_near(list.top(5_000), top - 1.0);
        }
        let _ = list.rest([]);
        let top = list.top(21);
        assert!((-SPACE..=SCREEN.height).contains(&top), "{down}: {top}");
    }
}

#[test]
fn a_reader_stays_when_a_tall_row_below_them_goes() {
    let order = |ids: Vec<u64>| rows(ids.into_iter().chain(5..=40));
    let mut list = List::new(&order(vec![1, 2, 3, 4, 5_000]), 0.0);
    list.scroll(list.top(4) + 20.0);
    let tops = list.tops();
    let mut ids: Vec<Row> = order(vec![1, 2, 3]);
    ids.insert(30, (4, vec![4]));
    list.show(&ids);
    assert_goes_on(&list, &tops, &HashMap::new());
    let _ = list.rest([]);
    assert!(list.top(5).abs() <= SPACE, "{}", list.top(5));
}

#[test]
fn a_reader_of_a_tall_row_that_moves_sees_the_rows_that_were_around_it() {
    for (down, place) in [100.0, 2_000.0, 4_200.0]
        .into_iter()
        .flat_map(|down| [(down, 1), (down, 30)])
    {
        let mut ids: Vec<u64> = (1..=20).chain([5_000]).chain(21..=40).collect();
        let mut list = List::new(&rows(ids.clone()), 0.0);
        list.scroll(list.top(5_000) + down);
        ids.remove(20);
        ids.insert(place, 5_000);
        list.show(&rows(ids));
        let _ = list.rest([]);
        let top = list.top(21);
        assert!(
            (-SPACE..=SCREEN.height + SPACE).contains(&top),
            "{down} {place}: {top}"
        );
    }
}

#[test]
fn a_reader_of_a_tall_row_sees_the_one_that_takes_its_place() {
    let order = |first: u64, second: u64| {
        let ids = (1..=20).chain([first]).chain(21..=40).chain([second]);
        rows(ids.chain(41..=60))
    };
    for down in [100.0, 2_000.0] {
        let mut list = List::new(&order(5_000, 6_000), 0.0);
        list.scroll(list.top(5_000) + down);
        list.show(&order(6_000, 5_000));
        let _ = list.rest([]);
        assert_near(list.top(6_000), -down);
    }
}

#[test]
fn a_reader_of_a_tall_row_sees_the_one_in_its_place_when_another_one_goes() {
    let order = |first: u64, others: &[u64], second: u64| {
        let ids = (1..=20).chain([first]).chain(others.iter().copied());
        rows(ids.chain(21..=40).chain([second]).chain(41..=60))
    };
    let mut list = List::new(&order(5_000, &[5_500], 6_000), 0.0);
    list.scroll(list.top(5_000) + 2_000.0);
    list.show(&order(6_000, &[], 5_000));
    let _ = list.rest([]);
    assert_near(list.top(6_000), -2_000.0);
}

#[test]
fn a_reader_goes_to_the_rows_around_a_tall_one_that_is_gone_at_once() {
    let all: Vec<u64> = (1..=20).chain([5_000]).chain(21..=40).collect();
    let show_without = |swapped: usize| {
        let mut ids = all.clone();
        let mut list = List::new(&rows(ids.clone()), 0.0);
        list.scroll(list.top(5_000) + 2_000.0);
        ids.remove(20);
        ids.swap(swapped, swapped + 1);
        list.update_with(&rows(ids), CollectionUpdate::default());
        list
    };
    assert_near(show_without(2).top(21), 0.0);
    let top = show_without(20).top(22);
    assert!((-SPACE..=SCREEN.height).contains(&top), "{top}");
}

#[test]
fn a_tall_row_that_goes_still_shows_in_the_reverse_order() {
    let all: Vec<u64> = (1..=5).chain([5_000]).chain(6..=40).collect();
    let mut list = List::new(&rows(all), 0.0);
    list.scroll(list.top(5_000) + 2_000.0);
    list.show(&rows((1..=40).rev()));
    let place = list.layout.place(5_000);
    assert_near(place.map_or(f64::NAN, |place| place.translation_y), 0.0);
}

#[test]
fn an_anchor_stays_while_rows_above_it_change_their_order() {
    let mut list = List::new(&rows(1..=5), 0.0);
    let top = list.top(4);
    let update = CollectionUpdate {
        anchor: Some(4),
        is_animated: true,
        ..CollectionUpdate::default()
    };
    list.update_with(&rows([2, 1, 3, 4, 5]), update);
    list.show_frame();
    let change = list
        .layout
        .set_size(1, size(height_of(1) + 50.0, ContentChange::Moved(0.0)));
    list.follow(change);
    while list.layout.is_animating() {
        assert_near(list.top(4), top);
        list.show_frame();
    }
    assert_near(list.top(4), top);
}

#[test]
fn rows_go_on_from_where_they_show_to_other_places_without_an_animation() {
    let mut list = List::new(&rows(1..=5), 0.0);
    let place = list.top(1);
    list.show(&rows([3, 2, 1, 4, 5]));
    for _ in 0..12 {
        list.show_frame();
    }
    let (tops, edges) = (list.tops(), list.edges());
    list.update_with(&rows(1..=5), CollectionUpdate::default());
    assert_goes_on(&list, &tops, &edges);
    let _ = list.rest([]);
    assert_near(list.top(1), place);
}

/// Numbers that look random and are the same in every run.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self, count: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap_or(0) % count
    }
}

/// Changes the order of the rows in one of the ways in which an app does.
fn change_rows(rows: &mut Vec<Row>, numbers: &mut Numbers, new_id: u64) {
    let index = numbers.next(rows.len());
    let other = numbers.next(rows.len());
    match numbers.next(6) {
        0 | 1 => rows.insert(index, (new_id, vec![new_id])),
        2 => {
            let _ = rows.remove(index);
        }
        3 => rows.swap(index, other),
        4 => {
            let row = rows.remove(index);
            rows.insert(other.min(rows.len()), row);
        }
        _ => rows[index..].reverse(),
    }
}

/// Adds an item to a row, takes one away or moves it to another row.
fn change_items(rows: &mut [Row], numbers: &mut Numbers, new_id: u64) {
    let index = numbers.next(rows.len());
    let other = numbers.next(rows.len());
    match numbers.next(3) {
        1 if rows[index].1.len() > 1 => {
            let _ = rows[index].1.pop();
        }
        2 if rows[index].1.len() > 1 => {
            let item = rows[index].1.pop();
            rows[other].1.extend(item);
        }
        _ => rows[index].1.push(new_id),
    }
}

/// Asserts that everything in the view shows where it did.
fn assert_goes_on(list: &List, tops: &HashMap<u64, f64>, edges: &HashMap<(u64, bool), f64>) {
    for (id, top) in tops {
        let now = list.top(*id);
        let is_gone = now.is_nan();
        assert!(is_gone || (now - top).abs() < 0.3, "{id}: {top}, {now}");
    }
    let now = list.edges();
    for (edge, earlier) in edges {
        let now = now.get(edge).copied().unwrap_or(*earlier);
        assert!((now - earlier).abs() < 0.3, "{edge:?}: {earlier}, {now}");
    }
}

/// Asserts that the edges of a box in the view are those of the item in it.
fn assert_boxes_fit(list: &List) {
    let items: Vec<_> = list.layout.items_in(-1e9..1e9).collect();
    for (id, edge) in list.edges() {
        let (id, is_bottom) = id;
        let Some(item) = items.iter().find(|item| item.section_id == id) else {
            continue;
        };
        let top = item.top + item.translation_y - list.offset;
        let shown = if is_bottom { item.shown_height } else { 0.0 };
        assert!((top + shown - edge).abs() < 1.0, "{id}: {top}, {edge}");
    }
}

#[test]
fn nothing_jumps_in_any_order_of_changes() {
    for seed in 0..60 {
        let has_rows_of_one_item = seed % 2 == 0;
        let mut numbers = Numbers(seed);
        let mut rows = rows(1..=14);
        let mut list = List::new(&rows, 300.0);
        for step in 0..60 {
            if has_rows_of_one_item || numbers.next(2) == 0 {
                change_rows(&mut rows, &mut numbers, 100 + step);
            } else {
                change_items(&mut rows, &mut numbers, 100 + step);
            }
            let (tops, edges) = (list.tops(), list.edges());
            if numbers.next(5) == 0 {
                let moving = list.layout.items_in(-1e9..1e9);
                let moving = moving.filter(|place| place.translation_y != 0.0);
                let moving: Vec<u64> = moving.map(|place| place.id).collect();
                let tops = tops.into_iter().filter(|(id, _)| moving.contains(id));
                list.update_with(&rows, CollectionUpdate::default());
                assert_goes_on(&list, &tops.collect(), &HashMap::new());
            } else {
                list.show(&rows);
                assert_goes_on(&list, &tops, &edges);
            }
            for _ in 0..numbers.next(20) {
                list.show_frame();
                if has_rows_of_one_item {
                    assert_boxes_fit(&list);
                }
            }
            if numbers.next(4) == 0 {
                let distance = f64::from(u32::try_from(numbers.next(300)).unwrap_or(0));
                list.scroll(list.offset + distance - 150.0);
            }
        }
        let _ = list.rest([]);
        let mut other = List::new(&rows, 0.0);
        let _ = other.rest([]);
        for id in rows.iter().flat_map(|(_, ids)| ids) {
            let place = |list: &List| list.layout.place(*id).map(|place| place.top.round());
            assert_eq!(place(&list), place(&other), "{seed}, {id}");
        }
        assert_eq!(list.layout.len(), other.layout.len());
    }
}

#[test]
fn a_row_goes_to_the_other_side_with_its_box() {
    let sections = |order: [(u64, HorizontalAlignment); 2]| {
        order.map(|(id, alignment)| Section {
            id,
            maximum_width: Some(100.0),
            alignment,
            ..Section::default()
        })
    };
    let items = [1, 2].map(|id| Item {
        id,
        estimated_height: 50.0,
        ..Item::default()
    });
    let mut layout = CollectionLayout::new();
    let _ = layout.set_viewport(SCREEN);
    let (leading, trailing) = (HorizontalAlignment::Leading, HorizontalAlignment::Trailing);
    for (alignment, lefts) in [(leading, [0.0; 2]), (trailing, [0.0, 300.0])] {
        let mut sections = sections([(1, alignment), (2, trailing)]);
        for (section, item) in sections.iter_mut().zip(&items) {
            section.items = std::slice::from_ref(item);
        }
        let update = CollectionUpdate {
            is_animated: true,
            ..CollectionUpdate::default()
        };
        let _ = layout.update_sections(sections, update);
        for left in lefts {
            let item = layout.place(1);
            let item = item.map(|place| place.content_left + place.translation_x);
            assert_near(item.unwrap_or(f64::NAN), left);
            let section = layout.sections_in(0.0..1.0).next();
            assert_near(section.map_or(f64::NAN, |place| place.left), left);
            while layout.is_animating() {
                let _ = layout.advance_animation(FRAME);
            }
        }
    }
}

/// Returns the size of a text whose longest line has a width.
fn sized(width: f64) -> ItemSize {
    ItemSize {
        extent: Some(Extent {
            left: 0.0,
            right: width,
        }),
        ..size(50.0, ContentChange::Scaled)
    }
}

#[test]
fn a_box_that_gets_another_item_gets_wider_at_once() {
    let item = |id| Item {
        id,
        estimated_height: 50.0,
        ..Item::default()
    };
    let (first, second) = (item(1), item(2));
    let both = [first, second];
    let section = |id, alignment, items| Section {
        id,
        alignment,
        hugs_content: true,
        items,
        ..Section::default()
    };
    let (leading, trailing) = (HorizontalAlignment::Leading, HorizontalAlignment::Trailing);
    let mut layout = CollectionLayout::new();
    let _ = layout.set_viewport(SCREEN);
    let _ = layout.set_sections([
        section(1, trailing, &both[..1]),
        section(2, leading, &both[1..]),
    ]);
    let _ = layout.set_sizes([(1, sized(100.0)), (2, sized(100.0))]);
    let update = CollectionUpdate {
        is_animated: true,
        ..CollectionUpdate::default()
    };
    let _ = layout.update_sections([section(1, trailing, &both)], update);
    let left = |layout: &CollectionLayout, id| {
        let place = layout.place(id);
        place.map_or(f64::NAN, |place| place.content_left + place.translation_x)
    };
    assert_near(left(&layout, 2), 0.0);
    let _ = layout.set_size(1, sized(300.0));
    assert_near(left(&layout, 1), 100.0);
    assert_near(left(&layout, 2), 0.0);
}

#[test]
fn a_box_that_goes_to_the_other_side_learns_its_width_on_the_way() {
    let item = Item {
        id: 1,
        estimated_height: 50.0,
        ..Item::default()
    };
    let show = |layout: &mut CollectionLayout, alignment, maximum_width| {
        let section = Section {
            id: 1,
            maximum_width: Some(maximum_width),
            alignment,
            hugs_content: true,
            items: &[item],
            ..Section::default()
        };
        let update = CollectionUpdate {
            is_animated: true,
            ..CollectionUpdate::default()
        };
        let _ = layout.update_sections([section], update);
    };
    let lefts = |layout: &CollectionLayout| {
        let item = layout.place(1);
        let item = item.map(|place| place.content_left + place.translation_x);
        let section = layout.sections_in(0.0..1.0).next();
        [item, section.map(|place| place.left)].map(|left| left.unwrap_or(f64::NAN))
    };
    for maximum_width in [300.0, 400.0] {
        let mut layout = CollectionLayout::new();
        let _ = layout.set_viewport(SCREEN);
        show(&mut layout, HorizontalAlignment::Leading, 200.0);
        let _ = layout.set_size(1, sized(150.0));
        show(&mut layout, HorizontalAlignment::Trailing, maximum_width);
        let _ = layout.set_size(1, sized(100.0));
        let mut earlier = [0.0; 2];
        while layout.is_animating() {
            let now = lefts(&layout);
            assert_near(now[0], now[1]);
            assert!(now[0] >= earlier[0] && now[0] < earlier[0] + 30.0);
            earlier = now;
            let _ = layout.advance_animation(FRAME);
        }
        for left in lefts(&layout) {
            assert_near(left, 300.0);
        }
    }
}
