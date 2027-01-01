mod selection;

use std::mem::MaybeUninit;
use std::ptr;

use crate::{
    RMD_HORIZONTAL_ALIGNMENT_LEADING, RMD_HORIZONTAL_ALIGNMENT_TRAILING, RMD_INVALID_ARGUMENT,
    RMD_OK, RMD_SCROLL_POSITION_BOTTOM, RMD_SCROLL_POSITION_TOP, RmdCollectionLayout,
    RmdCollectionLayoutChange, RmdCollectionUpdate, RmdItem, RmdItemPlace, RmdItemSize, RmdMargins,
    RmdSection, RmdSectionPlace, RmdStatus, RmdViewport, rmd_collection_layout_advance_animation,
    rmd_collection_layout_closed_items, rmd_collection_layout_create,
    rmd_collection_layout_distance_moved_since, rmd_collection_layout_distance_to_end,
    rmd_collection_layout_far_items, rmd_collection_layout_free,
    rmd_collection_layout_is_animating, rmd_collection_layout_items_in,
    rmd_collection_layout_next_item, rmd_collection_layout_offset,
    rmd_collection_layout_offset_of_item, rmd_collection_layout_place,
    rmd_collection_layout_place_in_view, rmd_collection_layout_scroll,
    rmd_collection_layout_sections_in, rmd_collection_layout_set_needs_layout,
    rmd_collection_layout_set_sections, rmd_collection_layout_set_sizes,
    rmd_collection_layout_set_viewport,
};

/// Runs a call that writes one value, and checks that it succeeds.
fn output<T>(call: impl FnOnce(&mut MaybeUninit<T>) -> RmdStatus) -> T {
    let mut value = MaybeUninit::uninit();
    assert_eq!(call(&mut value), RMD_OK);
    // SAFETY: The call succeeded, so it wrote the value.
    unsafe { value.assume_init() }
}

/// Runs a call that writes a value if there is one.
fn found<T>(
    call: impl FnOnce(&mut MaybeUninit<T>, &mut MaybeUninit<bool>) -> RmdStatus,
) -> Option<T> {
    let mut has_item = MaybeUninit::uninit();
    let value = output(|value| call(value, &mut has_item));
    // SAFETY: The call succeeded, so it wrote both outputs.
    unsafe { has_item.assume_init() }.then_some(value)
}

const VIEWPORT: RmdViewport = RmdViewport {
    width: 400.0,
    height: 300.0,
    top_inset: 0.0,
    bottom_inset: 0.0,
    is_right_to_left: false,
};

const SECTION: RmdSection = RmdSection {
    id: 0,
    margins: RmdMargins {
        top: 0.0,
        leading: 0.0,
        bottom: 0.0,
        trailing: 0.0,
    },
    maximum_width: f64::INFINITY,
    item_count: 0,
    alignment: RMD_HORIZONTAL_ALIGNMENT_LEADING,
    hugs_content: false,
};

const AT_ONCE: RmdCollectionUpdate = RmdCollectionUpdate {
    anchor: 0,
    has_anchor: false,
    follows_end: false,
    is_animated: false,
};

const fn item(id: u64) -> RmdItem {
    RmdItem {
        id,
        margins: RmdMargins {
            top: 10.0,
            ..SECTION.margins
        },
        estimated_height: 100.0,
    }
}

const fn size(id: u64, height: f64) -> RmdItemSize {
    RmdItemSize {
        id,
        height,
        content_shift: 0.0,
        extent_left: 0.0,
        extent_right: 0.0,
        is_scaled: true,
        fills_width: true,
        is_estimated: false,
    }
}

/// A layout of items of 100 points with 10 points above each, in a view of 300 points.
struct Items(*mut RmdCollectionLayout);

impl Items {
    fn new(ids: impl IntoIterator<Item = u64>) -> Self {
        // SAFETY: The output points to storage for a pointer.
        let items = Self(output(|layout| unsafe {
            rmd_collection_layout_create(Some(layout))
        }));
        // SAFETY: The layout is from this library, and the output points to storage.
        let _: RmdCollectionLayoutChange = output(|change| unsafe {
            rmd_collection_layout_set_viewport(items.layout(), VIEWPORT, Some(change))
        });
        items.set_items(ids);
        items
    }

