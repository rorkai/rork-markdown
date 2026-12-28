//! Copies documents as plain text.

mod written_font;
mod written_platform;

use std::ops::Range;

use rork_markdown_layout::document::DocumentLayout;
use rork_markdown_layout::excerpt::{SelectedText, plain_text};

use written_font::Result;
use written_platform::{Shown, lay_out};

/// Copies a selection that starts at an offset in the first element of a document and ends at one
/// in the last element.
fn copied(layout: &DocumentLayout<Shown>, start: u32, end: Option<u32>) -> Result<String> {
    let mut selection = Vec::new();
    for place in layout.fragments(0.0..100_000.0) {
        let laid_out = place.fragment.value.0.as_ref().ok_or("no layout")?;
        let elements = layout.elements_of(place.id.block);
        selection.push(SelectedText {
            part: place.id.block,
            is_marker: place.is_marker,
            element: elements.get(place.id.element).ok_or("no element")?,
            text: &laid_out.text,
            range: 0..u32::try_from(laid_out.text.text.len())?,
        });
    }
    if let Some(first) = selection.first_mut() {
        first.range.start = start;
    }
    if let (Some(last), Some(end)) = (selection.last_mut(), end) {
        last.range.end = end;
    }
    Ok(plain_text(&selection))
}

#[test]
fn a_copy_keeps_markers_and_puts_an_empty_line_between_blocks() -> Result {
    for (markdown, copy) in [
        (
            "# Plan\n\nOne *and* two\\\nthree\n\n- One\n- Two\n\n1. First\n2. Second\n\n> Quote\n\n```\na\n\nb\n```",
            "Plan\n\nOne and two\nthree\n\n•\tOne\n•\tTwo\n\n1.\tFirst\n2.\tSecond\n\nQuote\n\na\n\nb",
        ),
        (
            "- [x] one\n- [ ] $x$\n  - two\n    1. [X] three\n- four",
            "☑\tone\n☐\t$x$\n◦\ttwo\n☑\tthree\n•\tfour",
        ),
        (
            "1. Open\n   ```\n   a\n   b\n   ```\n   and read.\n2. Done\n\nAfter",
            "1.\tOpen\na\nb\nand read.\n2.\tDone\n\nAfter",
        ),
        (
            "- [x] a\n  ```\n  b\n  ```\n  c\n- [ ] d",
            "☑\ta\nb\nc\n☐\td",
        ),
        ("1. ```\n   a\n   ```\n2. More", "1.\ta\n2.\tMore"),
        (
            "| Name | Law |\n| - | - |\n| a<br>b | $c$ |",
            "Name\tLaw\na b\t$c$",
        ),
        ("Above\n\n---\n\nBelow\n\n***", "Above\n\nBelow"),
        ("Above\n\n> ***\n> ***\n\nBelow", "Above\n\nBelow"),
        (
            "> One\n>\n> ***\n>\n> Two\n>\n> ***\n\nBelow",
            "One\nTwo\n\nBelow",
        ),
        ("---\n\n***", ""),
        ("> ---\n> ***", ""),
        ("A ![red *cat*](/a) sleeps", "A red cat sleeps"),
    ] {
        assert_eq!(
            copied(&lay_out(markdown, true, None)?, 0, None)?,
            copy,
            "{markdown:?}"
        );
    }
    Ok(())
}

#[test]
fn a_copied_formula_is_its_source() -> Result {
    let same = None;
    for (markdown, copy) in [
        ("Let $x^2$ and \\(y\\) be.", same),
        ("$$\nx = 1 \\\\\ny = 2\n$$", same),
        ("$$x$$\n\n\\[\ny\n\\]", same),
        ("```math\na\n```", same),
        ("```math\n\n  \na\n\nb\n\n```", same),
        ("> ```math\n>\n> a\n> ```", Some("```math\n\na\n```")),
        ("~~~math\na\n~~~", Some("```math\na\n```")),
        (
            "> A \\(b\n> c\\) d\n>\n> $$\n> x\n> $$",
            Some("A \\(b\nc\\) d\n$$\nx\n$$"),
        ),
        ("- One $a$\n- Two $b$", Some("•\tOne $a$\n•\tTwo $b$")),
        (
            "- $$x^2$$\n- \\[\n  y\n  \\]",
            Some("•\t$$x^2$$\n•\t\\[\ny\n\\]"),
        ),
    ] {
        let copy = copy.unwrap_or(markdown);
        assert_eq!(
            copied(&lay_out(markdown, true, None)?, 0, None)?,
            copy,
            "{markdown:?}"
        );
    }
    for (markdown, copy) in [
        ("$$\nx + \\fra", same),
        ("Let \\(x + \\fra", same),
        ("Let \\(x\n\\fra", same),
        ("```math\nx\n\\fra", same),
        ("> $$\n> x\n> \\fra", Some("$$\nx\n\\fra")),
    ] {
        let copy = copy.unwrap_or(markdown);
        assert_eq!(
            copied(&lay_out(markdown, false, None)?, 0, None)?,
            copy,
            "{markdown:?}"
        );
    }
    Ok(())
}

#[test]
fn a_copy_starts_and_ends_where_the_selection_does() -> Result {
    let cases: [(&str, Range<u32>, &str); 7] = [
        ("- [x] one\n- two", 1..2, "one\n•\t"),
        ("> ***\n>\n> Two", 1..5, "Two"),
        ("> ***\n>\n> Two", 0..1, ""),
        ("Let $a + b$ be", 6..8, "$a + b$"),
        ("| a<br>b |\n| - |", 0..3, "a\nb"),
        ("| a<br>b | c |\n| - | - |", 0..5, "a b\tc"),
        ("| a<br>b | c |\n| - | - |", 2..3, "b"),
    ];
    for (markdown, range, copy) in cases {
        let layout = lay_out(markdown, true, None)?;
        assert_eq!(
            copied(&layout, range.start, Some(range.end))?,
            copy,
            "{markdown:?}"
        );
    }
    Ok(())
}
