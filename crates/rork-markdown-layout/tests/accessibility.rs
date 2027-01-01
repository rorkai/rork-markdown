//! Checks where a screen reader stops in whole documents, what it reads there and how the numbers
//! of the stops follow a text that changes.

mod written_font;
mod written_platform;

use std::cell::RefCell;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use rork_markdown_core::{MathDelimiters, Parser};
use rork_markdown_layout::accessibility::{
    AccessibilityContainerKind, AccessibilityElement, AccessibilityKind, AccessibilityPart,
    AccessibilityTree, FormulaLanguage, SpokenRun, spoken_text, text_beside,
};
use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::content::{DocumentContent, LINES_PER_ELEMENT};
use rork_markdown_layout::document::{
    CodeViewKind, DocumentLayout, DocumentStyle, FragmentId, KeptFragments, LaidOutText, TextUnit,
};
use rork_markdown_layout::element_layout::{ElementLayouts, LaidOutElement, Simplification};
use rork_markdown_layout::images::ImageSizes;
use rork_markdown_math::Spoken;

use written_font::Result;
use written_platform::{Platform, Shown, WrittenDocument, document_style, lay_out};

/// The texts of a document that shows its images.
struct Texts<'a> {
    layout: &'a DocumentLayout<Shown>,
    platform: &'a mut Platform,
}

impl Texts<'_> {
    /// Returns what a screen reader reads for a part, with a formula as its tokens in braces.
    fn words(&mut self, element: &AccessibilityElement) -> Option<String> {
        let source = self.layout.element(element.fragment)?;
        let text = self.text(element.fragment)?;
        let mut words = String::new();
        for run in spoken_text(source, &text, &element.part) {
            match run {
                SpokenRun::Text(text) => words += &text,
                SpokenRun::Bullet => words += "•",
                SpokenRun::Formula(tokens) => {
                    let tokens: Vec<String> = tokens.iter().map(token).collect();
                    let _ = write!(words, "{{{}}}", tokens.join(" "));
                }
            }
        }
        Some(words)
    }
}

impl LaidOutText for Texts<'_> {
    fn laid_out(&mut self, _: FragmentId) -> Option<Arc<LaidOutElement>> {
        None
    }

    fn text(&mut self, element: FragmentId) -> Option<Arc<BlockText>> {
        let element = self.layout.element(element)?;
        let mut layouts = ElementLayouts::new(self.platform);
        let style = document_style();
        let width = self.layout.width();
        let text = layouts.text(element, &style, width, Simplification::None)?;
        Some(Arc::new(text))
    }
}

fn platform_with_images() -> Result<Platform> {
    let mut platform = Platform::new(None)?;
    platform.fonts.image_size = Some((10.0, 10.0));
    Ok(platform)
}

/// A document that a screen reader reads while its text changes.
struct Read {
    document: WrittenDocument,
    platform: RefCell<Platform>,
    tree: AccessibilityTree,
    focused: Option<u32>,
}

impl Read {
    fn new(markdown: &str, is_finished: bool) -> Result<Self> {
        let mut read = Self {
            document: WrittenDocument::new(None)?,
            platform: RefCell::new(platform_with_images()?),
            tree: AccessibilityTree::new(),
            focused: None,
        };
        read.show_code_rows(true);
        read.push(markdown, is_finished);
        Ok(read)
    }

    /// Lays the document out in a style with or without a row above code.
    fn show_code_rows(&mut self, are_shown: bool) {
        let style = Arc::new(DocumentStyle {
            code_header_baseline: are_shown.then_some(10.0),
            ..(*document_style()).clone()
        });
        let mut elements = ElementLayouts::new(self.platform.get_mut());
        let layout = &mut self.document.layout;
        let kept = KeptFragments::All;
        layout.set_width_and_style(layout.width(), style, kept, &mut elements);
    }

    /// Shows all code in views of the app, or in the blocks of the document.
    fn show_code_views(&mut self, are_shown: bool) {
        let platform = self.platform.get_mut();
        platform.code_view = are_shown.then_some(CodeViewKind::WhenClosed);
        let mut elements = ElementLayouts::new(platform);
        self.document.layout.code_views_changed(&mut elements);
        self.measure_code_views();
        self.update();
    }

    /// Gives the views of the app a height, from which on they show.
    fn measure_code_views(&mut self) {
        let mut elements = ElementLayouts::new(self.platform.get_mut());
        let layout = &mut self.document.layout;
        let heights: Vec<_> = layout.blocks().map(|block| (block.id, 50.0)).collect();
        layout.set_view_heights(&heights, &mut elements);
    }

    fn push(&mut self, markdown: &str, is_finished: bool) {
        self.document.push(markdown, is_finished);
        self.update();
    }

    fn update(&mut self) {
        let blocks = &self.document.parser.document().blocks;
        let layout = &self.document.layout;
        let platform = self.platform.get_mut();
        let mut texts = Texts { layout, platform };
        [self.focused] = self.tree.update(layout, blocks, &mut texts, [self.focused]);
    }

    /// Shows a finished text that differs only in the boxes of tasks, without a new start.
    fn check(&mut self, markdown: &str) {
        let parser = &mut self.document.parser;
        *parser = Parser::with_math(MathDelimiters::ALL);
        let _ = parser.push(markdown.as_bytes());
        let _ = parser.finish();
        let change = self.document.content.update(parser);
        self.document.apply(&change);
        self.push("", true);
    }

    /// Shows another finished text, as an app does that edits the text or replaces it.
    fn replace(&mut self, markdown: &str) {
        let WrittenDocument {
            parser,
            content,
            layout,
            ..
        } = &mut self.document;
        *parser = Parser::with_math(MathDelimiters::ALL);
        let _ = parser.push(markdown.as_bytes());
        let _ = parser.finish();
        *content = DocumentContent::new();
        let change = content.update(parser);
        let mut elements = ElementLayouts::new(self.platform.get_mut());
        layout.apply(content, &change, true, true, &mut elements);
        self.measure_code_views();
        self.update();
    }