    fn layout(&self) -> Option<&RmdCollectionLayout> {
        // SAFETY: The pointer is from this library, and only `drop` frees it.
        unsafe { self.0.as_ref() }
    }

    fn set_items(&self, ids: impl IntoIterator<Item = u64>) -> RmdCollectionLayoutChange {
        let items: Vec<_> = ids.into_iter().map(item).collect();
        let section = RmdSection {
            item_count: items.len(),
            ..SECTION
        };
        output(|change| self.set_sections(&[section], &items, change))
    }

    fn set_sections(
        &self,
        sections: &[RmdSection],
        items: &[RmdItem],
        change: &mut MaybeUninit<RmdCollectionLayoutChange>,
    ) -> RmdStatus {
        self.update_sections(sections, items, AT_ONCE, change)
    }

    fn update_sections(
        &self,
        sections: &[RmdSection],
        items: &[RmdItem],
        update: RmdCollectionUpdate,
        change: &mut MaybeUninit<RmdCollectionLayoutChange>,
    ) -> RmdStatus {
        // SAFETY: The arrays stay readable during the call, and the output points to storage.
        unsafe {
            rmd_collection_layout_set_sections(
                self.layout(),
                sections.as_ptr(),
                sections.len(),
                items.as_ptr(),
                items.len(),
                update,
                Some(change),
            )
        }
    }

    fn is_animating(&self) -> bool {
        // SAFETY: The layout is from this library, and the output points to storage.
        output(|answer| unsafe { rmd_collection_layout_is_animating(self.layout(), Some(answer)) })
    }

    fn advance_animation(&self, seconds: f64) -> RmdCollectionLayoutChange {
        // SAFETY: The layout is from this library, and the output points to storage.
        output(|change| unsafe {
            rmd_collection_layout_advance_animation(self.layout(), seconds, Some(change))
        })
    }

    fn closed_items(&self) -> Vec<u64> {
        let mut ids = Vec::with_capacity(4);
        // SAFETY: The layout is from this library, and the outputs point to storage.
        let count = output(|count| unsafe {
            rmd_collection_layout_closed_items(self.layout(), ids.as_mut_ptr(), 4, Some(count))
        });
        // SAFETY: The call wrote as many ids as there are, up to the capacity.
        unsafe { ids.set_len(count.min(4)) };
        ids
    }

    fn set_size(&self, size: RmdItemSize) -> RmdCollectionLayoutChange {
        // SAFETY: The size stays readable during the call, and the output points to storage.
        output(|change| unsafe {
            rmd_collection_layout_set_sizes(
                self.layout(),
                &raw const size,
                1,
                AT_ONCE,
                Some(change),
            )
        })
    }

    fn place(&self, id: u64) -> Option<RmdItemPlace> {
        // SAFETY: The layout is from this library, and the outputs point to storage.
        found(|place, has_item| unsafe {
            rmd_collection_layout_place(self.layout(), id, Some(place), Some(has_item))
        })
    }

    fn offset(&self) -> f64 {
        // SAFETY: The layout is from this library, and the output points to storage.
        output(|offset| unsafe { rmd_collection_layout_offset(self.layout(), Some(offset)) })
    }

    fn scroll(&self, offset: f64) {
        // SAFETY: The layout is from this library.
        let status = unsafe { rmd_collection_layout_scroll(self.layout(), offset) };
        assert_eq!(status, RMD_OK);
    }

    fn set_needs_layout(&self, id: u64, needs_layout: bool) {
        let layout = self.layout();
        // SAFETY: The layout is from this library.
        let status = unsafe { rmd_collection_layout_set_needs_layout(layout, id, needs_layout) };
        assert_eq!(status, RMD_OK);
    }

    /// Returns the ids that a call for places writes to an array with room for some of them, and
    /// the number of all of them.
    fn ids(
        capacity: usize,
        call: impl FnOnce(*mut RmdItemPlace, usize, &mut MaybeUninit<usize>) -> RmdStatus,
    ) -> (Vec<u64>, usize) {
        let mut places = Vec::with_capacity(capacity);
        let count = output(|count| call(places.as_mut_ptr(), capacity, count));
        // SAFETY: The call wrote as many places as there are, up to the capacity.
        unsafe { places.set_len(count.min(capacity)) };
        (places.iter().map(|place| place.id).collect(), count)
    }
}

