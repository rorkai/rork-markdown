//! Tests the row above the code of a code block, and the code that its button copies.

#[path = "written_font/mod.rs"]
mod written_font;
#[path = "written_platform/mod.rs"]
mod written_platform;

use rork_markdown_layout::code_header::{CodeHeader, NameFont, fitted_name, language_name};
use rork_markdown_layout::document::DocumentLayout;
use rork_markdown_layout::geometry::Extent;
use rork_markdown_layout::style::Padding;

use written_platform::{Shown, WrittenDocument, lay_out};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[test]
fn a_word_after_a_fence_finds_its_language_in_any_case() {
    for (word, name) in [
        ("js", Some("JavaScript")),
        ("Swift", Some("Swift")),
        ("CPP", Some("C++")),
        ("c#", Some("C#")),
        ("proto", Some("Protocol Buffers")),
        ("applescript", Some("AppleScript")),
        ("zsh", Some("Zsh")),
        ("acme", None),
        ("Protocol", None),
        ("j", None),
        ("", None),
    ] {
        assert_eq!(language_name(word), name, "{word}");
    }
}

#[test]
fn a_row_mirrors_its_parts_and_keeps_them_in_a_narrow_block() {
    let font = NameFont {
        size: 13.0,
        line_height: 15.5,
        ascent: 12.5,
    };
    let header = CodeHeader::new(&font, 1.0);
    assert_eq!(
        (header.height, header.baseline, header.symbol_size),
        (36.0, 22.75, 11.0)
    );
    assert_eq!(CodeHeader::new(&font, 2.0).height, 56.0);
    assert_eq!(CodeHeader::new(&font, 2.625).height, 69.0);

    let padding = Padding {
        left: 10.0,
        right: 24.0,
        ..Padding::default()
    };
    let extent = |left, right| Extent { left, right };
    let place = header.place(300.0, &padding, false, 44.0);
    assert_eq!(place.name, extent(10.0, 254.0));
    assert_eq!(place.button, extent(254.0, 276.0));
    assert_eq!(place.touch_area, extent(254.0, 300.0));
    let place = header.place(300.0, &padding, true, 44.0);
    assert_eq!(place.name, extent(44.0, 276.0));
    assert_eq!(place.button, extent(10.0, 44.0));
    assert_eq!(place.touch_area, extent(0.0, 44.0));
    let place = header.place(30.0, &padding, false, 44.0);
    assert_eq!(place.name, extent(10.0, 10.0));
    assert_eq!(place.touch_area, extent(0.0, 30.0));
}

#[test]
fn a_long_name_ends_where_its_room_does() {
    let ten_each = |text: &str| text.chars().map(|_| 10.0).sum::<f64>();
    for (name, width, fitted) in [
        ("Kotlin", 60.0, "Kotlin"),
        ("Kotlin", 59.0, "Kotl\u{2026}"),
        ("Kotlin", 10.0, "\u{2026}"),
        ("Kotlin", 9.0, ""),
        ("", 0.0, ""),
        ("ae\u{301}o", 35.0, "a\u{2026}"),
    ] {
        assert_eq!(
            fitted_name(name, width, ten_each),
            fitted,
            "{name} in {width}"
        );
    }
    let long = "a".repeat(100_000);
    let mut longest = 0;
    let fitted = fitted_name(&long, f64::INFINITY, |text| {
        longest = longest.max(text.len());
        0.0
    });
    assert_eq!(fitted.chars().count(), 501);
    assert!(longest < 1_000);
}

/// Checks the code of each block, which is `None` for a block without code.
#[track_caller]
fn assert_codes(layout: &DocumentLayout<Shown>, expected: &[Option<&str>]) {
    let codes = layout.blocks().map(|block| layout.code(block.id));
    let codes: Vec<_> = codes
        .map(|code| code.map(|code| String::from_utf16_lossy(&code)))
        .collect();
    let codes: Vec<_> = codes.iter().map(Option::as_deref).collect();
    assert_eq!(codes, expected);
}

#[test]
fn a_copy_takes_the_lines_of_a_code_block_and_no_other_text() -> Result {
    let long = "let a = 1\n".repeat(100);
    let lines = vec!["let a = 1"; 100].join("\n");
    for (markdown, codes) in [
        ("```js\na\n\n\tb  \n```\n", vec![Some("a\n\n\tb  ")]),
        ("```\r\na\r\nb\r\n```\r\n", vec![Some("a\nb")]),
        ("```js\na\nb", vec![Some("a\nb")]),
        ("```js\n", vec![Some("")]),
        ("Text\n\n    a\n    b\n", vec![None, Some("a\nb")]),
        ("> ```\n> a\n> ```\n", vec![Some("a")]),
        ("- a\n\n  ```\n    b\n  ```\n", vec![None, Some("  b")]),
        (&format!("```\n{long}```\n"), vec![Some(lines.as_str())]),
    ] {
        assert_codes(&lay_out(markdown, false, None)?, &codes);
    }

    let mut document = WrittenDocument::new(None)?;
    document.push("```js\na", false);
    assert_codes(&document.layout, &[Some("a")]);
    document.push("b\nc\n```\n", true);
    assert_codes(&document.layout, &[Some("ab\nc")]);
    assert_eq!(document.layout.code(u64::MAX), None);
    Ok(())
}
