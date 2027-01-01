//! A selected part of a document, written as Markdown, as HTML or as plain text.
//!
//! Markdown and HTML show the same text with the same formatting as the document. They are written
//! from the records of the elements and not cut out of the source, because the source of a selection
//! can start inside bold text or below the header row of its table, and would then mean something
//! else. Plain text is written from the text that the elements show.
//!
//! For Markdown and HTML, a selection is the elements that it touches, in the order of the
//! document, with a range of UTF-16 offsets in the source. The first element of a table or a code
//! block always comes with the others of its block, because only that element holds the header row
//! or the language. The range holds the marker of a list item if it holds the start of the item.
//! The work grows with the length of the elements and with the depth of their lists and quotes.

mod escape;
mod html;
mod joined;
mod markdown;
mod plain;
mod source;

use std::ops::Range;

use crate::content::{PLAIN_TEXT_PART, TextElement};

pub use plain::{SelectedText, plain_text};
pub use source::source_range;
pub(crate) use source::{SourceOffsets, source_offsets};

use html::HtmlWriter;
use joined::JoinedRecords;
use markdown::MarkdownWriter;

/// Writes a selection as Markdown.
///
/// Blocks have an empty line between them, and none follows the last one. Text that shows as its
/// source keeps the line breaks that it has. A selection inside a
/// single block leaves out the lists, quotes and tables around it, except a list whose marker it
/// holds. A part of a heading alone is only its text, and a part of code within one line is a code
/// span, so that both paste into a line. Several cells keep the header row of their table, because
/// Markdown has no table without one. A formula comes whole, and a link holds its destination
/// itself.
///
/// `goes_on` tells that the selection goes on in another document. A single block then keeps the
/// lists, quotes and marks around it, as each of several blocks does.
///
/// The Markdown is empty when the range is empty or holds only white space of one block, apart from
/// a block that the document shows as its source.
#[must_use]
pub fn markdown(elements: &[&TextElement], range: &Range<u32>, goes_on: bool) -> String {
    if range.is_empty() {
        return String::new();
    }
    let blocks = joined_blocks(elements);
    let writers: Vec<MarkdownWriter<'_>> = blocks
        .iter()
        .map(|(block, is_plain_text)| MarkdownWriter::new(block, range.clone(), *is_plain_text))
        .filter(|writer| writer.holds_part(0))
        .collect();
    if let ([writer], false) = (&writers[..], goes_on) {
        return writer.innermost_markdown();
    }
    let mut markdown = String::new();
    let mut above: Option<&MarkdownWriter<'_>> = None;
    for writer in &writers {
        if above.is_some_and(|above| !above.is_plain_text || !writer.is_plain_text) {
            markdown.push_str("\n\n");
        }
        markdown.push_str(&writer.markdown(0));
        above = Some(writer);
    }
    markdown
}

/// Writes a selection as HTML, for apps that paste text with its formatting.
///
/// The HTML has tags for the structure, bold, italic and struck text, code and links. It names no
/// typeface and no color. A formula is its source, and an image is its alternative text, because an
/// app would load the picture of an `<img>`. A selection inside one paragraph, heading or table
/// cell gives only the text with its inline tags, so that it pastes into a line. The lists, quotes
/// and tables around a selection are left out when it lies in a single block or cell inside them.
///
/// `goes_on` tells that the selection goes on in another document. A single block then has its own
/// tag and those around it, as each of several blocks does.
///
/// Returns `None` when the selection has no formatting. Text without a `<` in its HTML pastes the
/// same as plain text.
#[must_use]
pub fn html(elements: &[&TextElement], range: &Range<u32>, goes_on: bool) -> Option<String> {
    if range.is_empty() {
        return None;
    }
    let blocks = joined_blocks(elements);
    let writers: Vec<HtmlWriter<'_>> = blocks
        .iter()
        .map(|(block, _)| HtmlWriter::new(block, range.clone()))
        .filter(|writer| writer.is_selected(0))
        .collect();
    let mut html = String::new();
    if let ([writer], false) = (&writers[..], goes_on) {
        writer.add_innermost(0, &mut html);
    } else {
        for writer in &writers {
            writer.add(0, &mut html);
        }
    }
    html.contains('<').then_some(html)
}

/// Writes text that is no Markdown as paragraphs that show it as it is.
pub(crate) fn markdown_of_text(text: &str) -> String {
    let paragraphs: Vec<String> = paragraphs(text)
        .map(|lines| escape::escaped_lines(&lines))
        .collect();
    paragraphs.join("\n\n")
}

/// Writes text that is no Markdown as paragraphs of HTML.
pub(crate) fn html_of_text(text: &str) -> String {
    let mut html = String::new();
    for lines in paragraphs(text) {
        html.push_str("<p>");
        html::escape(&lines, "<br>", &mut html);
        html.push_str("</p>");
    }
    html
}

/// Returns the parts of a text that empty lines divide.
fn paragraphs(text: &str) -> impl Iterator<Item = String> {
    let lines: Vec<&str> = text.lines().collect();
    let paragraphs = lines.split(|line| line.trim().is_empty());
    let paragraphs: Vec<String> = paragraphs.map(|lines| lines.join("\n")).collect();
    paragraphs.into_iter().filter(|lines| !lines.is_empty())
}

/// Returns the records of each block, and whether the document shows its source as it is.
fn joined_blocks<'a>(elements: &[&'a TextElement]) -> Vec<(JoinedRecords<'a>, bool)> {
    elements
        .chunk_by(|above, below| above.block == below.block)
        .map(|elements| {
            let is_plain_text = elements[0].block & PLAIN_TEXT_PART != 0;
            (JoinedRecords::new(elements), is_plain_text)
        })
        .filter(|(block, _)| !block.records().is_empty())
        .collect()
}

/// Adds UTF-16 text to a string, with a replacement character for each unpaired surrogate.
///
/// Most paragraphs are ASCII, which needs no search for surrogates.
fn push_utf16(text: &[u16], string: &mut String) {
    if text.iter().all(|unit| *unit < 0x80) {
        let ascii = text.iter().map(|unit| unit.to_le_bytes()[0]).collect();
        string.push_str(&String::from_utf8(ascii).unwrap_or_default());
        return;
    }
    let characters = char::decode_utf16(text.iter().copied());
    string.extend(characters.map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER)));
}

/// Returns UTF-16 text as a string with a line feed for each CRLF and each carriage return.
fn with_line_feeds(text: &[u16]) -> String {
    let mut string = String::with_capacity(text.len());
    push_utf16(text, &mut string);
    let text = string;
    if text.contains('\r') {
        return text.replace("\r\n", "\n").replace('\r', "\n");
    }
    text
}