    /// Returns the parts that a screen reader reads.
    fn elements(&self) -> impl Iterator<Item = &AccessibilityElement> {
        let elements = self.tree.elements();
        elements.filter(|element| !element.part.is_silent)
    }

    /// Returns the number of each part with what a screen reader reads there.
    fn numbers(&self) -> Vec<(u32, String)> {
        self.elements()
            .map(|element| (element.number, self.words(element)))
            .collect()
    }

    fn words(&self, element: &AccessibilityElement) -> String {
        let layout = &self.document.layout;
        let platform = &mut *self.platform.borrow_mut();
        Texts { layout, platform }
            .words(element)
            .unwrap_or_default()
    }

    /// Returns what a screen reader reads at the focus.
    fn focused_words(&self) -> Option<String> {
        Some(self.words(self.tree.element(self.focused?)?))
    }

    fn focus(&mut self, words: &str) -> Result {
        let numbers = self.numbers();
        let found = numbers.iter().find(|(_, read)| read == words);
        self.focused = Some(found.ok_or("nothing reads that")?.0);
        Ok(())
    }
}

/// Returns the text of a token, or its name in MathSpeak with its numbers.
fn token(token: &Spoken) -> String {
    match token {
        Spoken::Symbol(symbol) => symbol.to_string(),
        Spoken::Number(text) | Spoken::Name(text) | Spoken::Text(text) => text.clone(),
        Spoken::StartMatrix { rows, columns } => format!("StartMatrix {rows} {columns}"),
        Spoken::Row(row) => format!("Row {row}"),
        Spoken::Column(column) => format!("Column {column}"),
        token => format!("{token:?}"),
    }
}

/// Returns what a part is.
fn kind(part: &AccessibilityPart) -> &'static str {
    match part.kind {
        AccessibilityKind::Text if part.heading_level.is_some() => "heading",
        AccessibilityKind::Text => "text",
        AccessibilityKind::Formula => "formula",
        AccessibilityKind::Link { .. } => "link",
        AccessibilityKind::Image => "image",
        AccessibilityKind::Cell { .. } => "cell",
        AccessibilityKind::CodeLanguage => "language",
        AccessibilityKind::CopyButton => "copy button",
        AccessibilityKind::CodeView => "code view",
    }
}

/// Returns a line for each part of a document with its kind, what a screen reader reads and all else
/// that a platform needs, with tabs between the three. The tabs before nothing are left out.
fn transcript(markdown: &str) -> Result<String> {
    let read = Read::new(markdown, true)?;
    let mut lines = String::from("kind\twords\tplace\n");
    for element in read.elements() {
        let part = &element.part;
        let kind = kind(part);
        let words = read.words(element).replace('\\', "\\\\");
        let words = words.replace('\n', "\\n").replace('\t', "\\t");
        let place = places(&read, element).join(", ");
        let line = format!("{kind}\t{words}\t{place}");
        let _ = writeln!(lines, "{}", line.trim_end());
    }
    Ok(lines)
}

/// Returns where a part stands and what it does besides its words.
fn places(read: &Read, element: &AccessibilityElement) -> Vec<String> {
    let part = &element.part;
    let mut places = Vec::new();
    if let Some(level) = part.heading_level {
        places.push(format!("level {level}"));
    }
    let mut containers = read.tree.containers().iter();
    let container = containers.find(|container| Some(container.number) == element.container);
    match (container.map(|container| container.kind), part.kind) {
        (Some(AccessibilityContainerKind::List { item_count, level }), _) => {
            if let Some(position) = element.position {
                places.push(format!("item {} of {item_count}", position + 1));
            }
            places.push(format!("list {level}"));
        }
        (
            Some(AccessibilityContainerKind::Table {
                row_count,
                column_count,
            }),
            AccessibilityKind::Cell { column, .. },
        ) => {
            let row = element.fragment.element + 1;
            places.push(format!("row {row} of {row_count}"));
            places.push(format!("column {} of {column_count}", column + 1));
        }
        _ => {}
    }
    if let Some(task) = part.task {
        places.push(if task.is_checked { "done" } else { "to do" }.to_owned());
    }
    if part.starts_quote {
        places.push("quote".to_owned());
    }
    let source = read.document.layout.element(element.fragment);
    let address = match part.kind {
        AccessibilityKind::Link { destination } => Some(destination),
        AccessibilityKind::Cell { destination, .. } => destination,
        _ => None,
    };
    if let Some(address) = address.and_then(|index| source?.string(index)) {
        places.push(format!("opens {address}"));
    }
    places
}

/// Each file of the fixture holds what a screen reader reads in the short document of its name. With
/// `RORK_MARKDOWN_WRITE_FIXTURES` in the environment, the test writes the files again.
#[test]
fn a_screen_reader_stops_where_the_fixtures_say() -> Result {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let folder = fixtures.join("accessibility");
    let mut count = 0;
    for entry in fs::read_dir(fixtures.join("short-documents"))? {
        let path = entry?.path();
        let expected = folder.join(path.with_extension("tsv").file_name().ok_or("no name")?);
        let transcript = transcript(&fs::read_to_string(&path)?)?;
        if std::env::var_os("RORK_MARKDOWN_WRITE_FIXTURES").is_some() {
            fs::create_dir_all(&folder)?;
            fs::write(&expected, &transcript)?;
        }
        assert_eq!(transcript, fs::read_to_string(&expected)?, "{path:?}");
        count += 1;
    }
    assert!(count > 0);
    Ok(())
}

/// Returns what the parts of a document say with their places, without their numbers.
fn stops(read: &Read) -> Vec<(String, Vec<String>)> {
    read.elements()
        .map(|element| (read.words(element), places(read, element)))
        .collect()
}

