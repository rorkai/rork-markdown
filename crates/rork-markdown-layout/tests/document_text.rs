//! Moves carets through whole documents and finds what a selection covers there.

mod kept_text;
mod written_font;
mod written_platform;

use std::fs;
use std::ops::Range;
use std::path::Path;

use rork_markdown_layout::document::{
    CardContent, Caret, DocumentLayout, DocumentText, Frame, KeptFragments, KeptTexts, LaidOutText,
    LineHost, PlacedCard, SelectedArea, TextPosition, TextSelection, TextUnit,
};
use rork_markdown_layout::element_layout::ElementLayouts;
use rork_markdown_layout::font_state::CellPlacement;
use rork_markdown_layout::geometry::Affinity;

use kept_text::KeptText;
use written_font::Result;
use written_platform::{Platform, Shown, WrittenDocument, document_style, lay_out};

/// Returns the number of an element from the top of the document and an offset in its text.
fn numbered(layout: &DocumentLayout<Shown>, position: TextPosition) -> (usize, u32) {
    let fragments = layout.fragments(0.0..f64::INFINITY);
    let above = fragments.take_while(|place| place.id != position.fragment);
    (above.count(), position.offset)
}

/// Returns the caret before the text at an offset of the element with a number from the top.
fn caret(layout: &DocumentLayout<Shown>, element: usize, offset: u32) -> Result<Caret> {
    let place = layout.fragments(0.0..f64::INFINITY).nth(element);
    Ok(Caret {
        position: TextPosition {
            fragment: place.ok_or("no element")?.id,
            offset,
        },
        affinity: Affinity::Downstream,
    })
}

