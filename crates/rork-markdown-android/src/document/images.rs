//! The images of a document, which the app loads once their boxes come near the window.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_layout::document::KeptTexts;
use rork_markdown_layout::element_layout::ElementLayouts;
use rork_markdown_layout::images::{Image, ImageSizes};

use super::{Document, count, text, with_document};
use crate::call;
use crate::drawing::whole;
use crate::images::Images;
use crate::jni::{NativeMethod, RawEnvironment, Reference};

/// The images that Kotlin has, by the ids of their blocks and their offsets in the source text.
pub type SentImages = HashMap<(u64, u32), Image>;

/// Returns the functions that `CoreLibrary` declares for the images of a document.
pub fn functions() -> [NativeMethod; 5] {
    [
        NativeMethod::new(c"documentShowImages", c"(JZ)V", show as *const _),
        NativeMethod::new(c"documentImageLoaded", c"(JJIIIII)Z", did_load as *const _),
        NativeMethod::new(c"documentImageFailed", c"(J[B)V", did_fail as *const _),
        NativeMethod::new(c"documentRetryImages", c"(J)V", retry as *const _),
        NativeMethod::new(c"documentImages", c"(JII)[B", places as *const _),
    ]
}

impl Document {
    /// Gives every image a box in the size of another loader, or shows the alternative texts of all
    /// of them.
    ///
    /// The document forgets which images failed.
    fn show_images(&mut self, shows_images: bool) {
        self.image_loader = self.image_loader.wrapping_add(1);
        self.images = shows_images.then(ImageSizes::default);
        self.follow_images(None);
    }

    /// Notes the size of a picture that the app loaded for a room, both in pixels, so that its box
    /// takes the shape of the picture.
    ///
    /// The image is one of those that Kotlin read last. Returns whether the text needs another
    /// layout.
    fn image_loaded(&mut self, id: (u64, u32), size: (f64, f64), room: (f64, f64)) -> bool {
        let (Some(image), Some(images)) = (self.sent_images.get(&id), &mut self.images) else {
            return false;
        };
        let source = Arc::clone(&image.source);
        let is_new = images.learn(&source, size, room);
        if is_new {
            self.follow_images(Some(&source));
        }
        is_new
    }

    /// Shows the alternative texts of the images with an address from now on.
    fn image_failed(&mut self, source: &str) {
        if self
            .images
            .as_mut()
            .is_some_and(|images| images.fail(source))
        {
            self.follow_images(Some(source));
        }
    }

    /// Gives the images that failed their boxes again.
    fn retry_images(&mut self) {
        let images = self.images.as_mut();
        if images.is_some_and(ImageSizes::forget_failures) {
            self.follow_images(None);
        }
    }

    /// Returns what a layout knows about the images, or `None` when they show their alternative
    /// texts.
    pub(super) fn images_to_size(&self) -> Option<Images> {
        Some(Images::new(self.images.clone()?, self.image_loader))
    }

    /// Forgets the pictures of the images that a replaced text no longer has.
    pub(super) fn forget_earlier_images(&mut self) {
        let Some(sizes) = &mut self.images else {
            return;
        };
        let mut sources = Vec::new();
        for index in 0..self.content.part_count() {
            let Some((_, part)) = self.content.part(index) else {
                continue;
            };
            for element in part.elements() {
                if element.has_images {
                    sources.extend(Image::all_in(element).into_iter().map(|image| image.source));
                }
            }
        }
        sizes.retain(sources);
        let images = self.images_to_size();
        if let Some(shown) = &mut self.shown {
            shown.elements.set_images(images);
        }
    }

    /// Lets the text with images wait for another layout.
    ///
    /// With a `source`, only images with that address changed.
    fn follow_images(&mut self, source: Option<&str>) {
        let images = self.images_to_size();
        if let Some(shown) = &mut self.shown {
            shown.elements.set_images(images);
            let mut elements = ElementLayouts::new(&mut shown.elements);
            let change = shown.layout.images_changed(source, &mut elements);
            shown.kept = KeptTexts::default();
            shown.stops.forget_texts();
            shown.follow(change);
        }
    }

    /// Returns the images whose boxes overlap some heights, from top to bottom, as bytes and as what
    /// Kotlin has once it read them.
    ///
    /// A paragraph keeps its boxes until it has another layout. Those that an earlier loader sized
    /// are left out, because the current one may not want to load their images.
    ///
    /// Their number comes first in 32 bits, with its highest byte first. Then follow the bytes of
    /// each [`PlacedImage`](crate::images::PlacedImage).
    fn image_places(&self, heights: Range<f64>) -> (Vec<u8>, SentImages) {
        let mut images = Vec::new();
        let mut sent = SentImages::new();
        let mut found = 0;
        let mut link = None;
        if let Some((shown, sizes)) = self.shown.as_ref().zip(self.images.as_ref()) {
            let density = shown.elements.sizes().density;
            for place in shown.layout.fragments(heights.clone()) {
                let top = f64::from(whole(place.top));
                let Some(fragment) = &place.fragment.value else {
                    continue;
                };
                let images_there = fragment.images.iter();
                for image in images_there.filter(|image| image.loader == self.image_loader) {
                    let frame = image.frame;
                    if top + frame.top < heights.end && top + frame.bottom > heights.start {
                        let id = (place.id.block, image.image.offset);
                        let known = self.sent_images.get(&id);
                        let is_current = sizes.is_current(&image.image, &image.laid_out, density);
                        image.write(id.0, place.top, is_current, known, &mut link, &mut images);
                        sent.insert(id, image.image.clone());
                        found += 1;
                    }
                }
            }
        }
        let mut bytes = count(found).to_be_bytes().to_vec();
        bytes.extend(images);
        (bytes, sent)
    }
}

/// Sets whether a document shows images, as [`Document::show_images`] describes it.
unsafe extern "system" fn show(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    shows_images: bool,
) {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.show_images(shows_images);
                Ok(())
            })
        });
    }
}

/// Notes the size of a picture, as [`Document::image_loaded`] describes it.
unsafe extern "system" fn did_load(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    block: i64,
    offset: i32,
    width: i32,
    height: i32,
    room_width: i32,
    room_height: i32,
) -> bool {
    let id = (block.cast_unsigned(), offset.cast_unsigned());
    let size = (width.into(), height.into());
    let room = (room_width.into(), room_height.into());
    // SAFETY: As in `show`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                Ok(document.image_loaded(id, size, room))
            })
        })
    }
}

/// Notes that the picture at an address cannot be shown.
unsafe extern "system" fn did_fail(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    source: Reference,
) {
    // SAFETY: As in `show`.
    unsafe {
        call(environment, |environment| {
            let source = text::read(environment, source)?;
            with_document(document, |document| {
                document.image_failed(&source);
                Ok(())
            })
        });
    }
}

/// Lets the app load the images again that failed.
unsafe extern "system" fn retry(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) {
    // SAFETY: As in `show`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.retry_images();
                Ok(())
            })
        });
    }
}

/// Returns the images in some heights, as [`Document::image_places`] describes them.
unsafe extern "system" fn places(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    top: i32,
    bottom: i32,
) -> Reference {
    // SAFETY: As in `show`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                let heights = f64::from(top)..f64::from(bottom);
                let (bytes, sent) = document.image_places(heights);
                let bytes = environment.byte_array(&bytes)?;
                document.sent_images = sent;
                Ok(bytes)
            })
        })
    }
}
