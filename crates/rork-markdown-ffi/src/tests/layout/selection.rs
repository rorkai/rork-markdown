//! Tests of the exports that find the places of a selection.

use super::document::{EVERY_HEIGHT, TestDocument, output, value};
use super::*;

/// The texts of a selection, which are freed when this is dropped.
struct Texts(*mut RmdSelectedTexts);

impl Texts {
    fn new() -> Self {
        Self(rmd_selected_texts_create())
    }

    fn get(&self) -> Option<&RmdSelectedTexts> {
        // SAFETY: The texts live until this is dropped.
        unsafe { self.0.as_ref() }
    }
}

impl Drop for Texts {
    fn drop(&mut self) {
        // SAFETY: The texts come from this library, and nothing uses them afterward.
        unsafe { rmd_selected_texts_free(self.0) };
    }
}

fn document(markdown: &str) -> TestDocument {
    let document = TestDocument::new(markdown);
    assert_eq!(document.layout_visible(0.0..200.0).0, RMD_OK);
    document
}

fn caret_at(document: &TestDocument, texts: &Texts, (x, y): (f64, f64)) -> RmdCaret {
    // SAFETY: The document and the texts are valid, and there are no cards.
    value(|caret| unsafe {
        rmd_document_layout_caret_at(document.get(), texts.get(), x, y, ptr::null(), 0, caret)
    })
}

fn moved(document: &TestDocument, caret: RmdCaret, count: i64, is_by_lines: bool) -> RmdCaret {
    // SAFETY: The document and the caret are valid, and there are no cards and no texts.
    value(|moved| unsafe {
        let (layout, cards) = (document.get(), ptr::null());
        rmd_document_layout_move_caret(
            layout,
            None,
            Some(&caret),
            count,
            is_by_lines,
            cards,
            0,
            moved,
        )
    })
}

const fn selection(start: RmdDocumentPosition, end: RmdDocumentPosition) -> RmdDocumentSelection {
    RmdDocumentSelection {
        start,
        end,
        has_start: true,
        has_end: true,
    }
}

#[test]
fn a_caret_lies_at_a_point_and_moves() {
    let document = document("ab cd\n\nef\n");
    let texts = Texts::new();
    let first = caret_at(&document, &texts, (11.0, 5.0));
    assert_eq!(first.position.offset, 2);
    let (mut frame, mut has_frame) = (MaybeUninit::uninit(), MaybeUninit::uninit());
    // SAFETY: The document, the texts and the caret are valid, and there are no cards.
    let status = unsafe {
        rmd_document_layout_caret_frame(
            document.get(),
            texts.get(),
            Some(&first),
            2.0,
            ptr::null(),
            0,
            Some(&mut frame),
            Some(&mut has_frame),
        )
    };
    // SAFETY: The call wrote both outputs.
    let (frame, has_frame) = unsafe { (frame.assume_init(), has_frame.assume_init()) };
    assert_eq!((status, has_frame), (RMD_OK, true));
    assert_eq!((frame.left, frame.right), (10.0, 12.0));

    let below = moved(&document, first, 1, true);
    assert_ne!(below.position.fragment, first.position.fragment);
    assert_eq!(below.position.offset, 2);
    assert_eq!(moved(&document, below, -1, true), first);
    assert_eq!(moved(&document, first, 2, true), RmdCaret::default());
    assert_eq!(moved(&document, first, 4, false).position.offset, 0);
    assert_eq!(moved(&document, below, -3, false).position.offset, 5);

    // SAFETY: The document is valid, and there are no cards and no texts.
    let range: RmdDocumentSelection = value(|range| unsafe {
        rmd_document_layout_character_at(document.get(), None, 7.0, 5.0, ptr::null(), 0, range)
    });
    assert_eq!((range.start.offset, range.end.offset), (1, 2));
    assert!(range.has_start && range.has_end);

    let (mut order, mut has_order) = (MaybeUninit::uninit(), MaybeUninit::uninit());
    for (one, other, expected) in [(first, below, (-1, true)), (below, first, (1, true))] {
        // SAFETY: The document is valid, and the outputs point to storage.
        let order = unsafe {
            let (one, other) = (one.position, other.position);
            let (out, has_out) = (Some(&mut order), Some(&mut has_order));
            rmd_document_layout_position_order(document.get(), one, other, out, has_out);
            (order.assume_init(), has_order.assume_init())
        };
        assert_eq!(order, expected);
    }
}

