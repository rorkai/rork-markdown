use super::Screen;
use crate::collection::{
    CollectionLayout, CollectionPosition, CollectionSelection, ContentChange, ItemPosition,
};
use crate::document::{FragmentId, TextPosition, TextSelection};

fn text(offset: u32) -> ItemPosition {
    ItemPosition::Text(TextPosition {
        fragment: FragmentId {
            block: 0,
            version: 0,
            element: 0,
        },
        offset,
    })
}

const fn at(item: u64, position: ItemPosition) -> CollectionPosition {
    CollectionPosition { item, position }
}

/// Selects from one place to another in documents of one element.
fn select(
    layout: &mut CollectionLayout,
    first: CollectionPosition,
    second: CollectionPosition,
) -> Option<CollectionSelection> {
    layout.select(first, second, |first, second| {
        Some(first.offset.cmp(&second.offset))
    })
}

/// Returns the selected items with the offsets of the ends that lie in their text.
fn selected(layout: &CollectionLayout) -> Vec<(u64, Option<u32>, Option<u32>)> {
    let offset = |position: Option<TextPosition>| position.map(|position| position.offset);
    layout
        .selected_items()
        .map(|(place, part)| (place.id, offset(part.start), offset(part.end)))
        .collect()
}

#[test]
fn a_selection_has_its_ends_in_order_and_a_part_of_each_item() {
    let mut layout = Screen::new(1..=4, 0.0).layout;
    let expected = CollectionSelection {
        start: at(1, text(5)),
        end: at(3, text(2)),
    };
    for (first, second) in [
        (expected.start, expected.end),
        (expected.end, expected.start),
    ] {
        assert_eq!(select(&mut layout, first, second), Some(expected));
        assert_eq!(
            selected(&layout),
            [(1, Some(5), None), (2, None, None), (3, None, Some(2))]
        );
    }
    assert_eq!(layout.selection_in(4), None);
    let _ = select(&mut layout, at(2, text(7)), at(2, text(3)));
    assert_eq!(selected(&layout), [(2, Some(3), Some(7))]);
    layout.end_selection();
    assert_eq!(selected(&layout), []);
}

#[test]
fn a_selection_that_only_touches_an_item_leaves_it_out() {
    let mut layout = Screen::new(1..=4, 0.0).layout;
    let _ = select(
        &mut layout,
        at(4, ItemPosition::Start),
        at(1, ItemPosition::End),
    );
    assert_eq!(selected(&layout), [(2, None, None), (3, None, None)]);
    let _ = select(
        &mut layout,
        at(2, ItemPosition::End),
        at(2, ItemPosition::Start),
    );
    assert_eq!(selected(&layout), [(2, None, None)]);
    let _ = select(&mut layout, at(2, text(3)), at(2, ItemPosition::Start));
    assert_eq!(selected(&layout), [(2, None, Some(3))]);
    assert_eq!(select(&mut layout, at(1, text(0)), at(9, text(0))), None);
}

#[test]
fn an_end_moves_to_the_closest_selected_item_when_its_own_is_gone() {
    for (ids, expected) in [
        (vec![0, 3, 4, 5], &[(3, None, None), (4, None, Some(2))][..]),
        (vec![0, 1, 2, 5], &[(1, Some(5), None), (2, None, None)]),
        (vec![0, 3, 5], &[(3, None, None)]),
        (vec![1, 5], &[(1, Some(5), None)]),
        (vec![0, 5], &[]),
        (vec![], &[]),
        (vec![4, 3, 2, 1], &[]),
        (
            vec![1, 9, 4],
            &[(1, Some(5), None), (9, None, None), (4, None, Some(2))],
        ),
        (vec![5, 0], &[]),
    ] {
        let mut screen = Screen::new(0..=5, 0.0);
        let _ = select(&mut screen.layout, at(1, text(5)), at(4, text(2)));
        let is_kept = !expected.is_empty();
        screen.set_items(ids.iter().copied());
        assert_eq!(selected(&screen.layout), expected, "{ids:?}");
        assert_eq!(screen.layout.selection().is_some(), is_kept, "{ids:?}");
    }
}

#[test]
fn a_selection_ends_when_only_edges_of_other_items_are_left() {
    for end in [at(2, ItemPosition::End), at(3, ItemPosition::Start)] {
        let mut screen = Screen::new(1..=3, 0.0);
        let _ = select(&mut screen.layout, at(1, ItemPosition::End), end);
        screen.set_items([1, 3]);
        assert_eq!(screen.layout.selection(), None);
    }
}

#[test]
fn everything_selected_holds_later_text_and_no_later_items() {
    let mut screen = Screen::new([], 0.0);
    assert_eq!(screen.layout.select_all(), None);
    screen.set_items(1..=2);
    assert!(screen.layout.select_all().is_some());
    screen.set_items(1..=3);
    screen.set_height(2, 300.0, ContentChange::Moved(0.0));
    assert_eq!(selected(&screen.layout), [(1, None, None), (2, None, None)]);
}

#[test]
fn a_document_moves_only_the_ends_in_its_own_text() {
    let part = |start: Option<u32>, end: Option<u32>| {
        let position = |offset| text(offset).text();
        Some(TextSelection {
            start: start.and_then(position),
            end: end.and_then(position),
        })
    };
    let mut layout = Screen::new(1..=4, 0.0).layout;
    let _ = select(&mut layout, at(1, text(5)), at(3, text(2)));
    layout.keep_selection(3, part(None, Some(3)));
    layout.keep_selection(2, part(None, None));
    layout.keep_selection(4, None);
    let expected = [(1, Some(5), None), (2, None, None), (3, None, Some(3))];
    assert_eq!(selected(&layout), expected);
    layout.keep_selection(1, None);
    assert_eq!(layout.selection(), None);
}