/// Returns where a caret stops that moves by a unit from one end of a document to the other.
fn stops(markdown: &str, unit: TextUnit, is_forward: bool) -> Result<Vec<(usize, u32)>> {
    let layout = lay_out(markdown, true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let whole = text.whole_text().ok_or("no text")?;
    let start = if is_forward { whole.start } else { whole.end };
    let mut caret = Caret {
        position: start,
        affinity: Affinity::Downstream,
    };
    let mut stops = Vec::new();
    loop {
        let next = if is_forward {
            text.caret_after(caret, unit)
        } else {
            text.caret_before(caret, unit)
        };
        let Some(next) = next else {
            return Ok(stops);
        };
        caret = next;
        stops.push(numbered(&layout, caret.position));
    }
}

#[test]
fn a_caret_moves_by_characters_and_words_from_block_to_block() -> Result {
    let text = "Hi $x$!\n\n---\n\na bc";
    let characters = stops(text, TextUnit::Character, true)?;
    let expected = [
        (0, 1),
        (0, 2),
        (0, 3),
        (0, 6),
        (0, 7),
        (1, 0),
        (1, 1),
        (2, 0),
        (2, 1),
        (2, 2),
        (2, 3),
        (2, 4),
    ];
    assert_eq!(characters, expected);
    let mut back = stops(text, TextUnit::Character, false)?;
    back.reverse();
    back.push((2, 4));
    assert_eq!(back[0], (0, 0));
    assert_eq!(back[1..], expected);

    let words = stops(text, TextUnit::Word, true)?;
    assert_eq!(words, [(0, 2), (0, 6), (2, 1), (2, 4)]);
    let words = stops(text, TextUnit::Word, false)?;
    assert_eq!(words, [(2, 2), (2, 0), (0, 3), (0, 0)]);
    let words = stops("a!\n\n!", TextUnit::Word, true)?;
    assert_eq!(words, [(0, 1), (1, 1)]);
    Ok(())
}

#[test]
fn a_caret_moves_by_paragraphs_to_the_next_one_with_text() -> Result {
    let text = "> aa\n>\n> bb\n\ncc";
    assert_eq!(
        stops(text, TextUnit::Paragraph, true)?,
        [(0, 2), (0, 5), (1, 2)]
    );
    assert_eq!(
        stops(text, TextUnit::Paragraph, false)?,
        [(1, 0), (0, 3), (0, 0)]
    );
    assert_eq!(stops(text, TextUnit::Document, true)?, [(1, 2)]);
    Ok(())
}

/// The lines hold 19, 1 and 8 letters. The caret starts after the ninth letter.
#[test]
fn a_caret_keeps_its_column_across_a_short_line() -> Result {
    let layout = lay_out("aaaaaaaaaaaaaaaaaaa\\\na\n\naaaaaaaa", true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let start = caret(&layout, 0, 9)?;
    let x = text.caret_frame(start).ok_or("no caret")?.left;
    assert_eq!(x, 45.0);
    let short = text.caret_below(start, x).ok_or("no line below")?;
    assert_eq!(numbered(&layout, short.position), (0, 21));
    let last = text.caret_below(short, x).ok_or("no line below")?;
    assert_eq!(numbered(&layout, last.position), (1, 8));
    assert_eq!(text.caret_below(last, x), None);
    let short = text.caret_above(last, x).ok_or("no line above")?;
    let first = text.caret_above(short, x).ok_or("no line above")?;
    assert_eq!(first, start);
    assert_eq!(text.caret_above(first, x), None);
    Ok(())
}

/// The first line of 20 characters ends with a space, after which the paragraph wraps.
#[test]
fn a_caret_moves_to_the_ends_of_its_line() -> Result {
    let layout = lay_out("aaaaaaaaa aaaaaaaaa aaa", true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let start = caret(&layout, 0, 5)?;
    let end = text.caret_after(start, TextUnit::Line).ok_or("no end")?;
    assert_eq!(
        (end.position.offset, end.affinity),
        (20, Affinity::Upstream)
    );
    assert_eq!(text.caret_after(end, TextUnit::Line), Some(end));
    assert_eq!(
        text.caret_before(end, TextUnit::Line),
        Some(caret(&layout, 0, 0)?)
    );
    let next = caret(&layout, 0, 20)?;
    assert_eq!(text.caret_before(next, TextUnit::Line), Some(next));

    let layout = lay_out("a\u{c}b", true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let start = caret(&layout, 0, 0)?;
    let end = text.caret_after(start, TextUnit::Line).ok_or("no end")?;
    assert_eq!(end.position.offset, 1);
    Ok(())
}

#[test]
fn a_press_finds_the_word_under_it() -> Result {
    let layout = lay_out("aa, bbb\n\n| a c |\n| - |", true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let mut range = |x: f64, y: f64, unit| -> Result<(usize, Range<u32>)> {
        let range = text.range_at(x, y, unit).ok_or("no text")?;
        let (element, start) = numbered(&layout, range.start);
        Ok((element, start..range.end.offset))
    };
    assert_eq!(range(3.0, 5.0, TextUnit::Word)?, (0, 0..2));
    assert_eq!(range(11.0, 5.0, TextUnit::Word)?, (0, 2..3));
    assert_eq!(range(13.0, 5.0, TextUnit::Word)?, (0, 2..3));
    assert_eq!(range(16.0, 5.0, TextUnit::Word)?, (0, 3..4));
    assert_eq!(range(19.0, 5.0, TextUnit::Word)?, (0, 4..7));
    assert_eq!(range(99.0, -40.0, TextUnit::Word)?, (0, 4..7));
    assert_eq!(range(13.0, 5.0, TextUnit::Character)?, (0, 2..3));
    assert_eq!(range(13.0, 5.0, TextUnit::Line)?, (0, 0..7));
    assert_eq!(range(13.0, 500.0, TextUnit::Paragraph)?, (1, 0..3));
    let whole = text.range_at(13.0, 5.0, TextUnit::Document);
    assert_eq!(whole, text.whole_text());
    Ok(())
}

/// The formatting inside a link cuts it into pieces, and two links can stand side by side.
#[test]
fn a_place_in_a_link_finds_its_whole_text() -> Result {
    let layout = lay_out("a[b*c*d](/x)[e](/y) f", true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let mut link_at = |offset| -> Result<Option<Range<u32>>> {
        let link = text.link_at(caret(&layout, 0, offset)?.position);
        Ok(link.map(|link| link.start.offset..link.end.offset))
    };
    let mut links = Vec::new();
    for offset in 0..8 {
        links.push(link_at(offset)?);
    }
    let (first, second) = (Some(1..4), Some(4..5));
    let expected = [
        None,
        first.clone(),
        first.clone(),
        first,
        second,
        None,
        None,
        None,
    ];
    assert_eq!(links, expected);
    Ok(())
}

#[test]
fn a_selection_covers_only_the_shown_heights_and_marks_its_ends() -> Result {
    let layout = lay_out("aaaa\n\naaaa\n\naaaa", true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let selection: TextSelection =
        (caret(&layout, 0, 1)?.position..caret(&layout, 2, 3)?.position).into();
    let mut areas = |selection: TextSelection, heights: Range<f64>| -> Vec<_> {
        let areas = text.selection_areas(&selection, heights);
        let area = |area: &SelectedArea| {
            let frame = area.frame;
            let ends = (area.contains_start, area.contains_end);
            (frame.left, frame.top, frame.right, frame.bottom, ends)
        };
        areas.iter().map(area).collect()
    };
    let first = (5.0, 0.0, 20.0, 10.0, (true, false));
    let second = (0.0, 10.0, 20.0, 20.0, (false, false));
    let last = (0.0, 20.0, 15.0, 30.0, (false, true));
    assert_eq!(areas(selection, 0.0..100.0), [first, second, last]);
    assert_eq!(areas(selection, 12.0..18.0), [second]);
    let without_start = TextSelection {
        start: None,
        ..selection
    };
    let without_end = TextSelection {
        end: None,
        ..selection
    };
    let first_line = (0.0, 0.0, 20.0, 10.0, (false, false));
    let last_line = (0.0, 20.0, 20.0, 30.0, (false, false));
    let all = 0.0..100.0;
    assert_eq!(
        areas(without_start, all.clone()),
        [first_line, second, last]
    );
    assert_eq!(areas(without_end, all.clone()), [first, second, last_line]);
    let without_ends = TextSelection {
        start: None,
        end: None,
    };
    let whole = areas(without_ends, all);
    assert_eq!(whole, [first_line, second, last_line]);
    for selection in [selection, without_start, without_end] {
        assert_eq!(text.whole_characters(&selection), Some(selection));
    }
    Ok(())
}

/// The reader scrolled the card by 45 points, which hides the text of the first column. The second
/// column starts 15 points right of the edge of the card, and its text ends 15 points before the
/// other edge.
#[test]
fn a_selection_on_a_card_moves_with_it_and_ends_at_its_edges() -> Result {
    let place = |left| CellPlacement {
        left,
        width: 40.0,
        text_width: f64::INFINITY,
    };
    let table = "| aaaa | aaaa |\n| - | - |";
    let layout = lay_out(table, true, Some(&[place(10.0), place(60.0)]))?;
    let fragment = layout.fragments(0.0..100.0).next().ok_or("no row")?;
    let cards = [PlacedCard {
        content: CardContent::Block(fragment.id.block),
        frame: Frame {
            left: 0.0,
            top: 0.0,
            right: 50.0,
            bottom: 100.0,
        },
        columns: 0.0..50.0,
        offset: 45.0,
    }];
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &cards, &mut kept);
    let found = text.caret_at(26.0, 5.0).ok_or("no caret")?;
    assert_eq!(found.position.offset, 7);
    assert_eq!(text.caret_frame(found).ok_or("no frame")?.left, 25.0);
    for (x, offset) in [(-5.0, 5), (2.0, 5), (70.0, 9)] {
        let found = text.caret_at(x, 5.0).ok_or("no caret")?;
        assert_eq!(found.position.offset, offset, "{x}");
    }
    let whole = text.whole_text().ok_or("no text")?;
    let areas = text.selection_areas(&whole.into(), 0.0..100.0);
    assert_eq!(edges(&areas), [(15.0, 35.0)]);
    Ok(())
}

/// Each letter and each space is 5 points wide, and a card hides part of the text on its left. A
/// press on the space after a hidden word, beside a hidden cell or beside the card finds the word that
/// shows, and one on a letter still finds its word when the card cuts it.
#[test]
fn a_press_at_the_edge_of_a_card_finds_a_word_that_shows() -> Result {
    let word_at = |markdown, cells: Option<&[CellPlacement]>, offset, x| -> Result<_> {
        let layout = lay_out(markdown, true, cells)?;
        let first = caret(&layout, 0, 0)?.position;
        let mut card = card(CardContent::Block(first.fragment.block), offset);
        card.columns = 10.0..40.0;
        let cards = [card];
        let mut kept = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &cards, &mut kept);
        let word = text.range_at(x, 5.0, TextUnit::Word).ok_or("no word")?;
        Ok(word.start.offset..word.end.offset)
    };
    let code = "```\naaa bbb ccc ddd\n```";
    for x in [-20.0, 9.0, 10.0, 11.0, 14.0, 16.0] {
        assert_eq!(word_at(code, None, 5.0, x)?, 4..7, "{x}");
    }
    assert_eq!(word_at(code, None, 4.0, 10.5)?, 0..3);
    assert_eq!(word_at(code, None, 4.0, 11.5)?, 4..7);
    for x in [39.0, 40.0, 41.0, 90.0] {
        assert_eq!(word_at(code, None, 0.0, x)?, 4..7, "{x}");
    }
    let spaces = "```\naaa   bbb\n```";
    for x in [9.0, 11.0] {
        assert_eq!(word_at(spaces, None, 5.0, x)?, 6..9, "{x}");
    }
    let place = |left| CellPlacement {
        left,
        width: 30.0,
        text_width: f64::INFINITY,
    };
    let places = [place(0.0), place(40.0), place(80.0)];
    let table = "| aaa | bbb | ccc |\n| - | - | - |";
    for x in [9.0, 10.0, 12.0] {
        assert_eq!(word_at(table, Some(&places), 12.0, x)?, 4..7, "{x}");
    }
    let formulas = "| aaa | $x$ | bbb |\n| - | - | - |";
    for x in [9.0, 10.0, 12.0] {
        assert_eq!(word_at(formulas, Some(&places), 12.0, x)?, 4..7, "{x}");
    }
    Ok(())
}

/// Each letter and each space is 5 points wide. The card shows the text from the first space on, or 1
/// point of the letter before it when the reader scrolled 1 point less.
#[test]
fn a_touch_finds_the_closest_character_that_shows_for_a_word_that_a_card_hides() -> Result {
    let shown_for = |markdown, scrolled, word: Range<u32>, x| -> Result<_> {
        let layout = lay_out(markdown, true, None)?;
        let first = caret(&layout, 0, 0)?.position;
        let mut card = card(CardContent::Block(first.fragment.block), scrolled);
        card.columns = 10.0..40.0;
        let cards = [card];
        let mut kept = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &cards, &mut kept);
        let at = |offset| TextPosition { offset, ..first };
        let shown = text.shown_character(x, 5.0, &(at(word.start)..at(word.end)));
        Ok(shown.map(|shown| shown.start.offset..shown.end.offset))
    };
    let code = "```\naaa bbb ccc ddd\n```";
    assert_eq!(shown_for(code, 5.0, 0..3, 11.0)?, Some(4..5));
    assert_eq!(shown_for(code, 5.0, 0..3, 9.0)?, Some(4..5));
    assert_eq!(shown_for(code, 5.0, 0..3, 90.0)?, Some(8..9));
    assert_eq!(shown_for(code, 5.0, 4..7, 9.0)?, None);
    assert_eq!(shown_for(code, 5.0, 2..8, 11.0)?, None);
    assert_eq!(
        shown_for("```\naaa   bbb\n```", 5.0, 0..3, 11.0)?,
        Some(6..7)
    );
    assert_eq!(shown_for(code, 4.0, 0..3, 10.5)?, None);
    assert_eq!(shown_for(code, 4.0, 0..3, 9.0)?, Some(4..5));
    Ok(())
}

/// The formula of the first text lies between the offsets 3 and 8, and that of the last one between 0
/// and 3. Only text that is laid out counts.
#[test]
fn a_formula_is_a_word_of_its_own_in_the_words_of_the_platform() -> Result {
    let layout = lay_out("a ($x+y$) b\n\ncc\n\n$z$ d", true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let at = |(element, offset)| -> Result<TextPosition> {
        Ok(caret(&layout, element, offset)?.position)
    };
    let mut word = |place, is_forward, start, end| -> Result<_> {
        let end_at = |end: Option<(usize, u32)>| end.map(at).transpose();
        let word = TextSelection {
            start: end_at(start)?,
            end: end_at(end)?,
        };
        let found = text.word_beside_formulas(at(place)?, is_forward, &word);
        let found = found.ok_or("no place")?;
        Ok([found.start, found.end].map(|end| end.map(|end| numbered(&layout, end))))
    };
    for (place, is_forward, start, end, found) in [
        ((0, 2), true, (0, 2), (0, 5), [(0, 2), (0, 3)]),
        ((0, 3), true, (0, 4), (0, 5), [(0, 3), (0, 8)]),
        ((0, 5), false, (0, 4), (0, 5), [(0, 3), (0, 8)]),
        ((0, 3), false, (0, 2), (0, 3), [(0, 2), (0, 3)]),
        ((0, 8), false, (0, 8), (0, 8), [(0, 3), (0, 8)]),
        ((0, 8), true, (0, 6), (0, 9), [(0, 8), (0, 9)]),
        ((0, 0), true, (0, 0), (0, 1), [(0, 0), (0, 1)]),
        ((0, 9), true, (0, 9), (2, 2), [(0, 9), (2, 0)]),
        ((1, 0), false, (0, 6), (1, 0), [(0, 8), (1, 0)]),
    ] {
        let found_word = word(place, is_forward, Some(start), Some(end))?;
        assert_eq!(found_word, found.map(Some), "{place:?} {is_forward}");
    }
    let next = word((1, 2), true, Some((1, 2)), None)?;
    assert_eq!(next, [Some((1, 2)), Some((2, 0))]);
    let last = word((2, 5), true, Some((2, 5)), None)?;
    assert_eq!(last, [Some((2, 5)), None]);

    let mut document = WrittenDocument::new(None)?;
    document.push("aa", false);
    document.add("\n\n$z$", false);
    let mut kept = KeptText(&document.layout);
    let mut text = DocumentText::new(&document.layout, &[], &mut kept);
    let end = caret(&document.layout, 0, 2)?.position;
    let rest = TextSelection {
        start: Some(end),
        end: None,
    };
    assert_eq!(text.word_beside_formulas(end, true, &rest), Some(rest));
    Ok(())
}

/// Each letter is 5 points wide, and the card shows 30 points of a table. A point in the space around
/// the hidden letters of a cell finds the letters that show, and one in an empty cell stays there. So
/// does one beside hidden letters when the card shows none at all.
#[test]
fn a_caret_beside_the_hidden_text_of_a_cell_goes_to_the_text_that_shows() -> Result {
    let place = |left| CellPlacement {
        left,
        width: 30.0,
        text_width: f64::INFINITY,
    };
    let places = [place(0.0), place(40.0), place(80.0)];
    let caret_at = |markdown, offset, x| -> Result<_> {
        let layout = lay_out(markdown, true, Some(&places))?;
        let first = caret(&layout, 0, 0)?.position;
        let mut card = card(CardContent::Block(first.fragment.block), offset);
        card.columns = 10.0..40.0;
        let cards = [card];
        let mut kept = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &cards, &mut kept);
        let found = text.caret_at(x, 5.0).ok_or("no caret")?;
        Ok(found.position.offset)
    };
    let full = "| aaa | bbb | ccc |\n| - | - | - |";
    assert_eq!(caret_at(full, 8.0, 11.0)?, 4);
    assert_eq!(caret_at(full, 4.0, 11.0)?, 3);
    let empty = "| aaa | | ccc |\n| - | - | - |";
    assert_eq!(caret_at(empty, 45.0, 12.0)?, 4);
    assert_eq!(caret_at(empty, 22.0, 11.0)?, 3);
    Ok(())
}

/// Returns a card across the whole document, which is 100 points wide.
fn card(content: CardContent, offset: f64) -> PlacedCard {
    PlacedCard {
        content,
        frame: Frame {
            left: 0.0,
            top: 0.0,
            right: 100.0,
            bottom: 100.0,
        },
        columns: 0.0..100.0,
        offset,
    }
}

/// Returns the left and right edges of the areas of a selection.
fn edges(areas: &[SelectedArea]) -> Vec<(f64, f64)> {
    let edges = |area: &SelectedArea| (area.frame.left, area.frame.right);
    areas.iter().map(edges).collect()
}

/// The reader scrolled the code by its first line's 20 letters that lie past the document.
#[test]
fn a_selection_covers_code_that_lies_past_the_width_of_the_document() -> Result {
    let code = format!("```\n{}\nbb\n```", "a".repeat(40));
    let layout = lay_out(&code, true, None)?;
    let first = caret(&layout, 0, 0)?.position;
    let cards = [card(CardContent::Block(first.fragment.block), 100.0)];
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &cards, &mut kept);
    let at = |offset| TextPosition { offset, ..first };
    let areas = text.selection_areas(&(at(25)..at(30)).into(), 0.0..100.0);
    assert_eq!(edges(&areas), [(25.0, 50.0)]);
    let uncut = areas.iter().map(|area| (area.uncut.left, area.card));
    assert_eq!(uncut.collect::<Vec<_>>(), [(125.0, Some(0))]);
    let areas = text.selection_areas(&(at(25)..at(41)).into(), 0.0..100.0);
    assert_eq!(edges(&areas), [(25.0, 100.0)]);
    let ends = |areas: &[SelectedArea]| -> Vec<_> {
        let ends = |area: &SelectedArea| (area.contains_start, area.contains_end);
        areas.iter().map(ends).collect()
    };
    let hidden = text.selection_areas(&(at(5)..at(30)).into(), 0.0..10.0);
    assert_eq!(edges(&hidden), [(0.0, 50.0)]);
    assert_eq!(ends(&hidden), [(false, true)]);
    let scrolled_out = (at(5)..at(10)).into();
    assert_eq!(text.selection_areas(&scrolled_out, 0.0..10.0), []);
    let hidden = text.selection_areas_with_hidden(&scrolled_out, 0.0..10.0);
    assert_eq!(edges(&hidden), [(0.0, 0.0)]);
    let found = text.caret_at(52.0, 5.0).ok_or("no caret")?;
    assert_eq!(found.position, at(30));
    Ok(())
}

/// The first line lies on a card of its own, as one with a wide formula does.
#[test]
fn a_point_on_the_card_of_some_code_means_no_text_above_it() -> Result {
    let layout = lay_out("aaaa\n\n```\nbbbb\n```\n", true, None)?;
    let code = layout.blocks().nth(1).ok_or("no code")?;
    let top = code.top - 40.0;
    let mut card = card(CardContent::Block(code.id), 0.0);
    card.frame.top = top;
    card.frame.bottom = code.top + code.height;
    let cards = [card];
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &cards, &mut kept);
    let mut block_at = |y| {
        text.caret_at(5.0, y)
            .map(|caret| caret.position.fragment.block)
    };
    assert_eq!(block_at(top + 1.0), Some(code.id));
    assert_ne!(block_at(top - 1.0), Some(code.id));
    Ok(())
}

/// The quotes move their text by 10 points. The card lies between that and 50 points, and the reader
/// scrolled its text by 20 points. The document is 100 points wide.
#[test]
fn the_indent_before_a_line_on_a_card_stays_in_place() -> Result {
    for (markdown, indent) in [
        ("> aa\n>\n> aaaaaaaaaa", (0.0, 10.0)),
        ("> אא\n>\n> אאאאאאאאאא", (50.0, 100.0)),
        ("> אא\n>\n> אאאאאא aaa", (50.0, 100.0)),
    ] {
        let layout = lay_out(markdown, true, None)?;
        let start = caret(&layout, 0, 0)?.position;
        let at = |offset| TextPosition { offset, ..start };
        let content = CardContent::Line {
            fragment: start.fragment,
            line: 1,
        };
        let mut on_line = card(content, 20.0);
        on_line.columns = 10.0..50.0;
        let cards = [on_line];
        let mut kept = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &cards, &mut kept);
        let in_line = text.selection_areas(&(at(3)..at(13)).into(), 0.0..100.0);
        assert!(in_line.iter().all(|area| area.card == Some(0)));
        let areas = text.selection_areas(&(start..at(13)).into(), 0.0..100.0);
        let (on_card, beside): (Vec<_>, Vec<_>) =
            areas[1..].iter().partition(|area| area.card.is_some());
        assert_eq!(edges(&beside), [indent], "{markdown}");
        assert_eq!(beside[0].uncut, beside[0].frame);
        assert_eq!(on_card.len(), in_line.len());
        let all = edges(&areas[1..]);
        assert!(all.windows(2).all(|pair| pair[0].1 <= pair[1].0), "{all:?}");
    }
    Ok(())
}

/// A reader who selects a long document and scrolls through it asks for each of its elements once.
#[test]
fn a_selection_keeps_fewer_elements_when_they_are_long() -> Result {
    for (length, count) in [(10, 128), (1_000, 100), (30_000, 8)] {
        let layout = lay_out(&"a".repeat(length), true, None)?;
        let id = caret(&layout, 0, 0)?.position.fragment;
        let element = KeptText(&layout).laid_out(id);
        let mut kept = KeptTexts::default();
        for serial in 0..200 {
            kept.element(serial, || element.clone());
        }
        let known = (0..200).filter(|&serial| kept.element(serial, || None).is_some());
        assert_eq!(known.count(), count, "{length}");
    }
    Ok(())
}

#[test]
fn a_line_on_a_card_moves_without_the_lines_around_it() -> Result {
    let layout = lay_out("aaaaaaaaaa\\\naaaaaaaaaa", true, None)?;
    let start = caret(&layout, 0, 0)?.position;
    let line = CardContent::Line {
        fragment: start.fragment,
        line: 0,
    };
    let mut cards = [card(line, 20.0)];
    cards[0].frame.bottom = 10.0;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &cards, &mut kept);
    let at = |offset| TextPosition { offset, ..start };
    let areas = text.selection_areas(&(at(6)..at(8)).into(), 0.0..100.0);
    assert_eq!(edges(&areas), [(10.0, 20.0)]);
    let areas = text.selection_areas(&(at(13)..at(15)).into(), 0.0..100.0);
    assert_eq!(edges(&areas), [(10.0, 20.0)]);
    let above = text.caret_at(11.0, 5.0).ok_or("no caret")?;
    assert_eq!(above.position.offset, 6);
    assert_eq!(text.caret_frame(above).ok_or("no frame")?.left, 10.0);
    let below = text.caret_below(above, 10.0).ok_or("no line")?;
    assert_eq!(below.position.offset, 13);
    assert_eq!(text.caret_frame(below).ok_or("no frame")?.left, 10.0);
    assert_eq!(text.caret_above(below, 10.0), Some(above));
    Ok(())
}

