//! Images in the cells of tables, with the columns that make room for them.
//!
//! A character is 5 points wide and a line 10 points high. A cell has 5 points of space on each side
//! of its text, and the width of a column is a multiple of 8 points.

mod written_font;
mod written_platform;

use std::sync::Arc;

use rork_markdown_layout::document::{DocumentLayout, KeptFragments};
use rork_markdown_layout::element_layout::ElementLayouts;
use rork_markdown_layout::images::ImageSizes;

use written_font::Result;
use written_platform::{Shown, WrittenDocument, document_style, lay_out};

/// Returns the width of each column and the height of each row of the only table.
fn sizes(layout: &DocumentLayout<Shown>) -> (Vec<f64>, Vec<f64>) {
    let fragments = layout.fragments(0.0..layout.height());
    let mut heights = Vec::new();
    let mut widths = Vec::new();
    for place in fragments {
        heights.push(place.fragment.metrics.height);
        let laid_out = place
            .fragment
            .value
            .as_ref()
            .and_then(|shown| shown.0.as_ref());
        if let Some(laid_out) = laid_out.filter(|_| widths.is_empty()) {
            widths = laid_out.cells.iter().map(|cell| cell.width).collect();
        }
    }
    (widths, heights)
}

/// Shows the images of a document in boxes, after a change of what it knows about the pictures at
/// `source` or at every address.
fn change_pictures(
    document: &mut WrittenDocument,
    source: Option<&str>,
    change: impl FnOnce(&mut ImageSizes),
) {
    change(document.platform.fonts.pictures.get_or_insert_default());
    let mut elements = ElementLayouts::new(&mut document.platform);
    document.layout.images_changed(source, &mut elements);
    document.push("", false);
}

/// Shows the alternative texts of the images of a document from now on.
fn hide_pictures(document: &mut WrittenDocument) {
    document.platform.fonts.pictures = None;
    let mut elements = ElementLayouts::new(&mut document.platform);
    document.layout.images_changed(None, &mut elements);
}

/// Tells the size of a picture that was not scaled for a box.
fn learn(sizes: &mut ImageSizes, source: &str, size: (f64, f64)) {
    sizes.learn(&Arc::from(source), size, (f64::INFINITY, f64::INFINITY));
}

#[test]
fn a_column_and_a_row_make_room_for_an_image() -> Result {
    for (size, width, height) in [
        (None, 24.0, 10.0),
        (Some((76.0, 20.0)), 80.0, 10.0),
        (Some((160.0, 300.0)), 80.0, 140.0),
        (Some((900.0, 100.0)), 160.0, 8.0),
    ] {
        let markdown = "| a | a |\n|-|-|\n| ![a](x) | a |\n| a ![a](x) | a |\n";
        let (_, words) = sizes(&lay_out(markdown, true, None)?);
        let mut document = WrittenDocument::new(None)?;
        document.push(markdown, true);
        change_pictures(&mut document, None, |sizes| {
            if let Some(size) = size {
                learn(sizes, "x", size);
            }
        });
        let (widths, heights) = sizes(&document.layout);
        assert_eq!(widths, [width, 8.0], "{size:?}");
        assert_eq!(heights[1].round(), words[1] + height, "{size:?}");
        assert_eq!(heights[2], words[2], "{size:?}");
    }
    Ok(())
}

