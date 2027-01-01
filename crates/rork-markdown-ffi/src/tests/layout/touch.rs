//! Tests of the exports that tell what a touch means.

use super::document::{TestDocument, output};
use super::*;

const REACH: RmdTaskReach = RmdTaskReach {
    shortest_side: 44.0,
    past_left: 8.0,
    past_right: 8.0,
};

/// Returns a document with a link at 10 points from the left, a task 18 points from the top and a
/// table with a link 36 points from the top.
fn document() -> TestDocument {
    let document = TestDocument::new("a [b](/b)\n\n- [ ] c\n\n| [d](/d) |\n|---|\n");
    assert_eq!(document.layout_visible(0.0..200.0).0, RMD_OK);
    document
}

fn link_at(
    document: &TestDocument,
    point: (f64, f64),
    cards: &[RmdTouchCard],
) -> (RmdStatus, RmdTouchedLink) {
    link_within(document, point, 0.0, cards)
}

fn link_within(
    document: &TestDocument,
    (x, y): (f64, f64),
    reach: f64,
    cards: &[RmdTouchCard],
) -> (RmdStatus, RmdTouchedLink) {
    let (cards, count) = (cards.as_ptr(), cards.len());
    // SAFETY: The document and the cards are valid.
    output(|link| unsafe {
        rmd_document_layout_link_at(document.get(), x, y, reach, cards, count, link)
    })
}

fn task_box_at(
    document: &TestDocument,
    (x, y): (f64, f64),
    cards: &[RmdTouchCard],
) -> (RmdStatus, RmdTouchedTaskBox) {
    let (cards, count, reach) = (cards.as_ptr(), cards.len(), Some(&REACH));
    // SAFETY: The document, the reach and the cards are valid.
    output(|task_box| unsafe {
        rmd_document_layout_task_box_at(document.get(), x, y, reach, cards, count, task_box)
    })
}

#[test]
fn a_touch_finds_a_link_and_the_box_of_a_task() {
    let document = document();
    let (status, link) = link_at(&document, (13.0, 5.0), &[]);
    assert_eq!((status, link.text_start), (RMD_OK, 2));
    assert_eq!(link.fragment.block, document.blocks(0.0..5.0)[0].id);
    assert_ne!(link.fragment.version, 0);
    let none = (RMD_OK, RmdTouchedLink::default());
    assert_eq!(link_at(&document, (5.0, 5.0), &[]), none);
    let found = (RMD_OK, link);
    assert_eq!(link_within(&document, (5.0, 5.0), 5.1, &[]), found);
    assert_eq!(link_within(&document, (5.0, 5.0), 5.0, &[]), none);

    let (status, task_box) = task_box_at(&document, (-7.0, 23.0), &[]);
    assert_eq!(status, RMD_OK);
    assert_eq!(task_box.fragment.block, document.blocks(23.0..24.0)[0].id);
    assert_eq!((task_box.marker_start, task_box.is_checked), (13, false));
    let (frame, area) = (task_box.frame, task_box.touch_area);
    assert_eq!((frame.left, frame.right), (3.0, 15.0));
    assert_eq!((area.left, area.right), (-8.0, 19.0));
    assert_eq!((area.top, area.bottom), (1.0, 45.0));
    let none = (RMD_OK, RmdTouchedTaskBox::default());
    assert_eq!(task_box_at(&document, (13.0, 5.0), &[]), none);
}

#[test]
fn a_card_moves_its_link_and_covers_a_box() {
    let document = document();
    let (_, link) = link_at(&document, (4.0, 41.0), &[]);
    assert_eq!(task_box_at(&document, (17.0, 41.0), &[]).1.marker_start, 13);
    let mut card = RmdTouchCard {
        fragment: RmdFragmentId {
            block: link.fragment.block,
            ..RmdFragmentId::default()
        },
        line: 0,
        is_formula_part: false,
        frame: RmdFrame {
            left: 0.0,
            top: 36.0,
            right: 100.0,
            bottom: 46.0,
        },
        left: 1.0,
        right: 99.0,
        offset: -30.0,
    };
    assert_eq!(
        link_at(&document, (4.0, 41.0), &[card]).1.fragment.version,
        0
    );
    assert_eq!(link_at(&document, (34.0, 41.0), &[card]).1, link);
    let none = RmdTouchedTaskBox::default();
    assert_eq!(task_box_at(&document, (17.0, 41.0), &[card]).1, none);

    card.fragment = link.fragment;
    card.is_formula_part = true;
    assert_eq!(link_at(&document, (34.0, 41.0), &[card]).1, link);
    card.line = 1;
    assert_eq!(link_at(&document, (4.0, 41.0), &[card]).1, link);
}

#[test]
fn a_document_tells_whether_it_has_a_link() {
    let document = document();
    let has_link = |address: &[u8]| {
        // SAFETY: The document and the address are valid.
        output(|has_link| unsafe {
            rmd_document_layout_has_link(document.get(), address.as_ptr(), address.len(), has_link)
        })
    };
    let addresses: [&[u8]; 5] = [b"/b", b"/d", b"/c", b"", b"/b\xff"];
    let expected = [true, true, false, false, false].map(|has_link| (RMD_OK, has_link));
    assert_eq!(addresses.map(has_link), expected);
}

#[test]
fn a_touch_needs_a_place() {
    let document = document();
    let no_link = (RMD_INVALID_ARGUMENT, RmdTouchedLink::default());
    let no_box = (RMD_INVALID_ARGUMENT, RmdTouchedTaskBox::default());
    for point in [(f64::NAN, 5.0), (13.0, f64::NAN)] {
        assert_eq!(link_at(&document, point, &[]), no_link);
        assert_eq!(task_box_at(&document, point, &[]), no_box);
    }
    for reach in [f64::NAN, f64::INFINITY, -1.0] {
        assert_eq!(link_within(&document, (13.0, 5.0), reach, &[]), no_link);
    }
    let layout = document.get();
    let (x, y, cards) = (13.0, 5.0, ptr::null());
    // SAFETY: Null arguments need nothing else, and the other ones are valid.
    unsafe {
        let link = output(|link| rmd_document_layout_link_at(layout, x, y, 0.0, cards, 1, link));
        assert_eq!(link, no_link);
        let task_box = output(|task_box| {
            rmd_document_layout_task_box_at(layout, x, y, None, cards, 0, task_box)
        });
        assert_eq!(task_box, no_box);
        let status = rmd_document_layout_link_at(layout, x, y, 0.0, cards, 0, None);
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        let has_link =
            output(|has_link| rmd_document_layout_has_link(layout, ptr::null(), 1, has_link));
        assert_eq!(has_link, (RMD_INVALID_ARGUMENT, false));
    }
}