#[test]
fn a_document_that_streams_ends_with_the_parts_of_one_that_arrives_whole() -> Result {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/short-documents");
    for name in [
        "lists.md",
        "quotes.md",
        "tables.md",
        "images.md",
        "formulas.md",
        "code-in-blocks.md",
    ] {
        let markdown = fs::read_to_string(fixtures.join(name))?;
        let mut read = Read::new("", false)?;
        let mut rest = markdown.as_str();
        while !rest.is_empty() {
            let end = rest
                .char_indices()
                .nth(11)
                .map_or(rest.len(), |(end, _)| end);
            let (piece, after) = rest.split_at(end);
            read.push(piece, false);
            rest = after;
            let elements = read.tree.elements();
            let mut numbers: Vec<u32> = elements.map(|element| element.number).collect();
            numbers.extend(
                read.tree
                    .containers()
                    .iter()
                    .map(|container| container.number),
            );
            let count = numbers.len();
            numbers.sort_unstable();
            numbers.dedup();
            assert_eq!(numbers.len(), count, "{name}");
        }
        read.push("", true);
        assert_eq!(stops(&read), stops(&Read::new(&markdown, true)?), "{name}");
    }
    Ok(())
}

/// Returns the numbers of the parts that a document had and still has, with what they read before
/// and what they read now.
fn kept(before: &[(u32, String)], now: &[(u32, String)]) -> Vec<(String, String)> {
    let same = before.iter().filter_map(|(number, words)| {
        let (_, now) = now.iter().find(|(kept, _)| kept == number)?;
        Some((words.clone(), now.clone()))
    });
    same.collect()
}

#[test]
fn a_part_keeps_its_number_while_text_arrives() -> Result {
    let mut read = Read::new("Intro\n\n- One\n- Tw", false)?;
    let before = read.numbers();
    read.focus("•Tw")?;
    read.push("o and\n  - more\n- Three [link][a] $x$ on\n\n", false);
    assert_eq!(read.focused_words().as_deref(), Some("•Two and"));
    let now = read.numbers();
    let same = |words: &str| (words.to_owned(), words.to_owned());
    let grown = ("•Tw".to_owned(), "•Two and".to_owned());
    assert_eq!(kept(&before, &now), [same("Intro"), same("•One"), grown]);

    read.push("[a]: /b\n\nEnd", true);
    let linked = kept(&now, &read.numbers());
    assert_eq!(linked.len(), now.len());
    let link = ("•Three [link][a]".to_owned(), "•Three link".to_owned());
    assert!(linked.contains(&link), "{linked:?}");
    Ok(())
}

#[test]
fn a_paragraph_that_turns_into_a_table_gives_the_focus_to_its_first_cell() -> Result {
    let mut read = Read::new("Trains:\n\nTrain | Leaves", false)?;
    read.focus("Train | Leaves")?;
    let paragraph = read.focused;
    read.push("\n--- | ---\nRapid | 17:05", false);
    assert_eq!(read.focused_words().as_deref(), Some("Train"));
    assert_ne!(read.focused, paragraph);
    let cell = read.focused;
    read.push("\n\nAfter", false);
    assert_eq!(read.focused, cell);
    Ok(())
}

/// A bullet beside a card is no stop, so the table itself takes the place of the item.
#[test]
fn an_item_that_turns_into_a_table_gives_the_focus_to_its_number_or_to_the_table() -> Result {
    for (list, item, expected) in [
        ("1. Train | Leaves", "1. Train | Leaves", "1."),
        ("1. One\n2. Train | Leaves", "2. Train | Leaves", "2."),
        ("- One\n- Train | Leaves", "•Train | Leaves", "Train"),
    ] {
        let mut read = Read::new(list, false)?;
        read.focus(item)?;
        let paragraph = read.focused;
        read.push("\n   --- | ---\n", false);
        assert_eq!(read.focused_words().as_deref(), Some(expected), "{list:?}");
        assert_ne!(read.focused, paragraph, "{list:?}");
    }
    Ok(())
}

/// The definition makes the text before the formulas five characters shorter, so the second formula
/// then stands right where the first one stood.
#[test]
fn a_formula_keeps_its_number_when_the_text_before_it_gets_shorter() -> Result {
    let mut read = Read::new("[label][a] $x$  $y$\n\n", false)?;
    let before = read.numbers();
    read.push("[a]: /url", true);
    let words = |word: &str| (word.to_owned(), word.to_owned());
    let text = ("[label][a]".to_owned(), "label".to_owned());
    let kept = kept(&before, &read.numbers());
    assert_eq!(kept, [text, words("{x}"), words("{y}")]);
    Ok(())
}

#[test]
fn a_text_after_a_formula_keeps_its_number_when_it_turns_into_a_link() -> Result {
    let mut read = Read::new("$x$ [label][a]\n\n", false)?;
    let before = read.numbers();
    read.push("[a]: /url", true);
    let kept = kept(&before, &read.numbers());
    let text = ("[label][a]".to_owned(), "label".to_owned());
    assert_eq!(kept, [("{x}".to_owned(), "{x}".to_owned()), text]);
    Ok(())
}

/// An image in a text is one character there, whatever its alternative text says.
#[test]
fn a_text_whose_image_says_something_else_gets_another_number() -> Result {
    let mut read = Read::new("See ![a boat](/a)\n\n[![a gull](/b)](/c)", true)?;
    let before = read.numbers();
    read.replace("See ![a train](/a)\n\n[![a crow](/b)](/c)");
    assert_eq!(kept(&before, &read.numbers()), []);
    Ok(())
}

/// Both texts have the same images in the same places, and their alternative texts make the same words
/// when they stand together.
#[test]
fn the_images_of_a_text_count_one_by_one() -> Result {
    let mut read = Read::new("See ![a](/1) and ![bc](/2)", true)?;
    let before = read.numbers();
    read.replace("See ![ab](/1) and ![c](/2)");
    assert_eq!(kept(&before, &read.numbers()), []);
    Ok(())
}