#[test]
fn a_selection_ends_when_the_document_loses_an_end_of_it() -> Result {
    let layout = lay_out("aa\n\nbb", true, None)?;
    let start = caret(&layout, 0, 0)?.position;
    let mut lost = start;
    lost.fragment.element = 1;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    assert_eq!(layout.position_order(start, lost), None);
    assert_eq!(text.copied(&(start..lost).into()).plain_text(), "");
    assert_eq!(text.selection_areas(&(start..lost).into(), 0.0..100.0), []);
    assert_eq!(text.whole_characters(&(start..lost).into()), None);
    Ok(())
}

/// The accent joins the last selected letter, and `&am` turns into `&` once its end arrives.
#[test]
fn a_selection_stays_while_the_text_before_its_ends_does() -> Result {
    for (text, piece, kept) in [
        ("aaaa\n\nbbbb", " ccc\n\ndd", Some(4)),
        ("aaaa\n\nbbbb", "\u{301} cc", Some(5)),
        ("aaaa\n\n- [ ] b", "\n- c", Some(2)),
        ("aaaa\n\nb&am", "p; c", None),
    ] {
        let mut document = WrittenDocument::new(None)?;
        document.push(text, false);
        let mut shown = KeptText(&document.layout);
        let mut selected = DocumentText::new(&document.layout, &[], &mut shown);
        let mut range = selected.whole_text().ok_or("no text")?;
        range.start.offset = 1;
        let selection = range.clone().into();
        let texts = [range.start, range.end].map(|position| {
            let place = document.layout.fragment(position.fragment);
            place.and_then(|place| place.fragment.value.as_ref()?.0.clone())
        });
        let [Some(first), Some(last)] = texts else {
            return Err("no text".into());
        };
        document.push(piece, false);
        let mut shown = KeptText(&document.layout);
        let mut selected = DocumentText::new(&document.layout, &[], &mut shown);
        let earlier = [Some(&first.text), Some(&last.text)];
        let found = selected.kept_selection(&selection, earlier);
        let found = found.and_then(|kept| kept.start.zip(kept.end));
        let found = found.map(|(start, end)| (start.offset, end.offset));
        assert_eq!(found, kept.map(|end| (1, end)), "{piece:?}");
    }
    Ok(())
}

