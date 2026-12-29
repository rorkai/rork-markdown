//! Selects parts of random documents and checks what the layout crate writes for them.
//!
//! A case is a document and a range of its source that starts and ends at characters that the
//! reader sees. The Markdown of the selection is parsed again, and its blocks have the text of the
//! selected ones, with the same formatting and in the same quotes, lists and table rows. White
//! space at the ends of a block does not count, because the Markdown leaves it out there.
//!
//! The generator writes the Markdown of an ordinary document, whose marks belong together. The
//! parser shows marks that do not as text, and a selection that leaves out the text around them can
//! turn them into formatting. The tests name such cases, with the Markdown that they get.

use std::collections::BTreeSet;
use std::ops::Range;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::{fmt::Write as _, fs};

use rork_markdown_core::{Block, MathDelimiters, Parser, Record, RecordKind, Strings};
use rork_markdown_layout::analysis::grapheme_cluster_ends;
use rork_markdown_layout::content::{DocumentContent, TextElement};
use rork_markdown_layout::excerpt;

use super::random::Random;

/// A document and the part of its source that is selected, in UTF-16 code units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub text: String,
    pub range: Range<u32>,
}

/// The selected characters of a paragraph, a heading, a table cell or another block of text.
struct Shown {
    kind: BlockKind,
    /// The quotes, the list items and the table row around the block, outermost first.
    containers: Vec<Container>,
    characters: Vec<(char, Marks)>,
    /// Whether the selection leaves out some of the text.
    is_cut: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum BlockKind {
    Paragraph,
    Heading { level: u32 },
    Code { language: String },
    Html,
    Math,
    Cell { column: usize },
}

#[derive(Clone, Copy, Debug)]
struct Container {
    kind: ContainerKind,
    /// Where the container starts in the source, which tells it from the others of its kind.
    start: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContainerKind {
    Quote,
    Item {
        /// The number of an item in an ordered list.
        number: Option<u32>,
        /// Whether the box of a task is checked.
        is_checked: Option<bool>,
    },
    Row {
        is_header: bool,
    },
}

/// The formatting of a character.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Marks {
    styles: BTreeSet<Style>,
    /// The address and the title of the link around the character.
    link: Option<(String, String)>,
    /// The address and the title of the image whose alternative text holds the character.
    image: Option<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Style {
    Bold,
    Italic,
    Struck,
    Code,
    Formula,
}

/// Checks a selection and returns what went wrong, including a panic.
pub fn run(selection: &Selection) -> Result<(), String> {
    let _ = super::case::forget_panic();
    match panic::catch_unwind(AssertUnwindSafe(|| check(selection))) {
        Ok(outcome) => outcome,
        Err(_) => Err(super::case::forget_panic().unwrap_or_else(|| "a writer panics".to_owned())),
    }
}

/// Prints a failing case and writes it to the directory that `--output` names.
pub fn report(
    seed: u64,
    number: u64,
    selection: &Selection,
    problem: &str,
    output: Option<&String>,
) -> Result<u8, String> {
    let Range { start, end } = selection.range;
    let mut text = format!(
        "Case {number} of seed {seed} fails on the selection {start}..{end} of the document below, because {}\n{:?}\n",
        super::sentence(problem),
        selection.text
    );
    let _ = write!(
        text,
        "Run make fuzz-excerpts FUZZ_ARGUMENTS=\"--seed {seed} --case {number}\" to run it again."
    );
    if let Some(directory) = output {
        let path = Path::new(directory).join(format!("excerpt-seed-{seed}-case-{number}.txt"));
        fs::create_dir_all(directory)
            .and_then(|()| fs::write(&path, &text))
            .map_err(|error| format!("{} cannot be written: {error}", path.display()))?;
    }
    eprintln!("{text}");
    Ok(1)
}

fn parse(text: &str) -> Parser {
    let mut parser = Parser::with_math(MathDelimiters::ALL);
    let _ = parser.push(text.as_bytes());
    let _ = parser.finish();
    parser
}

fn check(selection: &Selection) -> Result<(), String> {
    let mut parser = parse(&selection.text);
    let range = &selection.range;
    for goes_on in [false, true] {
        let markdown = markdown(&mut parser, range, goes_on);
        let written = shown(&parse(&markdown), &(0..u32::MAX), true);
        let outcome =
            compare(&shown(&parser, range, true), &written, range, goes_on).or_else(|problem| {
                let without_header = shown(&parser, range, false);
                compare(&without_header, &written, range, goes_on).map_err(|_| problem)
            });
        outcome.map_err(|problem| {
            let place = if goes_on { " with an open end" } else { "" };
            format!("{problem}\nThe Markdown{place} is {markdown:?}")
        })?;
    }
    Ok(())
}

/// Writes a selection as the platform does, as Markdown and as HTML, and returns the Markdown.
///
/// `goes_on` tells whether the selection goes on in another document.
fn markdown(parser: &mut Parser, range: &Range<u32>, goes_on: bool) -> String {
    let mut content = DocumentContent::new();
    let _ = content.update(parser);
    let mut selected: Vec<&TextElement> = Vec::new();
    for index in 0..content.part_count() {
        let elements = content
            .part(index)
            .map_or(&[][..], |(_, elements)| elements.elements());
        let is_selected = |element: &TextElement| {
            element
                .records
                .first()
                .is_some_and(|root| touches(root, range))
        };
        let Some(first) = elements.iter().position(|element| is_selected(element)) else {
            continue;
        };
        let root = elements[0].records.first().map(|root| root.kind);
        if first > 0 && matches!(root, Some(RecordKind::Table | RecordKind::Code)) {
            selected.push(&elements[0]);
        }
        let elements = elements[first..].iter().map(|element| &**element);
        selected.extend(elements.take_while(|element| is_selected(element)));
    }
    let _ = excerpt::html(&selected, range, goes_on);
    excerpt::markdown(&selected, range, goes_on)
}

fn touches(record: &Record, range: &Range<u32>) -> bool {
    record.start < range.end && record.end > range.start
}

/// Compares the blocks of a selection with those that its Markdown shows.
///
/// The Markdown leaves out what is around everything that is selected, apart from a list whose
/// marker the range holds. A cell alone is a paragraph, and so is a part of another block alone.
fn compare(
    selected: &[Shown],
    written: &[Shown],
    range: &Range<u32>,
    goes_on: bool,
) -> Result<(), String> {
    let texts = |blocks: &[Shown]| blocks.iter().map(Shown::text).collect::<Vec<_>>();
    if texts(selected) != texts(written) {
        return Err(format!(
            "the Markdown shows {:?} and not {:?}",
            texts(written),
            texts(selected)
        ));
    }
    let depth = |blocks: &[Shown]| blocks.first().map_or(0, |block| block.containers.len());
    let left_out = depth(selected).saturating_sub(depth(written));
    let outer = selected.first().map_or(&[][..], |block| &block.containers);
    if goes_on && left_out > 0 {
        return Err(format!("the Markdown leaves out {:?}", outer[0].kind));
    }
    let item = outer[..left_out].iter().find(|container| {
        matches!(container.kind, ContainerKind::Item { .. }) && range.contains(&container.start)
    });
    if let Some(item) = item {
        return Err(format!("the Markdown leaves out {:?}", item.kind));
    }
    for (before, after) in selected.iter().zip(written) {
        let becomes_paragraph = !goes_on
            && selected.len() == 1
            && after.kind == BlockKind::Paragraph
            && (before.is_cut || matches!(before.kind, BlockKind::Cell { .. }));
        if before.kind != after.kind && !becomes_paragraph {
            return Err(format!(
                "{:?} is in {:?} and not in {:?}",
                after.text(),
                after.kind,
                before.kind
            ));
        }
        let kinds = |block: &Shown, from: usize| -> Vec<ContainerKind> {
            let containers = block.containers.iter().skip(from);
            containers.map(|container| container.kind).collect()
        };
        if kinds(before, left_out) != kinds(after, 0) {
            return Err(format!(
                "{:?} is in {:?} and not in {:?}",
                after.text(),
                kinds(after, 0),
                kinds(before, left_out)
            ));
        }
        for (before, after) in before.characters.iter().zip(&after.characters) {
            if before != after && !before.0.is_whitespace() {
                return Err(format!(
                    "{:?} has {:?} and not {:?}",
                    after.0, after.1, before.1
                ));
            }
        }
    }
    for (before, after) in selected.windows(2).zip(written.windows(2)) {
        if shared(before) != shared(after) + left_out {
            return Err(format!(
                "{:?} and {:?} are not in the same quotes, items and rows as in the document",
                after[0].text(),
                after[1].text()
            ));
        }
    }
    Ok(())
}

/// Returns how many of the outer containers hold both blocks of a pair.
fn shared(pair: &[Shown]) -> usize {
    let containers = pair[0].containers.iter().zip(&pair[1].containers);
    containers
        .take_while(|(above, below)| above.start == below.start)
        .count()
}

impl Shown {
    fn text(&self) -> String {
        let characters = self.characters.iter();
        characters.map(|(character, _)| character).collect()
    }
}

/// Returns the selected blocks of a document that show anything besides white space.
///
/// `shows_headers` tells whether a table has all of its header row, as it does in Markdown unless a
/// single cell is selected.
fn shown(parser: &Parser, range: &Range<u32>, shows_headers: bool) -> Vec<Shown> {
    let source: Vec<u16> = parser.text().encode_utf16().collect();
    let document = parser.document();
    let mut blocks = Vec::new();
    for block in &document.blocks {
        let reader = Reader {
            block,
            strings: &document.strings,
            source: &source,
            range: range.clone(),
            shows_headers,
        };
        reader.read_block(0, &mut Vec::new(), &mut blocks);
    }
    blocks.retain(|block| !block.characters.is_empty());
    blocks
}

/// Reads what a selection holds of one block at the top of a document.
///
/// An index names a record of the block.
#[derive(Clone)]
struct Reader<'a> {
    block: &'a Block,
    strings: &'a Strings,
    source: &'a [u16],
    range: Range<u32>,
    shows_headers: bool,
}

impl<'a> Reader<'a> {
    fn record(&self, index: usize) -> &'a Record {
        &self.block.records[index]
    }

