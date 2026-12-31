//! Follows streamed documents as a host does, from what each change says alone, and checks the
//! parts and elements that the host then holds.

use std::sync::Arc;

use rork_markdown_core::{MathDelimiters, Parser, RecordKind};
use rork_markdown_layout::content::{
    CutContainer, DocumentContent, DocumentContentChange, PLAIN_TEXT_PART, PartChange, PartContent,
    SHOWS_WAITING_TEXT, TextElement,
};
use rork_markdown_layout::display_list::WritingDirection;

/// A document with the parts that a host holds of it.
struct Host {
    parser: Parser,
    content: DocumentContent,
    parts: Vec<(u64, Vec<Arc<TextElement>>)>,
}

impl Host {
    fn new() -> Self {
        Self {
            parser: Parser::with_math(MathDelimiters::ALL),
            content: DocumentContent::new(),
            parts: Vec::new(),
        }
    }

    fn of(text: &str) -> Self {
        let mut host = Self::new();
        host.push(text);
        host
    }

    fn push(&mut self, text: &str) -> DocumentContentChange {
        let _ = self.parser.push(text.as_bytes());
        let change = self.content.update(&mut self.parser);
        self.apply(&change);
        change
    }

    fn apply(&mut self, change: &DocumentContentChange) {
        self.parts.retain(|(id, _)| !change.removed.contains(id));
        for part in &change.parts {
            let held = self.content.part(part.index);
            assert_eq!(held.map(|(id, _)| id), Some(part.id));
            let elements = held.map_or(&[][..], |(_, elements)| elements.elements());
            match part.change {
                PartChange::New => self.parts.insert(part.index, (part.id, elements.to_vec())),
                PartChange::Replaced => self.parts[part.index].1 = elements.to_vec(),
                PartChange::Elements { from, .. } => {
                    let held = &mut self.parts[part.index].1;
                    let same = part.same_element_count;
                    let changed = from..held.len() - same;
                    held.splice(
                        changed,
                        elements[from..elements.len() - same].iter().cloned(),
                    );
                }
            }
        }
    }

    /// Reads a longer text with a new parser.
    fn go_on_with(&mut self, text: &str) -> Option<DocumentContentChange> {
        self.parser = Parser::with_math(MathDelimiters::ALL);
        let _ = self.parser.push(text.as_bytes());
        self.content.follow_growth(&mut self.parser)
    }

    fn contents(&self) -> Vec<PartContent> {
        self.parts
            .iter()
            .map(|(_, elements)| elements[0].content)
            .collect()
    }

    /// Returns the index of the first element that a text changes in the only part.
    fn first_changed_element(&mut self, text: &str) -> Option<usize> {
        match self.push(text).parts[..] {
            [part] => match part.change {
                PartChange::Elements { from, .. } => Some(from),
                PartChange::New | PartChange::Replaced => None,
            },
            _ => None,
        }
    }
}

/// The parts that new content gives for a whole text.
fn parts(text: &str) -> Vec<(u64, Vec<Arc<TextElement>>)> {
    Host::of(text).parts
}

/// Returns the elements of a part without the id of their block, which depends on how a document
/// streams.
fn without_ids((_, elements): &(u64, Vec<Arc<TextElement>>)) -> Vec<TextElement> {
    let mut elements: Vec<TextElement> =
        elements.iter().map(|element| (**element).clone()).collect();
    for element in &mut elements {
        element.block = 0;
    }
    elements
}

fn text(element: &TextElement) -> String {
    String::from_utf16_lossy(&element.text)
}

#[test]
fn a_streamed_document_gives_a_host_the_elements_of_its_whole_text() {
    let code = |lines: usize| "let value = 1\n".repeat(lines);
    let text = [
        "Before the list, $x$ costs $5 and\n\n",
        "7. One **bold**\n   ```\n   a\n   b\n   ```\n   below\n8. Two\n\n   > - Three\n   >\n",
        "   >   | a | b |\n   >   |---|---|\n   >   | c | d |\n\n9. Four\n10. Five\n\n",
        &format!("```swift\n{}```\n\n", code(70)),
        "| Head | Two |\n|---|---|\n| [a](b) | `c` |\n| d | e |\n\n",
        &format!("{}\ndeep\r\nlines\r\n", "> ".repeat(70)),
    ]
    .concat();
    for length in [1, 7] {
        let mut host = Host::new();
        let characters: Vec<char> = text.chars().collect();
        for chunk in characters.chunks(length) {
            host.push(&chunk.iter().collect::<String>());
        }
        let streamed: Vec<_> = host.parts.iter().map(without_ids).collect();
        assert_eq!(
            streamed,
            parts(&text).iter().map(without_ids).collect::<Vec<_>>()
        );
    }
}