/// Returns where a finger on a point of a text lies once a piece arrived, and how often that laid out
/// the text before it.
fn moved_finger(
    text: &str,
    (x, y): (f64, f64),
    piece: &str,
) -> Result<(Option<(f64, f64)>, usize)> {
    let mut document = WrittenDocument::new(None)?;
    document.push(text, false);
    let mut shown = KeptText(&document.layout);
    let landed = DocumentText::new(&document.layout, &[], &mut shown).touched_text(x, y);
    let mut touched = landed.ok_or("no text")?;
    document.push(piece, false);
    let mut shown = KeptText(&document.layout);
    let mut moved = DocumentText::new(&document.layout, &[], &mut shown);
    let mut platform = Platform::new(None)?;
    let mut count = 0;
    let mut point = None;
    for _ in 0..2 {
        point = moved.touched_point(&mut touched, |touched| {
            count += 1;
            touched.lay_out(&mut ElementLayouts::new(&mut LineHost(&mut platform)))
        });
    }
    Ok((point, count))
}

#[test]
fn a_finger_stays_on_the_character_that_it_landed_on() -> Result {
    let long = "a".repeat(30);
    for (text, point, piece, moved) in [
        ("aa aa", (7.0, 5.0), "\n\nb", (Some((7.0, 5.0)), 0)),
        ("aa aa", (20.0, 5.0), &long, (Some((5.0, 15.0)), 1)),
        ("aa &am", (2.0, 5.0), "p; c", (Some((2.0, 5.0)), 1)),
        ("aa &am", (25.0, 5.0), "p; c", (None, 1)),
    ] {
        assert_eq!(moved_finger(text, point, piece)?, moved, "{text:?}");
    }
    Ok(())
}

