//! The images in the text of an element, and how large their boxes are.
//!
//! A platform draws the images itself, so only its app can know how large one is. [`ImageSizes`]
//! turns what the app knows into a box, by one rule for every platform.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{Record, RecordKind};

use crate::block_text::{
    ImageRequest, box_size, breaks_line, descendants, lines, segment_text, size, waits_for_address,
};
use crate::content::TextElement;

/// The width of the box for a picture of unknown size, divided by its height.
const UNKNOWN_ASPECT_RATIO: f64 = 1.5;

/// The largest height in points of the box for a picture of unknown size.
const UNKNOWN_HEIGHT_LIMIT: f64 = 320.0;

/// An image in the text of an element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// The index of the image's record in the element.
    pub record: usize,
    /// The offset of the image's `!` in the source text, in UTF-16 code units.
    pub offset: u32,
    /// The address of the image, with its backslash escapes and character references resolved.
    pub source: String,
    /// The title after the address, or `None` without one.
    pub title: Option<String>,
    /// The text that describes the image, without the marks of its formatting.
    pub alternative_text: String,
    /// The destination of the link around the image, or `None` without one.
    ///
    /// The images in one link share it.
    pub link_destination: Option<Arc<str>>,
    /// Whether the image shares its line of the paragraph with no text.
    ///
    /// The line can hold other images. In a list, the marker of the item does not count as text.
    pub is_alone: bool,
}

impl Image {
    /// Returns the images of an element whose addresses have arrived, in the order of the text.
    ///
    /// An image in the alternative text of another one is a part of that text. The time that this
    /// takes grows with the element.
    #[must_use]
    pub fn all_in(element: &TextElement) -> Vec<Self> {
        let mut images = Vec::new();
        let mut alone = images_without_text(element).into_iter().peekable();
        let mut link: Option<(Arc<str>, usize)> = None;
        let mut index = 0;
        while let Some(record) = element.records.get(index) {
            let next = index + size(record);
            match record.kind {
                RecordKind::Image => {
                    let is_alone = alone.next_if_eq(&index).is_some();
                    if !waits_for_address(element, record) {
                        let around = link.as_ref().filter(|(_, end)| index < *end);
                        images.push(Self {
                            record: index,
                            offset: record.start,
                            source: string(element, record, 0).unwrap_or_default().to_owned(),
                            title: string(element, record, 1).map(str::to_owned),
                            alternative_text: alternative_text(element, index),
                            link_destination: around
                                .map(|(destination, _)| Arc::clone(destination)),
                            is_alone,
                        });
                    }
                    index = next;
                    continue;
                }
                RecordKind::Link => {
                    link = string(element, record, 0).map(|address| (address.into(), next));
                }
                _ => {}
            }
            index += 1;
        }
        images
    }
}

/// What an app knows about the size of an image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageSize {
    /// The image has a box with this width and this height, and no wider than its line.
    ///
    /// A size that is not positive and finite stands for no box, so the image shows its alternative
    /// text.
    Known(f64, f64),
    /// The app learns the size only once the picture is there.
    Unknown,
}

/// What a document knows about the sizes of its images, by their addresses.
///
/// A copy shares what it knows with the original until one of them changes, so a layout on another
/// thread can take one along.
#[derive(Clone, Debug, Default)]
pub struct ImageSizes {
    failed: Arc<HashSet<Box<str>>>,
}

impl ImageSizes {
    /// Returns the width and the height of the box of an image, or `None` to show its alternative
    /// text.
    ///
    /// A picture of unknown size that is alone gets a box in the shape 3:2, as wide as its line but
    /// at most 480 points wide and 320 points high. One between words gets a square as high as the
    /// letters.
    ///
    /// # Parameters
    ///
    /// - `request` tells the room that the image has.
    /// - `point_length` is the length of a point in the units of `request`.
    /// - `ask` returns what the app knows. It runs only when the box depends on that.
    pub fn box_of(
        &self,
        image: &Image,
        request: &ImageRequest,
        point_length: f64,
        ask: impl FnOnce() -> ImageSize,
    ) -> Option<(f64, f64)> {
        if self.failed.contains(&*image.source) {
            return None;
        }
        let size = match ask() {
            ImageSize::Known(width, height) => (width, height),
            ImageSize::Unknown if image.is_alone => {
                let widest = UNKNOWN_HEIGHT_LIMIT * point_length * UNKNOWN_ASPECT_RATIO;
                let width = request.maximum_width.min(widest);
                (width, width / UNKNOWN_ASPECT_RATIO)
            }
            ImageSize::Unknown => (request.line_height, request.line_height),
        };
        let (width, height) = box_size(Some(size))?;
        let scale = (request.maximum_width.max(point_length) / width).min(1.0);
        Some((width * scale, height * scale))
    }

    /// Notes that the picture at an address cannot be shown, so that images with it show their
    /// alternative texts.
    ///
    /// Returns whether this is new. The document then has to lay out its images again.
    pub fn fail(&mut self, source: &str) -> bool {
        !self.failed.contains(source) && Arc::make_mut(&mut self.failed).insert(source.into())
    }

    /// Forgets which pictures cannot be shown, so that their images get boxes again.
    ///
    /// Returns whether there were any. The document then has to lay out its images again.
    pub fn forget_failures(&mut self) -> bool {
        let had_failures = !self.failed.is_empty();
        self.failed = Arc::default();
        had_failures
    }
}

/// Returns a string of a record, or `None` when it is empty.
fn string<'a>(element: &'a TextElement, record: &Record, value: usize) -> Option<&'a str> {
    element
        .string(record.values[value])
        .filter(|text| !text.is_empty())
}

/// Returns the text of an image without the marks of its formatting, on one line.
fn alternative_text(element: &TextElement, image: usize) -> String {
    let text = segment_text(
        element,
        &element.records[descendants(&element.records, image)],
    );
    let lines: Vec<String> = lines(&text).map(String::from_utf16_lossy).collect();
    lines.join(" ")
}

/// Returns the indexes of the records of the images that share their lines with no text.
pub(crate) fn images_without_text(element: &TextElement) -> Vec<usize> {
    let mut found = Vec::new();
    for (index, record) in element.records.iter().enumerate() {
        if matches!(record.kind, RecordKind::Paragraph | RecordKind::Heading) {
            find_images_without_text(element, descendants(&element.records, index), &mut found);
        }
    }
    found
}

/// Adds the images among the records of a paragraph that share their lines with no text.
fn find_images_without_text(
    element: &TextElement,
    paragraph: Range<usize>,
    found: &mut Vec<usize>,
) {
    let mut line_start = found.len();
    let mut has_text = false;
    let mut index = paragraph.start;
    while index < paragraph.end {
        let record = &element.records[index];
        if record.kind == RecordKind::Image {
            if !waits_for_address(element, record) {
                found.push(index);
            }
            index += size(record);
            continue;
        }
        for character in shown_text(element, record) {
            if breaks_line(character) {
                if has_text {
                    found.truncate(line_start);
                }
                line_start = found.len();
                has_text = false;
            } else {
                has_text |= !is_whitespace(character);
            }
        }
        index += 1;
    }
    if has_text {
        found.truncate(line_start);
    }
}

fn shown_text(element: &TextElement, record: &Record) -> Vec<u16> {
    segment_text(element, std::slice::from_ref(record))
}

/// Returns whether a code unit is a character with the `White_Space` property, all of which lie in
/// the Basic Multilingual Plane.
fn is_whitespace(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(char::is_whitespace)
}
