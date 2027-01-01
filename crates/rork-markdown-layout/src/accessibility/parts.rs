//! Cuts the text of an element into the parts that a screen reader reads one by one.

use std::ops::Range;

use super::marks::{Mark, MarkKind, images_in, marks};
use crate::block_text::{Attachment, BlockText, TextMarkerKind};
use crate::content::{PartContent, TextElement};
use crate::excerpt::SelectedText;

/// What a part of a text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccessibilityKind {
    /// Text, whose formulas are parts of their own unless it is a heading.
    Text,
    /// A formula.
    Formula,
    /// A link, whose words are also in the text around it.
    Link {
        /// The index of the address among the [strings](TextElement::string) of the element.
        destination: u32,
    },
    /// An image outside of links, whose alternative text is also in the text around it.
    Image,
    /// A cell of a table with all of its text.
    Cell {
        /// The index of the cell in its row.
        column: u32,
        /// The index of the address of the link that is the whole text of the cell.
        destination: Option<u32>,
        /// Whether the cell holds nothing but an image outside of links.
        is_image: bool,
    },
    /// The name of the language in the row above some code.
    CodeLanguage,
    /// The button in that row, which copies the code.
    CopyButton,
    /// A block of code that a view of the app shows, with all of its code.
    CodeView,
}

/// The task that a list item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AccessibilityTask {
    /// The offset in UTF-16 code units of the source where the marker of the task starts, such as
    /// `[ ]`.
    pub marker_start: u32,
    /// Whether the task is done.
    pub is_checked: bool,
}

/// A part of the text of an element at which a screen reader stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibilityPart {
    /// What the part is.
    pub kind: AccessibilityKind,
    /// The offsets of the text that the part reads, which are equal for a task or a quote without
    /// text, for a part of the row above some code and for a view of the app.
    pub range: Range<u32>,
    /// The offsets of what a copy of the part takes, which are equal for a task or a quote without
    /// text, or `None` for a link, an image, the marker beside a card, the row above some code and a
    /// view of the app.
    ///
    /// The parts around a formula are pieces of a sentence, so a copy takes the whole heading or all
    /// text of the item, the quote or the paragraph.
    pub copied: Option<Range<u32>>,
    /// The level of the heading that the part is, from 1 to 6, or `None` for any other part.
    pub heading_level: Option<u32>,
    /// The index in the block of the record of the innermost list item around the part, or `None`
    /// outside of lists and in a table.
    pub item: Option<u32>,
    /// Whether the part is the first one of that item.
    ///
    /// An item that begins with a list has no such part, because the first item of the inner list
    /// starts there.
    pub starts_item: bool,
    /// The task that the part starts, or `None` for any other part.
    pub task: Option<AccessibilityTask>,
    /// Whether the part starts a quote.
    pub starts_quote: bool,
    /// Whether a screen reader leaves the part out, because it has nothing to say there.
    ///
    /// That is an image outside of links without an alternative text. A keyboard still reaches it,
    /// because a tap on the picture can do something.
    pub is_silent: bool,
}