#[test]
fn a_change_to_a_list_leaves_the_items_above_it() {
    let items = |count: usize| "- Item\n".repeat(count);
    assert_eq!(
        Host::of(&items(12)).first_changed_element("- Item\n"),
        Some(11)
    );
    assert_eq!(
        Host::of(&items(12)).first_changed_element("  more\n"),
        Some(11)
    );
}

#[test]
fn a_numbered_list_changes_whole_when_its_numbers_get_a_third_digit() {
    let items = |count: usize| "1. Item\n".repeat(count);
    let mut host = Host::of(&items(9));
    assert_eq!(host.first_changed_element("1. Item\n"), Some(8));
    assert_eq!(host.parts[0].1[0].marker_digits, 2);
    let mut host = Host::of(&items(99));
    assert_eq!(host.first_changed_element("1. Item\n"), Some(0));
    assert_eq!(host.parts[0].1[0].marker_digits, 3);
}

#[test]
fn code_splits_after_whole_lines_also_when_a_line_has_two_segments() {
    let lines = "\tline\n".repeat(40);
    let parts = parts(&format!("- text\n\n  ```swift\n{lines}  ```\n"));
    let elements = &parts[1].1;
    assert_eq!(elements[0].content, PartContent::Card);
    let children: Vec<_> = elements
        .iter()
        .map(|element| element.children.clone())
        .collect();
    assert_eq!(children, [Some(0..64), Some(64..80)]);
    assert_eq!(elements[1].counts.paragraphs, 8);
    let info: Vec<_> = elements.iter().map(|element| element.string(0)).collect();
    assert_eq!(info, [Some("swift"), Some("")]);
}

#[test]
fn a_change_names_the_first_record_that_changed() {
    let mut host = Host::of("```\none\ntwo\nthr");
    let change = host.push("ee\nfour\n");
    let changed = PartChange::Elements { from: 0, record: 3 };
    assert_eq!(change.parts[0].change, changed);
}

#[test]
fn a_replacement_names_the_first_line_that_says_something_else() {
    let mut host = Host::of("```\nlet a\nlet b\nlet c\n```\n");
    let mut parser = Parser::new();
    let _ = parser.push(b"```\nlet a\nvar b\nlet c\n```\n");
    let _ = parser.finish();
    let change = host.content.update(&mut parser);
    let changed = PartChange::Elements { from: 0, record: 2 };
    assert_eq!(change.parts[0].change, changed);
}

#[test]
fn a_checked_task_changes_no_other_item() {
    let mut host = Host::of("- [ ] One\n- [ ] Two\n- [ ] Three\n- [ ] Four\n");
    let checked = "- [ ] One\n- [x] Two\n- [ ] Three\n- [ ] Four\n";
    let mut parser = Parser::with_math(MathDelimiters::ALL);
    let _ = parser.push(checked.as_bytes());
    let change = host.content.update(&mut parser);
    host.apply(&change);
    let changed = PartChange::Elements { from: 1, record: 4 };
    assert_eq!(change.parts[0].change, changed);
    assert_eq!(change.parts[0].same_element_count, 2);
    assert_eq!(host.parts, parts(checked));
}

#[test]
fn a_card_whose_list_turns_loose_changes_from_the_list_on() {
    let mut host = Host::of("1. ```\n   code\n   ```\n2. Two\n");
    let change = host.push("\n3. Three\n");
    let changed = PartChange::Elements { from: 0, record: 0 };
    assert_eq!(change.parts[1].index, 1);
    assert_eq!(change.parts[1].change, changed);
}

#[test]
fn a_part_that_loses_its_last_element_changes_from_the_element_before_it() {
    let lines = "a\n".repeat(32);
    let mut host = Host::of(&format!("```\n{lines}b"));
    assert_eq!(host.parts[0].1.len(), 2);
    let mut parser = Parser::new();
    let _ = parser.push(format!("```\n{lines}").as_bytes());
    let change = host.content.update(&mut parser);
    let changed = PartChange::Elements {
        from: 0,
        record: 33,
    };
    assert_eq!(change.parts[0].change, changed);
}

#[test]
fn a_block_that_turns_into_a_list_changes_from_its_root() {
    let mut host = Host::of("Intro\n$$x\n- item\n");
    assert_eq!(host.parts[1].1[0].records[0].kind, RecordKind::Math);
    let _ = host.parser.finish();
    let change = host.content.update(&mut host.parser);
    let changed = PartChange::Elements { from: 0, record: 0 };
    assert_eq!(change.parts[1].change, changed);
}

