//! The images of an element and the sizes of their boxes.

use std::cell::Cell;
use std::sync::Arc;

use rork_markdown_core::{MathDelimiters, Parser};
use rork_markdown_layout::block_text::{CellRoom, ImageRequest};
use rork_markdown_layout::content::DocumentContent;
use rork_markdown_layout::images::{BoxShape, Image, ImageBox, ImageSize, ImageSizes};

const REQUEST: ImageRequest = ImageRequest {
    record: 0,
    maximum_width: 300.0,
    line_height: 20.0,
    cell: None,
};

/// Returns the images in the first element of a text that can go on.
fn images(markdown: &str) -> Vec<Image> {
    let mut parser = Parser::with_math(MathDelimiters::ALL);
    let _ = parser.push(markdown.as_bytes());
    let mut content = DocumentContent::new();
    content.update(&mut parser);
    let part = content.part(0);
    part.map_or_default(|(_, elements)| Image::all_in(&elements.elements()[0]))
}

/// Returns the box of an image that is alone in its paragraph or stands beside a word.
fn box_of(sizes: &ImageSizes, is_alone: bool, size: ImageSize) -> Option<(f64, f64)> {
    whole_box_of(sizes, is_alone, size).map(|image| (image.width, image.height))
}

fn whole_box_of(sizes: &ImageSizes, is_alone: bool, size: ImageSize) -> Option<ImageBox> {
    let text = if is_alone { "![a](b)\n" } else { "x ![a](b)\n" };
    sizes.box_of(&images(text)[0], &REQUEST, 1.0, || size)
}

/// Returns what a document knows after a picture of some size was loaded for a box, or `None` when
/// it learned nothing.
fn after_picture(size: (f64, f64), is_alone: bool) -> Option<ImageSizes> {
    let mut sizes = ImageSizes::default();
    let room = whole_box_of(&sizes, is_alone, ImageSize::Unknown)?;
    let room = (room.largest_width, room.largest_height);
    sizes.learn(&Arc::from("b"), size, room).then_some(sizes)
}

#[test]
fn an_image_tells_its_address_its_texts_and_the_link_around_it() {
    let text = "[x](/y) ![A *big*\ntree](a\\_b.jpg \"Oak &amp; ivy\") [![](c)](/d) ![e](f)\n";
    let found = images(text);
    let described: Vec<_> = found
        .iter()
        .map(|image| {
            (
                &*image.source,
                image.title.as_deref(),
                image.alternative_text.as_str(),
                image.link_destination.as_deref(),
            )
        })
        .collect();
    let expected = [
        ("a_b.jpg", Some("Oak & ivy"), "A big tree", None),
        ("c", None, "", Some("/d")),
        ("f", None, "e", None),
    ];
    assert_eq!(described, expected);
    assert_eq!(found[0].offset, 8);
}

#[test]
fn an_image_is_alone_without_text_on_its_line() {
    let cases: [(&str, &[bool]); 10] = [
        ("![a](b)\n", &[true]),
        ("![a](b) [![c](d)](e)\n", &[true, true]),
        ("Look: ![a](b)\n", &[false]),
        ("![a](b)\nA tree\n", &[true]),
        ("- ![a](b)\n", &[true]),
        ("![a ![b](c)](d)\n", &[true]),
        ("![a](b) ![c](d", &[true]),
        ("a<br>![a](b)\n", &[false]),
        ("| ![a](b) | x |\n|-|-|\n", &[true]),
        ("| ![a](b)<br>x ![a](b) |\n|-|\n", &[true, false]),
    ];
    for (text, expected) in cases {
        let alone: Vec<_> = images(text).iter().map(|image| image.is_alone).collect();
        assert_eq!(alone, expected, "{text}");
    }
}

#[test]
fn a_known_size_shrinks_to_the_line_and_an_invalid_one_shows_the_alternative_text() {
    let sizes = ImageSizes::default();
    let known = |width, height| box_of(&sizes, true, ImageSize::Known(width, height));
    assert_eq!(known(200.0, 900.0), Some((200.0, 900.0)));
    assert_eq!(known(600.0, 100.0), Some((300.0, 50.0)));
    assert_eq!(known(0.0, 0.0), None);
    assert_eq!(known(f64::INFINITY, 10.0), None);
}