    fn children(&self, index: usize) -> impl Iterator<Item = usize> + use<'a> {
        let records = &self.block.records;
        let end = index + records[index].size as usize;
        let mut next = index + 1;
        std::iter::from_fn(move || {
            let child = next;
            next += records.get(child)?.size as usize;
            (child < end).then_some(child)
        })
    }

    /// Returns a reader that sees all of a record.
    fn whole(&self, index: usize) -> Self {
        let record = self.record(index);
        Self {
            range: record.start..record.end,
            ..self.clone()
        }
    }

    fn string(&self, id: u32) -> String {
        self.strings.get(id).unwrap_or("").to_owned()
    }

    fn read_block(&self, index: usize, containers: &mut Vec<Container>, shown: &mut Vec<Shown>) {
        let record = self.record(index);
        if !touches(record, &self.range) {
            return;
        }
        let kind = match record.kind {
            RecordKind::Quote => {
                containers.push(Container {
                    kind: ContainerKind::Quote,
                    start: record.start,
                });
                for child in self.children(index) {
                    self.read_block(child, containers, shown);
                }
                containers.pop();
                return;
            }
            RecordKind::List => {
                for (position, item) in (0..).zip(self.children(index)) {
                    let number = (record.flags & 1 != 0).then(|| record.values[0] + position);
                    self.read_item(item, number, containers, shown);
                }
                return;
            }
            RecordKind::Table => {
                for (position, row) in self.children(index).enumerate() {
                    self.read_row(row, position == 0, containers, shown);
                }
                return;
            }
            RecordKind::Heading => BlockKind::Heading {
                level: record.values[0],
            },
            RecordKind::Code => BlockKind::Code {
                language: self.string(record.values[0]),
            },
            RecordKind::Html => BlockKind::Html,
            RecordKind::Math => BlockKind::Math,
            _ => BlockKind::Paragraph,
        };
        self.read_text(index, kind, containers, shown);
    }

    /// Reads an item. The box of a task counts if its marker or its text is selected.
    fn read_item(
        &self,
        item: usize,
        number: Option<u32>,
        containers: &mut Vec<Container>,
        shown: &mut Vec<Shown>,
    ) {
        let record = self.record(item);
        let mut held = self
            .children(item)
            .filter(|child| touches(self.record(*child), &self.range));
        let shows_box = self.range.start <= record.start
            || held
                .next()
                .is_some_and(|first| self.record(first).kind == RecordKind::Paragraph);
        let is_checked = (record.flags & 1 != 0 && shows_box).then_some(record.flags & 2 != 0);
        containers.push(Container {
            kind: ContainerKind::Item { number, is_checked },
            start: record.start,
        });
        for child in self.children(item) {
            self.read_block(child, containers, shown);
        }
        containers.pop();
    }

    fn read_row(
        &self,
        row: usize,
        is_header: bool,
        containers: &mut Vec<Container>,
        shown: &mut Vec<Shown>,
    ) {
        let whole = self.whole(row);
        let reader = if is_header && self.shows_headers {
            &whole
        } else {
            self
        };
        containers.push(Container {
            kind: ContainerKind::Row { is_header },
            start: self.record(row).start,
        });
        for (column, cell) in self.children(row).enumerate() {
            reader.read_text(cell, BlockKind::Cell { column }, containers, shown);
        }
        containers.pop();
    }

    /// Reads a block that holds text and no other blocks.
    fn read_text(
        &self,
        index: usize,
        kind: BlockKind,
        containers: &[Container],
        shown: &mut Vec<Shown>,
    ) {
        let styles = match kind {
            BlockKind::Code { .. } => BTreeSet::from([Style::Code]),
            BlockKind::Math => BTreeSet::from([Style::Formula]),
            _ => BTreeSet::new(),
        };
        let marks = Marks {
            styles,
            ..Marks::default()
        };
        let read = |reader: &Self| {
            let mut characters = Vec::new();
            reader.read_inlines(index, &marks, &mut characters);
            if characters.last().is_some_and(|(last, _)| *last == '\n') {
                characters.pop();
            }
            characters
        };
        let whole = read(&self.whole(index));
        let length = whole.len();
        let characters = if kind == BlockKind::Math {
            whole
        } else {
            read(self)
        };
        shown.push(Shown {
            is_cut: characters.len() < length || self.range.start > self.first_start(index),
            characters: joining_spaces(characters, matches!(kind, BlockKind::Code { .. })),
            kind,
            containers: containers.to_vec(),
        });
    }

    /// Returns where the first text, image or formula of a block starts.
    fn first_start(&self, index: usize) -> u32 {
        let record = self.record(index);
        match self.children(index).next() {
            Some(first) if !matches!(record.kind, RecordKind::Image | RecordKind::InlineMath) => {
                self.first_start(first)
            }
            _ => record.start,
        }
    }

    fn read_inlines(&self, parent: usize, marks: &Marks, characters: &mut Vec<(char, Marks)>) {
        for index in self.children(parent) {
            let record = self.record(index);
            if !touches(record, &self.range) {
                continue;
            }
            let mut inner = marks.clone();
            inner.styles.extend(match record.kind {
                RecordKind::Strong => Some(Style::Bold),
                RecordKind::Emphasis => Some(Style::Italic),
                RecordKind::Strikethrough => Some(Style::Struck),
                RecordKind::CodeSpan => Some(Style::Code),
                RecordKind::InlineMath => Some(Style::Formula),
                _ => None,
            });
            match record.kind {
                RecordKind::Text | RecordKind::Replaced => {
                    let text = self.segment(record);
                    let seen = text.chars().filter(|character| is_seen(*character));
                    characters.extend(seen.map(|character| (character, inner.clone())));
                    continue;
                }
                RecordKind::InlineHtml if self.is_break(record) => {
                    characters.push(('\n', inner));
                    continue;
                }
                RecordKind::Link => inner.link = Some(self.target(record)),
                RecordKind::Image => inner.image = Some(self.target(record)),
                _ => {}
            }
            if matches!(record.kind, RecordKind::InlineMath | RecordKind::Image) {
                self.whole(index).read_inlines(index, &inner, characters);
            } else {
                self.read_inlines(index, &inner, characters);
            }
        }
    }

    /// Returns the address and the title of a link or an image.
    fn target(&self, record: &Record) -> (String, String) {
        (self.string(record.values[0]), self.string(record.values[1]))
    }

    /// Returns the selected part of a segment, or all of one that shows something else than its
    /// source.
    fn segment(&self, record: &Record) -> String {
        if record.kind == RecordKind::Replaced {
            return self.string(record.values[0]);
        }
        let start = record.start.max(self.range.start);
        let end = record.end.min(self.range.end);
        String::from_utf16_lossy(&self.source[start as usize..end as usize])
    }

    /// Returns whether a tag is a line break, as in the cells of the generated tables.
    fn is_break(&self, record: &Record) -> bool {
        let tag = &self.source[record.start as usize..record.end as usize];
        String::from_utf16_lossy(tag) == "<br>"
    }

    /// Returns the source of each character that a reader can select in the block, in the ranges
    /// that the platform gives them.
    ///
    /// An image, a formula, a list marker and a character that its source names, such as `&amp;`,
    /// each count as one character at the start of their source.
    fn places(&self) -> Vec<Range<u32>> {
        let mut places = Vec::new();
        let mut index = 0;
        while let Some(record) = self.block.records.get(index) {
            let is_unit = match record.kind {
                RecordKind::InlineMath | RecordKind::Math | RecordKind::Image => true,
                RecordKind::InlineHtml => self.is_break(record),
                _ => false,
            };
            if record.kind == RecordKind::Text {
                let mut start = record.start;
                let text = &self.source[record.start as usize..record.end as usize];
                let text = String::from_utf16_lossy(text);
                let mut cluster = 0;
                for end in grapheme_cluster_ends(&text) {
                    let units = text[cluster..end].encode_utf16().count();
                    let next = start + u32::try_from(units).unwrap_or(0);
                    places.push(start..next);
                    (start, cluster) = (next, end);
                }
            } else if is_unit || matches!(record.kind, RecordKind::Replaced | RecordKind::Item) {
                let start = record.start + u32::from(record.kind == RecordKind::Image);
                places.push(start..start + 1);
            }
            index += if is_unit { record.size as usize } else { 1 };
        }
        places
    }
}

