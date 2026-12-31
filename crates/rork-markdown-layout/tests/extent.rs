//! Finds from where to where the text of whole documents reaches, for the box around it in a list.

mod written_font;
mod written_platform;

use rork_markdown_layout::collection::{
    CollectionLayout, ContentChange, Item, ItemSize, Section, Viewport,
};

use written_font::Result;
use written_platform::{WrittenDocument, lay_out};

/// Returns the edges of the text in a document 100 points wide, whose letters are 5 points wide.
fn extent(markdown: &str) -> Result<Option<(f64, f64)>> {
    let extent = lay_out(markdown, true, None)?.extent();
    Ok(extent.map(|extent| (extent.left, extent.right)))
}

#[test]
fn text_reaches_as_far_as_its_longest_line() -> Result {
    assert_eq!(extent("aaaa")?, Some((0.0, 20.0)));
    assert_eq!(extent("aaaa\n\naaaaaaa\n\na")?, Some((0.0, 35.0)));
    assert_eq!(extent("aaaaaaaaaaaaa aaaaaaaaa")?, Some((0.0, 65.0)));
    assert_eq!(extent("- aaaa")?, Some((0.0, 39.0)));
    assert_eq!(extent("> aaaa")?, Some((0.0, 30.0)));
    assert_eq!(extent("> >")?, Some((0.0, 20.0)));
    assert_eq!(extent("")?, None);
    Ok(())
}

#[test]
fn text_from_right_to_left_reaches_from_the_right_edge() -> Result {
    assert_eq!(extent("\u{5d0}\u{5d0}\u{5d0}")?, Some((85.0, 100.0)));
    assert_eq!(extent("\u{5d0}\u{5d0}\n\naaa")?, Some((0.0, 100.0)));
    let image = "![](https://example.com/a.png)";
    assert_eq!(
        extent(&format!("\u{5d0}\u{5d0}\n\n{image}"))?,
        Some((90.0, 100.0))
    );
    assert_eq!(extent(image)?, Some((0.0, 0.0)));
    Ok(())
}

#[test]
fn blocks_that_draw_across_the_document_take_its_width() -> Result {
    for block in ["```\na\n```", "---", "- ---", "|a|\n|-|\n|b|"] {
        assert_eq!(extent(&format!("aaaa\n\n{block}"))?, None, "{block}");
    }
    Ok(())
}

#[test]
fn blocks_that_wait_for_their_layout_take_the_width_too() -> Result {
    for block in ["```\na\n```\n", "---\n", "> ***\n", "- ___\n", "|a|\n|-|\n"] {
        let mut document = WrittenDocument::new(None)?;
        document.push("aaaa\n\n", false);
        assert!(document.layout.extent().is_some());
        document.add(block, false);
        assert_eq!(document.layout.extent(), None, "{block}");
    }
    let mut document = WrittenDocument::new(None)?;
    document.push("- aaaa\n", false);
    assert!(document.layout.extent().is_some());
    document.add("- ___\n", false);
    assert_eq!(document.layout.extent(), None);
    Ok(())
}

/// Shows a text that grows by a letter at a time in a box as wide as its longest line.
#[test]
fn the_box_around_growing_text_does_not_get_narrower() -> Result {
    let mut document = WrittenDocument::new(None)?;
    let mut list = CollectionLayout::new();
    let _ = list.set_viewport(Viewport {
        width: 100.0,
        height: 500.0,
        ..Viewport::default()
    });
    let _ = list.set_sections([Section {
        hugs_content: true,
        items: &[Item::default()],
        ..Section::default()
    }]);
    let text = "aaaa aaaaaaaa aaaaaaaaaaa aaaaaaaaaaaaaa aaaaaaaa\n\naaaa aaaaaaaaaaaaaaaaa aaa";
    let (mut earlier_line, mut earlier_width, mut shorter_lines) = (0.0, 0.0, 0);
    for letter in text.split_inclusive(|_| true) {
        document.push(letter, false);
        let extent = document.layout.extent();
        let size = ItemSize {
            height: document.layout.height(),
            content: ContentChange::Moved(0.0),
            extent,
            is_estimated: false,
        };
        let _ = list.set_size(0, size);
        let line = extent.map_or(0.0, |extent| extent.right);
        let place = list.sections_in(0.0..500.0).next().ok_or("no section")?;
        assert!(
            place.width >= earlier_width,
            "{} after {earlier_width}",
            place.width
        );
        shorter_lines += i32::from(line < earlier_line);
        (earlier_line, earlier_width) = (line, place.width);
    }
    assert!(shorter_lines > 0, "no line got shorter");
    Ok(())
}