/// Returns the parts of the text of an element, in the order in which a screen reader reads them.
///
/// A heading is one part, and so is a formula outside of headings. The text of a list item, a quote
/// or a paragraph is one part up to the next of these. A link and an image follow the part that holds
/// the end of their text. An image without an alternative text is
/// [silent](AccessibilityPart::is_silent) and starts nothing. A link with words is always in such a
/// part, also when the text has no other words. In an item or a quote with nothing but images, the
/// first image or the link around it starts the item or the quote itself. A task that starts with a
/// silent image has an empty part of text for its box before that image. In a table, each cell is a
/// part, and a cell that is nothing but a link or an image has no other part for that.
///
/// In a text with formulas or images, a run of only spaces, bullets and the punctuation of a
/// sentence is no part, because a screen reader says nothing of use there. The markers beside a card
/// are a part only with a number or a task.
///
/// `has_code_row` tells whether the element starts a code block that shows a row above its code. The
/// name of the language, if the block has one, and the button are then the first parts.
#[must_use]
pub fn parts(
    element: &TextElement,
    text: &BlockText,
    has_code_row: bool,
) -> Vec<AccessibilityPart> {
    if !text.cells.is_empty() {
        return cells(&SelectedText::whole(element, text));
    }
    let is_marker = element.content == PartContent::Marker;
    if is_marker && !is_marker_read(text) {
        return Vec::new();
    }
    let mut cutter = Cutter {
        whole: SelectedText::whole(element, text),
        is_plain: text.formulas.is_empty() && text.attachments.is_empty(),
        parts: Vec::new(),
        waiting: Vec::new(),
        item: None,
        end: 0,
        paragraph: (0, 0),
    };
    let mut marks = marks(text, &(0..length(text))).into_iter().peekable();
    let mut row = Vec::new();
    if has_code_row {
        if element.code_language().is_some() {
            row.push(AccessibilityKind::CodeLanguage);
        }
        row.push(AccessibilityKind::CopyButton);
    }
    for section in sections(element, text) {
        let first = cutter.parts.len();
        cutter.start(&section);
        for kind in row.drain(..) {
            cutter.add(kind, section.range.start..section.range.start);
        }
        let mut task = None;
        while let Some(mark) = marks.next_if(|mark| mark.range.start < section.range.end) {
            if let MarkKind::TaskBox {
                source_start,
                is_checked,
            } = mark.kind
            {
                task = Some(AccessibilityTask {
                    marker_start: source_start,
                    is_checked,
                });
            }
            cutter.add_mark(mark);
        }
        cutter.end(section.range.end);
        let mut silent = cutter.parts[first..].iter().map(|part| part.is_silent);
        let starts_silent = silent.next().unwrap_or(true);
        if starts_silent && (task.is_some() || section.starts_quote && silent.all(|part| part)) {
            let start = section.range.start;
            let mut part = part(AccessibilityKind::Text, start..start, section.item);
            part.copied = Some(start..start);
            cutter.parts.insert(first, part);
        }
        let mut parts = cutter.parts[first..].iter_mut();
        if let Some(part) = parts.find(|part| !part.is_silent) {
            part.starts_item = section.starts_item;
            part.starts_quote = section.starts_quote;
            part.task = task;
        }
    }
    let mut parts = cutter.parts;
    if is_marker {
        for part in &mut parts {
            part.copied = None;
        }
    }
    parts
}

/// Returns the only part of a block of code that a view of the app shows.
///
/// `element` is the first one of the block, and `text` its text.
pub(super) fn code_view(element: &TextElement, text: &BlockText) -> AccessibilityPart {
    let section = &sections(element, text)[0];
    AccessibilityPart {
        starts_item: section.starts_item,
        starts_quote: section.starts_quote,
        ..part(AccessibilityKind::CodeView, 0..0, section.item)
    }
}

/// Returns whether the markers beside a card say more than that a list goes on.
fn is_marker_read(text: &BlockText) -> bool {
    let is_task = |kind: &TextMarkerKind| matches!(kind, TextMarkerKind::TaskBox { .. });
    text.markers.iter().any(|marker| is_task(&marker.kind))
        || characters(&text.text).any(char::is_numeric)
}

/// Text between two places where a list item or a quote starts or ends.
struct Section {
    range: Range<u32>,
    item: Option<u32>,
    starts_item: bool,
    starts_quote: bool,
}

/// Returns the sections of a text in their order, which cover all of it.
fn sections(element: &TextElement, text: &BlockText) -> Vec<Section> {
    let items = &text.list_item_starts;
    let mut starts = vec![0];
    let mut quote_starts = Vec::new();
    starts.extend(items.iter().map(|item| item.offset));
    for quote in &text.quoted_text {
        starts.extend([quote.range.start, quote.range.end]);
        if quote.is_start {
            quote_starts.push(quote.range.start);
        }
    }
    starts.sort_unstable();
    starts.dedup();
    quote_starts.sort_unstable();
    let mut sections = Vec::with_capacity(starts.len());
    let mut item = None;
    let mut next = 0;
    for (index, &start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied();
        let mut starts_item = false;
        if let Some(found) = items.get(next).filter(|item| item.offset == start) {
            item = found.item.map(|item| element.index_in_block(item));
            starts_item = found.level.is_some();
            next += 1;
        }
        sections.push(Section {
            range: start..end.unwrap_or_else(|| length(text)).max(start),
            item,
            starts_item,
            starts_quote: quote_starts.binary_search(&start).is_ok(),
        });
    }
    sections
}

/// Collects the parts of a text from its start to its end.
struct Cutter<'a> {
    whole: SelectedText<'a>,
    /// Whether the text has neither formulas nor images.
    is_plain: bool,
    parts: Vec<AccessibilityPart>,
    /// The links and the images that come after the part that holds the end of their text.
    waiting: Vec<AccessibilityPart>,
    /// The item around the section.
    item: Option<u32>,
    /// Where the text starts that no part has yet.
    end: u32,
    /// Where the paragraph starts that a copy takes whole, and the index of its first part.
    paragraph: (u32, usize),
}