/// Returns whether a character counts, which the marks that keep a word or a formula together do
/// not.
fn is_seen(character: char) -> bool {
    !matches!(character, '\u{200B}' | '\u{2066}' | '\u{2069}')
}

/// Returns the characters of a block without the white space at its ends.
///
/// White space between words becomes one space or one line feed, unless `is_code` is set, because
/// only code shows it as it is.
fn joining_spaces(characters: Vec<(char, Marks)>, is_code: bool) -> Vec<(char, Marks)> {
    let mut text: Vec<(char, Marks)> = Vec::new();
    for (character, marks) in characters {
        let is_space = character.is_whitespace();
        match text.last_mut() {
            None if is_space => {}
            Some((last, _)) if is_space && !is_code && last.is_whitespace() => {
                if character == '\n' {
                    *last = '\n';
                }
            }
            _ if is_space && !is_code && character != '\n' => text.push((' ', marks)),
            _ => text.push((character, marks)),
        }
    }
    while text.last().is_some_and(|(last, _)| last.is_whitespace()) {
        text.pop();
    }
    text
}

const WORDS: [&str; 33] = [
    "word",
    "alpha",
    "beta",
    "a",
    "I",
    "É",
    "e\u{301}",
    "日本語",
    "👩\u{200D}🚀",
    "❤\u{FE0F}",
    "1.",
    "2)",
    "14",
    "#",
    "-",
    "+",
    "=",
    ">",
    "snake_case_name",
    "2 * 3",
    "a_b",
    "~5",
    "it's",
    "\"so\"",
    "C++",
    "x < y",
    "R&D",
    "[1]",
    "(see",
    "that)",
    "&amp;",
    "&copy;",
    "\\*",
];