/// Two parts can read the same, and a number then goes to neither unless the parts beside it tell
/// which one it is.
#[test]
fn a_part_that_reads_the_same_as_another_takes_no_number_from_it() -> Result {
    let mut read = Read::new("A\n\nB\n\nC", true)?;
    let before = read.numbers();
    read.replace("B\n\nA\n\nB\n\nD");
    let now = read.numbers();
    assert_eq!((now[1].0, now[2].0), (before[0].0, before[1].0));
    let mut read = Read::new("A\n\nB\n\nC", true)?;
    let before = read.numbers();
    read.replace("B\n\nX\n\nB\n\nD");
    assert_eq!(kept(&before, &read.numbers()), []);

    let mut read = Read::new("Yes\n\nOne\n\nYes\n\nTwo\n\nEnd", true)?;
    let before = read.numbers();
    read.replace("New\n\nYes\n\nTwo\n\nOther");
    let now = read.numbers();
    assert_eq!((now[1].0, now[2].0), (before[2].0, before[3].0));

    let mut read = Read::new("Yes\n\nYes", true)?;
    let before = read.numbers();
    read.replace("New\n\nYes\n\nYes");
    let now = read.numbers();
    assert_eq!((now[1].0, now[2].0), (before[0].0, before[1].0));

    let mut read = Read::new("One\n\nYes\n\nTwo\n\nEnd", true)?;
    let before = read.numbers();
    read.replace("One\n\nYes\n\nNew\n\nYes\n\nTwo\n\nOther");
    let now = read.numbers();
    assert_eq!((now[0].0, now[4].0), (before[0].0, before[2].0));
    assert!(
        before
            .iter()
            .all(|(number, _)| ![now[1].0, now[3].0].contains(number))
    );
    Ok(())
}

/// A day is known by the heading above its task, and a review by the item below it.
#[test]
fn a_part_takes_no_number_from_one_that_reads_the_same_elsewhere() -> Result {
    let [monday, tuesday, sunday] =
        ["Monday", "Tuesday", "Sunday"].map(|day| format!("# {day}\n\n- [ ] Milk\n\n"));
    let [first, second, third] =
        ["One", "Two", "Three"].map(|name| format!("- [ ] Review\n  - {name}\n"));
    let days = [&monday, &tuesday, &sunday];
    let reviews = [&first, &second, &third];
    for ([one, two, new], is_known_above) in [(days, true), (reviews, false)] {
        let tasks = |read: &Read| -> Vec<(String, u32)> {
            let parts = read.numbers();
            let is_task = |words: &str| words == "Milk" || words == "Review";
            let tasks = parts
                .iter()
                .enumerate()
                .filter(|(_, part)| is_task(&part.1));
            let beside = |place: usize| if is_known_above { place - 1 } else { place + 1 };
            let named = tasks.map(|(place, part)| (parts[beside(place)].1.clone(), part.0));
            named.collect()
        };
        for (text, edited) in [
            (format!("{one}{two}"), one.clone()),
            (format!("{one}{two}"), two.clone()),
            (format!("{one}{two}"), format!("{two}{one}")),
            (format!("{one}{two}"), format!("{new}{one}{two}")),
            (format!("{one}{two}"), format!("{one}{new}{two}")),
            (format!("{one}{two}"), format!("{one}{two}{new}")),
            (one.clone(), format!("{one}{new}")),
            (one.clone(), format!("{new}{one}")),
        ] {
            for (start, end) in [("", ""), ("Start\n\n", ""), ("", "\n\nEnd")] {
                let edited = format!("{start}{edited}{end}");
                let mut read = Read::new(&format!("{start}{text}{end}"), true)?;
                let before = tasks(&read);
                read.replace(&edited);
                for (name, number) in tasks(&read) {
                    let same = before.iter().find(|(_, earlier)| *earlier == number);
                    let is_right = same.is_none_or(|(earlier, _)| *earlier == name);
                    assert!(is_right, "{name} was {same:?} in {edited:?}");
                }
            }
        }
    }
    Ok(())
}

/// A quote is one element with all its items, which only their places tell apart.
#[test]
fn an_empty_task_in_a_quote_keeps_its_number_when_its_text_arrives() -> Result {
    let mut read = Read::new("> - One\n> - Two\n> - [ ] ", false)?;
    read.focused = read.tree.elements().last().map(|element| element.number);
    let number = read.focused;
    read.push("Water", false);
    assert_eq!(read.focused_words().as_deref(), Some("Water"));
    assert_eq!(read.focused, number);
    Ok(())
}

/// The bullet of an item gives way to a box once its text starts with `[ ]`.
#[test]
fn an_item_that_turns_into_a_task_keeps_its_number() -> Result {
    let mut read = Read::new("- [", false)?;
    read.focus("•")?;
    let item = read.focused;
    read.push(" ] Water", false);
    assert_eq!(read.focused_words().as_deref(), Some("Water"));
    assert_eq!(read.focused, item);
    Ok(())
}

#[test]
fn a_task_of_one_picture_gives_the_focus_to_its_text_with_the_box() -> Result {
    for picture in ["![Photo](a.png)", "[![Photo](a.png)](/photo)"] {
        let mut read = Read::new(&format!("- [ ] {picture}"), false)?;
        read.focus("Photo")?;
        read.push(" of us", false);
        let focused = read.focused.and_then(|number| read.tree.element(number));
        let focused = focused.ok_or("no focus")?;
        assert_eq!(focused.part.kind, AccessibilityKind::Text, "{picture}");
        assert!(focused.part.task.is_some(), "{picture}");
    }
    Ok(())
}

