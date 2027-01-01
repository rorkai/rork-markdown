//! The exports that give the images of a document a box while the app does not know their sizes.

use std::mem::{self, MaybeUninit};
use std::ptr;
use std::sync::Arc;

use rork_markdown_layout::block_text::ImageRequest;
use rork_markdown_layout::images::{Image, ImageSizes};

use super::document::{RmdDocumentLayout, write};
use super::values;
use crate::{Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus};
use crate::{clear, guarded, panic_if_selected};

/// The length of a point in the units of a host, which gives all lengths in points.
const POINT_LENGTH: f64 = 1.0;

/// The room of a picture that no loader shrank or enlarged to fit.
const ANY_ROOM: (f64, f64) = (f64::INFINITY, f64::INFINITY);

/// What a document knows about the sizes of its pictures, by the addresses of their images.
///
/// `rmd_image_sizes_with_picture` and `rmd_image_sizes_in_document` create one, and
/// `rmd_image_sizes_free` frees it. It never changes, so a layout on another thread can go on with
/// it while the document learns more, and any number of threads can use it at the same time. The host
/// never reads its fields.
#[derive(Debug)]
pub struct RmdImageSizes {
    sizes: ImageSizes,
}

/// Gives the box of an image whose size the app does not know.
///
/// `source` points to the `length` UTF-8 bytes of the address of the image. `is_alone` tells whether
/// the image shares its line with no text. The line is `maximum_width` points wide, and a line of
/// letters around the image is `line_height` points high. `sizes` is null when the document knows no
/// size yet.
///
/// Until the size of the picture is known, an image that is alone gets a box in the shape 3:2, as
/// wide as its line but at most 480 points wide and 320 points high. One between words gets a square
/// as high as the letters. After that, the box has the shape of the picture. An image that is alone
/// is then at most as wide as its line and at most twice as high as that, and one between words at
/// most as high as the letters. A smaller picture shows at its own size.
///
/// On `RMD_OK`, `*out_width` and `*out_height` hold the size of the box in points. The call returns
/// `RMD_INVALID_ARGUMENT` when an output is null, when `source` is null although `length` is not 0,
/// when the bytes are not UTF-8 and when a number is not finite and larger than 0. Any other status
/// than `RMD_OK` leaves both at 0.
///
/// # Safety
///
/// `sizes` is null or from `rmd_image_sizes_with_picture` or `rmd_image_sizes_in_document`, and
/// nothing frees it during the call. `source` points to `length` readable bytes that stay unchanged
/// during the call, unless `length` is 0. `out_width` and `out_height` are null or point to aligned
/// storage for a number, which may be uninitialized. The two do not overlap, and nothing else uses
/// them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_image_sizes_box(
    sizes: Option<&RmdImageSizes>,
    source: *const u8,
    length: usize,
    is_alone: bool,
    maximum_width: f64,
    line_height: f64,
    out_width: Option<&mut MaybeUninit<f64>>,
    out_height: Option<&mut MaybeUninit<f64>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let outputs = clear(out_width, 0.0).zip(clear(out_height, 0.0));
        // SAFETY: The caller guarantees that `source` points to `length` readable bytes.
        let source = unsafe { address(source, length) };
        let (Some((out_width, out_height)), Some(source)) = (outputs, source) else {
            return RMD_INVALID_ARGUMENT;
        };
        if ![maximum_width, line_height].into_iter().all(is_length) {
            return RMD_INVALID_ARGUMENT;
        }
        panic_if_selected(Function::ImageSizesBox);
        let request = ImageRequest {
            record: 0,
            maximum_width,
            line_height,
            cell: None,
        };
        let nothing = ImageSizes::default();
        let sizes = sizes.map_or(&nothing, |sizes| &sizes.sizes);
        let Some(image) = sizes.box_of_unknown(source, is_alone, &request, POINT_LENGTH) else {
            return RMD_INVALID_ARGUMENT;
        };
        (*out_width, *out_height) = (image.width, image.height);
        RMD_OK
    })
}

