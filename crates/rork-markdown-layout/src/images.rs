//! The images in the text of an element, and how large their boxes are.
//!
//! A platform draws the images itself, so only its app can know how large one is. [`ImageSizes`]
//! turns what the app knows into a box, by one rule for every platform.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{Record, RecordKind};

use crate::block_text::{
    ImageRequest, box_size, breaks_line, descendants, lines, segment_text, size, waits_for_address,
};
use crate::content::TextElement;

/// The largest height of the box for a picture that is alone, divided by the width of its line.
const HEIGHT_LIMIT: f64 = 2.0;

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
    pub source: Arc<str>,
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
                            source: string(element, record, 0).unwrap_or_default().into(),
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

/// The box of an image, in the units of its [`ImageRequest`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageBox {
    /// The width of the box, which is not larger than that of the line.
    pub width: f64,
    /// The height of the box.
    pub height: f64,
    /// The largest width that the box can get in this place, whatever shape the picture has.
    ///
    /// A picture needs no more pixels than this and [`largest_height`](Self::largest_height).
    pub largest_width: f64,
    /// The largest height that the box can get in this place.
    pub largest_height: f64,
    /// Where the shape of the box comes from.
    pub shape: BoxShape,
}

/// Where the shape of a box comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxShape {
    /// The app gave the size, so the box keeps it.
    App,
    /// Nobody knows the size yet. The shape is the same for every picture.
    Assumed,
    /// A picture with this address told it.
    Picture,
}

/// What a document knows about the pictures of its images, by their addresses.
///
/// A copy shares what it knows with the original until one of them changes, so a layout on another
/// thread can take one along. The time that a change takes grows with the number of addresses.
#[derive(Clone, Debug, Default)]
pub struct ImageSizes {
    addresses: Arc<BTreeMap<Arc<str>, Address>>,
}

/// What a document knows about the picture at an address.
#[derive(Clone, Copy, Debug, Default)]
struct Address {
    has_failed: bool,
    picture: Option<Picture>,
}

/// The size of a picture in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Picture {
    width: f64,
    height: f64,
    /// Whether the picture filled the room that it was loaded for. It can have been shrunk or
    /// enlarged for that, so only its shape is known then.
    is_fitted: bool,
}

impl ImageSizes {
    /// Returns the box of an image, or `None` to show its alternative text.
    ///
    /// The size that the app knows comes first. A picture that is alone and larger than its place
    /// gets a box in its own shape that is as wide as the line, but at most twice as high as that.
    /// Between words, its box is as high as the letters. A smaller picture shows at one point for
    /// each pixel, also there.
    ///
    /// Until the size of a picture is known, one that is alone gets a box in the shape 3:2, as wide
    /// as its line but at most 480 points wide and 320 points high. One between words gets a square
    /// as high as the letters.
    ///
    /// # Parameters
    ///
    /// - `request` tells the room that the image has.
    /// - `point_length` is the length of a point in the units of `request`.
    /// - `ask` returns what the app knows. It does not run for a picture that failed.
    pub fn box_of(
        &self,
        image: &Image,
        request: &ImageRequest,
        point_length: f64,
        ask: impl FnOnce() -> ImageSize,
    ) -> Option<ImageBox> {
        let address = self.addresses.get(&image.source);
        if address.is_some_and(|address| address.has_failed) {
            return None;
        }
        let line_width = request.maximum_width.max(point_length);
        if let ImageSize::Known(width, height) = ask() {
            let (width, height) = box_size(Some((width, height)))?;
            let scale = (line_width / width).min(1.0);
            return Some(ImageBox {
                width: width * scale,
                height: height * scale,
                largest_width: width * scale,
                largest_height: height * scale,
                shape: BoxShape::App,
            });
        }
        self.box_of_unknown(&image.source, image.is_alone, request, point_length)
    }

    /// Returns the box of an image whose size the app does not know, or `None` to show its
    /// alternative text because its picture failed.
    ///
    /// [`box_of`](Self::box_of) describes the box. `source` is the address of the image, and
    /// `is_alone` tells whether it shares its line with no text.
    #[must_use]
    pub fn box_of_unknown(
        &self,
        source: &str,
        is_alone: bool,
        request: &ImageRequest,
        point_length: f64,
    ) -> Option<ImageBox> {
        let address = self.addresses.get(source);
        if address.is_some_and(|address| address.has_failed) {
            return None;
        }
        let line_width = request.maximum_width.max(point_length);
        let largest_height = if is_alone {
            line_width * HEIGHT_LIMIT
        } else {
            request.line_height
        };
        self.box_in(source, is_alone, (line_width, largest_height), point_length)
    }