#[test]
fn a_picture_of_unknown_size_gets_the_same_box_on_every_platform() {
    let sizes = ImageSizes::default();
    assert_eq!(
        box_of(&sizes, true, ImageSize::Unknown),
        Some((300.0, 200.0))
    );
    assert_eq!(
        box_of(&sizes, false, ImageSize::Unknown),
        Some((20.0, 20.0))
    );
    let wide = ImageRequest {
        maximum_width: 3_000.0,
        ..REQUEST
    };
    let image = &images("![a](b)\n")[0];
    let size = sizes.box_of(image, &wide, 2.0, || ImageSize::Unknown);
    assert_eq!(
        size.map(|size| (size.width, size.height)),
        Some((960.0, 640.0))
    );
}

#[test]
fn a_box_takes_the_shape_of_the_picture() {
    let cases = [
        ((300.0, 100.0), (300.0, 100.0), (60.0, 20.0)),
        ((300.0, 600.0), (300.0, 600.0), (10.0, 20.0)),
        ((60.0, 600.0), (60.0, 600.0), (2.0, 20.0)),
        ((1_200.0, 900.0), (300.0, 225.0), (20.0 * 4.0 / 3.0, 20.0)),
        ((100.0, 50.0), (100.0, 50.0), (40.0, 20.0)),
        ((10.0, 5.0), (10.0, 5.0), (10.0, 5.0)),
    ];
    for (picture, alone, between_words) in cases {
        let sizes = after_picture(picture, true).unwrap();
        for (is_alone, expected) in [(true, alone), (false, between_words)] {
            let found = whole_box_of(&sizes, is_alone, ImageSize::Unknown).unwrap();
            assert_eq!((found.width, found.height), expected, "{picture:?}");
            assert_eq!(found.shape, BoxShape::Picture);
            let image = &images(if is_alone { "![a](b)\n" } else { "x ![a](b)\n" })[0];
            assert!(sizes.is_current(image, &found, 1.0));
            let mut later = sizes.clone();
            assert!(later.learn(&image.source, (2_000.0, 10.0), (300.0, 600.0)));
            assert!(!later.is_current(image, &found, 1.0));
        }
        let known = whole_box_of(&sizes, true, ImageSize::Known(30.0, 40.0)).unwrap();
        assert_eq!((known.width, known.height), (30.0, 40.0));
        assert_eq!(known.shape, BoxShape::App);
    }
}

/// The text is as wide as on a phone and has 17 points, in two columns with 12 points of space on
/// each side.
#[test]
fn a_box_in_a_cell_does_not_depend_on_the_width_of_its_column() {
    let in_cell = ImageRequest {
        maximum_width: 272.0,
        cell: Some(CellRoom {
            point_size: 17.0,
            column_share: 161.0,
        }),
        ..REQUEST
    };
    let image = |is_alone| images(if is_alone { "![a](b)\n" } else { "x ![a](b)\n" }).remove(0);
    let find = |sizes: &ImageSizes, is_alone| {
        let found = sizes.box_of(&image(is_alone), &in_cell, 1.0, || ImageSize::Unknown);
        found.unwrap()
    };
    let unknown = ImageSizes::default();
    let unknown_boxes = [true, false].map(|is_alone| {
        let found = find(&unknown, is_alone);
        (found.width, found.height)
    });
    assert_eq!(unknown_boxes, [(20.0, 20.0), (20.0, 20.0)]);

    let room = find(&unknown, true);
    let room = (room.largest_width, room.largest_height);
    assert_eq!(room, (272.0, 322.0));
    let cases = [
        ((76.0, 20.0), (76.0, 20.0)),
        ((146.0, 20.0), (146.0, 20.0)),
        ((48.0, 48.0), (48.0, 48.0)),
        ((1_170.0, 2_532.0), (149.0, 322.0)),
        ((1_600.0, 900.0), (161.0, 91.0)),
        ((600.0, 60.0), (272.0, 27.0)),
    ];
    for (picture, expected) in cases {
        let scale = (room.0 / picture.0).min(room.1 / picture.1).min(1.0);
        let loaded = (picture.0 * scale, picture.1 * scale);
        for (size, room) in [(picture, (f64::INFINITY, f64::INFINITY)), (loaded, room)] {
            let mut sizes = ImageSizes::default();
            assert!(sizes.learn(&Arc::from("b"), size, room));
            let found = find(&sizes, true);
            assert_eq!(
                (found.width.round(), found.height.round()),
                expected,
                "{picture:?}"
            );
            assert!(sizes.is_current(&image(true), &found, 1.0));
            assert!(find(&sizes, false).height <= 20.0);
        }
    }
}

