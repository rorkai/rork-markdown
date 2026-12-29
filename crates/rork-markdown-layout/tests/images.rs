//! The images of an element and the sizes of their boxes.

use std::cell::Cell;

use rork_markdown_core::{MathDelimiters, Parser};
use rork_markdown_layout::block_text::ImageRequest;
use rork_markdown_layout::content::DocumentContent;
use rork_markdown_layout::images::{Image, ImageSize, ImageSizes};

const REQUEST: ImageRequest = ImageRequest {
    record: 0,
    maximum_width: 300.0,
    line_height: 20.0,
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
    let text = if is_alone { "![a](b)\n" } else { "x ![a](b)\n" };
    sizes.box_of(&images(text)[0], &REQUEST, 1.0, || size)
}

#[test]
fn an_image_tells_its_address_its_texts_and_the_link_around_it() {
    let text = "[x](/y) ![A *big*\ntree](a\\_b.jpg \"Oak &amp; ivy\") [![](c)](/d) ![e](f)\n";
    let found = images(text);
    let described: Vec<_> = found
        .iter()
        .map(|image| {
            (
                image.source.as_str(),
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
    let cases: [(&str, &[bool]); 7] = [
        ("![a](b)\n", &[true]),
        ("![a](b) [![c](d)](e)\n", &[true, true]),
        ("Look: ![a](b)\n", &[false]),
        ("![a](b)\nA tree\n", &[true]),
        ("- ![a](b)\n", &[true]),
        ("![a ![b](c)](d)\n", &[true]),
        ("![a](b) ![c](d", &[true]),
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
    assert_eq!(size, Some((960.0, 640.0)));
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
    assert!(box_of(&earlier, true, ImageSize::Unknown).is_some());
    assert!(sizes.forget_failures());
    assert!(!sizes.forget_failures());
    assert!(box_of(&sizes, true, ImageSize::Unknown).is_some());
}
