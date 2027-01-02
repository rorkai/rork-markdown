//! Copies documents as plain text and as Markdown.

mod kept_text;
mod written_font;
mod written_platform;

use std::fs;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::collection::CopiedItems;
use rork_markdown_layout::document::{
    CopiedText, DocumentLayout, DocumentText, FragmentId, LaidOutText, TextPosition, TextSelection,
};
use rork_markdown_layout::element_layout::{ElementLayouts, LaidOutElement, Simplification};

use kept_text::KeptText;
use written_font::Result;
use written_platform::{Platform, Shown, WrittenDocument, document_style, lay_out};

/// Copies the text of a document from an offset in its first element to an offset in its last one.
fn copied(layout: &DocumentLayout<Shown>, start: u32, end: Option<u32>) -> Result<String> {
    let mut kept = KeptText(layout);
    let mut text = DocumentText::new(layout, &[], &mut kept);
    let mut range = text.whole_text().ok_or("no text")?;
    range.start.offset = start;
    range.end.offset = end.unwrap_or(range.end.offset);
    Ok(text.copied(&range.into()).plain_text())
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
        ("a\u{200B}b $x\u{200B}y$", "a\u{200B}b $x\u{200B}y$"),
        (
            "```\na\u{200B}b\n\nc\n```\n\n- d\n-",
            "a\u{200B}b\n\nc\n\n•\td\n•\t",
        ),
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

/// Returns the copy of the first place where a document shows `selection`, or of the whole document.
///
/// A line feed stands between two elements.
fn copy_of(markdown: &str, selection: Option<&str>, is_finished: bool) -> Result<CopiedText> {
    let layout = lay_out(markdown, is_finished, None)?;
    let mut shown: Vec<(u16, TextPosition)> = Vec::new();
    for place in layout.fragments(0.0..f64::INFINITY) {
        let laid_out = place.fragment.value.as_ref();
        let laid_out = laid_out
            .and_then(|shown| shown.0.as_ref())
            .ok_or("no layout")?;
        let units = laid_out.text.text.iter().copied().chain([0x0A]);
        shown.extend(units.zip(0..).map(|(unit, offset)| {
            let fragment = place.id;
            (unit, TextPosition { fragment, offset })
        }));
    }
    let selection: Option<Vec<u16>> = selection.map(|text| text.encode_utf16().collect());
    let (start, length) = match &selection {
        Some(selection) => {
            let units: Vec<u16> = shown.iter().map(|(unit, _)| *unit).collect();
            let found = units
                .windows(selection.len())
                .position(|part| part == selection);
            let found = found.ok_or_else(|| String::from_utf16_lossy(&units))?;
            (found, selection.len())
        }
        None => (0, shown.len() - 1),
    };
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    Ok(text.copied(&(shown[start].1..shown[start + length].1).into()))
}

#[test]
fn a_copy_as_markdown_gives_the_selected_text_with_its_formatting() -> Result {
    let table = "| Name | Price |\n| - | - |\n| *a* | 85 |\n| b | |";
    for (markdown, selection, copy) in [
        ("One **bold word** two", "word", "**word**"),
        ("One **bold word** two", "bold ", "**bold**"),
        ("a \\* b \\* c", "* b *", "\\* b \\*"),
        ("## Long title", "title", "title"),
        ("## Long title\n\nText", "title\nText", "## title\n\nText"),
        (
            "- a\n- > one\n  > two\n  >\n  > three",
            "one\u{2028}two",
            "one\ntwo",
        ),
        (
            "3. one\n4. two\n   - deep\n5. three",
            "wo\n◦\tdeep\n5.\tth",
            "4. wo\n   - deep\n5. th",
        ),
        (
            "```swift\nlet a = 1\n\nlet b = 2\nlet c = 3\n```",
            "a = 1\n\u{200B}\nlet b",
            "```swift\na = 1\n\nlet b\n```",
        ),
        (
            "See https://example.com/_a_b",
            "com/_a",
            "[com/\\_a](https://example.com/_a_b)",
        ),
        (
            "![a cat](none) and $x + y$",
            "cat and \u{2066}x",
            "![a cat](none) and $x + y$",
        ),
        ("- $$x$$", "\u{2066}x\u{2069}", "$$\nx\n$$"),
        (
            table,
            "85\nb",
            "| Name | Price |\n| --- | --- |\n|  | 85 |\n| b |  |",
        ),
        (table, "85", "85"),
        (table, "b\t", "| Name | Price |\n| --- | --- |\n| b |  |"),
        (
            "| A | B |\n| - | - |\n| one | |\n| two | |",
            "\t\ntwo",
            "| A | B |\n| --- | --- |\n|  |  |\n| two |  |",
        ),
        ("> # A $x$\n>\n> Next", "A \u{2066}x\u{2069}", "# A $x$"),
    ] {
        let copied = copy_of(markdown, Some(selection), true)?;
        assert_eq!(copied.markdown(), copy, "{markdown:?}");
    }
    Ok(())
}

/// The document shows a formula of more than 8,192 code units as lines in several elements.
#[test]
fn a_copy_of_some_lines_of_a_very_long_formula_holds_only_those() -> Result {
    let lines: Vec<String> = (0..1500).map(|line| format!("x_{line} +")).collect();
    let layout = lay_out(&format!("$$\n{}\n$$", lines.join("\n")), true, None)?;
    let second = layout.fragments(0.0..f64::INFINITY).nth(1);
    let fragment = second.ok_or("the formula has one element")?.id;
    let at = |offset| TextPosition { fragment, offset };
    let mut kept = KeptText(&layout);
    let mut text = DocumentText::new(&layout, &[], &mut kept);
    let copied = text.copied(&(at(7)..at(21)).into());
    assert_eq!(copied.plain_text(), "x_33 +\nx_34 +\n");
    let html = copied.html();
    assert_eq!(html.as_deref(), Some("<p>x_33 +<br>x_34 +<br></p>"));
    Ok(())
}

/// The document holds such a text in parts of 32 lines.
#[test]
fn a_copy_of_text_that_shows_as_its_source_is_that_text() -> Result {
    let text = "a\n".repeat(70);
    let mut document = WrittenDocument::new(None)?;
    let change = document.content.show_plain_text(&text);
    document.apply(&change);
    let mut kept = KeptText(&document.layout);
    let mut shown = DocumentText::new(&document.layout, &[], &mut kept);
    let whole = shown.whole_text().ok_or("no text")?;
    let copied = shown.copied(&whole.into());
    assert_eq!(copied.plain_text(), text);
    assert_eq!(copied.markdown(), text);
    Ok(())
}

/// A selection of one block that goes on in another document keeps what stands around the block.
#[test]
fn a_copy_that_goes_on_in_another_document_keeps_the_marks_of_a_block() -> Result {
    let table = "| a<br>b |\n| - |";
    for (markdown, start, copy, html, plain_text) in [
        (
            "> Later",
            None,
            "> Later",
            Some("<blockquote><p>Later</p></blockquote>"),
            "Later",
        ),
        ("## Plan", None, "## Plan", Some("<h2>Plan</h2>"), "Plan"),
        (
            "## A plan",
            Some(2),
            "## plan",
            Some("<h2>plan</h2>"),
            "plan",
        ),
        ("Text", None, "Text", Some("<p>Text</p>"), "Text"),
        (
            "- One",
            None,
            "- One",
            Some("<ul><li>One</li></ul>"),
            "•\tOne",
        ),
        (
            "```\na\n```",
            None,
            "```\na\n```",
            Some("<pre><code>a</code></pre>"),
            "a",
        ),
        (
            table,
            None,
            "| a<br>b |\n| --- |",
            Some("<table><tr><th>a<br>b</th></tr></table>"),
            "a b",
        ),
        ("---", None, "---", None, ""),
    ] {
        let layout = lay_out(markdown, true, None)?;
        let mut kept = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &[], &mut kept);
        let first = text.whole_text().ok_or("no text")?.start;
        let start = start.map(|offset| TextPosition { offset, ..first });
        let copied = text.copied(&TextSelection { start, end: None });
        assert_eq!(copied.markdown(), copy, "{markdown:?}");
        assert_eq!(copied.html().as_deref(), html, "{markdown:?}");
        assert_eq!(copied.plain_text(), plain_text, "{markdown:?}");
    }
    Ok(())
}

