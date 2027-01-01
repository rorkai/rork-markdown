//! The images of a document, whose sizes and pictures come from the app.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use rork_markdown_layout::block_text::{Attachment, ImageRequest};
use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::font_state::{CheckedLineGroups, ElementLayout};
use rork_markdown_layout::geometry::LineGroups;
use rork_markdown_layout::images::{BoxShape, Image, ImageBox, ImageSizes};

use crate::callbacks;
use crate::drawing::{self, Frame, whole};

thread_local! {
    /// The image that this thread asked the app about last, which Kotlin keeps too.
    #[allow(clippy::missing_const_for_thread_local, reason = "It is const, which Android hides.")]
    static ASKED: RefCell<Option<Image>> = const { RefCell::new(None) };
}

/// The first byte of an image that Kotlin already has.
const KNOWN: u8 = 2;

/// The number that stands for the link of the image before in place of a length.
const SAME_LINK: i32 = -2;

/// Lets go of the image that this thread asked the app about last, as Kotlin does when it freed a
/// document.
pub fn forget_asked() {
    ASKED.set(None);
}

/// The images of an element, in the order of the text.
#[derive(Clone)]
struct ElementImages {
    element: Arc<TextElement>,
    images: Arc<[Image]>,
    /// The latest box of each image, or `None` for one that shows its alternative text.
    boxes: Vec<Option<ImageBox>>,
}

impl ElementImages {
    fn new(element: &Arc<TextElement>) -> Self {
        let images: Arc<[Image]> = if element.has_images {
            Image::all_in(element).into()
        } else {
            Arc::default()
        };
        Self {
            element: Arc::clone(element),
            boxes: vec![None; images.len()],
            images,
        }
    }
}

/// A row of a table, by the id and the version of its block and its index there.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub table: (u64, u64),
    pub index: usize,
}

/// The images of the element that is laid out, in a document that shows images.
#[derive(Clone, Default)]
pub struct Images {
    sizes: ImageSizes,
    /// The number of the loader that gives the sizes.
    loader: u32,
    /// The element whose images were read last.
    read: Option<ElementImages>,
    /// The place of that element in a table, or `None` outside of tables.
    row: Option<Row>,
    /// The rows of that table that were read before and have no place yet, by their indexes.
    ///
    /// A table measures all of its rows before it places the first one, and a row that is placed
    /// does not ask for the sizes of its images again.
    rows: HashMap<usize, ElementImages>,
    /// The boxes that the screen shows for the element, by the records of their images, or `None` to
    /// ask the app.
    shown: Option<HashMap<usize, ImageBox>>,
}

impl Images {
    /// `loader` is the number that the document gave the loader of the app.
    pub fn new(sizes: ImageSizes, loader: u32) -> Self {
        Self {
            sizes,
            loader,
            ..Self::default()
        }
    }

    /// Returns images that keep the boxes on the screen and show their alternative texts without
    /// one, for another layout of the same element.
    ///
    /// The app can know more about a size now than it did for the layout that shows.
    pub fn with_shown_boxes(self, images: &[PlacedImage]) -> Self {
        let boxes = images
            .iter()
            .map(|image| (image.image.record, image.laid_out));
        Self {
            shown: Some(boxes.collect()),
            ..self
        }
    }

    /// Reads the images of an element, for which [`box_of`](Self::box_of) then answers.
    ///
    /// `row` is the place of the element in a table, or `None` outside of tables.
    pub fn read(&mut self, element: &Arc<TextElement>, row: Option<Row>) {
        let is_element = |read: &ElementImages| Arc::ptr_eq(&read.element, element);
        if self.row == row && self.read.as_ref().is_some_and(is_element) {
            return;
        }
        let earlier = (self.row.take(), self.read.take());
        if let (Some(earlier), Some(images)) = earlier
            && !images.images.is_empty()
        {
            self.rows.insert(earlier.index, images);
        }
        if earlier.0.map(|row| row.table) != row.map(|row| row.table) {
            self.rows.clear();
        }
        let known = row.and_then(|row| self.rows.remove(&row.index));
        let known = known.filter(is_element);
        self.read = Some(known.unwrap_or_else(|| ElementImages::new(element)));
        self.row = row;
    }