#[test]
fn a_selection_that_goes_on_in_the_next_document_holds_the_text_that_arrives() -> Result {
    let mut document = WrittenDocument::new(None)?;
    document.push("aaaa\n\nb&am", false);
    let selection = TextSelection {
        start: Some(caret(&document.layout, 0, 1)?.position),
        end: None,
    };
    let first = document.layout.fragments(0.0..10.0).next();
    let first = first.and_then(|place| place.fragment.value.as_ref()?.0.clone());
    let first = first.ok_or("no text")?;
    document.push("p; c\n\n- d", false);
    let mut shown = KeptText(&document.layout);
    let mut selected = DocumentText::new(&document.layout, &[], &mut shown);
    let kept = selected.kept_selection(&selection, [Some(&first.text), None]);
    assert_eq!(kept, Some(selection));
    let copy = selected.copied(&selection);
    assert_eq!(copy.plain_text(), "aaa\n\nb& c\n\n•\td");
    let areas = selected.selection_areas(&selection, 0.0..100.0);
    assert_eq!(areas.last().ok_or("no area")?.frame.top, 20.0);
    Ok(())
}

/// The formula lies between the offsets 2 and 61 on four lines, and only its ends have a caret.
#[test]
fn a_caret_passes_a_formula_that_wraps() -> Result {
    let formula = "$aaaaaaaaaaaa + aaaaaaaaaaaa + aaaaaaaaaaaa + aaaaaaaaaaaa$";
    let layout = lay_out(&format!("a {formula} a"), true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let start = caret(&layout, 0, 2)?;
    let below = text.caret_below(start, 12.0).ok_or("no line")?;
    assert_eq!(below.position.offset, 61);
    assert_eq!(text.caret_above(below, 12.0), Some(start));
    let mut line_at = |y| {
        let line = text.range_at(12.0, y, TextUnit::Line);
        line.map(|line| line.start.offset..line.end.offset)
    };
    let lines = [5.0, 15.0, 25.0, 35.0].map(&mut line_at);
    assert_eq!(lines, [0..61, 2..61, 2..61, 2..63].map(Some));
    Ok(())
}

/// The space and the joiner after it are one character, and the next line starts between them.
#[test]
fn a_caret_moves_by_a_line_to_a_whole_character() -> Result {
    let layout = lay_out("a \u{200D}aaaaaaaaaaaaaaaaaaa", true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let start = caret(&layout, 0, 0)?;
    let below = text.caret_below(start, 0.0).ok_or("no line")?;
    assert_eq!(below, caret(&layout, 0, 3)?);
    let above = text.caret_above(below, 1000.0).ok_or("no line")?;
    assert_eq!(above, caret(&layout, 0, 1)?);
    Ok(())
}

/// The marker of an item lies beside the first line of a card, so the line below it is the second.
#[test]
fn a_caret_moves_from_a_marker_to_the_line_below_the_one_beside_it() -> Result {
    let cell = CellPlacement {
        left: 20.0,
        width: 40.0,
        text_width: f64::INFINITY,
    };
    for (markdown, element, offset) in [
        ("- ```\n  aa\n  bb\n  ```", 1, 3),
        ("- | a |\n  | - |\n  | b |", 2, 0),
        ("- | a |\n  | - |\n\nbb", 2, 0),
    ] {
        let layout = lay_out(markdown, true, Some(&[cell]))?;
        let mut kept = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &[], &mut kept);
        let below = text.caret_below(caret(&layout, 0, 0)?, 0.0);
        let below = below.ok_or("no line")?.position;
        assert_eq!(numbered(&layout, below), (element, offset), "{markdown:?}");
    }
    Ok(())
}

/// A search that never ends would hang the app.
#[test]
fn a_point_that_is_not_finite_finds_nothing() -> Result {
    let numbers = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
    for markdown in ["aaaa\n\naaaa", "---", ""] {
        let layout = lay_out(markdown, true, None)?;
        let mut kept = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &[], &mut kept);
        for number in numbers {
            for (x, y) in [(number, 5.0), (5.0, number), (number, number)] {
                assert_eq!(text.caret_at(x, y), None);
                for unit in [TextUnit::Word, TextUnit::Document] {
                    assert_eq!(text.range_at(x, y, unit), None);
                }
            }
        }
    }
    let layout = lay_out("aaaa\n\naaaa", true, None)?;
    let first = caret(&layout, 0, 0)?;
    let card = PlacedCard {
        columns: 0.0..f64::INFINITY,
        ..card(CardContent::Block(first.position.fragment.block), 1000.0)
    };
    let cards = [card];
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &cards, &mut kept);
    let hidden = text.caret_at(-5.0, 5.0).ok_or("no caret")?;
    assert_eq!(hidden.position.offset, 4);
    let whole = text.whole_text().ok_or("no text")?.into();
    for number in numbers {
        let below = text.caret_below(first, number).ok_or("no line")?;
        assert_eq!(text.caret_above(below, -1000.0), Some(first));
        assert_eq!(text.selection_areas(&whole, number..number), []);
    }
    Ok(())
}