/// Text after a single `$` shows when the closing one takes too long, and can still become a formula.
#[test]
fn a_text_that_turns_into_a_formula_gives_the_focus_to_it() -> Result {
    let mut read = Read::new("$x + y", false)?;
    let change = read.document.content.show_waiting_text();
    read.document.apply(&change);
    read.push("", false);
    read.focus("$x + y")?;
    let text = read.focused;
    read.push("$ is", false);
    assert_eq!(read.focused_words().as_deref(), Some("{x + y}"));
    assert_ne!(read.focused, text);
    Ok(())
}

#[test]
fn a_definition_that_leaves_the_text_gives_its_number_to_no_other_text() -> Result {
    let mut read = Read::new("Intro\n\n[a]: /b", false)?;
    let before = read.numbers();
    read.push("\n\nOther", false);
    let now = read.numbers();
    let kept = kept(&before, &now);
    assert!(kept.iter().all(|(before, now)| before == now), "{kept:?}");
    Ok(())
}

/// The focus stays on its text, or it goes to the part in its place, which then has another number,
/// so that the platform has it read.
#[test]
fn an_edited_text_keeps_the_numbers_of_the_parts_that_read_the_same() -> Result {
    let text = "# Plan\n\nPack a coat.\n\n1. One\n2. Two\n\nBe early.";
    for (edited, focused, expected, keeps) in [
        (
            "New\n\n# Plan\n\nPack a coat.\n\n1. One\n2. Two\n\nBe early.",
            "Pack a coat.",
            "Pack a coat.",
            true,
        ),
        (
            "# Plan\n\nPack two coats.\n\n1. One\n2. Two\n\nBe early.",
            "Pack a coat.",
            "Pack two coats.",
            false,
        ),
        (
            "# Plan\n\n1. One\n2. Two\n\nBe early.",
            "Pack a coat.",
            "1. One",
            false,
        ),
        (
            "# Plan\n\nPack a coat.\n\n1. New\n2. One\n3. Two\n\nBe early.",
            "2. Two",
            "3. Two",
            true,
        ),
        (
            "# Plan\n\nPack a coat.\n\nPack a coat.\n\n1. One\n2. Two\n\nBe late.",
            "2. Two",
            "2. Two",
            true,
        ),
        (
            "Be early.\n\n# Plan\n\nPack a coat.\n\n1. One\n2. Two\n\nBe early.",
            "# Plan",
            "Plan",
            true,
        ),
        (
            "Be early.\n\n# Plan\n\nPack a coat.\n\n1. One\n2. Two",
            "Pack a coat.",
            "Pack a coat.",
            true,
        ),
        ("# Plan\n\nPack a coat.", "Be early.", "Pack a coat.", false),
        ("Other", "# Plan", "Other", false),
    ] {
        let mut read = Read::new(text, true)?;
        let focused = focused.trim_start_matches("# ");
        read.focus(focused)?;
        let number = read.focused;
        read.replace(edited);
        assert_eq!(
            read.focused_words().as_deref(),
            Some(expected),
            "{edited:?}"
        );
        assert_eq!(read.focused == number, keeps, "{edited:?}");
    }
    for (text, edited, focused, place) in [
        (
            "| a | b |\n| - | - |\n| c | d |",
            "| n | a | b |\n| - | - | - |\n| m | c | d |",
            "c",
            4,
        ),
        ("> To [One](/a)", "> To [One](/a)\n>\n> Two", "One", 1),
        ("1. Water", "1. Water\n\nWater", "1. Water", 0),
        ("1. Water", "1. Water\n\n- Water", "1. Water", 0),
        ("# Water", "# Water\n\nWater", "Water", 0),
        ("> Water", "> Water\n\nWater", "Water", 0),
        ("- [ ] Water", "- [ ] Water\n- Water", "Water", 0),
    ] {
        let mut read = Read::new(text, true)?;
        read.focus(focused)?;
        let number = read.focused;
        read.replace(edited);
        let mut numbers = read.tree.elements().map(|element| Some(element.number));
        assert_eq!(numbers.nth(place), Some(number), "{edited:?}");
        assert_eq!(read.focused, number, "{edited:?}");
    }
    let mut read = Read::new(text, true)?;
    read.focus("Plan")?;
    read.replace("");
    assert_eq!(read.focused, None);
    assert_eq!(read.tree.elements().count(), 0);
    Ok(())
}

/// The parts come from the text alone, which a document keeps while no view shows it.
#[test]
fn a_document_that_lets_go_of_its_lines_keeps_its_parts() -> Result {
    let mut read = Read::new(
        "# Plan\n\n| a | [b](/b) |\n| - | - |\n\n- One\n- Two $x$",
        false,
    )?;
    let (numbers, parts) = (read.numbers(), stops(&read));
    read.document.layout.discard_lines();
    let fragments = read.document.layout.fragments(0.0..f64::INFINITY);
    assert!(
        fragments
            .into_iter()
            .all(|place| place.fragment.value.is_none())
    );
    read.update();
    assert_eq!((read.numbers(), stops(&read)), (numbers.clone(), parts));
    read.push(" more", false);
    let now = read.numbers();
    assert_eq!(kept(&numbers, &now).len(), numbers.len());
    assert_eq!(now.last().map(|(_, words)| words.as_str()), Some("more"));
    Ok(())
}

/// The element stays the same, and only the text that shows it changes.
#[test]
fn an_image_that_the_app_starts_to_show_is_a_stop_before_a_layout() -> Result {
    let mut read = Read::new("", false)?;
    read.platform.get_mut().fonts.image_size = None;
    read.document.add("One\n\nSee ![a boat](/a)", true);
    read.update();
    let words = |read: &Read| -> Vec<String> {
        read.numbers().into_iter().map(|(_, words)| words).collect()
    };
    assert_eq!(words(&read), ["One", "See a boat"]);

    read.platform.get_mut().fonts.image_size = Some((10.0, 10.0));
    let mut elements = ElementLayouts::new(read.platform.get_mut());
    read.document.layout.images_changed(None, &mut elements);
    read.update();
    assert_eq!(words(&read), ["One", "See a boat", "a boat"]);
    Ok(())
}