impl Drop for Items {
    fn drop(&mut self) {
        // SAFETY: The pointer is from this library, and nothing else frees it.
        let status = unsafe { rmd_collection_layout_free(Some(&mut self.0)) };
        assert_eq!(status, RMD_OK);
        assert!(self.0.is_null());
    }
}

#[test]
fn a_collection_places_items_and_moves_the_offset() {
    let items = Items::new(1..=9);
    assert_eq!(items.offset(), 0.0);
    items.scroll(370.0);
    let change = items.set_size(size(1, 150.0));
    assert_eq!(change.offset_shift, 50.0);
    assert_eq!(change.height, 1_040.0);
    assert!(change.changes_height);
    assert_eq!(items.offset(), 420.0);
    let change = items.set_size(RmdItemSize {
        content_shift: 25.0,
        is_scaled: false,
        ..size(4, 300.0)
    });
    assert_eq!(change.offset_shift, 25.0);
    let fourth = items
        .place(4)
        .map(|place| (place.id, place.index, place.top, place.height));
    assert_eq!(fourth, Some((4, 3, 390.0, 300.0)));
    assert!(items.place(10).is_none());
    let offset = |id, position| {
        // SAFETY: The layout is from this library, and the outputs point to storage.
        found(|offset, has_item| unsafe {
            rmd_collection_layout_offset_of_item(
                items.layout(),
                id,
                position,
                Some(offset),
                Some(has_item),
            )
        })
    };
    assert_eq!(offset(4, RMD_SCROLL_POSITION_TOP), Some(380.0));
    assert_eq!(offset(4, RMD_SCROLL_POSITION_BOTTOM), Some(390.0));
    assert_eq!(offset(10, RMD_SCROLL_POSITION_TOP), None);
    assert_eq!(items.set_items(3..=30).offset_shift, -270.0);
}

#[test]
fn a_collection_places_the_boxes_of_its_sections() {
    let items = Items::new([]);
    let sections = [
        RmdSection {
            id: 7,
            item_count: 1,
            ..SECTION
        },
        RmdSection {
            id: 8,
            margins: RmdMargins {
                leading: 40.0,
                trailing: 20.0,
                ..SECTION.margins
            },
            maximum_width: 200.0,
            item_count: 2,
            alignment: RMD_HORIZONTAL_ALIGNMENT_TRAILING,
            hugs_content: true,
        },
    ];
    let change: RmdCollectionLayoutChange =
        output(|change| items.set_sections(&sections, &[1, 2, 3].map(item), change));
    assert_eq!(change.height, 330.0);
    for (id, width) in [(2, 50.0), (3, 80.0)] {
        let _ = items.set_size(RmdItemSize {
            extent_right: width,
            fills_width: false,
            ..size(id, 100.0)
        });
    }
    let mut places: Vec<RmdSectionPlace> = Vec::with_capacity(2);
    // SAFETY: The layout is from this library, and the array has room for 2 places.
    let count = output(|count| unsafe {
        rmd_collection_layout_sections_in(
            items.layout(),
            0.0,
            400.0,
            places.as_mut_ptr(),
            2,
            Some(count),
        )
    });
    assert_eq!(count, 2);
    // SAFETY: The call wrote both places.
    unsafe { places.set_len(count) };
    let boxes: Vec<_> = places
        .iter()
        .map(|place| (place.id, place.first_item, place.item_count, place.left))
        .collect();
    assert_eq!(boxes, [(7, 0, 1, 0.0), (8, 1, 2, 300.0)]);
    let sizes: Vec<_> = places
        .iter()
        .map(|place| (place.index, place.top, place.width, place.height))
        .collect();
    assert_eq!(sizes, [(0, 0.0, 400.0, 110.0), (1, 110.0, 80.0, 220.0)]);
    let second = items.place(2).map(|place| {
        (
            place.section_id,
            place.left,
            place.width,
            place.content_width,
        )
    });
    assert_eq!(second, Some((8, 300.0, 80.0, 200.0)));

    let mut change = MaybeUninit::uninit();
    let mut set_first = |section| items.set_sections(&[section], &[1, 2].map(item), &mut change);
    let unknown_side = RmdSection {
        item_count: 2,
        alignment: 3,
        ..SECTION
    };
    let more_items = RmdSection {
        item_count: 3,
        ..SECTION
    };
    for section in [SECTION, sections[0], more_items, unknown_side] {
        assert_eq!(set_first(section), RMD_INVALID_ARGUMENT);
    }
    assert_eq!(items.place(3).map(|place| place.index), Some(2));
}

