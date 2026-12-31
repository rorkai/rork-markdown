//! What a view of an app gets of the code that arrives.

use crate::content::LINES_PER_ELEMENT;
use crate::document::NewCode;

use super::*;

/// A view that shows the code that it gets, and counts how often it starts over.
#[derive(Default)]
struct Shown {
    code: Vec<u16>,
    starts: usize,
}

impl Shown {
    /// Takes what the first block of a page has for it, and returns the text that it gets.
    fn update(&mut self, page: &mut Page) -> Option<String> {
        let block = page.blocks()[0].id;
        let code = match page.layout.new_code(block, self.starts == 0)? {
            NewCode::Whole(code) => {
                self.starts += 1;
                self.code.clone_from(&code);
                code
            }
            NewCode::Added(code) => {
                assert_ne!(code, [0; 0]);
                self.code.extend(&code);
                code
            }
        };
        assert_eq!(page.layout.code(block), Some(self.code.clone()));
        Some(String::from_utf16_lossy(&code))
    }
}

impl Page {
    fn with_live_views() -> Self {
        let mut page = Self::new();
        page.app.view = Some(CodeViewKind::Live);
        page
    }
}

#[test]
fn a_view_gets_each_piece_of_its_code_once() {
    let lines = "let a = 1;\r\n\r\n  b\n".repeat(LINES_PER_ELEMENT);
    let mut page = Page::with_live_views();
    let mut shown = Shown::default();
    page.push("```js");
    let mut length = 0;
    for piece in format!("\n{lines}```\n\nText").split_inclusive(['=', '\r', '\n']) {
        page.push(piece);
        length += shown.update(&mut page).map_or(0, |code| code.len());
    }
    assert_eq!(shown.starts, 1);
    assert_eq!(length, String::from_utf16_lossy(&shown.code).len());
    assert_eq!(shown.update(&mut page), None);
}

#[test]
fn a_view_starts_over_when_its_code_changed_before_the_end() {
    let long = "a\n".repeat(LINES_PER_ELEMENT * 2);
    for (before, after, starts) in [
        ("one\ntwo", "one\ntwo\nthree", 1),
        ("one\ntwo", "one\ntwenty", 1 + 1),
        ("one\ntwo", "one", 1 + 1),
        ("one\ntwo", "zero\ntwo\nthree", 1 + 1),
        ("one\ne", "one\ne\u{301}", 1 + 1),
        ("one\ne", "one\ne\n\u{301}", 1),
        ("one\n\u{1F1E9}", "one\n\u{1F1E9}\u{1F1EA}", 1 + 1),
        (&long, &format!("{long}b"), 1),
        (&long, &format!("b\n{long}"), 1 + 1),
    ] {
        let mut page = Page::with_live_views();
        let mut shown = Shown::default();
        page.push(&format!("```js\n{before}"));
        shown.update(&mut page);
        page.replace(&format!("```js\n{after}"));
        shown.update(&mut page);
        assert_eq!(shown.starts, starts, "{before:?} {after:?}");
        assert_eq!(String::from_utf16_lossy(&shown.code), after.trim_end());
    }
}