/// The formula lies between the offsets 2 and 7 of the first text.
#[test]
fn a_selection_without_text_gets_none_from_the_character_around_it() -> Result {
    for (markdown, offset, kept) in [("a $x+y$ b", 4, 2), ("ae\u{301}", 2, 1), ("aaa", 2, 2)] {
        let layout = lay_out(markdown, true, None)?;
        let mut kept_text = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &[], &mut kept_text);
        let place = caret(&layout, 0, offset)?.position;
        let whole = text.whole_characters(&(place..place).into());
        let expected = caret(&layout, 0, kept)?.position;
        assert_eq!(whole, Some((expected..expected).into()), "{markdown:?}");
    }
    Ok(())
}

/// Each line of the fixture has a document, a unit and where a caret stops that moves by it, forward
/// from the start of the text and back from its end. A stop is the number of an element and an offset
/// in its text.
#[test]
fn a_caret_moves_through_right_to_left_text_in_the_order_of_the_text() -> Result {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/caret-moves");
    let fixture = fs::read_to_string(folder.join("right-to-left.tsv"))?;
    let mut count = 0;
    for line in fixture.lines().skip(1) {
        let columns: Vec<&str> = line.split('\t').collect();
        let [markdown, unit, forward, backward] = columns[..] else {
            return Err(format!("{line:?} has other columns").into());
        };
        let markdown = markdown.replace("\\n", "\n");
        let unit = match unit {
            "character" => TextUnit::Character,
            "word" => TextUnit::Word,
            unit => return Err(format!("no unit {unit:?}").into()),
        };
        for (is_forward, expected) in [(true, forward), (false, backward)] {
            let stops = stops(&markdown, unit, is_forward)?;
            let stops = stops
                .iter()
                .map(|(element, offset)| format!("{element}:{offset}"));
            let stops: Vec<String> = stops.collect();
            assert_eq!(stops.join(" "), expected, "{markdown:?} by {unit:?}");
        }
        count += 1;
    }
    assert!(count > 0);
    Ok(())
}