/// A loader shrinks a picture to its room, so the same picture can come in several sizes.
#[test]
fn the_picture_with_the_most_pixels_gives_the_shape() {
    let mut sizes = after_picture((27.0, 20.0), false).unwrap();
    let source = Arc::from("b");
    let alone = |sizes: &ImageSizes| box_of(sizes, true, ImageSize::Unknown).unwrap();
    assert!((alone(&sizes).1 - 300.0 * 20.0 / 27.0).abs() < 1e-9);
    assert!(sizes.learn(&source, (200.0, 150.0), (300.0, 600.0)));
    assert_eq!(alone(&sizes), (200.0, 150.0));
    assert!(!sizes.learn(&source, (27.0, 20.0), (300.0, 20.0)));
    assert!(!sizes.learn(&source, (200.0, 150.0), (200.0, 400.0)));
    assert_eq!(alone(&sizes), (200.0, 150.0));
    assert!(sizes.learn(&source, (20.0, 20.0), (300.0, 20.0)));
    assert_eq!(alone(&sizes), (300.0, 300.0));
}

#[test]
fn a_picture_without_a_size_teaches_nothing() {
    let mut sizes = ImageSizes::default();
    for size in [(-1.0, -1.0), (0.0, 5.0), (f64::NAN, 5.0)] {
        assert!(!sizes.learn(&Arc::from("b"), size, (300.0, 600.0)));
    }
    let shape = whole_box_of(&sizes, true, ImageSize::Unknown).map(|found| found.shape);
    assert_eq!(shape, Some(BoxShape::Assumed));
}

/// A view then does not load the picture again once its box has the right shape.
#[test]
fn the_room_for_a_picture_does_not_depend_on_its_shape() {
    let room = |sizes: &ImageSizes, is_alone| {
        let found = whole_box_of(sizes, is_alone, ImageSize::Unknown).unwrap();
        (found.largest_width, found.largest_height)
    };
    for sizes in [
        ImageSizes::default(),
        after_picture((300.0, 100.0), true).unwrap(),
    ] {
        assert_eq!(room(&sizes, true), (300.0, 600.0));
        assert_eq!(room(&sizes, false), (300.0, 20.0));
    }
}

#[test]
fn a_picture_that_failed_shows_the_alternative_text_until_its_failure_is_forgotten() {
    let mut sizes = ImageSizes::default();
    let earlier = sizes.clone();
    assert!(sizes.fail("b"));
    assert!(!sizes.fail("b"));
    let asked = Cell::new(false);
    let size = sizes.box_of(&images("![a](b)\n")[0], &REQUEST, 1.0, || {
        asked.set(true);
        ImageSize::Unknown
    });
    assert_eq!((size, asked.get()), (None, false));
    assert!(sizes.learn(&Arc::from("b"), (200.0, 100.0), (300.0, 600.0)));
    assert_eq!(box_of(&sizes, true, ImageSize::Unknown), None);
    assert!(box_of(&earlier, true, ImageSize::Unknown).is_some());
    assert!(sizes.forget_failures());
    assert!(!sizes.forget_failures());
    assert_eq!(
        box_of(&sizes, true, ImageSize::Unknown),
        Some((200.0, 100.0))
    );
}