#[test]
fn a_copy_of_text_that_arrives_leaves_out_what_does_not_show() -> Result {
    for (markdown, copy) in [
        ("One **bold ", "One **bold**"),
        ("- [x] Bread\n  - [ ] ", "- [x] Bread\n  - [ ]"),
        ("The area\n\n$$\n", "The area"),
        ("The sum $a + b", "The sum"),
        ("Read **[the guide", "Read"),
    ] {
        assert_eq!(
            copy_of(markdown, None, false)?.markdown(),
            copy,
            "{markdown:?}"
        );
    }
    let copied = copy_of("**bold** text", Some("ld te"), true)?;
    assert_eq!(copied.html().as_deref(), Some("<strong>ld</strong> te"));
    assert_eq!(copy_of("plain", None, true)?.html(), None);
    assert_eq!(copy_of("---", None, true)?.plain_text(), "");
    Ok(())
}

#[test]
fn a_copy_without_a_character_is_empty_in_every_form() -> Result {
    for (markdown, has_text) in [
        ("---", false),
        ("> ***", false),
        ("```\n```", false),
        ("```\n```\n\n---", false),
        ("-", true),
        ("```\n```\n\nOne", true),
        ("$x$", true),
    ] {
        let layout = lay_out(markdown, true, None)?;
        let mut kept = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &[], &mut kept);
        let whole = text.whole_text().ok_or("no text")?.into();
        assert_eq!(text.has_text_to_copy(&whole), has_text, "{markdown:?}");
        let copy = text.copied(&whole);
        let together = copied_together(&[markdown])?;
        assert_eq!(copy.has_text(), has_text, "{markdown:?}");
        assert_eq!(together.has_text(), has_text, "{markdown:?}");
        for (plain, markup, html) in [
            (copy.plain_text(), copy.markdown(), copy.html()),
            (together.plain_text(), together.markdown(), together.html()),
        ] {
            assert_eq!(plain.is_empty(), !has_text, "{markdown:?}");
            assert_eq!(markup.is_empty(), !has_text, "{markdown:?}");
            assert!(has_text || html.is_none(), "{markdown:?}");
        }
    }
    Ok(())
}