    /// Forgets the images of the row that was read last, because it has its place.
    pub fn forget_row(&mut self) {
        if self.row.is_some() {
            self.read = None;
        }
    }

    /// Returns the width and the height in pixels of the box of an image, or `None` to show its
    /// alternative text.
    ///
    /// `density` is the number of pixels in a density-independent pixel.
    pub fn box_of(&mut self, request: &ImageRequest, density: f64) -> Option<(f64, f64)> {
        let read = self.read.as_mut()?;
        let index = read
            .images
            .binary_search_by_key(&request.record, |image| image.record);
        let index = index.ok()?;
        let image = &read.images[index];
        let found = if let Some(shown) = &self.shown {
            shown.get(&image.record).copied()
        } else {
            self.sizes.box_of(image, request, density, || {
                let bytes = ASKED.with_borrow_mut(|asked| {
                    let mut link = asked
                        .as_ref()
                        .and_then(|asked| asked.link_destination.clone());
                    let bytes = bytes(image, asked.as_ref(), &mut link);
                    *asked = Some(image.clone());
                    bytes
                });
                callbacks::image_size(&bytes, request)
            })
        };
        read.boxes[index] = found;
        found.map(|found| (found.width, found.height))
    }
}

/// An image that has a box in an element.
#[derive(Clone)]
pub struct PlacedImage {
    pub image: Image,
    /// The offset in the text of the element of the U+FFFC that stands for the image.
    pub text_offset: u32,
    /// The number of the loader that sized the image, and that no other loader has.
    pub loader: u32,
    /// The box that the layout got for the image, before it is rounded.
    pub laid_out: ImageBox,
    /// The box in whole pixels from the top left corner of the element.
    ///
    /// On a card, it is where the box lies before the reader scrolls the card.
    pub frame: Frame,
    /// Whether the image lies on the card of a table, which moves and hides it.
    pub is_on_card: bool,
}