impl Cutter<'_> {
    fn start(&mut self, section: &Section) {
        self.item = section.item;
        self.end = section.range.start;
        self.paragraph = (self.end, self.parts.len());
    }

    fn add_mark(&mut self, mark: Mark) {
        let range = mark.range;
        match mark.kind {
            MarkKind::Heading { level } => {
                self.add_text(range.start);
                self.end_paragraph(range.start);
                let spoken = self.spoken_range(&range);
                let spoken = spoken.or_else(|| self.has_words(&range).then(|| range.clone()));
                if let Some(spoken) = spoken {
                    let part = self.add(AccessibilityKind::Text, spoken);
                    part.copied = Some(range.clone());
                    part.heading_level = Some(level);
                }
                self.end = range.end;
                self.paragraph = (range.end, self.parts.len());
            }
            MarkKind::Formula(_) if range.start >= self.end => {
                self.add_text(range.start);
                self.end = range.end;
                self.add(AccessibilityKind::Formula, range);
            }
            MarkKind::Link { destination } => {
                let kind = AccessibilityKind::Link { destination };
                self.waiting.push(part(kind, range, self.item));
            }
            MarkKind::Image(index) => {
                let is_in = |part: &AccessibilityPart| part.range.end > range.start;
                let image = &self.whole.text.attachments[index];
                if !self.waiting.last().is_some_and(is_in) {
                    let mut part = part(AccessibilityKind::Image, range, self.item);
                    part.is_silent = !is_image_read(&self.whole, image);
                    self.waiting.push(part);
                }
            }
            MarkKind::Formula(_) | MarkKind::Bullet | MarkKind::TaskBox { .. } => {}
        }
    }

    /// Ends the section at an offset.
    fn end(&mut self, end: u32) {
        self.add_text(end);
        self.end_paragraph(end);
        self.parts.append(&mut self.waiting);
    }

    /// Adds a part after the links and the images whose text ends before it.
    fn add(&mut self, kind: AccessibilityKind, range: Range<u32>) -> &mut AccessibilityPart {
        let count = self
            .waiting
            .partition_point(|part| part.range.end <= range.start);
        self.parts.extend(self.waiting.drain(..count));
        self.parts.push(part(kind, range, self.item));
        let last = self.parts.len() - 1;
        &mut self.parts[last]
    }

    /// Adds the text up to an offset that no part has yet, unless a screen reader would say nothing
    /// for it.
    fn add_text(&mut self, end: u32) {
        if let Some(range) = self.spoken_range(&(self.end..end.max(self.end))) {
            self.add(AccessibilityKind::Text, range);
        }
    }

    /// Lets a copy of the latest parts take the text from the start of their paragraph to an offset.
    fn end_paragraph(&mut self, end: u32) {
        let (start, first) = self.paragraph;
        let copied = trimmed(self.whole.text, &(start..end.max(start)), is_line_end);
        for part in &mut self.parts[first..] {
            if matches!(
                part.kind,
                AccessibilityKind::Text | AccessibilityKind::Formula
            ) {
                part.copied = Some(copied.clone());
            }
        }
    }

    /// Returns a range without the spaces at its ends, or `None` when a screen reader would say
    /// nothing for its text.
    fn spoken_range(&self, range: &Range<u32>) -> Option<Range<u32>> {
        let mut characters = characters(slice(self.whole.text, range));
        characters
            .any(|character| !is_space(character) && (self.is_plain || !is_silent(character)))
            .then(|| trimmed(self.whole.text, range, is_space))
    }

    /// Returns whether a heading has anything to read, which can be a single question mark.
    fn has_words(&self, range: &Range<u32>) -> bool {
        let text = self.whole.text;
        let mut images = text.attachments[images_in(text, range)].iter();
        characters(slice(text, range))
            .any(|character| !is_space(character) && character != '\u{FFFC}')
            || images.any(|image| is_image_read(&self.whole, image))
    }
}

/// Returns whether a screen reader has something to say for an image.
fn is_image_read(whole: &SelectedText<'_>, image: &Attachment) -> bool {
    characters(&whole.alternative_text(image)).any(|character| !is_space(character))
}

fn part(kind: AccessibilityKind, range: Range<u32>, item: Option<u32>) -> AccessibilityPart {
    AccessibilityPart {
        kind,
        range,
        copied: None,
        heading_level: None,
        item,
        starts_item: false,
        task: None,
        starts_quote: false,
        is_silent: false,
    }
}