/// A picture can be narrower than the square that stood for it, and one that fails shows its words.
#[test]
fn no_column_moves_back_while_badges_arrive_in_a_table_that_grows() -> Result {
    let mut document = WrittenDocument::new(None)?;
    document.is_complete = false;
    change_pictures(&mut document, None, |_| {});
    document.push("| a | a | a |\n|-|-|-|\n", false);
    let steps = [
        ("| ![a](x) | a | ![a](y) |\n", "x", Some((90.0, 20.0))),
        ("| ![a](x) | ![a](z) | a |\n", "z", Some((6.0, 20.0))),
        ("| ![a](v) | ![a", "y", Some((60.0, 20.0))),
        ("](w) | ![a](u)", "v", None),
        (" |\n", "w", Some((120.0, 14.0))),
        ("| a | a | ![a](t) |\n", "t", Some((61.0, 20.0))),
        ("| a | a | a |\n", "u", Some((200.0, 100.0))),
    ];
    let mut earlier = sizes(&document.layout);
    for (text, source, size) in steps {
        for arrives in [false, true] {
            if arrives {
                change_pictures(&mut document, Some(source), |sizes| match size {
                    Some(size) => learn(sizes, source, size),
                    None => assert!(sizes.fail(source)),
                });
            } else {
                document.push(text, false);
            }
            let now = sizes(&document.layout);
            let moves_back = |earlier: &[f64], now: &[f64]| {
                let mut pairs = earlier.iter().zip(now);
                pairs.any(|(earlier, now)| now < earlier) || now.len() < earlier.len()
            };
            assert!(
                !moves_back(&earlier.0, &now.0) && !moves_back(&earlier.1, &now.1),
                "{source} {arrives}: {earlier:?} {now:?}"
            );
            earlier = now;
        }
    }
    assert_eq!(earlier.0, [90.0, 120.0, 80.0]);
    Ok(())
}

/// The box of a large picture depends on the width of the document, unlike the width of text.
#[test]
fn a_column_follows_its_picture_to_a_new_width() -> Result {
    let markdown = "| a | a |\n|-|-|\n| a | a |\n| ![a](x) | a |\n| a | a |\n";
    let mut document = WrittenDocument::new(None)?;
    change_pictures(&mut document, None, |sizes| {
        learn(sizes, "x", (900.0, 900.0));
    });
    document.push(markdown, true);
    let style = document_style();
    for (width, column) in [(100.0, 80.0), (400.0, 192.0), (100.0, 80.0)] {
        let mut elements = ElementLayouts::new(&mut document.platform);
        document.layout.set_width_and_style(
            width,
            Arc::clone(&style),
            KeptFragments::None,
            &mut elements,
        );
        document.push("", false);
        let (widths, heights) = sizes(&document.layout);
        assert_eq!(widths, [column, 8.0], "{width}");
        assert!(heights[2] > 80.0, "{heights:?}");
    }
    Ok(())
}

#[test]
fn the_cells_show_words_again_once_the_document_shows_no_images() -> Result {
    let markdown = "| ![words](x) | a |\n|-|-|\n| a | a |\n";
    let mut document = WrittenDocument::new(None)?;
    document.push(markdown, true);
    let words = sizes(&document.layout);
    change_pictures(&mut document, None, |sizes| learn(sizes, "x", (80.0, 40.0)));
    assert_ne!(sizes(&document.layout), words);
    hide_pictures(&mut document);
    document.push("", false);
    assert_eq!(sizes(&document.layout), words);

    let pictures = document
        .platform
        .fonts
        .pictures
        .insert(ImageSizes::default());
    learn(pictures, "x", (80.0, 40.0));
    let mut elements = ElementLayouts::new(&mut document.platform);
    document.layout.images_changed(None, &mut elements);
    let job = document.layout.take_job(&mut elements).ok_or("no job")?;
    let (results, generation) = (job.run(&mut elements), job.generation());
    hide_pictures(&mut document);
    let mut elements = ElementLayouts::new(&mut document.platform);
    document.layout.install(results, generation, &mut elements);
    document.push("", false);
    assert_eq!(sizes(&document.layout), words);
    Ok(())
}

/// The text beside a high picture would otherwise start at the lower edge of the picture.
#[test]
fn a_high_picture_and_the_text_beside_it_start_at_the_top_of_the_row() -> Result {
    for size in [(10.0, 6.0), (10.0, 10.0), (40.0, 40.0)] {
        let mut document = WrittenDocument::new(None)?;
        change_pictures(&mut document, None, |sizes| learn(sizes, "/a", size));
        document.push("| ![A](/a) | word |\n| - | - |", true);
        let mut fragments = document.layout.fragments(0.0..document.layout.height());
        let row = fragments
            .next()
            .and_then(|place| place.fragment.value.as_ref());
        let row = row.and_then(|shown| shown.0.as_ref()).ok_or("no row")?;
        let tops: Vec<_> = row
            .layout
            .fragment
            .lines
            .iter()
            .map(|line| line.top)
            .collect();
        assert_eq!(tops, [3.0, 3.0], "{size:?}");
    }
    Ok(())
}