/// The plain text has what the source does not, such as an empty line between two blocks. The party
/// popper takes two code units.
#[test]
fn a_copy_fits_in_the_length_of_its_plain_text() -> Result {
    for markdown in [
        "One 🎉",
        "One\n\n- [x] two\n\n| a | b |\n| - | - |\n| c | $x^2$ |",
        "```\n```\n\n1. One\n\n       code\n\n---\n\nTwo\n\n```\n```",
        "| | a |\n| - | - |\n| | |\n\nOne\\\ntwo",
        "---",
    ] {
        let layout = lay_out(markdown, true, None)?;
        let mut kept = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &[], &mut kept);
        let whole = text.whole_text().ok_or("no text")?.into();
        let length = text.copied(&whole).plain_text().encode_utf16().count();
        assert!(text.copy_fits(&whole, length), "{markdown:?}");
        if let Some(shorter) = length.checked_sub(1) {
            assert!(!text.copy_fits(&whole, shorter), "{markdown:?}");
        }
    }
    Ok(())
}

/// Copies whole documents and the texts of views, where a text that starts with `@` is a view.
fn copied_together(items: &[&str]) -> Result<CopiedItems> {
    let mut copied = CopiedItems::new();
    for item in items {
        if let Some(view) = item.strip_prefix('@') {
            copied.push_view(view);
            continue;
        }
        let layout = lay_out(item, true, None)?;
        let mut kept = KeptText(&layout);
        let mut text = DocumentText::new(&layout, &[], &mut kept);
        let whole = TextSelection {
            start: None,
            end: None,
        };
        copied.push_document(text.copied(&whole));
    }
    Ok(copied)
}

#[test]
fn documents_and_views_are_copied_together_with_their_structure() -> Result {
    for (items, plain, markdown, html) in [
        (
            &["## Plan", "> Later", "- a\n- b"][..],
            "Plan\n\nLater\n\n•\ta\n•\tb",
            "## Plan\n\n> Later\n\n- a\n- b",
            Some("<h2>Plan</h2><blockquote><p>Later</p></blockquote><ul><li>a</li><li>b</li></ul>"),
        ),
        (
            &["One", "@Is 1*2*3 < 7?\nYes\n\n# No", "Two"],
            "One\n\nIs 1*2*3 < 7?\nYes\n\n# No\n\nTwo",
            "One\n\nIs 1\\*2\\*3 \\< 7?\nYes\n\n\\# No\n\nTwo",
            Some("<p>One</p><p>Is 1*2*3 &lt; 7?<br>Yes</p><p># No</p><p>Two</p>"),
        ),
        (&["", "@ ", "> Later"], "Later", "Later", None),
        (&["@a *b*"], "a *b*", "a \\*b\\*", None),
        (&["@a\n==="], "a\n===", "a\n\\===", None),
        (
            &["@a | b\n--- | ---\n1 | 2"],
            "a | b\n--- | ---\n1 | 2",
            "a | b\n\\--- | ---\n1 | 2",
            None,
        ),
        (
            &["One", "---", "Two"],
            "One\n\nTwo",
            "One\n\n---\n\nTwo",
            Some("<p>One</p><p>Two</p>"),
        ),
        (
            &["1. a", "1. b", "@c", "1. d"],
            "1.\ta\n\n1.\tb\n\nc\n\n1.\td",
            "1. a\n\n<!-- -->\n\n1. b\n\nc\n\n1. d",
            Some("<ol><li>a</li></ol><ol><li>b</li></ol><p>c</p><ol><li>d</li></ol>"),
        ),
        (&[], "", "", None),
    ] {
        let copied = copied_together(items)?;
        assert_eq!(copied.plain_text(), plain, "{items:?}");
        assert_eq!(copied.markdown(), markdown, "{items:?}");
        assert_eq!(copied.html().as_deref(), html, "{items:?}");
    }
    Ok(())
}