/// The paragraph in the middle is too long for a frame and waits for a job.
#[test]
fn a_caret_passes_text_that_is_not_laid_out() {
    let document = TestDocument::new(&format!("ab\n\n{}\n\ncd\n", "word ".repeat(6)));
    assert_eq!(document.layout_visible_up_to(20, 0.0..10_000.0).0, RMD_OK);
    let texts = Texts::new();
    let first = caret_at(&document, &texts, (0.0, 5.0));
    let last = caret_at(&document, &texts, (100.0, 9_000.0));
    assert_eq!(last.position.offset, 2);
    for (count, is_by_lines) in [(3, false), (1, true)] {
        let below = moved(&document, first, count, is_by_lines);
        assert_eq!(below.position.fragment, last.position.fragment);
        assert_eq!(moved(&document, below, -count, is_by_lines), first);
    }
    assert_eq!(moved(&document, last, 1, false), RmdCaret::default());
}

/// The document keeps the lines of its last paragraph, whose source is long, and a view shows only its
/// first one again.
#[test]
fn a_caret_passes_text_whose_lines_are_gone() {
    let link = format!("[ef](/{})", "a".repeat(2_048));
    let mut document = TestDocument::new(&format!("ab\n\ncd\n\n{link}\n"));
    assert_eq!(document.layout_visible(0.0..10_000.0).0, RMD_OK);
    let job = document.take_job(false);
    document.run(job);
    // SAFETY: The document is valid.
    let status = unsafe { rmd_document_layout_discard_lines(document.get()) };
    assert_eq!(status, RMD_OK);
    assert_eq!(document.layout_visible(0.0..5.0).0, RMD_OK);
    let first = caret_at(&document, &Texts::new(), (0.0, 5.0));
    for (count, is_by_lines) in [(3, false), (1, true)] {
        let below = moved(&document, first, count, is_by_lines);
        assert_eq!(below.position.fragment.block, 3);
        assert_eq!(moved(&document, below, -count, is_by_lines), first);
    }
}

/// Holds the text of a document up to an offset, adds text and returns where the selection ends then.
fn end_after(markdown: &str, end: u32, more: &str) -> Option<u32> {
    let mut document = document(markdown);
    let texts = Texts::new();
    let start = caret_at(&document, &texts, (0.0, 5.0)).position;
    let selected = selection(
        start,
        RmdDocumentPosition {
            offset: end,
            ..start
        },
    );
    // SAFETY: The document, the texts and the selection are valid.
    let ask = |document: &TestDocument, is_held: bool| unsafe {
        let (layout, selected) = (document.get(), Some(&selected));
        value(|found| {
            if is_held {
                rmd_document_layout_kept_selection(layout, texts.get(), selected, found)
            } else {
                rmd_document_layout_whole_characters(layout, texts.get(), selected, found)
            }
        })
    };
    assert_eq!(ask(&document, false), selected);
    assert!(!ask(&document, true).has_end);
    let (layout, held) = (document.get(), Some(&selected));
    // SAFETY: The document, the texts and the selection are valid.
    let status = unsafe { rmd_document_layout_hold_selection(layout, texts.get(), held) };
    assert_eq!(status, RMD_OK);
    assert_eq!(ask(&document, true), selected);

    document.append(more);
    let job = document.take_job(false);
    document.run(job);
    let kept = ask(&document, true);
    assert_eq!(kept.has_start, kept.has_end);
    kept.has_end.then_some(kept.end.offset)
}