/// A picture beside words is a part of its own, as a link is, and the one that fills its cell is
/// the cell. A picture in a link belongs to the link.
#[test]
fn an_image_in_a_cell_is_a_stop_unless_it_fills_the_cell() -> Result {
    let row =
        "| ![a boat](/a) | on ![a sea](/b) ![](/c) | [![a map](/d)](/e) | [see ![](/f)](/g)! |";
    let mut read = Read::new("", false)?;
    let platform = read.platform.get_mut();
    platform.fonts.pictures = Some(ImageSizes::default());
    read.document.add(
        &format!("| a | b | c | d |\n| - | - | - | - |\n{row}"),
        true,
    );
    read.update();
    let cells = read.tree.elements().skip(4);
    let parts: Vec<_> = cells
        .map(|element| {
            let fills_cell = matches!(
                element.part.kind,
                AccessibilityKind::Cell { is_image: true, .. }
            );
            let is_silent = element.part.is_silent;
            (
                kind(&element.part),
                read.words(element),
                fills_cell,
                is_silent,
            )
        })
        .collect();
    let part =
        |kind, words: &str, fills_cell, is_silent| (kind, words.to_owned(), fills_cell, is_silent);
    assert_eq!(
        parts,
        [
            part("cell", "a boat", true, false),
            part("cell", "on a sea", false, false),
            part("image", "a sea", false, false),
            part("image", "", false, true),
            part("cell", "a map", false, false),
            part("cell", "see !", false, false),
            part("link", "see", false, false),
        ]
    );
    Ok(())
}

/// The alternative text goes with its formula once the image shows, and the formula after it then
/// comes first.
#[test]
fn a_formula_keeps_its_number_when_an_image_hides_the_one_before_it() -> Result {
    let mut read = Read::new("", false)?;
    read.platform.get_mut().fonts.image_size = None;
    read.document.add("![$x$](/a) $y$", true);
    read.update();
    let before = read.numbers();
    read.platform.get_mut().fonts.image_size = Some((10.0, 10.0));
    let mut elements = ElementLayouts::new(read.platform.get_mut());
    read.document.layout.images_changed(None, &mut elements);
    read.update();
    let kept = kept(&before, &read.numbers());
    assert_eq!(kept, [("{y}".to_owned(), "{y}".to_owned())]);
    Ok(())
}

#[test]
fn a_task_that_is_checked_keeps_its_number() -> Result {
    let mut read = Read::new("- [ ] Water the plants\n- [ ] Rest", true)?;
    let numbers = read.numbers();
    let task = |read: &Read| {
        read.tree
            .elements()
            .next()
            .and_then(|element| element.part.task)
    };
    assert_eq!(task(&read).map(|task| task.is_checked), Some(false));
    read.replace("- [x] Water the plants\n- [ ] Rest");
    assert_eq!(read.numbers(), numbers);
    let task = task(&read).ok_or("no task")?;
    assert_eq!((task.is_checked, task.marker_start), (true, 2));
    Ok(())
}

/// The brackets in an address count as the box of a task when a text changes.
#[test]
fn a_cell_that_opens_another_address_gets_another_number() -> Result {
    let table = "| a |\n|---|\n| [go](/b?c=[x])";
    let mut read = Read::new(table, false)?;
    read.focus("go")?;
    let number = read.focused;
    read.push(" on", false);
    assert_eq!(read.focused_words().as_deref(), Some("go on"));
    assert_eq!(read.focused, number);

    let mut read = Read::new(table, true)?;
    read.focus("go")?;
    let number = read.focused;
    read.check(&table.replace("[x]", "[X]"));
    assert_eq!(read.focused_words().as_deref(), Some("go"));
    assert_ne!(read.focused, number);
    Ok(())
}

#[test]
fn the_marker_beside_a_card_is_read_with_a_number_or_a_task() -> Result {
    let read = Read::new(
        "1. ```\n   a\n   ```\n2. b\n\n- ```\n  c\n  ```\n- [ ]\n  ```\n  d\n  ```",
        true,
    )?;
    let texts: Vec<_> = stops(&read);
    let expected = [
        ("1.", "item 1 of 2, list 1"),
        ("", ""),
        ("a", ""),
        ("2. b", "item 2 of 2, list 1"),
        ("", ""),
        ("c", ""),
        ("", "item 2 of 2, list 1, to do"),
        ("", ""),
        ("d", ""),
    ];
    let texts: Vec<_> = texts
        .iter()
        .map(|(words, places)| (words.as_str(), places.join(", ")))
        .collect();
    let expected: Vec<_> = expected
        .map(|(words, place)| (words, place.to_owned()))
        .into();
    assert_eq!(texts, expected);
    let parts = read.tree.elements().map(|element| &element.part);
    let texts = parts.filter(|part| part.kind == AccessibilityKind::Text);
    let copied: Vec<_> = texts.map(|part| part.copied.clone()).collect();
    assert_eq!(
        copied,
        [None, Some(0..1), Some(0..4), Some(0..1), None, Some(0..1)]
    );
    Ok(())
}

/// Returns the number of each part with what it is and what a screen reader reads there.
fn numbered_kinds(read: &Read) -> Vec<(u32, &'static str, String)> {
    let elements = read.tree.elements();
    elements
        .map(|element| (element.number, kind(&element.part), read.words(element)))
        .collect()
}

/// Lets the button after some code of a document have the focus, or the one at the top for 0.
fn focus_button(read: &mut Read, index: usize) -> Result {
    let kinds = numbered_kinds(read);
    let mut buttons = kinds.iter().filter(|(_, kind, _)| *kind == "copy button");
    read.focused = Some(buttons.nth(index).ok_or("no such button")?.0);
    Ok(())
}