/// The texts of a document whose images have boxes, with the elements that had to be built.
struct TextsWithImages<'a> {
    layout: &'a DocumentLayout<Shown>,
    width: f64,
    built: Vec<FragmentId>,
}

impl LaidOutText for TextsWithImages<'_> {
    fn laid_out(&mut self, _: FragmentId) -> Option<Arc<LaidOutElement>> {
        None
    }

    fn text(&mut self, id: FragmentId) -> Option<Arc<BlockText>> {
        self.built.push(id);
        let mut platform = Platform::new(None).ok()?;
        platform.fonts.image_size = Some((20.0, 10.0));
        let element = self.layout.element(id)?;
        ElementLayouts::new(&mut platform)
            .text(element, &document_style(), self.width, Simplification::None)
            .map(Arc::new)
    }
}

/// Copies a document from a place on in each form, and returns the elements that it had to build for
/// that.
fn taken(
    layout: &DocumentLayout<Shown>,
    width: f64,
    start: Option<TextPosition>,
) -> ([Option<String>; 3], Vec<FragmentId>) {
    let mut texts = TextsWithImages {
        layout,
        width,
        built: Vec::new(),
    };
    let end = None;
    let copied = DocumentText::new(layout, &[], &mut texts).copied(&TextSelection { start, end });
    let forms = [
        Some(copied.plain_text()),
        Some(copied.markdown()),
        copied.html(),
    ];
    (forms, texts.built)
}

#[test]
fn an_image_without_alternative_text_leaves_no_empty_lines_at_the_ends_of_a_copy() -> Result {
    for (markdown, plain) in [
        ("![](a.png)\n\nOne", "One"),
        ("One\n\n![](a.png)", "One"),
        ("One\n\n![](a.png)\n\nTwo", "One\n\n\n\nTwo"),
        ("-\n- One", "•\t\n•\tOne"),
    ] {
        let layout = lay_out(markdown, true, None)?;
        let ([text, ..], _) = taken(&layout, layout.width(), None);
        assert_eq!(text.as_deref(), Some(plain), "{markdown:?}");
    }
    Ok(())
}

/// Asserts that a selection takes each element of a document whole as the platform shows it.
///
/// A selection that starts at the end of the element above takes an element whole, and one that
/// starts in the element itself takes the text of the platform.
fn assert_whole_elements(markdown: &str, is_finished: bool) -> Result {
    let layout = lay_out(markdown, is_finished, None)?;
    for width in [layout.width(), 53.0, 20.0] {
        let mut whole = taken(&layout, width, None).0;
        for fragment in layout.fragments(0.0..f64::INFINITY) {
            let start_at = |offset| {
                Some(TextPosition {
                    fragment: fragment.id,
                    offset,
                })
            };
            let (copy, built) = taken(&layout, width, start_at(0));
            assert_eq!(built.first(), Some(&fragment.id));
            assert_eq!(copy, whole, "{:?} of {markdown:?}", fragment.id);
            whole = taken(&layout, width, start_at(u32::MAX)).0;
        }
    }
    Ok(())
}

#[test]
fn an_element_that_is_selected_whole_is_copied_as_the_document_shows_it() -> Result {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/short-documents");
    for entry in fs::read_dir(fixtures)? {
        assert_whole_elements(&fs::read_to_string(entry?.path())?, true)?;
    }
    for (markdown, is_finished) in [
        ("1. 1. b\n\nEnd", true),
        ("1. > 1. b\n\nEnd", true),
        ("1. 1. ```\n      b\n      ```", true),
        ("a![b](", false),
        ("See![](/a)", true),
        ("| a | c |\n| - | - |\n| ![a<br>b](/x) | d |\n\nEnd", true),
    ] {
        assert_whole_elements(markdown, is_finished)?;
    }
    Ok(())
}

#[test]
fn a_copy_of_whole_elements_asks_the_platform_for_no_text() -> Result {
    let markdown = "# Plan\n\nOne\n\n- a\n  - b\n\n> $x$\n\n```\nc\n```\n\n| d |\n| - |\n| e |";
    let layout = lay_out(markdown, true, None)?;
    assert_eq!(taken(&layout, layout.width(), None).1, []);
    let image = lay_out("One\n\n![Two](/a)", true, None)?;
    assert_eq!(taken(&image, image.width(), None).1.len(), 1);
    Ok(())
}