#[test]
fn a_selection_goes_on_while_the_text_before_its_ends_stays() {
    assert_eq!(end_after("One two", 7, " three"), Some(7));
    assert_eq!(end_after("One cafe", 8, "\u{301} two"), Some(9));
    assert_eq!(end_after("One &amp", 4, "; two"), Some(4));
    assert_eq!(end_after("One &amp", 7, "; two"), None);
}

/// Returns up to `capacity` areas of a selection in all heights, with their number.
fn areas(
    document: &TestDocument,
    selected: &RmdDocumentSelection,
    cards: &[RmdTouchCard],
    capacity: usize,
) -> (Vec<RmdSelectedArea>, usize) {
    let mut areas = vec![RmdSelectedArea::default(); capacity];
    let (start, end) = (EVERY_HEIGHT.start, EVERY_HEIGHT.end);
    // SAFETY: The document, the selection and the cards are valid, and the array has the capacity.
    let count = value(|count| unsafe {
        rmd_document_layout_selected_areas(
            document.get(),
            None,
            Some(selected),
            start,
            end,
            cards.as_ptr(),
            cards.len(),
            areas.as_mut_ptr(),
            capacity,
            count,
        )
    });
    areas.truncate(count);
    (areas, count)
}

/// The reader scrolled the code by 10 points.
#[test]
fn a_selection_covers_areas_on_and_beside_a_card() {
    let document = document("ab\n\n```\ncd\n```\n\nef\n");
    let texts = Texts::new();
    let first = caret_at(&document, &texts, (0.0, 5.0)).position;
    let last = caret_at(&document, &texts, (100.0, 190.0)).position;
    let blocks = document.blocks(EVERY_HEIGHT);
    let code = blocks[1];
    let card = RmdTouchCard {
        fragment: RmdFragmentId {
            block: code.id,
            version: code.version,
            element: 0,
        },
        line: 0,
        is_formula_part: false,
        frame: RmdFrame {
            left: 0.0,
            top: code.top,
            right: 100.0,
            bottom: code.top + code.height,
        },
        left: 0.0,
        right: 100.0,
        offset: 5.0,
    };
    let selected = selection(first, last);
    let (found, count) = areas(&document, &selected, &[card], 8);
    let shown = |area: &RmdSelectedArea| {
        let moved = area.uncut.right - area.frame.right;
        let ends = (area.contains_start, area.contains_end);
        (area.card, moved, ends)
    };
    let shown: Vec<_> = found.iter().map(shown).collect();
    let expected = [
        (1, 0.0, (true, false)),
        (0, 5.0, (false, false)),
        (1, 0.0, (false, true)),
    ];
    assert_eq!(shown, expected);
    assert_eq!(count, 3);
    assert_eq!(
        areas(&document, &selected, &[card], 1),
        (found[..1].to_vec(), 3)
    );
    let none = RmdDocumentSelection::default();
    assert_eq!(areas(&document, &none, &[], 0), (Vec::new(), 3));
}

fn hold(document: &TestDocument, texts: &Texts, selected: &RmdDocumentSelection) {
    let (layout, selected) = (document.get(), Some(selected));
    // SAFETY: The document, the texts and the selection are valid.
    let status = unsafe { rmd_document_layout_hold_selection(layout, texts.get(), selected) };
    assert_eq!(status, RMD_OK);
}

/// Returns the edges of the carets at some offsets of an element.
fn carets(
    document: &TestDocument,
    texts: Option<&RmdSelectedTexts>,
    element: RmdDocumentPosition,
) -> [[f64; 4]; 3] {
    [0, 3, 7].map(|offset| {
        let caret = RmdCaret {
            position: RmdDocumentPosition { offset, ..element },
            is_upstream: false,
        };
        let mut has_frame = MaybeUninit::uninit();
        // SAFETY: The document, the texts and the caret are valid, and there are no cards.
        let frame: RmdFrame = value(|frame| unsafe {
            let (layout, cards, out) = (document.get(), ptr::null(), Some(&mut has_frame));
            rmd_document_layout_caret_frame(layout, texts, Some(&caret), 2.0, cards, 0, frame, out)
        });
        [frame.left, frame.top, frame.right, frame.bottom]
    })
}