const FORMULAS: [&str; 5] = [
    "$x^2$",
    "\\(a + b\\)",
    "$\\frac{1}{2}$",
    "$a_1 < b$",
    "\\(\\alpha\\)",
];

/// Builds a document of ordinary blocks and selects a part of it.
pub fn selection(random: &mut Random) -> Selection {
    let text = blocks(random, 0);
    let places = places(&text);
    let first = random.below(places.len());
    let length = match random.below(4) {
        0 => 1,
        1 => random.between(1, 8),
        2 => random.between(1, 40),
        _ => 1 + random.below(places.len()),
    };
    let last = (first + length).min(places.len()).saturating_sub(1);
    let start = places.get(first).map_or(0, |place| place.start);
    let end = places.get(last).map_or(0, |place| place.end);
    Selection {
        text,
        range: start..end,
    }
}

/// Returns the source of each character that a reader can select in a document.
fn places(text: &str) -> Vec<Range<u32>> {
    let parser = parse(text);
    let source: Vec<u16> = parser.text().encode_utf16().collect();
    let document = parser.document();
    let readers = document.blocks.iter().map(|block| Reader {
        block,
        strings: &document.strings,
        source: &source,
        range: 0..u32::MAX,
        shows_headers: true,
    });
    readers.flat_map(|reader| reader.places()).collect()
}

