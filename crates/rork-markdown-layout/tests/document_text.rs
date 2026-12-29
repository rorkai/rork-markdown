//! Moves carets through whole documents and finds what a selection covers there.

mod written_font;
mod written_platform;

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_layout::document::{
    CardContent, Caret, DocumentLayout, DocumentText, FragmentId, Frame, LaidOutText, PlacedCard,
    TextPosition, TextUnit,
};
use rork_markdown_layout::element_geometry::SelectionArea;
use rork_markdown_layout::element_layout::LaidOutElement;
use rork_markdown_layout::font_state::CellPlacement;
use rork_markdown_layout::geometry::Affinity;

use written_font::Result;
use written_platform::{Shown, lay_out};

/// The texts that the platform keeps with the fragments.
struct Kept<'a>(&'a DocumentLayout<Shown>);

impl LaidOutText for Kept<'_> {
    fn laid_out(&mut self, element: FragmentId) -> Option<Arc<LaidOutElement>> {
        self.0.fragment(element)?.fragment.value.0.clone()
    }
}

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
    let mut kept = Kept(&layout);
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
    let mut kept = Kept(&layout);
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
    let mut kept = Kept(&layout);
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
    Ok(())
}

#[test]
fn a_press_finds_the_word_under_it() -> Result {
    let layout = lay_out("aa, bbb\n\n| a c |\n| - |", true, None)?;
    let mut kept = Kept(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let mut range = |x: f64, y: f64, unit| -> Result<(usize, Range<u32>)> {
        let range = text.range_at(x, y, unit).ok_or("no text")?;
        let (element, start) = numbered(&layout, range.start);
        Ok((element, start..range.end.offset))
    };
    assert_eq!(range(3.0, 5.0, TextUnit::Word)?, (0, 0..2));
    assert_eq!(range(13.0, 5.0, TextUnit::Word)?, (0, 2..3));
    assert_eq!(range(19.0, 5.0, TextUnit::Word)?, (0, 4..7));
    assert_eq!(range(99.0, -40.0, TextUnit::Word)?, (0, 4..7));
    assert_eq!(range(13.0, 5.0, TextUnit::Character)?, (0, 2..3));
    assert_eq!(range(13.0, 5.0, TextUnit::Line)?, (0, 0..7));
    assert_eq!(range(13.0, 500.0, TextUnit::Paragraph)?, (1, 0..3));
    let whole = text.range_at(13.0, 5.0, TextUnit::Document);
    assert_eq!(whole, text.whole_text());
    Ok(())
}

#[test]
fn a_selection_covers_only_the_shown_heights_and_marks_its_ends() -> Result {
    let layout = lay_out("aaaa\n\naaaa\n\naaaa", true, None)?;
    let mut kept = Kept(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let range = caret(&layout, 0, 1)?.position..caret(&layout, 2, 3)?.position;
    let mut areas = |heights: Range<f64>| -> Vec<_> {
        let areas = text.selection_areas(&range, heights);
        let area = |area: &SelectionArea| {
            let frame = area.frame;
            let ends = (area.contains_start, area.contains_end);
            (frame.left, frame.top, frame.right, frame.bottom, ends)
        };
        areas.iter().map(area).collect()
    };
    let first = (5.0, 0.0, 20.0, 10.0, (true, false));
    let second = (0.0, 10.0, 20.0, 20.0, (false, false));
    let last = (0.0, 20.0, 15.0, 30.0, (false, true));
    assert_eq!(areas(0.0..100.0), [first, second, last]);
    assert_eq!(areas(12.0..18.0), [second]);
    let whole = text.whole_characters(&range);
    assert_eq!(whole, Some(range));
    Ok(())
}

/// The second column starts 5 points right of the card, which the reader scrolled by 45 points.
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
    let mut kept = Kept(&layout);
    let mut text = DocumentText::new(&layout, &cards, &mut kept);
    let found = text.caret_at(26.0, 5.0).ok_or("no caret")?;
    assert_eq!(found.position.offset, 7);
    assert_eq!(text.caret_frame(found).ok_or("no frame")?.left, 25.0);
    let whole = text.whole_text().ok_or("no text")?;
    let areas = text.selection_areas(&whole, 0.0..100.0);
    let edges: Vec<_> = areas
        .iter()
        .map(|area| (area.frame.left, area.frame.right))
        .collect();
    assert_eq!(edges, [(15.0, 35.0)]);
    Ok(())
}