impl PlacedImage {
    /// Returns those of the images read last that have a box in the layout of their element, in the
    /// order of the text.
    ///
    /// `attachments` are those of the element's text, and `groups` the line groups of its paragraphs.
    /// `is_on_card` tells whether the element is a row of a table.
    pub fn all_in(
        images: &Images,
        attachments: &[Attachment],
        layout: &ElementLayout,
        groups: &[CheckedLineGroups<'_>],
        is_on_card: bool,
    ) -> Box<[Self]> {
        let loader = images.loader;
        let Some(read) = images.read.as_ref().filter(|read| !read.images.is_empty()) else {
            return Box::default();
        };
        let (images, boxes_of_images) = (&read.images, &read.boxes);
        let mut placed: Vec<Self> = Vec::new();
        for line in &layout.fragment.lines {
            for (group, index) in drawing::parts(line) {
                let Some(group) = groups[line.paragraph].group(group) else {
                    continue;
                };
                let Some(part) = group.line(index) else {
                    continue;
                };
                let boxes = group.inline_boxes_of(&part);
                for inline_box in boxes.filter(|inline_box| inline_box.is_attachment) {
                    let offset = inline_box.object_id;
                    let index = images.binary_search_by_key(&offset, |image| image.offset);
                    let Some((index, laid_out)) = index
                        .ok()
                        .and_then(|index| Some((index, boxes_of_images[index]?)))
                    else {
                        continue;
                    };
                    let attachment = attachments.binary_search_by_key(&offset, |a| a.identity);
                    let Ok(attachment) = attachment else {
                        continue;
                    };
                    let left = (f64::from(inline_box.left) + line.x_offset).round();
                    let top = (line.baseline - f64::from(inline_box.height)).round();
                    let width = f64::from(inline_box.right - inline_box.left);
                    let height = f64::from(inline_box.height + inline_box.depth);
                    let text_offset = attachments[attachment].offset;
                    let place = placed.partition_point(|image| image.text_offset < text_offset);
                    let image = Self {
                        image: images[index].clone(),
                        text_offset,
                        loader,
                        laid_out,
                        frame: Frame {
                            left,
                            top,
                            right: left + width.round().max(1.0),
                            bottom: top + height.round().max(1.0),
                        },
                        is_on_card,
                    };
                    placed.insert(place, image);
                }
            }
        }
        placed.into()
    }

    /// Adds the image to some bytes, in an element that starts at a height of the document.
    ///
    /// Every number starts with its highest byte and has 32 bits, except for the id of the block,
    /// which comes first and has 64. The offset of the image in the source text and the left, top,
    /// right and bottom edge of its box follow, and then the largest width and height that the box
    /// can get. The next byte is 0 for a box in the size that the app gave, 1 for one in the shape
    /// of the latest picture and 2 for one that needs another layout for a picture. The one after it
    /// is 1 for an image on the card of a table and otherwise 0. At last come the image's
    /// [`bytes`].
    ///
    /// `is_current` tells whether the box needs no other layout for the pictures so far.
    /// `known` is the image that Kotlin has for the same block and offset, and `link` the link
    /// around the image that was added before.
    pub fn write(
        &self,
        block: u64,
        top: f64,
        is_current: bool,
        known: Option<&Image>,
        link: &mut Option<Arc<str>>,
        to: &mut Vec<u8>,
    ) {
        to.extend(block.to_be_bytes());
        to.extend(self.image.offset.to_be_bytes());
        let frame = self.frame;
        let top = f64::from(whole(top));
        for edge in [frame.left, top + frame.top, frame.right, top + frame.bottom] {
            to.extend(whole(edge).to_be_bytes());
        }
        let width = self.laid_out.largest_width.round().max(1.0);
        let height = self.laid_out.largest_height.round().max(1.0);
        to.extend(whole(width).to_be_bytes());
        to.extend(whole(height).to_be_bytes());
        to.push(match self.laid_out.shape {
            BoxShape::App => 0,
            BoxShape::Picture | BoxShape::Assumed if is_current => 1,
            BoxShape::Picture | BoxShape::Assumed => 2,
        });
        to.push(self.is_on_card.into());
        to.extend(bytes(&self.image, known, link));
    }
}

/// Returns what the Kotlin class `ImageReader` reads as an image.
///
/// The first byte is 1 for an image that is alone and otherwise 0. The address, the title, the
/// alternative text and the destination of the link follow. Each starts with the number of its bytes
/// in UTF-8, which has 32 bits and starts with its highest byte. The number is -1 for a text that
/// the image does not have.
///
/// An address can hold a whole picture, so nothing but the byte [`KNOWN`] stands for an image that
/// equals `known`, which is the one that the reader has in its place.
///
/// A link can hold many images and have a long destination, so only the first of them brings it. The
/// others have [`SAME_LINK`] there. `link` is the link that the reader got last.
fn bytes(image: &Image, known: Option<&Image>, link: &mut Option<Arc<str>>) -> Vec<u8> {
    let destination = image.link_destination.as_ref();
    if known == Some(image) {
        if destination.is_some() {
            *link = destination.cloned();
        }
        return vec![KNOWN];
    }
    let mut bytes = vec![image.is_alone.into()];
    let is_same_link = destination
        .zip(link.as_ref())
        .is_some_and(|(destination, link)| Arc::ptr_eq(destination, link));
    let texts = [
        Some(&*image.source),
        image.title.as_deref(),
        Some(&*image.alternative_text),
        destination.map(|destination| &**destination),
    ];
    let count = if is_same_link { 3 } else { 4 };
    for text in &texts[..count] {
        let length = text.map_or(-1, |text| i32::try_from(text.len()).unwrap_or(0));
        bytes.extend(length.to_be_bytes());
        if let Some(text) = text.filter(|_| length > 0) {
            bytes.extend(text.as_bytes());
        }
    }
    if is_same_link {
        bytes.extend(SAME_LINK.to_be_bytes());
    } else if destination.is_some() {
        *link = destination.cloned();
    }
    bytes
}