#[test]
fn the_row_above_code_keeps_its_numbers_while_code_arrives() -> Result {
    let mut read = Read::new("Intro\n\n```json\n", false)?;
    let before = numbered_kinds(&read);
    let kinds: Vec<_> = before
        .iter()
        .map(|(_, kind, words)| (*kind, words.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [("text", "Intro"), ("language", "JSON"), ("copy button", "")]
    );
    read.push("{}\n", false);
    let mut now = numbered_kinds(&read);
    let code = now.pop();
    assert_eq!(now, before);
    assert_eq!(code.map(|(_, _, words)| words).as_deref(), Some("{}"));
    Ok(())
}

/// The focus on a button never moves to a button that copies other code without a new number, which
/// has the platform read it.
#[test]
fn a_button_keeps_its_number_only_with_its_code() -> Result {
    let text = "```\none\n```\n\n```\ntwo\n```";
    let long = |last: &str| format!("```\n{}{last}\n```", "line\n".repeat(LINES_PER_ELEMENT));
    let (long, other, indented) = (long("one"), long("two"), long(" one"));
    let moved = format!("New\n\n{long}");
    for (text, edited, focused, expected, keeps) in [
        (text, "New\n\n```\none\n```\n\n```\ntwo\n```", 1, 1, true),
        (text, "```\ntwo\n```", 1, 0, true),
        (text, "```\ntwo\n```", 0, 0, false),
        (text, "```\nthree\n```", 0, 0, false),
        (&long, &moved, 0, 0, true),
        (&long, &other, 0, 0, false),
        (&long, &indented, 0, 0, false),
    ] {
        let mut read = Read::new(text, true)?;
        focus_button(&mut read, focused)?;
        let number = read.focused;
        read.replace(edited);
        let now = read.focused;
        assert_eq!(now == number, keeps, "{edited:?}");
        focus_button(&mut read, expected)?;
        assert_eq!(now, read.focused, "{edited:?}");
    }
    Ok(())
}

/// Long code has several elements, and a view of the app shows all of it.
#[test]
fn code_in_a_view_of_the_app_is_one_stop() -> Result {
    let code = "line\n".repeat(LINES_PER_ELEMENT + 1);
    let mut read = Read::new(&format!("Intro\n\n```js\n{code}```\n\nEnd"), true)?;
    assert_eq!(numbered_kinds(&read).len(), 6);
    read.focused = Some(numbered_kinds(&read)[4].0);
    read.show_code_views(true);
    let shown = numbered_kinds(&read);
    let kinds: Vec<_> = shown.iter().map(|(_, kind, _)| *kind).collect();
    assert_eq!(kinds, ["text", "code view", "text"]);
    let view = Some(shown[1].0);
    assert_eq!(read.focused, view);
    for (edited, keeps) in [("New\n\n", true), ("Other\n\n```\none\n```\n\n", false)] {
        read.replace(&format!("{edited}```js\n{code}```\n\nEnd"));
        let now = numbered_kinds(&read);
        let views = now.iter().filter(|(_, kind, _)| *kind == "code view");
        let first = views.map(|(number, ..)| *number).next();
        assert_eq!(first == view, keeps, "{edited:?}");
        assert_eq!(read.focused, view, "{edited:?}");
    }
    read.show_code_views(false);
    assert_eq!(numbered_kinds(&read).len(), 8);
    Ok(())
}

/// The elements stay the same, and only the style changes.
#[test]
fn a_style_without_a_row_above_code_has_no_stops_there() -> Result {
    let mut read = Read::new("", false)?;
    read.push("Intro\n\n```js\none\n```", true);
    let with_row = numbered_kinds(&read);
    assert_eq!(with_row.len(), 4);
    focus_button(&mut read, 0)?;
    read.show_code_rows(false);
    read.update();
    let kinds = numbered_kinds(&read);
    assert_eq!(kinds, [with_row[0].clone(), with_row[3].clone()]);
    assert_eq!(read.focused_words().as_deref(), Some("one"));
    read.show_code_rows(true);
    read.update();
    assert_eq!(numbered_kinds(&read).len(), 4);
    Ok(())
}

#[test]
fn a_copy_of_a_piece_of_a_sentence_takes_the_whole_paragraph() -> Result {
    let read = Read::new("> # T\n> Let $x$ be [one](/a).", true)?;
    let copied = read
        .tree
        .elements()
        .map(|element| element.part.copied.clone());
    let copied: Vec<_> = copied.collect();
    assert_eq!(
        copied,
        [Some(0..1), Some(2..17), Some(2..17), Some(2..17), None]
    );
    Ok(())
}

/// An image without a text of its own says nothing, one in a link belongs to the link, and a link
/// without words says its address.
#[test]
fn an_image_is_read_once_beside_its_text_and_can_start_an_item() -> Result {
    let read = Read::new(
        "- ![A boat](/a)\n- See ![](/b)\n- [![A gull](/c)](/d) and ![a bay](/e)\n- [![](/f)](/g)",
        true,
    )?;
    let texts: Vec<_> = stops(&read)
        .into_iter()
        .map(|(words, places)| format!("{words}, {}", places.join(", ")))
        .collect();
    let expected = [
        "A boat, item 1 of 4, list 1",
        "•See, item 2 of 4, list 1",
        "•A gull and a bay, item 3 of 4, list 1",
        "A gull, list 1, opens /d",
        "a bay, list 1",
        "/g, item 4 of 4, list 1, opens /g",
    ];
    assert_eq!(texts, expected);
    Ok(())
}

/// Beside a formula, a question mark in a sentence is no stop, but a heading is one with any text.
#[test]
fn a_heading_of_one_mark_is_a_stop_beside_a_formula() -> Result {
    let read = Read::new("> # ?\n> $x$ ?\n> # ![](/a)", true)?;
    let words: Vec<_> = read.numbers().into_iter().map(|(_, words)| words).collect();
    assert_eq!(words, ["?", "{x}"]);
    Ok(())
}

/// A screen reader would stop at the first image and say nothing.
#[test]
fn an_image_with_only_spaces_as_its_text_is_no_stop() -> Result {
    let read = Read::new("> ![ &nbsp; ](/a) ![a bay](/b)", true)?;
    let expected = [("a bay".to_owned(), vec!["quote".to_owned()])];
    assert_eq!(stops(&read), expected);
    Ok(())
}

/// A tap on such an image can do something, so a keyboard has to reach it.
#[test]
fn an_image_without_words_is_a_silent_part_after_its_text() -> Result {
    let markdown = "See ![](/a) here\n\n- [ ] ![](/b)\n- [ ] ![](/c) ![D](/d)\n\n> ![](/e)\n\n\
                    > ![](/f) ![G](/g)\n\n[![](/h)](/i)";
    let mut read = Read::new(markdown, false)?;
    let parts = |read: &Read| {
        let parts = read.tree.elements().map(|element| {
            let part = &element.part;
            let starts = part.task.is_some() || part.starts_quote;
            (element.number, kind(part), part.is_silent, starts)
        });
        parts.collect::<Vec<_>>()
    };
    let before = parts(&read);
    let kinds: Vec<_> = before
        .iter()
        .map(|&(_, kind, is_silent, starts)| (kind, is_silent, starts))
        .collect();
    let image = ("image", true, false);
    let expected = [
        ("text", false, false),
        image,
        ("text", false, true),
        image,
        ("text", false, true),
        image,
        ("image", false, false),
        ("text", false, true),
        image,
        image,
        ("image", false, true),
        ("link", false, false),
    ];
    assert_eq!(kinds, expected);
    read.push("\n\nMore", true);
    assert_eq!(parts(&read)[..before.len()], before);
    Ok(())
}

/// The words of a formula need a space where the text beside them has none.
#[test]
fn a_formula_never_runs_into_the_words_beside_it() -> Result {
    for (markdown, expected) in [
        ("# a\\(x\\)b", "a {x} b"),
        ("# a $x$, b", "a {x}, b"),
        ("# \\(x\\)\\(y\\)", "{x} {y}"),
        ("# ($x$)", "({x})"),
    ] {
        let read = Read::new(markdown, true)?;
        let words: Vec<String> = read.numbers().into_iter().map(|(_, words)| words).collect();
        assert_eq!(words, [expected]);
    }
    Ok(())
}

#[test]
fn the_words_near_a_formula_tell_its_language() -> Result {
    let (english, russian) = (FormulaLanguage::English, FormulaLanguage::Russian);
    let mut platform = Platform::new(None)?;
    for (markdown, expected) in [
        ("$x$", vec![english]),
        ("Пусть $x$", vec![russian]),
        ("$x$\n\nПример выше.", vec![russian, russian]),
        (
            "Пример.\n\n| $x$ |\n| - |\n| y |\n\nThe end",
            vec![russian, russian, russian, english],
        ),
        ("| Сила | $F$ |\n| - | - |", vec![russian]),
        ("Функция `compute_loss(model)` дает $x$", vec![russian]),
        ("The word привет and $x$", vec![english]),
        ("Нехай $x$ є числом", vec![english]),
        ("Първото число $x$", vec![english]),
        ("Объект $x$", vec![russian]),
        ("```\nПример\n```\n\n$x$", vec![english, english]),
    ] {
        let layout = lay_out(markdown, true, None)?;
        let mut tree = AccessibilityTree::new();
        let mut texts = Texts {
            layout: &layout,
            platform: &mut platform,
        };
        let [] = tree.update(&layout, &[], &mut texts, []);
        let mut fragments: Vec<FragmentId> =
            tree.elements().map(|element| element.fragment).collect();
        fragments.dedup();
        let languages: Vec<_> = fragments
            .into_iter()
            .map(|fragment| tree.formula_language(fragment))
            .collect();
        assert_eq!(languages, expected, "{markdown:?}");
    }
    Ok(())
}

#[test]
fn a_reader_steps_through_the_letters_the_words_and_the_paragraphs_of_a_stop() {
    let text: Vec<u16> = "Cafe\u{301}, 👋🏽 no\n\nمرحبا".encode_utf16().collect();
    let length = u32::try_from(text.len()).unwrap_or(0);
    let steps = |unit, is_forward: bool| {
        let mut offset = if is_forward { 0 } else { length };
        let mut found = Vec::new();
        while let Some(range) = text_beside(&text, offset, unit, is_forward, None) {
            offset = if is_forward { range.end } else { range.start };
            found.push((range.start, range.end));
        }
        found
    };
    for (unit, expected) in [
        (TextUnit::Word, vec![(0, 5), (12, 14), (16, 21)]),
        (TextUnit::Paragraph, vec![(0, 14), (16, 21)]),
        (TextUnit::Line, vec![(0, 14), (16, 21)]),
        (TextUnit::Document, vec![(0, 21)]),
    ] {
        assert_eq!(steps(unit, true), expected, "{unit:?}");
        let mut back = steps(unit, false);
        back.reverse();
        assert_eq!(back, expected, "{unit:?}");
    }
    let letters = steps(TextUnit::Character, true);
    assert_eq!(letters[3], (3, 5));
    assert_eq!(letters[6], (7, 11));
    assert_eq!(letters.last(), Some(&(20, 21)));
    let from_the_middle = |is_forward| text_beside(&text, 2, TextUnit::Word, is_forward, None);
    assert_eq!(from_the_middle(true), Some(2..5));
    assert_eq!(from_the_middle(false), Some(0..2));
    let from_inside = |is_forward| text_beside(&text, 4, TextUnit::Word, is_forward, None);
    assert_eq!(from_inside(true), Some(3..5));
    assert_eq!(from_inside(false), Some(0..5));

    let text: Vec<u16> = "One\r\nTwo".encode_utf16().collect();
    let next = |offset| text_beside(&text, offset, TextUnit::Paragraph, true, None);
    assert_eq!(next(0), Some(0..4));
    assert_eq!(next(4), Some(5..8));
}
