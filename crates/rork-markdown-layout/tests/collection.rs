//! The time that a collection of many items takes.

use std::time::Duration;

use rork_markdown_layout::collection::{
    CollectionLayout, CollectionUpdate, ContentChange, Item, ItemSize, Section, Viewport,
};
use thread_time::thread_time;

mod thread_time;

const VIEWPORT: Viewport = Viewport {
    width: 400.0,
    height: 800.0,
    top_inset: 0.0,
    bottom_inset: 0.0,
    is_right_to_left: false,
};

/// Shows a section in which every second item closes and opens again, and returns the time of that
/// and the largest number of items in the view.
fn time_of_moves(count: u64, height: f64) -> (Duration, usize) {
    let items: Vec<Item> = (0..2 * count)
        .map(|id| Item {
            id,
            ..Item::default()
        })
        .collect();
    let titles: Vec<Item> = items.iter().step_by(2).copied().collect();
    let mut layout = CollectionLayout::new();
    let _ = layout.set_viewport(VIEWPORT);
    let _ = layout.set_sections([Section {
        items: &items,
        ..Section::default()
    }]);
    let size = ItemSize {
        height,
        content: ContentChange::Scaled,
        extent: None,
        is_estimated: false,
    };
    let _ = layout.set_sizes(items.iter().map(|item| (item.id, size)));
    layout.scroll(f64::from(u32::try_from(count).unwrap_or(0)) * height);
    let mut most = 0;
    let start = thread_time();
    for items in [&titles, &items] {
        let update = CollectionUpdate {
            anchor: Some(count),
            is_animated: true,
            ..CollectionUpdate::default()
        };
        let section = Section {
            items,
            ..Section::default()
        };
        let _ = layout.update_sections([section], update);
        let _ = layout.set_sizes(items.iter().map(|item| (item.id, size)));
        for _ in 0..4 {
            let _ = layout.advance_animation(1.0 / 120.0);
            let offset = layout.offset();
            let shown = layout.items_in(offset..offset + VIEWPORT.height);
            most = most.max(shown.count());
        }
        let _ = layout.set_sections([section]);
    }
    (thread_time().saturating_sub(start), most)
}

#[test]
fn many_items_that_close_and_open_take_time_linear_in_their_number() {
    for height in [0.0, 40.0] {
        let (mut small, mut large) = (Duration::MAX, Duration::MAX);
        for _ in 0..3 {
            small = small.min(time_of_moves(2_000, height).0);
            large = large.min(time_of_moves(20_000, height).0);
        }
        assert!(
            large < small * 30,
            "2,000 items took {small:?} and 20,000 took {large:?}"
        );
    }
}

#[test]
fn only_the_items_in_the_view_move() {
    let (_, most) = time_of_moves(5_000, 40.0);
    assert!(most < 60, "{most} items are in the view at the same time.");
}