    /// Returns whether a box has the shape of the latest picture with the address of its image, or
    /// the size that the app gave.
    ///
    /// Such a box needs no other layout for its picture. `point_length` is as in
    /// [`box_of`](Self::box_of).
    #[must_use]
    pub fn is_current(&self, image: &Image, shown: &ImageBox, point_length: f64) -> bool {
        let room = (shown.largest_width, shown.largest_height);
        match shown.shape {
            BoxShape::App => true,
            BoxShape::Assumed => false,
            BoxShape::Picture => {
                let current = self.box_in(&image.source, image.is_alone, room, point_length);
                current == Some(*shown)
            }
        }
    }

    /// Returns the box of an image whose size the app does not know, for the largest width and
    /// height that it can get.
    fn box_in(
        &self,
        source: &str,
        is_alone: bool,
        room: (f64, f64),
        point_length: f64,
    ) -> Option<ImageBox> {
        let (line_width, largest_height) = room;
        let address = self.addresses.get(source);
        let picture = address.and_then(|address| address.picture);
        let (width, height) = if let Some(picture) = picture {
            let scale = (line_width / picture.width).min(largest_height / picture.height);
            let scale = if picture.is_fitted {
                scale
            } else {
                scale.min(point_length)
            };
            (picture.width * scale, picture.height * scale)
        } else if is_alone {
            let widest = UNKNOWN_HEIGHT_LIMIT * point_length * UNKNOWN_ASPECT_RATIO;
            let width = line_width.min(widest);
            (width, width / UNKNOWN_ASPECT_RATIO)
        } else {
            let side = largest_height.min(line_width);
            (side, side)
        };
        let (width, height) = box_size(Some((width, height)))?;
        Some(ImageBox {
            width,
            height,
            largest_width: line_width,
            largest_height,
            shape: picture.map_or(BoxShape::Assumed, |_| BoxShape::Picture),
        })
    }

    /// Notes the width and the height in pixels of the picture at an address, so that boxes without
    /// a size from the app take its shape.
    ///
    /// `room` is the largest width and height that the app loaded the picture for. The document can
    /// have the same picture in several places with another room each, and the one with the most
    /// pixels counts.
    ///
    /// Returns whether this is new. The document then has to lay out its images again. A size that
    /// is not positive and finite changes nothing.
    pub fn learn(&mut self, source: &Arc<str>, size: (f64, f64), room: (f64, f64)) -> bool {
        let Some((width, height)) = box_size(Some(size)) else {
            return false;
        };
        let picture = Picture {
            width,
            height,
            is_fitted: width + 1.0 >= room.0 || height + 1.0 >= room.1,
        };
        let known = self.addresses.get(source);
        if known
            .and_then(|address| address.picture)
            .is_some_and(|known| !picture.tells_more_than(&known))
        {
            return false;
        }
        let addresses = Arc::make_mut(&mut self.addresses);
        addresses.entry(Arc::clone(source)).or_default().picture = Some(picture);
        true
    }

    /// Notes that the picture at an address cannot be shown, so that images with it show their
    /// alternative texts.
    ///
    /// Returns whether this is new. The document then has to lay out its images again.
    pub fn fail(&mut self, source: &str) -> bool {
        let known = self.addresses.get(source);
        if known.is_some_and(|address| address.has_failed) {
            return false;
        }
        let addresses = Arc::make_mut(&mut self.addresses);
        addresses.entry(source.into()).or_default().has_failed = true;
        true
    }

    /// Forgets the pictures at all addresses but some, such as those of a text that takes the place
    /// of another one.
    ///
    /// An address can hold a whole picture, so a document must not keep those of every text that it
    /// ever had.
    pub fn retain(&mut self, sources: impl IntoIterator<Item = Arc<str>>) {
        let mut addresses = BTreeMap::new();
        for source in sources {
            if let Some(&address) = self.addresses.get(&source) {
                *addresses.entry(source).or_default() = address;
            }
        }
        self.addresses = Arc::new(addresses);
    }

    /// Returns whether the document knows nothing about any picture.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.addresses.is_empty()
    }

    /// Forgets which pictures cannot be shown, so that their images get boxes again.
    ///
    /// Returns whether there were any. The document then has to lay out its images again.
    pub fn forget_failures(&mut self) -> bool {
        if !self.addresses.values().any(|address| address.has_failed) {
            return false;
        }
        for address in Arc::make_mut(&mut self.addresses).values_mut() {
            address.has_failed = false;
        }
        true
    }
}

impl Picture {
    /// Returns whether this size replaces the one that is known for the same address.
    ///
    /// A loader shrinks a picture to whole pixels, so its shape can differ by one pixel in each
    /// direction. A larger difference means that the address has another picture now.
    fn tells_more_than(&self, known: &Self) -> bool {
        let (small, large) = if self.width < known.width {
            (self, known)
        } else {
            (known, self)
        };
        let difference = (small.width * large.height - large.width * small.height).abs();
        let has_same_shape = difference <= large.width + large.height;
        let rank = |picture: &Self| (picture.width * picture.height, !picture.is_fitted);
        !has_same_shape || rank(self) > rank(known)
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
