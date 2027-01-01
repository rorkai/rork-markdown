//! The text of paragraphs, headings and table cells, with emphasis, links, code spans and images.

use std::ops::Range;

use rork_markdown_core::{Record, RecordKind};

use crate::content::{TextElement, is_line_break};
use crate::fragment::TextRun;
use crate::shape::narrow;
use crate::style::{FontTraits, TextStyle};

use super::{
    Attachment, BlockText, Boundaries, Builder, CARRIAGE_RETURN, ImageRequest, LINE_FEED,
    LINE_SEPARATOR, Link, MAX_DEPTH, add_run, box_size, segment_text, source, to_u32,
};

/// U+FFFC OBJECT REPLACEMENT CHARACTER, which holds the place of an attachment.
const ATTACHMENT: u16 = 0xFFFC;

/// What the inline elements around some text change about it.
#[derive(Clone, Copy, Default)]
pub(super) struct Inline {
    pub(super) traits: FontTraits,
    /// The index of the address of the link around the text among the strings of the element.
    pub(super) destination: Option<u32>,
    pub(super) is_struck: bool,
    pub(super) is_code: bool,
    pub(super) place: Place,
}

/// Where the inline elements stand, which decides how images and `<br>` show.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Place {
    #[default]
    Paragraph,
    /// A table cell, in which `<br>` is the only way to break a line.
    Cell,
    /// The alternative text of an image, which holds no boxes of other images.
    AlternativeText,
}

/// The attributes of the parts of a paragraph, before the grapheme clusters decide where they
/// change.
#[derive(Default)]
pub(super) struct ParagraphAttributes {
    parts: Vec<Part>,
}

/// A part of a paragraph with the same attributes.
struct Part {
    end: u32,
    run: TextRun,
    /// The index of the address of the part's link among the strings of the element.
    destination: Option<u32>,
}

impl ParagraphAttributes {
    /// Gives the text of the block from the last part up to `end` its attributes.
    pub(super) fn add(&mut self, end: u32, run: TextRun, destination: Option<u32>) {
        self.parts.push(Part {
            end,
            run,
            destination,
        });
    }

    /// Turns the parts of the paragraph that starts at `start` into runs and links of the block.
    ///
    /// A record can end inside a grapheme cluster, for example when the text of a link is a letter
    /// and the text after it starts with a combining accent. The cluster then takes the attributes
    /// and the link of its first character.
    pub(super) fn finish(self, element: &TextElement, block: &mut BlockText, start: usize) {
        let text = &block.text[start..];
        let mut boundaries = Boundaries::new(text);
        let base = to_u32(start);
        let mut first = base;
        for part in self.parts {
            let end = (part.end - base).min(to_u32(text.len()));
            let end = base + boundaries.at_or_after(end);
            if end <= first {
                continue;
            }
            let link = part
                .destination
                .filter(|&destination| {
                    element
                        .string(destination)
                        .is_some_and(|text| !text.is_empty())
                })
                .map(|destination| add_link(element, &mut block.links, first..end, destination));
            add_run(&mut block.runs, end, &TextRun { link, ..part.run });
            first = end;
        }
    }
}