#[test]
fn a_card_splits_the_list_around_it() {
    let host = Host::of("9. One\n10. ```\n    code\n    ```\n    below\n11. Three\n");
    let contents = [
        PartContent::Text,
        PartContent::Marker,
        PartContent::Card,
        PartContent::Text,
    ];
    assert_eq!(host.contents(), contents);
    let [_, marker, card, below] = &host.parts[..] else {
        panic!("The list has {} parts.", host.parts.len());
    };
    let kinds: Vec<_> = marker.1[0]
        .records
        .iter()
        .map(|record| record.kind)
        .collect();
    assert_eq!(kinds, [RecordKind::List, RecordKind::Item]);
    assert_eq!(marker.1[0].marker_digits, 2);
    let kinds: Vec<_> = card.1[0]
        .card_containers
        .iter()
        .map(|record| record.kind)
        .collect();
    assert_eq!(kinds, [RecordKind::List, RecordKind::Item]);
    assert_eq!(card.1[0].containers[0].position, 1);
    assert_eq!(text(&below.1[0]), "below\n");
    let cut = |record, first_position, marker_digits| CutContainer {
        record,
        first_position,
        marker_digits,
    };
    assert_eq!(*below.1[0].cuts, [cut(0, 1, 2), cut(1, 1, 0)]);
    assert_eq!(below.1[0].children, Some(1..2));
    assert_eq!(below.1[1].children, Some(2..3));
}

#[test]
fn a_card_makes_room_for_another_digit_in_the_list_around_it() {
    let mut host = Host::of("98. ```\n    code\n    ```\n99. Two\n");
    let digits = |host: &Host| host.parts[1].1[0].containers[0].marker_digits;
    assert_eq!(digits(&host), 2);
    let change = host.push("100. Three\n");
    let changed: Vec<_> = change.parts.iter().map(|part| part.index).collect();
    assert_eq!(changed, [0, 1, 2]);
    let changed = PartChange::Elements { from: 0, record: 0 };
    assert_eq!(change.parts[0].change, changed);
    assert_eq!(change.parts[1].change, changed);
    assert_eq!(digits(&host), 3);
}

#[test]
fn an_item_that_goes_on_below_a_card_ends_before_the_next_item() {
    let host = Host::of("> - ```\n>   code\n>   ```\n>   below\n> - next\n");
    let records = &host.parts[2].1[0].records;
    let items: Vec<_> = records
        .iter()
        .filter(|record| record.kind == RecordKind::Item)
        .collect();
    assert_eq!(items.len(), 2);
    assert!(items[0].end <= items[1].start);
}

#[test]
fn a_quote_goes_on_beside_a_card() {
    let host = Host::of("> above\n>\n> ```\n> code\n> ```\n>\n> below\n");
    let open: Vec<_> = host
        .parts
        .iter()
        .map(|(_, elements)| &*elements[0].open_quotes)
        .collect();
    assert_eq!(open, [&[0][..], &[], &[]]);
}

#[test]
fn a_card_takes_the_direction_of_the_text_around_it() {
    let direction = |text: &str| {
        let host = Host::of(text);
        let card = host
            .contents()
            .iter()
            .position(|content| *content == PartContent::Card);
        host.parts[card.unwrap()].1[0].direction
    };
    let code = "  ```\n  code\n  ```\n";
    let arabic = "\u{1F1F8}\u{1F1E6} \u{0645}\u{0631}\u{062D}";
    let right_to_left = Some(WritingDirection::RightToLeft);
    assert_eq!(direction(&format!("- {arabic}\n\n{code}")), right_to_left);
    assert_eq!(
        direction(&format!("- 1\n\n{code}\n  {arabic}\n")),
        right_to_left
    );
    assert_eq!(
        direction(&format!("- text\n\n{code}\n  {arabic}\n")),
        Some(WritingDirection::LeftToRight)
    );
    assert_eq!(direction(&format!("- 1\n\n{code}")), None);
}

#[test]
fn a_direction_changes_a_card_from_its_root_and_a_marker_from_its_first_record() {
    let mut host = Host::of("> ```\n> a\n");
    let change = host.push("> b\n> ```\n> \u{645}\u{631}\u{62D}\u{628}\u{627}\n");
    let changed = PartChange::Elements { from: 0, record: 1 };
    assert_eq!(host.contents()[0], PartContent::Card);
    assert_eq!(change.parts[0].change, changed);

    let mut host = Host::of("> 98. 1\n> 99. ```\n>     a\n>     ```\n");
    let change = host.push("> 100. \u{645}\u{631}\u{62D}\u{628}\u{627}\n");
    let marker = change.parts.iter().find(|part| part.index == 1);
    let changed = PartChange::Elements { from: 0, record: 0 };
    assert_eq!(host.contents()[1], PartContent::Marker);
    assert_eq!(marker.map(|marker| marker.change), Some(changed));
}