fn blocks(random: &mut Random, depth: usize) -> String {
    let count = random.between(1, if depth == 0 { 5 } else { 3 });
    let blocks: Vec<String> = (0..count).map(|_| block(random, depth)).collect();
    blocks.join("\n\n")
}

fn block(random: &mut Random, depth: usize) -> String {
    match random.below(if depth < 3 { 14 } else { 8 }) {
        0..=4 => paragraph(random, true),
        5 => format!(
            "{} {}",
            "#".repeat(random.between(1, 6)),
            paragraph(random, false)
        ),
        6 => {
            let lines = ["let a = 1", "  b", "", "`c` ```", "\td * e", "日本 # f"];
            let lines: Vec<&str> = (0..random.between(1, 4))
                .map(|_| *random.pick(&lines))
                .collect();
            let language = random.pick(&["", "rust"]);
            format!("````{language}\n{}\n````", lines.join("\n"))
        }
        7 => format!("$$\n{}\n$$", random.pick(&["x^2", "a\n+ b", "\\sum_i i"])),
        8..=9 => indented(&blocks(random, depth + 1), "> ", "> "),
        10..=12 => list(random, depth, false),
        _ => table(random),
    }
}

/// Puts `first` before the first line of some text and `others` before each other one.
fn indented(text: &str, first: &str, others: &str) -> String {
    let lines = text.split('\n').enumerate().map(|(number, line)| {
        let start = if number == 0 { first } else { others };
        format!("{start}{line}").trim_end().to_owned()
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Builds a list, whose items hold another block now and then.
///
/// Only a nested list stands directly below the text of its item, and that text starts with a word.
/// Another block could become a part of the text, and a text such as `1.` would be a list itself.
/// A numbered list below text starts with 1, because Markdown reads it as text otherwise.
fn list(random: &mut Random, depth: usize, is_below_text: bool) -> String {
    let marker = random.below(4);
    let start = if is_below_text {
        1
    } else {
        random.between(1, 12)
    };
    let is_loose = random.one_in(3);
    let mut items = Vec::new();
    for position in 0..random.between(1, 4) {
        let marker = match marker {
            0 => format!("{}. ", start + position),
            1 => format!("{}) ", start + position),
            2 => "- [x] ".to_owned(),
            _ => "- ".to_owned(),
        };
        let mut content = paragraph(random, false);
        if random.one_in(3) {
            content = if is_loose {
                format!("{content}\n\n{}", block(random, depth + 1))
            } else {
                format!("word {content}\n{}", list(random, 3, true))
            };
        }
        let width = marker.trim_end_matches("[x] ").len();
        items.push(indented(&content, &marker, &" ".repeat(width)));
    }
    items.join(if is_loose { "\n\n" } else { "\n" })
}

fn table(random: &mut Random) -> String {
    let columns = random.between(1, 3);
    let mut rows = Vec::new();
    for row in 0..random.between(2, 5) {
        let cells: Vec<String> = (0..columns).map(|_| cell(random)).collect();
        rows.push(format!("| {} |", cells.join(" | ")));
        if row == 0 {
            let marks: Vec<&str> = (0..columns)
                .map(|_| *random.pick(&["---", ":--", ":-:", "--:"]))
                .collect();
            rows.push(format!("| {} |", marks.join(" | ")));
        }
    }
    rows.join("\n")
}

fn cell(random: &mut Random) -> String {
    match random.below(7) {
        0 => String::new(),
        1 => format!("{}<br>{}", paragraph(random, false), random.pick(&WORDS)),
        2 => "`a\\|b`".to_owned(),
        3 => format!(
            "**a<br>{}** {}",
            random.pick(&WORDS),
            paragraph(random, false)
        ),
        _ => paragraph(random, false),
    }
}

/// Builds the text of a paragraph, with line breaks if `breaks` is set.
///
/// White space follows an element, because an emphasis mark between two words could open or close
/// an emphasis with marks that belong to others.
fn paragraph(random: &mut Random, breaks: bool) -> String {
    let mut text = String::new();
    for number in 0..random.between(1, 6) {
        if number > 0 {
            text.push_str(match random.below(12) {
                0 if breaks => "\n",
                1 if breaks => "\\\n",
                2 if !text.ends_with(['*', '~', '`', '$']) => "",
                3 => ", ",
                _ => " ",
            });
        }
        text.push_str(&inline(random, &[]));
    }
    text
}

/// An element whose text holds other elements.
#[derive(Clone, Copy, PartialEq)]
enum Element {
    Strong,
    Emphasis,
    Strikethrough,
    Link,
}

/// Builds an element or a few words inside the elements of `outer`, and none of them again.
fn inline(random: &mut Random, outer: &[Element]) -> String {
    let inside = |element| [outer, &[element]].concat();
    match random.below(20) {
        0..=1 if !outer.contains(&Element::Strong) => {
            let outer = inside(Element::Strong);
            format!("**{} {}**", words(random, &outer), inline(random, &outer))
        }
        2..=3 if !outer.contains(&Element::Emphasis) => {
            let outer = inside(Element::Emphasis);
            format!("*{} {}*", words(random, &outer), inline(random, &outer))
        }
        4 if !outer.contains(&Element::Strikethrough) => {
            let outer = inside(Element::Strikethrough);
            format!("~~{}~~", inline(random, &outer))
        }
        5..=6 => (*random.pick(&["`code`", "`` a`b ``", "`a  b`", "`*c*`"])).to_owned(),
        7..=8 if !outer.contains(&Element::Link) => {
            let outer = inside(Element::Link);
            let text = format!("{} {}", words(random, &outer), inline(random, &outer));
            let address = random.pick(&["", "a_b", "(c)", "?q=1&r=2 \"T\""]);
            format!("[{text}](https://example.com/{address})")
        }
        9 => format!("![{}](/a.png)", words(random, &[Element::Link])),
        10 if !outer.contains(&Element::Link) => "<https://example.com/a_b>".to_owned(),
        11..=12 => (*random.pick(&FORMULAS)).to_owned(),
        _ => words(random, outer),
    }
}

/// Builds a few words. A link has none with a bracket, and struck, bold or italic text none with a
/// tilde, because a selection can part such a mark from the one that it belongs to.
fn words(random: &mut Random, outer: &[Element]) -> String {
    let is_in_link = outer.contains(&Element::Link);
    let is_in_style = outer.iter().any(|element| *element != Element::Link);
    let words: Vec<&str> = (0..random.between(1, 3))
        .map(|_| match *random.pick(&WORDS) {
            "[1]" if is_in_link => "word",
            "~5" if is_in_style => "word",
            word => word,
        })
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::super::random::Random;
    use super::{Selection, markdown, parse, run, selection};

    /// Selects the first occurrence of some text in a document.
    fn select(text: &str, selected: &str) -> Selection {
        let offset = |text: &str| u32::try_from(text.encode_utf16().count()).unwrap();
        let start = offset(&text[..text.find(selected).unwrap()]);
        Selection {
            text: text.to_owned(),
            range: start..start + offset(selected),
        }
    }

    fn written(selection: &Selection) -> String {
        markdown(&mut parse(&selection.text), &selection.range, false)
    }

    #[test]
    fn generated_selections_pass() {
        for number in 0..200 {
            let selection = selection(&mut Random::for_case(1, number));
            if let Err(problem) = run(&selection) {
                panic!("Case {number} fails on {selection:?}, because {problem}");
            }
        }
    }

    #[test]
    fn marks_beside_the_ends_of_a_selection_keep_their_meaning() {
        let cases = [
            ("```\na\n\nb\n```", "\n\n", ""),
            ("*a *b* c*", "*b* c", "*b c*"),
            (
                "**Try **Swift**_UI_ now**",
                "**Try **Swift**_UI_ now**",
                "**Try **Swift**_UI_ now**",
            ),
            (
                "**Try **Swift**_UI_ now**",
                "Swift**_UI_ now",
                "****Swift**_UI_ now**",
            ),
            ("[two words](/a)", " ", ""),
            ("**one * two**", " * two", "**\\* two**"),
            ("**&copy; * two**", " * two", "**\\* two**"),
            (
                "- [ ] ~~~5~~\n- b",
                "- [ ] ~~~5~~\n- b",
                "- [ ] \\~\\~\\~5~~\n- b",
            ),
            ("- one\n  - > 1. b", "- one\n  - > 1", "- one"),
            ("See (*\\\nthis*)", "See (*\\\nthis*)", "See (*\\\nthis*)"),
            ("See (*\\\nthis*)", "*\\\nthis*", "*this*"),
            (
                "See [\\\nthis](/a) now",
                "See [\\\nthis](/a) now",
                "See [\\\nthis](/a) now",
            ),
            (
                "> See (*\\\n> this*)",
                "See (*\\\n> this*)",
                "See (*\\\nthis*)",
            ),
            ("See *\\\n[ this](/a)*", "See *\\\n[ ", "See"),
            ("Go `\nrun it` now", "Go `\nrun", "Go `run`"),
        ];
        for (text, selected, expected) in cases {
            let selection = select(text, selected);
            assert_eq!(written(&selection), expected, "{text:?}");
            assert_eq!(run(&selection), Ok(()), "{text:?}");
        }
    }

    /// Three equal `-` or `*` bullets on one line, or one beside a thematic break of the same mark,
    /// are a break and not a list.
    #[test]
    fn bullets_that_would_be_a_thematic_break_stay_a_list() {
        let cases = [
            (
                "- Monday\n  - Morning\n\n    -\n\n    Call Anna\n- Tuesday",
                "-\n\n    Call Anna\n- Tuesday",
                "- -\n    -\n\n    Call Anna\n- Tuesday",
            ),
            (
                "1. Monday\n   * Morning\n\n     * *\n         *\n\n     Call Anna\n2. Tuesday",
                "* *\n         *\n\n     Call Anna\n2. Tuesday",
                "1. * *\n       *\n         *\n\n     Call Anna\n2. Tuesday",
            ),
            (
                "-\n  ---\n  Monday\n- Tuesday",
                "-\n  ---\n  Monday\n- Tuesday",
                "- ___\n  Monday\n- Tuesday",
            ),
            ("- ***\n- Tuesday", "- ***\n- Tuesday", "- ***\n- Tuesday"),
        ];
        for (text, selected, expected) in cases {
            let selection = select(text, selected);
            assert_eq!(written(&selection), expected, "{text:?}");
            assert_eq!(run(&selection), Ok(()), "{text:?}");
        }
    }

    /// Each selection starts or ends beside marks that the document shows as text. The Markdown of
    /// the part turns them into formatting, and a change that solves a case moves it to the test
    /// above.
    #[test]
    fn the_known_exceptions_show_something_else() {
        let cases = [
            (
                "brackets that become the box of a task",
                ("- Mark [x] here\n- b", "[x] here\n- b"),
                "- [x] here\n- b",
            ),
            (
                "a task that starts with a table and loses its box",
                (
                    "- [x]\n  | a |\n  | --- |\n- b",
                    "- [x]\n  | a |\n  | --- |\n- b",
                ),
                "- | a |\n  | --- |\n- b",
            ),
            (
                "a bracket in bold text that hides the link around it",
                ("[a **[b] c**](https://example.com/)", "a **[b"),
                "[a **[b**](https://example.com/)",
            ),
            (
                "a tag that starts a block",
                ("Use <div> here", "<div> here"),
                "<div> here",
            ),
            (
                "dollar signs in a cell that become a formula",
                ("| a |\n| --- |\n| $$x$$ |", "$$x$$"),
                "$$x$$",
            ),
            (
                "a formula beside a letter without the marks between them",
                ("*a $x$*b* c*", "$x$*b"),
                "*$x$b*",
            ),
            (
                "a line break of a cell at the end of bold text",
                ("| **a<br>** b |\n| --- |", "**a<br>** b"),
                "**a** b",
            ),
            (
                "an address that becomes a link without the letter before it",
                ("xhttps://example.com", "https://example.com"),
                "https://example.com",
            ),
            (
                "a tilde at the end of bold text that starts inside a word",
                ("un**~5 b**", "un**~"),
                "un**\\~**",
            ),
            (
                "a tilde that hides the struck text around it",
                ("**~~a ~5 [1]~~**", "a ~5 [1"),
                "**~~a ~5 [1~~**",
            ),
            (
                "a star without an emphasis that closes the bold text around it",
                ("**so *it's a*****b c**", "**so *it's"),
                "**so *it's**",
            ),
        ];
        for (name, (text, selected), expected) in cases {
            let selection = select(text, selected);
            assert_eq!(written(&selection), expected, "{name}");
            assert!(run(&selection).is_err(), "{name}");
        }
    }
}