impl Builder<'_> {
    /// Adds the text of the children of a record.
    pub(super) fn add_inlines(
        &mut self,
        parent: usize,
        inline: Inline,
        text: &TextStyle,
        attributes: &mut ParagraphAttributes,
    ) -> Option<()> {
        let element = self.element;
        for child in children(&element.records, parent) {
            let start = self.block.len();
            self.add_inline(child, inline, text, attributes)?;
            self.locate(child, start);
        }
        Some(())
    }

    fn add_inline(
        &mut self,
        index: usize,
        inline: Inline,
        text: &TextStyle,
        attributes: &mut ParagraphAttributes,
    ) -> Option<()> {
        let element = self.element;
        let record = &element.records[index];
        if record.depth >= MAX_DEPTH && record.size != 1 {
            let run = self.run(inline, text)?;
            self.add_text(
                &segment_text(
                    element,
                    &element.records[descendants(&element.records, index)],
                ),
                run,
                inline,
                attributes,
            );
            return Some(());
        }
        let nested = match record.kind {
            RecordKind::Text => {
                let run = self.run(inline, text)?;
                self.add_text(
                    source(element, record.start..record.end),
                    run,
                    inline,
                    attributes,
                );
                return Some(());
            }
            RecordKind::Replaced => {
                let run = self.run(inline, text)?;
                let string: Vec<u16> = element
                    .string(record.values[0])
                    .unwrap_or("")
                    .encode_utf16()
                    .collect();
                self.add_text(&string, run, inline, attributes);
                return Some(());
            }
            RecordKind::InlineMath => {
                return self.add_inline_formula(index, inline, text, attributes);
            }
            RecordKind::Image
                if !self.options.is_plain_text
                    && match inline.place {
                        Place::Paragraph => self.options.shows_images,
                        Place::Cell => self.options.cell_room.is_some(),
                        Place::AlternativeText => false,
                    } =>
            {
                return self.add_image(index, inline, text, attributes);
            }
            RecordKind::InlineHtml if inline.place == Place::Cell && is_break(element, record) => {
                let run = self.run(inline, text)?;
                self.add_text(&[LINE_FEED], run, inline, attributes);
                return Some(());
            }
            RecordKind::Emphasis => Inline {
                traits: FontTraits {
                    is_italic: true,
                    ..inline.traits
                },
                ..inline
            },
            RecordKind::Strong => Inline {
                traits: FontTraits {
                    is_bold: true,
                    ..inline.traits
                },
                ..inline
            },
            RecordKind::Strikethrough => Inline {
                is_struck: true,
                ..inline
            },
            RecordKind::CodeSpan => Inline {
                is_code: true,
                ..inline
            },
            RecordKind::Link => Inline {
                destination: Some(record.values[0]),
                ..inline
            },
            _ => inline,
        };
        self.add_inlines(index, nested, text, attributes)
    }

    /// Adds text with attributes, with U+2028 in place of each line break so that it stays inside
    /// the paragraph.
    pub(super) fn add_text(
        &mut self,
        text: &[u16],
        run: TextRun,
        inline: Inline,
        attributes: &mut ParagraphAttributes,
    ) {
        let mut rest = text;
        while let Some(position) = rest.iter().position(|unit| breaks_line(*unit)) {
            self.block.text.extend_from_slice(&rest[..position]);
            self.block.text.push(LINE_SEPARATOR);
            let is_pair = rest[position..].starts_with(&[CARRIAGE_RETURN, LINE_FEED]);
            rest = &rest[position + 1 + usize::from(is_pair)..];
        }
        self.block.text.extend_from_slice(rest);
        attributes.add(self.block.len(), run, inline.destination);
    }

    /// Adds the U+FFFC that stands for the box of an image, or the alternative text when the host
    /// gives the image no size.
    ///
    /// An image whose address has not arrived shows nothing, because the size of its box can depend
    /// on the address.
    ///
    /// A box that is at least as high as a line of letters reaches as far below the baseline as the
    /// font does, so that a line of only an image has no gap below it. A lower box lies in the
    /// middle of the letters. No line is drawn through or below the box, where it would cross the
    /// image or show in the gap below it.
    fn add_image(
        &mut self,
        index: usize,
        inline: Inline,
        text: &TextStyle,
        attributes: &mut ParagraphAttributes,
    ) -> Option<()> {
        let element = self.element;
        let image = &element.records[index];
        if waits_for_address(element, image) {
            return Some(());
        }
        let font = self.font(text.font)?;
        let (ascent, descent) = (font.ascent().floor(), font.descent().floor());
        let line_height = ascent + descent;
        let cell = self
            .options
            .cell_room
            .filter(|_| inline.place == Place::Cell);
        let request = ImageRequest {
            record: index,
            maximum_width: cell.map_or(self.line_width, |cell| cell.largest_width()),
            line_height,
            cell,
        };
        let Some((width, height)) = box_size(self.host.image_size(&request)) else {
            let inline = Inline {
                place: Place::AlternativeText,
                ..inline
            };
            return self.add_inlines(index, inline, text, attributes);
        };
        let depth = descent - (line_height - height).max(0.0) / 2.0;
        self.block.attachments.push(Attachment {
            offset: self.block.len(),
            identity: image.start,
            width: narrow(width),
            height: narrow(height - depth),
            depth: narrow(depth),
        });
        let run = TextRun {
            is_struck: false,
            is_underlined: false,
            ..self.run(inline, text)?
        };
        self.add_text(&[ATTACHMENT], run, inline, attributes);
        Some(())
    }

    /// Returns the attributes of text inside some inline elements.
    pub(super) fn run(&mut self, inline: Inline, text: &TextStyle) -> Option<TextRun> {
        let code_font = self.style.code_span.font.filter(|_| inline.is_code);
        let font = self.face(code_font.unwrap_or(text.font), inline.traits)?;
        Some(TextRun {
            font: font.index(),
            ..self.colors(inline, text)
        })
    }

    /// Returns the attributes of text inside some inline elements without its font.
    pub(super) fn colors(&self, inline: Inline, text: &TextStyle) -> TextRun {
        let style = self.style;
        let mut run = TextRun {
            color: text.color,
            is_struck: inline.is_struck,
            ..TextRun::default()
        };
        if inline.is_code {
            run.color = style.code_span.color.unwrap_or(run.color);
            run.background = style.code_span.background;
        }
        if inline.destination.is_some() {
            run.color = style.link.color.unwrap_or(run.color);
            run.is_underlined = style.link.is_underlined;
        }
        run
    }
}