#[test]
fn a_collection_names_the_items_near_the_screen_and_far_from_it() {
    let items = Items::new(1..=20);
    let shown = |capacity| {
        // SAFETY: The layout is from this library, and the array has room for `capacity` places.
        Items::ids(capacity, |places, capacity, count| unsafe {
            rmd_collection_layout_items_in(
                items.layout(),
                0.0,
                300.0,
                places,
                capacity,
                Some(count),
            )
        })
    };
    assert_eq!(shown(8), (vec![1, 2, 3], 3));
    assert_eq!(shown(2), (vec![1, 2], 3));
    let next = || {
        // SAFETY: The layout is from this library, and the outputs point to storage.
        found(|place, has_item| unsafe {
            rmd_collection_layout_next_item(items.layout(), 50.0, Some(place), Some(has_item))
        })
        .map(|place: RmdItemPlace| place.id)
    };
    for id in 1..=3 {
        assert_eq!(next(), Some(id));
        items.set_needs_layout(id, false);
    }
    assert_eq!(next(), Some(4));
    items.set_needs_layout(4, false);
    assert_eq!(next(), None);
    items.scroll(1_000.0);
    // SAFETY: The layout is from this library, and the array has room for `capacity` places.
    let far = Items::ids(8, |places, capacity, count| unsafe {
        rmd_collection_layout_far_items(items.layout(), 600.0, places, capacity, Some(count))
    });
    assert_eq!(far, (vec![1, 2, 3], 3));
}

#[test]
fn a_collection_tells_how_far_the_reader_sees_the_text_move() {
    let items = Items::new(1..=30);
    items.scroll(500.0);
    // SAFETY: The layout is from this library, and the outputs point to storage.
    unsafe {
        let earlier =
            output(|place| rmd_collection_layout_place_in_view(items.layout(), Some(place)));
        assert_eq!(earlier.content_top, -500.0);
        assert_eq!(earlier.content_end, 30.0 * 110.0 - 500.0);
        assert_eq!(
            (earlier.has_text, earlier.item, earlier.text),
            (true, 5, 0.0)
        );
        assert!(!earlier.shows_all);
        let viewport = RmdViewport {
            top_inset: 40.0,
            ..VIEWPORT
        };
        let _: RmdCollectionLayoutChange = output(|change| {
            rmd_collection_layout_set_viewport(items.layout(), viewport, Some(change))
        });
        let distance = output(|distance| {
            rmd_collection_layout_distance_moved_since(
                items.layout(),
                earlier,
                false,
                Some(distance),
            )
        });
        assert_eq!(distance, 40.0);
        let end =
            output(|end| rmd_collection_layout_distance_to_end(items.layout(), 500.0, Some(end)));
        assert_eq!((end.height, end.is_exact), (30.0 * 110.0 - 800.0, false));
    }
}