/// Each letter is 5 points wide, and the text runs from 100 points to the left. The Latin word lies
/// between 55 and 75 points and runs to the right.
#[test]
fn an_arabic_text_selects_from_right_to_left() -> Result {
    let layout = lay_out("أهلا Rust بك\n\nسلام", true, None)?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    for (x, offset, word) in [
        (97.0, 1, 0..4),
        (72.0, 8, 5..9),
        (57.0, 5, 5..9),
        (47.0, 11, 10..12),
        (3.0, 12, 10..12),
    ] {
        let found = text.caret_at(x, 5.0).ok_or("no caret")?;
        assert_eq!(found.position.offset, offset, "{x}");
        let found = text.range_at(x, 5.0, TextUnit::Word).ok_or("no word")?;
        assert_eq!(found.start.offset..found.end.offset, word, "{x}");
    }
    let start = caret(&layout, 0, 0)?;
    let edge = text.caret_frame(start).ok_or("no caret")?.left;
    assert_eq!(edge, 100.0);
    assert_eq!(text.caret_below(start, edge), Some(caret(&layout, 1, 0)?));

    let range = caret(&layout, 0, 2)?.position..caret(&layout, 0, 7)?.position;
    let areas = text.selection_areas(&range.into(), 0.0..100.0);
    let areas: Vec<_> = areas
        .iter()
        .map(|area| {
            (
                area.frame.left,
                area.frame.right,
                area.contains_start,
                area.contains_end,
            )
        })
        .collect();
    assert_eq!(
        areas,
        [(55.0, 65.0, false, true), (75.0, 90.0, true, false)]
    );
    Ok(())
}