/// Adds a link over a stretch of text, and returns its index.
///
/// A stretch that follows a link to the same address goes on with that link, which then names the
/// address by the index of the stretch, so that the next one does not compare the addresses again.
fn add_link(
    element: &TextElement,
    links: &mut Vec<Link>,
    range: Range<u32>,
    destination: u32,
) -> u32 {
    let is_same =
        |other: u32| other == destination || element.string(other) == element.string(destination);
    match links.last_mut() {
        Some(last) if last.range.end == range.start && is_same(last.destination) => {
            last.range.end = range.end;
            last.destination = destination;
        }
        _ => links.push(Link { range, destination }),
    }
    to_u32(links.len() - 1)
}

/// Returns the indexes of the children of a record.
pub(crate) fn children(
    records: &[Record],
    parent: usize,
) -> impl Iterator<Item = usize> + Clone + '_ {
    let descendants = descendants(records, parent);
    let mut next = descendants.start;
    std::iter::from_fn(move || {
        let child = next;
        next += size(records.get(child).filter(|_| child < descendants.end)?);
        Some(child)
    })
}

/// Returns the indexes of the records under a record.
pub(crate) fn descendants(records: &[Record], index: usize) -> Range<usize> {
    let end = index + size(&records[index]);
    index + 1..end.min(records.len())
}

/// Returns the number of records from a record to the next one that lies beside it or above it.
pub(crate) fn size(record: &Record) -> usize {
    (record.size as usize).max(1)
}

/// Returns whether a code unit ends a line or a paragraph.
pub(crate) const fn breaks_line(unit: u16) -> bool {
    matches!(unit, LINE_FEED | CARRIAGE_RETURN | 0x85 | 0x2029)
}

/// Returns whether inline HTML is a `<br>` tag.
pub(crate) fn is_break(element: &TextElement, html: &Record) -> bool {
    is_line_break(&String::from_utf16_lossy(source(
        element,
        html.start..html.end,
    )))
}

/// Returns whether the address of an image is still arriving.
///
/// The record of such an image ends with the parenthesis that opens the address.
pub(crate) fn waits_for_address(element: &TextElement, image: &Record) -> bool {
    source(element, image.start..image.end).last() == Some(&0x28)
}