#[test]
fn text_that_the_parser_does_not_read_comes_after_the_blocks() {
    let deep = format!("Before\n\n{}", "> ".repeat(70));
    let mut host = Host::of(&deep);
    host.push(&"line\r\n".repeat(40));
    let ids: Vec<_> = host.parts[1..].iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, [PLAIN_TEXT_PART, PLAIN_TEXT_PART | 1]);
    let element = &host.parts[1].1[0];
    assert_eq!(element.counts.line_breaks, 32);
    assert!(text(element).ends_with("line\r\n"));
    let change = host.push("more");
    assert_eq!(change.parts.len(), 1);
    assert_eq!(change.parts[0].id, PLAIN_TEXT_PART | 1);
    assert!(text(&host.parts[2].1[0]).ends_with("more"));
}

#[test]
fn a_document_whose_parser_failed_shows_as_plain_text() {
    let mut host = Host::of("# Title\n\nText");
    let change = host.content.show_plain_text("# Title\n\nText and");
    host.apply(&change);
    assert_eq!(host.parts.len(), 1);
    assert_eq!(text(&host.parts[0].1[0]), "# Title\n\nText and");
    let change = host.content.show_plain_text("");
    host.apply(&change);
    assert_eq!(host.parts, []);
}

#[test]
fn waiting_text_shows_until_the_parser_knows_what_it_is() {
    let mut host = Host::of("It costs $5 and");
    assert_eq!(host.content.hidden_wait(), Some(9));
    let shown = |host: &Host| {
        let records = host.parts[0].1[0].records.iter();
        records
            .filter(|record| record.flags & SHOWS_WAITING_TEXT != 0)
            .count()
    };
    assert_eq!(shown(&host), 0);
    let change = host.content.show_waiting_text();
    host.apply(&change);
    assert_eq!((shown(&host), host.content.hidden_wait()), (1, None));
    host.push(" more");
    assert_eq!((shown(&host), host.content.hidden_wait()), (1, None));
    assert_eq!(
        host.content.show_waiting_text(),
        DocumentContentChange::default()
    );
    host.push("\n\n");
    assert_eq!((shown(&host), host.content.hidden_wait()), (0, None));
}

#[test]
fn content_finds_what_differs_in_the_document_of_another_parser() {
    let mut host = Host::of("One\n\nTwo\n\nThree\n\n");
    let mut other = Parser::new();
    let _ = other.push(b"One\n\n2\n\n");
    let change = host.content.update(&mut other);
    let changed: Vec<_> = change.parts.iter().map(|part| part.index).collect();
    assert_eq!((changed, change.removed.len()), (vec![1], 1));

    let deep = "> ".repeat(70);
    let mut host = Host::of(&format!("{deep}One"));
    let mut other = Parser::with_math(MathDelimiters::ALL);
    let _ = other.push(format!("{deep}Two").as_bytes());
    let change = host.content.update(&mut other);
    host.apply(&change);
    assert!(text(&host.parts.last().unwrap().1[0]).ends_with("Two"));
}

/// The end of a text can mean something else once more follows, such as a paragraph that turns into
/// a heading.
#[test]
fn a_finished_text_that_goes_on_keeps_the_blocks_above_its_last_one() {
    for (text, more) in [
        ("One\n\nTwo", " and more\n\nThree"),
        ("One\n\nTwo", "\n===\n\nThree"),
        ("One\n\n- Two", "\n- Three\n\n  ```\n  code"),
        ("One\n\n[a]: /b", " c"),
        ("[One][a]\n\nTwo", "\n\n[a]: /b"),
        ("One\n\n$$\nx\n\ny", "\n$$"),
    ] {
        let mut host = Host::of(text);
        let _ = host.parser.finish();
        let change = host.content.update(&mut host.parser);
        host.apply(&change);

        let whole = format!("{text}{more}");
        let change = host.go_on_with(&whole).unwrap();
        host.apply(&change);
        assert_eq!(host.parts, parts(&whole), "{whole:?}");
    }
}

#[test]
fn a_block_above_the_last_one_that_goes_needs_new_content() {
    let mut host = Host::of("One\n\nTwo\n\nThree");
    assert_eq!(host.go_on_with("One"), None);
}

#[test]
fn a_parser_of_another_generation_needs_new_content() {
    let mut host = Host::of("");
    let _ = host.parser.reset(2, b"One").unwrap();
    let change = host.content.update(&mut host.parser);
    host.apply(&change);
    assert_eq!(host.go_on_with("One\n\nTwo"), None);

    let mut host = Host::of("");
    host.content = DocumentContent::new();
    let _ = host.content.show_plain_text("One");
    assert_eq!(host.go_on_with("One\n\nTwo"), None);
}