/// The first column lies right of the second one.
#[test]
fn an_arabic_table_goes_on_in_the_column_to_the_left() -> Result {
    let place = |left| CellPlacement {
        left,
        width: 40.0,
        text_width: f64::INFINITY,
    };
    let table = "| أهلا | بك |\n| - | - |\n| نعم | لا |";
    let layout = lay_out(table, true, Some(&[place(60.0), place(10.0)]))?;
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let second = text.caret_at(12.0, 8.0).ok_or("no caret")?;
    assert_eq!(numbered(&layout, second.position), (0, 7));
    let below = text.caret_below(second, 12.0).ok_or("no row below")?;
    assert_eq!(numbered(&layout, below.position), (1, 6));
    let above = text.caret_above(below, 12.0);
    assert_eq!(above, Some(second));
    Ok(())
}

#[test]
fn an_element_that_is_laid_out_again_is_the_one_that_shows() -> Result {
    let markdown = "aaaaaaaaaaaaaaa aaaaaaaaaaa\n\n- [x] a\n  ```\n  aa\n  ```\n\n> $a$\n\n| a a | b |\n| - | -: |\n| a | a |";
    let place = |left| CellPlacement {
        left,
        width: 12.0,
        text_width: f64::INFINITY,
    };
    let cells = [place(0.0), place(40.0)];
    let layout = lay_out(markdown, true, Some(&cells))?;
    let mut platform = Platform::new(Some(&cells))?;
    let mut elements = ElementLayouts::new(&mut platform);
    let mut count = 0;
    for place in layout.fragments(0.0..f64::INFINITY) {
        let again = layout
            .lay_out_again(place.id, &mut elements)
            .and_then(|shown| shown.0);
        let again = again.ok_or("no layout")?;
        let shown = place.fragment.value.as_ref();
        let shown = shown
            .and_then(|shown| shown.0.as_ref())
            .ok_or("no layout")?;
        assert_eq!(again.text, shown.text);
        assert_eq!(again.layout.fragment.lines, shown.layout.fragment.lines);
        assert_eq!(again.cells, shown.cells);
        count += 1;
    }
    assert_eq!(count, 6);
    Ok(())
}

/// The text of a quote starts further left in a narrow document.
#[test]
fn an_element_is_laid_out_again_at_the_width_that_shows() -> Result {
    let mut document = WrittenDocument::new(None)?;
    document.push("> ```\n> aa\n> ```", true);
    document.layout.did_draw();
    let mut platform = Platform::new(None)?;
    let mut elements = ElementLayouts::new(&mut platform);
    let kept = KeptFragments::All;
    document
        .layout
        .set_width_and_style(10.0, document_style(), kept, &mut elements);
    let place = document.layout.fragments(0.0..100.0).next();
    let place = place.ok_or("no code")?;
    let again = document.layout.lay_out_again(place.id, &mut elements);
    let again = again.and_then(|shown| shown.0).ok_or("no layout")?;
    let shown = place.fragment.value.as_ref();
    let shown = shown
        .and_then(|shown| shown.0.as_ref())
        .ok_or("no layout")?;
    assert_eq!(again.layout.fragment.lines, shown.layout.fragment.lines);
    Ok(())
}

#[test]
fn everything_can_be_selected_before_it_is_laid_out() -> Result {
    let mut document = WrittenDocument::new(None)?;
    document.add("aa *a*\n\n- a\n- aaa", true);
    let layout = &document.layout;
    assert_eq!(layout.fragments(0.0..f64::INFINITY).count(), 0);
    let mut kept = KeptText(layout);
    let mut text = DocumentText::new(layout, &[], &mut kept);
    let whole = text.whole_text().ok_or("no text")?;
    assert_eq!((whole.start.offset, whole.end.offset), (0, 5));
    assert_eq!(
        text.copied(&whole.clone().into()).plain_text(),
        "aa a\n\n•\ta\n•\taaa"
    );
    let mut platform = Platform::new(None)?;
    let mut elements = ElementLayouts::new(&mut platform);
    let last = layout.lay_out_again(whole.end.fragment, &mut elements);
    let last = last.and_then(|shown| shown.0).ok_or("no layout")?;
    assert_eq!(last.layout.fragment.lines.len(), 1);
    Ok(())
}