/// Adds text to a document and returns whether the texts of a selection up to its last element still have
/// the lines of that element, or up to the first one when `is_held_to_end` is false.
fn keeps_lines(arriving: &str, is_held_to_end: bool) -> bool {
    let mut document = document(&format!("First\n\n{arriving}"));
    let texts = Texts::new();
    let first = caret_at(&document, &texts, (0.0, 5.0)).position;
    let last = caret_at(&document, &texts, (100.0, 190.0)).position;
    assert_ne!(first.fragment, last.fragment);
    let end = if is_held_to_end { last } else { first };
    hold(&document, &texts, &selection(first, end));
    document.append(" more");
    let job = document.take_job(false);
    document.run(job);
    document.host().requests.clear();
    let found = carets(&document, texts.get(), last);
    let keeps_lines = document.host().requests.is_empty();
    assert_eq!(found, carets(&document, None, last), "{arriving}");
    keeps_lines
}

#[test]
fn a_selection_keeps_the_lines_around_its_ends_while_text_arrives() {
    for arriving in [
        "One two",
        "- One *two* $x$",
        "| a | b |\n|---|---|\n| One | two",
        "```\nlet one",
    ] {
        assert!(keeps_lines(arriving, true), "{arriving}");
    }
    assert!(!keeps_lines("One two", false));
}

#[test]
fn a_finger_stays_on_the_character_that_it_landed_on() {
    let mut document = document("One two");
    // SAFETY: The document is valid, and there are no cards.
    let touched = value(|touched| unsafe {
        rmd_document_layout_touched_text(document.get(), 22.0, 5.0, ptr::null(), 0, touched)
    });
    document.append("three four five six seven");
    let job = document.take_job(false);
    document.run(job);
    let (mut y, mut has_point) = (MaybeUninit::uninit(), MaybeUninit::uninit());
    // SAFETY: The document and the touch are valid, and the call writes its outputs.
    let (x, y, has_point) = unsafe {
        let x = value(|x| {
            let (layout, touched) = (document.get(), touched.as_ref());
            let outputs = (Some(&mut y), Some(&mut has_point));
            rmd_document_layout_touched_point(layout, None, touched, x, outputs.0, outputs.1)
        });
        (x, y.assume_init(), has_point.assume_init())
    };
    assert_eq!((x, y, has_point), (22.0, 5.0, true));
    // SAFETY: The touch comes from this library, and nothing uses it afterward.
    unsafe { rmd_touched_text_free(touched) };
}

#[test]
fn the_places_of_a_selection_need_their_arguments() {
    let document = document("ab\n");
    let (layout, cards) = (document.get(), ptr::null());
    let none = (RMD_INVALID_ARGUMENT, RmdCaret::default());
    // SAFETY: Null arguments need nothing else, and the other ones are valid.
    unsafe {
        let caret =
            output(|caret| rmd_document_layout_caret_at(None, None, 0.0, 0.0, cards, 0, caret));
        assert_eq!(caret, none);
        let caret =
            output(|caret| rmd_document_layout_caret_at(layout, None, 0.0, 0.0, cards, 1, caret));
        assert_eq!(caret, none);
        let caret = output(|caret| {
            rmd_document_layout_caret_at(layout, None, f64::NAN, 0.0, cards, 0, caret)
        });
        assert_eq!(caret, (RMD_OK, RmdCaret::default()));
        let caret = output(|caret| {
            rmd_document_layout_move_caret(layout, None, None, 1, false, cards, 0, caret)
        });
        assert_eq!(caret, none);
        let selected = RmdDocumentSelection::default();
        let kept =
            output(|kept| rmd_document_layout_kept_selection(layout, None, Some(&selected), kept));
        assert_eq!(kept, (RMD_INVALID_ARGUMENT, selected));
        let status = rmd_document_layout_hold_selection(layout, None, Some(&selected));
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        rmd_selected_texts_free(ptr::null_mut());
    }
}

