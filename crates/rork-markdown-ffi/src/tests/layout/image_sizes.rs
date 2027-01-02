//! Tests that give images boxes through the exports.

use super::document::{TestDocument, output, value};
use super::*;

const LINE: RmdImageRoom = RmdImageRoom {
    maximum_width: 300.0,
    line_height: 20.0,
    is_in_cell: false,
    cell_point_size: 0.0,
    cell_column_share: 0.0,
};

/// Sizes from the exports, which are freed when they are dropped.
struct Sizes(*mut RmdImageSizes);

impl Sizes {
    fn get(&self) -> Option<&RmdImageSizes> {
        // SAFETY: Only `drop` frees the sizes.
        unsafe { self.0.as_ref() }
    }

    /// Returns the sizes with that of a picture, or `None` when it tells nothing new.
    fn with(&self, source: &str, size: (f64, f64)) -> Option<Self> {
        let (width, height) = size;
        // SAFETY: The sizes and the address are readable.
        let sizes = value(|sizes| unsafe {
            rmd_image_sizes_with_picture(
                self.get(),
                source.as_ptr(),
                source.len(),
                width,
                height,
                sizes,
            )
        });
        (!sizes.is_null()).then_some(Self(sizes))
    }

    /// Returns the box of an image on a line of 300 points between letters of 20 points.
    fn box_of(&self, source: &str, is_alone: bool) -> (f64, f64) {
        self.box_in(&LINE, source, is_alone)
    }

    fn box_in(&self, room: &RmdImageRoom, source: &str, is_alone: bool) -> (f64, f64) {
        let mut height = MaybeUninit::uninit();
        // SAFETY: The sizes and the address are readable.
        let width = value(|width| unsafe {
            let (bytes, length) = (source.as_ptr(), source.len());
            let height = Some(&mut height);
            rmd_image_sizes_box(
                self.get(),
                bytes,
                length,
                is_alone,
                Some(room),
                width,
                height,
            )
        });
        // SAFETY: The export wrote both numbers.
        (width, unsafe { height.assume_init() })
    }
}

impl Drop for Sizes {
    fn drop(&mut self) {
        // SAFETY: The sizes came from an export.
        let status = unsafe { rmd_image_sizes_free(Some(&mut self.0)) };
        assert_eq!((status, self.0), (RMD_OK, ptr::null_mut()));
    }
}

#[test]
fn a_box_follows_the_picture_and_the_earlier_sizes_stay() {
    let nothing = Sizes(ptr::null_mut());
    assert_eq!(nothing.box_of("a", true), (300.0, 200.0));
    assert_eq!(nothing.box_of("a", false), (20.0, 20.0));

    let Some(known) = nothing.with("a", (90.0, 20.0)) else {
        panic!("a first picture tells its size");
    };
    assert_eq!(known.box_of("a", true), (90.0, 20.0));
    assert_eq!(known.box_of("b", true), (300.0, 200.0));
    assert!(known.with("a", (45.0, 10.0)).is_none());
    assert!(known.with("a", (0.0, 10.0)).is_none());

    let Some(later) = known.with("a", (100.0, 100.0)) else {
        panic!("a picture of another shape is new");
    };
    assert_eq!(later.box_of("a", true), (100.0, 100.0));
    assert_eq!(known.box_of("a", true), (90.0, 20.0));
}

#[test]
fn a_box_in_a_cell_depends_on_the_share_of_its_column() {
    let room = |cell_column_share| RmdImageRoom {
        maximum_width: 256.0,
        is_in_cell: true,
        cell_point_size: 16.0,
        cell_column_share,
        ..LINE
    };
    let nothing = Sizes(ptr::null_mut());
    assert_eq!(nothing.box_in(&room(150.0), "a", true), (20.0, 20.0));

    let Some(known) = nothing.with("a", (600.0, 300.0)) else {
        panic!("a first picture tells its size");
    };
    assert_eq!(known.box_in(&room(150.0), "a", true), (150.0, 75.0));
    assert_eq!(known.box_in(&room(50.0), "a", true), (128.0, 64.0));
    assert_eq!(known.box_in(&room(150.0), "a", false), (40.0, 20.0));
}

#[test]
fn a_document_keeps_the_sizes_of_the_images_that_it_has() {
    let nothing = Sizes(ptr::null_mut());
    let known = nothing.with("a", (90.0, 20.0));
    let Some(known) = known.and_then(|known| known.with("b", (90.0, 20.0))) else {
        panic!("both pictures tell their sizes");
    };
    let kept_in = |text| {
        let document = TestDocument::new(text);
        // SAFETY: The sizes and the document are valid.
        Sizes(value(|sizes| unsafe {
            rmd_image_sizes_in_document(known.get(), document.get(), sizes)
        }))
    };
    assert!(kept_in("y\n").0.is_null());
    let kept = kept_in("- x\n- ![](b)\n\ny\n");
    assert_eq!(kept.box_of("a", true), (300.0, 200.0));
    assert_eq!(kept.box_of("b", true), (90.0, 20.0));
}

#[test]
fn the_image_exports_need_their_arguments() {
    let (invalid, null) = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    let (bytes, nan) = ([0xFF_u8], f64::NAN);
    // SAFETY: Null arguments need nothing else, and the other ones are valid.
    unsafe {
        let without_width = RmdImageRoom {
            maximum_width: nan,
            ..LINE
        };
        let without_letters = RmdImageRoom {
            is_in_cell: true,
            ..LINE
        };
        for (source, length, room) in [
            (ptr::null(), 1, Some(&LINE)),
            (bytes.as_ptr(), 1, Some(&LINE)),
            (bytes.as_ptr(), 0, Some(&without_width)),
            (bytes.as_ptr(), 0, Some(&without_letters)),
            (bytes.as_ptr(), 0, None),
        ] {
            let mut height = MaybeUninit::uninit();
            let height = Some(&mut height);
            let width =
                output(|out| rmd_image_sizes_box(None, source, length, true, room, out, height));
            assert_eq!(width, (invalid, 0.0));
        }
        let room = Some(&LINE);
        let width =
            output(|out| rmd_image_sizes_box(None, bytes.as_ptr(), 0, true, room, out, None));
        assert_eq!(width, (invalid, 0.0));
        let images =
            output(|out| rmd_text_element_images_without_text(None, ptr::null_mut(), 0, out));
        assert_eq!(images, (invalid, 0));
        let sizes = output(|out| rmd_image_sizes_with_picture(None, null, 1, 1.0, 1.0, out));
        assert_eq!(sizes, (invalid, null.cast()));
        let sizes = output(|out| rmd_image_sizes_in_document(None, None, out));
        assert_eq!(sizes, (invalid, null.cast()));
        assert_eq!(rmd_image_sizes_free(None), invalid);
        assert_eq!(rmd_image_sizes_free(Some(&mut ptr::null_mut())), RMD_OK);
    }
}