/// Adds the size of the picture at an address to what a document knows.
///
/// `source` points to the `length` UTF-8 bytes of the address. The picture is `width` points wide
/// and `height` points high, which is its own size and not that of a copy for a smaller box. `sizes`
/// is null when the document knows no size yet, and it stays as it is.
///
/// The same address can be in several places, and the largest picture counts unless the address has a
/// picture of another shape by now.
///
/// On `RMD_OK`, `*out_sizes` holds what the document then knows, which the caller owns and frees with
/// `rmd_image_sizes_free`. It is null when the size tells nothing new, so the document needs no other
/// layout. A size that is not finite and larger than 0 tells nothing. The call returns
/// `RMD_INVALID_ARGUMENT` when `out_sizes` is null, when `source` is null although `length` is not 0
/// and when the bytes are not UTF-8. Any other status than `RMD_OK` leaves `*out_sizes` null.
///
/// # Safety
///
/// `sizes` and `source` are as for `rmd_image_sizes_box`. `out_sizes` is null or points to aligned
/// storage for a pointer, which may be uninitialized and which nothing else uses during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_image_sizes_with_picture(
    sizes: Option<&RmdImageSizes>,
    source: *const u8,
    length: usize,
    width: f64,
    height: f64,
    out_sizes: Option<&mut MaybeUninit<*mut RmdImageSizes>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_sizes = clear(out_sizes, ptr::null_mut());
        // SAFETY: As in `rmd_image_sizes_box`.
        let source = unsafe { address(source, length) };
        let (Some(out_sizes), Some(source)) = (out_sizes, source) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::ImageSizesWithPicture);
        let mut sizes = sizes.map_or_else(ImageSizes::default, |sizes| sizes.sizes.clone());
        if sizes.learn(&Arc::from(source), (width, height), ANY_ROOM) {
            *out_sizes = Box::into_raw(Box::new(RmdImageSizes { sizes }));
        }
        RMD_OK
    })
}

/// Gives what a document knows about the pictures that its text still has.
///
/// A host calls it after another text took the place of the earlier one, because an address can hold
/// a whole picture and the document would keep those of every text that it ever had. `sizes` stays as
/// it is. The time that the call takes grows with the elements of the document, and with the text of
/// those that hold images.
///
/// On `RMD_OK`, `*out_sizes` holds sizes that the caller owns and frees with `rmd_image_sizes_free`,
/// or null when the text has none of the pictures. The call returns `RMD_INVALID_ARGUMENT` when an
/// argument is null, `RMD_RECURSIVE_CALL` during another call on the document and `RMD_POISONED`
/// after a panic of the document. Any other status than `RMD_OK` leaves `*out_sizes` null.
///
/// # Safety
///
/// `sizes` is as for `rmd_image_sizes_box`. `layout` is null or a document from
/// `rmd_document_layout_create` that no other thread uses. `out_sizes` is null or points to aligned
/// storage for a pointer, which may be uninitialized and which nothing else uses during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_image_sizes_in_document(
    sizes: Option<&RmdImageSizes>,
    layout: Option<&RmdDocumentLayout>,
    out_sizes: Option<&mut MaybeUninit<*mut RmdImageSizes>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_sizes = clear(out_sizes, ptr::null_mut());
        let (Some(sizes), Some(layout), Some(out_sizes)) = (sizes, layout, out_sizes) else {
            return RMD_INVALID_ARGUMENT;
        };
        let known = layout.read_layout(Function::ImageSizesInDocument, |layout| {
            let blocks = layout.blocks();
            let elements = blocks.flat_map(|block| layout.elements_of(block.id));
            let images = elements
                .filter(|element| element.has_images)
                .flat_map(|element| Image::all_in(element));
            let mut sizes = sizes.sizes.clone();
            sizes.retain(images.map(|image| image.source));
            if sizes.is_empty() {
                ptr::null_mut()
            } else {
                Box::into_raw(Box::new(RmdImageSizes { sizes }))
            }
        });
        write(known, out_sizes)
    })
}

/// Frees what a document knows about its pictures, and sets the caller's pointer to null.
///
/// A null `sizes` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. If freeing it panics, the call returns `RMD_PANIC` and the pointer is null
/// anyway.
///
/// # Safety
///
/// `sizes` is null or points to a null pointer or to sizes from `rmd_image_sizes_with_picture` or
/// `rmd_image_sizes_in_document` that no other call uses and nothing else frees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_image_sizes_free(sizes: Option<&mut *mut RmdImageSizes>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = sizes else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that the pointer is from this library and that nothing
            // else uses or frees the sizes.
            let _freed = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::ImageSizesFree);
        }
        RMD_OK
    })
}

/// Returns the address of an image, or `None` for a null pointer with a length and for bytes that are
/// not UTF-8.
///
/// # Safety
///
/// `source` points to `length` readable bytes that stay unchanged during the call, unless `length`
/// is 0.
unsafe fn address<'a>(source: *const u8, length: usize) -> Option<&'a str> {
    // SAFETY: The caller guarantees that `source` points to `length` readable bytes.
    let bytes = unsafe { values(source, length) }?;
    str::from_utf8(bytes).ok()
}

fn is_length(length: f64) -> bool {
    length.is_finite() && length > 0.0
}