#[test]
fn a_row_opens_below_its_title_and_closes_again() {
    let items = Items::new([1, 2]);
    let _ = items.advance_animation(0.1);
    assert!(!items.is_animating());
    let animated = RmdCollectionUpdate {
        anchor: 1,
        has_anchor: true,
        follows_end: false,
        is_animated: true,
    };
    let shown = |ids: &[u64]| {
        let shown: Vec<_> = ids.iter().copied().map(item).collect();
        let section = RmdSection {
            item_count: shown.len(),
            ..SECTION
        };
        output(|change| items.update_sections(&[section], &shown, animated, change))
    };
    let shown_height = |id| items.place(id).map(|place| place.shown_height);
    let height = shown_height(1);

    let _ = shown(&[1, 3, 2]);
    assert_eq!(shown_height(3), Some(0.0));
    assert!(items.is_animating());
    let mut frames = 0;
    while items.is_animating() {
        let change = items.advance_animation(1.0 / 60.0);
        assert!(change.changes_height);
        frames += 1;
        assert!(frames < 100, "The row never comes to rest.");
    }
    assert_eq!(shown_height(3), height);

    let _ = shown(&[1, 2]);
    while items.is_animating() {
        assert_eq!(items.closed_items(), [] as [u64; 0]);
        let _ = items.advance_animation(1.0 / 60.0);
    }
    assert_eq!(items.closed_items(), [3]);
    assert_eq!(shown_height(3), None);

    let mut change = MaybeUninit::uninit();
    // SAFETY: Null pointers are allowed, and the output points to storage.
    unsafe {
        for (layout, seconds) in [(items.layout(), f64::NAN), (None, 0.0)] {
            assert_eq!(
                rmd_collection_layout_advance_animation(layout, seconds, Some(&mut change)),
                RMD_INVALID_ARGUMENT
            );
        }
        assert_eq!(
            rmd_collection_layout_is_animating(items.layout(), None),
            RMD_INVALID_ARGUMENT
        );
    }
}

#[test]
fn rows_go_to_their_new_places() {
    let items = Items::new([]);
    let update = |rows: &[u64], update| {
        let shown: Vec<_> = rows.iter().copied().map(item).collect();
        let sections: Vec<_> = rows
            .iter()
            .map(|&id| RmdSection {
                id,
                item_count: 1,
                ..SECTION
            })
            .collect();
        output(|change| items.update_sections(&sections, &shown, update, change))
    };
    let animated = RmdCollectionUpdate {
        is_animated: true,
        ..AT_ONCE
    };
    let _ = update(&[1, 2, 3], AT_ONCE);
    let place = |id| items.place(id);
    let shown_top = |id| place(id).map(|place| place.top + place.translation_y);
    let tops = [1, 2, 3].map(shown_top);

    let _ = update(&[3, 4, 2, 1], animated);
    assert_eq!([1, 2, 3].map(shown_top), tops);
    assert_eq!(place(3).map(|place| place.top), tops[0]);
    assert_eq!(place(4).map(|place| place.opacity), Some(0.0));
    while items.is_animating() {
        let _ = items.advance_animation(1.0 / 60.0);
    }
    assert_eq!(shown_top(3), tops[0]);
    assert_eq!(place(4).map(|place| place.opacity), Some(1.0));
}

#[test]
fn a_collection_refuses_missing_pointers() {
    let items = Items::new(1..=2);
    let mut change = MaybeUninit::uninit();
    // SAFETY: Null pointers are allowed, and the output points to storage.
    unsafe {
        assert_eq!(rmd_collection_layout_create(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_collection_layout_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(
            rmd_collection_layout_set_sizes(
                items.layout(),
                ptr::null(),
                1,
                AT_ONCE,
                Some(&mut change)
            ),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(change.assume_init().offset_shift.to_bits(), 0);
        for (layout, sections, items) in
            [(items.layout(), 1, 0), (items.layout(), 0, 1), (None, 0, 0)]
        {
            assert_eq!(
                rmd_collection_layout_set_sections(
                    layout,
                    ptr::null(),
                    sections,
                    ptr::null(),
                    items,
                    AT_ONCE,
                    Some(&mut change)
                ),
                RMD_INVALID_ARGUMENT
            );
        }
        assert_eq!(
            rmd_collection_layout_scroll(None, 0.0),
            RMD_INVALID_ARGUMENT
        );
        let mut offset = MaybeUninit::uninit();
        let mut has_item = MaybeUninit::uninit();
        assert_eq!(
            rmd_collection_layout_offset_of_item(
                items.layout(),
                1,
                3,
                Some(&mut offset),
                Some(&mut has_item)
            ),
            RMD_INVALID_ARGUMENT
        );
        assert!(!has_item.assume_init());
        let mut count = MaybeUninit::uninit();
        assert_eq!(
            rmd_collection_layout_items_in(
                items.layout(),
                f64::NAN,
                1.0,
                ptr::null_mut(),
                0,
                Some(&mut count)
            ),
            RMD_INVALID_ARGUMENT
        );
    }
}