/// Returns the cells of a table row, each followed by the links and the images in it.
fn cells(whole: &SelectedText<'_>) -> Vec<AccessibilityPart> {
    let text = whole.text;
    let mut parts = Vec::with_capacity(text.cells.len());
    let mut links = text.links.iter().peekable();
    let mut images = text.attachments.iter().peekable();
    for (column, cell) in (0..).zip(&text.cells) {
        let index = parts.len();
        let first = images.peek().map(|image| image.offset..image.offset + 1);
        let kind = AccessibilityKind::Cell {
            column,
            destination: None,
            is_image: first.as_ref() == Some(&cell.range),
        };
        let mut cell_part = part(kind, cell.range.clone(), None);
        cell_part.copied = Some(cell.range.clone());
        parts.push(cell_part);
        loop {
            let link = links.next_if(|link| link.range.end <= cell.range.end);
            let before = link.map_or(cell.range.end, |link| link.range.start);
            while let Some(image) = images.next_if(|image| image.offset < before) {
                let range = image.offset..image.offset + 1;
                if range != cell.range {
                    let mut image_part = part(AccessibilityKind::Image, range, None);
                    image_part.is_silent = !is_image_read(whole, image);
                    parts.push(image_part);
                }
            }
            let Some(link) = link else {
                break;
            };
            while images
                .next_if(|image| image.offset < link.range.end)
                .is_some()
            {}
            let destination = link.destination;
            if link.range == cell.range && !link.range.is_empty() {
                parts[index].kind = AccessibilityKind::Cell {
                    column,
                    destination: Some(destination),
                    is_image: false,
                };
            } else if !link.range.is_empty() {
                let kind = AccessibilityKind::Link { destination };
                parts.push(part(kind, link.range.clone(), None));
            }
        }
    }
    parts
}

/// Returns a range without the characters at its ends that `is_left_out` finds, which is empty for a
/// text of only such characters.
pub(super) fn trimmed(
    text: &BlockText,
    range: &Range<u32>,
    is_left_out: fn(char) -> bool,
) -> Range<u32> {
    let units = slice(text, range);
    let count = |character: char| u32::try_from(character.len_utf16()).unwrap_or(1);
    let before: u32 = characters(units)
        .take_while(|&character| is_left_out(character))
        .map(count)
        .sum();
    let start = range.start + before;
    if start >= range.end {
        return range.start..range.start;
    }
    let after: u32 = char::decode_utf16(units.iter().rev().copied())
        .map(|character| character.unwrap_or('\u{FFFD}'))
        .take_while(|&character| is_left_out(character))
        .map(count)
        .sum();
    start..range.end - after
}

pub(super) fn is_line_end(character: char) -> bool {
    matches!(character, '\n' | '\u{2028}')
}

/// Returns whether a character is a space or U+200B, which holds the place of text.
pub(super) fn is_space(character: char) -> bool {
    character.is_whitespace() || character == '\u{200B}'
}

/// Returns whether a character is a bullet, a mark that ends or surrounds a sentence, or the place
/// of an image.
fn is_silent(character: char) -> bool {
    matches!(
        character,
        '•' | '◦'
            | '▪'
            | '\u{FE0E}'
            | '\u{FFFC}'
            | '.'
            | ','
            | ';'
            | ':'
            | '!'
            | '?'
            | '…'
            | '('
            | ')'
            | '['
            | ']'
            | '"'
            | '\''
            | '“'
            | '”'
            | '‘'
            | '’'
            | '«'
            | '»'
            | '。'
            | '、'
            | '，'
            | '；'
            | '：'
            | '！'
            | '？'
            | '（'
            | '）'
            | '「'
            | '」'
            | '،'
            | '؛'
            | '؟'
            | '।'
    )
}

/// Returns the characters of a text, with U+FFFD for each half of a surrogate pair that stands
/// alone.
pub(super) fn characters(units: &[u16]) -> impl Iterator<Item = char> + '_ {
    char::decode_utf16(units.iter().copied()).map(|character| character.unwrap_or('\u{FFFD}'))
}

pub(super) fn slice<'a>(text: &'a BlockText, range: &Range<u32>) -> &'a [u16] {
    let range = range.start as usize..range.end as usize;
    text.text.get(range).unwrap_or_default()
}

fn length(text: &BlockText) -> u32 {
    u32::try_from(text.text.len()).unwrap_or(u32::MAX)
}