/// The line of the paragraph holds 20 letters. The formula of the last text lies between the offsets 3
/// and 6.
#[test]
fn a_line_a_paragraph_and_a_word_lie_around_a_place() {
    let document = document("aaaaaaaaa aaaaaaaaa aaa\n\nb ($z$)\n");
    let texts = Texts::new();
    let first = caret_at(&document, &texts, (25.0, 5.0)).position;
    let around = |offset, is_upstream, is_line| -> RmdDocumentSelection {
        let caret = RmdCaret {
            position: RmdDocumentPosition { offset, ..first },
            is_upstream,
        };
        // SAFETY: The document, the texts and the caret are valid.
        value(|range| unsafe {
            let (layout, texts) = (document.get(), texts.get());
            rmd_document_layout_text_around(layout, texts, Some(&caret), is_line, range)
        })
    };
    assert_eq!(offsets(around(5, false, true)), Some((0, 20)));
    assert_eq!(offsets(around(20, true, true)), Some((0, 20)));
    assert_eq!(offsets(around(20, false, true)), Some((20, 23)));
    assert_eq!(offsets(around(20, false, false)), Some((0, 23)));

    let last = caret_at(&document, &texts, (0.0, 190.0)).position;
    let at = |offset| RmdDocumentPosition { offset, ..last };
    for (place, is_forward, word, found) in [
        (2, true, (2, 5), (2, 3)),
        (3, true, (2, 5), (3, 6)),
        (6, false, (4, 7), (3, 6)),
    ] {
        let word = selection(at(word.0), at(word.1));
        // SAFETY: The document, the texts, the place and the word are valid.
        let range = value(|range| unsafe {
            rmd_document_layout_word_beside_formulas(
                document.get(),
                texts.get(),
                Some(&at(place)),
                is_forward,
                Some(&word),
                range,
            )
        });
        assert_eq!(offsets(range), Some(found), "{place}");
    }
}

fn offsets(range: RmdDocumentSelection) -> Option<(u32, u32)> {
    (range.has_start && range.has_end).then_some((range.start.offset, range.end.offset))
}

/// Each letter is 5 points wide. The card starts 10 points from the left, and the reader scrolled the
/// code by 5 points.
#[test]
fn a_touch_finds_a_character_that_shows_for_a_hidden_word() {
    let document = document("```\naa bb\n```\n");
    let texts = Texts::new();
    let first = caret_at(&document, &texts, (0.0, 15.0)).position;
    let code = document.blocks(EVERY_HEIGHT)[0];
    let card = RmdTouchCard {
        fragment: first.fragment,
        line: 0,
        is_formula_part: false,
        frame: RmdFrame {
            left: 0.0,
            top: code.top,
            right: 100.0,
            bottom: code.top + code.height,
        },
        left: 10.0,
        right: 100.0,
        offset: 5.0,
    };
    let at = |offset| RmdDocumentPosition { offset, ..first };
    for (word, shown) in [((0, 2), Some((3, 4))), ((3, 5), None)] {
        let word = selection(at(word.0), at(word.1));
        // SAFETY: The document, the texts, the card and the word are valid.
        let range = value(|range| unsafe {
            let (layout, texts) = (document.get(), texts.get());
            let word = Some(&word);
            rmd_document_layout_shown_character(
                layout,
                texts,
                10.0,
                15.0,
                &raw const card,
                1,
                word,
                range,
            )
        });
        assert_eq!(offsets(range), shown);
    }
}
