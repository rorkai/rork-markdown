//! Tests of the exports that read a layout fragment.

use super::document::{EVERY_HEIGHT, TestDocument};
use super::job::TestHost;
use super::*;

/// Lays out a paragraph with `ab` on one line and the link `cd` on the next.
fn laid_out() -> TestDocument {
    let document = TestDocument::new("ab\\\n[cd](x)\n");
    assert_eq!(document.layout_visible(EVERY_HEIGHT).0, RMD_OK);
    document
}

/// Returns the lines of the first element of a document.
fn first(document: &TestDocument) -> *mut RmdLayoutFragment {
    document.made()[0].fragment.get()
}

pub(super) fn contents(fragment: *mut RmdLayoutFragment) -> (RmdStatus, RmdLayoutFragmentContents) {
    let mut contents = MaybeUninit::uninit();
    // SAFETY: The fragment is null or came from a document and has not been
    // freed.
    let status = unsafe { rmd_layout_fragment_contents(fragment.as_ref(), Some(&mut contents)) };
    // SAFETY: `rmd_layout_fragment_contents` writes its output before anything else.
    (status, unsafe { contents.assume_init() })
}

/// Returns the offset and the length of a paragraph's text and the number of its line groups.
pub(super) fn paragraph(
    fragment: *mut RmdLayoutFragment,
    index: usize,
) -> (RmdStatus, Option<(u32, u32, usize)>) {
    let mut paragraph = MaybeUninit::uninit();
    let status =
        // SAFETY: The fragment is null or came from a document and has not been
        // freed.
        unsafe { rmd_layout_fragment_paragraph(fragment.as_ref(), index, Some(&mut paragraph)) };
    // SAFETY: `rmd_layout_fragment_paragraph` writes its output before anything else.
    let paragraph = unsafe { paragraph.assume_init() };
    // SAFETY: The display list is null or belongs to the fragment.
    let display_list = unsafe { paragraph.display_list.as_ref() };
    let found = display_list.map(|display_list| {
        let mut count = MaybeUninit::uninit();
        // SAFETY: The display list has not been freed, and the call writes the count.
        let count = unsafe {
            rmd_display_list_line_group_count(Some(display_list), Some(&mut count));
            count.assume_init()
        };
        (paragraph.text_start, paragraph.text_length, count)
    });
    (status, found)
}

/// Returns how far the lines reach, counting the whitespace at their ends up to a limit.
fn right_of_lines(fragment: *mut RmdLayoutFragment, limit: f64) -> (RmdStatus, f64) {
    let mut right = MaybeUninit::uninit();
    let out = Some(&mut right);
    // SAFETY: The fragment is null or came from a document and has not been freed.
    let status = unsafe { rmd_layout_fragment_right_of_lines(fragment.as_ref(), limit, out) };
    // SAFETY: `rmd_layout_fragment_right_of_lines` writes its output before anything else.
    (status, unsafe { right.assume_init() })
}

/// Returns the left and right edges of the strikethroughs and underlines, and their number.
fn decorations(
    fragment: *mut RmdLayoutFragment,
    scale: f64,
    capacity: usize,
) -> (RmdStatus, Vec<(f64, f64)>, usize) {
    let mut rectangles = Vec::with_capacity(capacity);
    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: The fragment is null or came from a job and has not been
    // freed, and the vector has room for `capacity` values.
    let status = unsafe {
        rmd_layout_fragment_decorations(
            fragment.as_ref(),
            0,
            usize::MAX,
            scale,
            rectangles.as_mut_ptr(),
            capacity,
            Some(&mut count),
        )
    };
    // SAFETY: `rmd_layout_fragment_decorations` writes `*out_count` before anything else.
    let count = unsafe { count.assume_init() };
    // SAFETY: The call wrote as many values as it counted, up to the capacity.
    unsafe { rectangles.set_len(count.min(capacity)) };
    let edges = rectangles
        .iter()
        .map(|it: &RmdFragmentRectangle| (it.x, it.x + it.width))
        .collect();
    (status, edges, count)
}

#[test]
fn a_layout_fragment_outlives_its_font_state() {
    let _exclusive = exclusive();
    let document = laid_out();
    let mut fragment = document.made()[0].fragment.replace(ptr::null_mut());
    drop(document);
    let (status, contents) = contents(fragment);
    assert_eq!(status, RMD_OK);
    // SAFETY: The fragment has not been freed, and it holds `line_count` lines.
    let lines = unsafe { std::slice::from_raw_parts(contents.lines, contents.line_count) };
    let places: Vec<_> = lines
        .iter()
        .map(|line| {
            (
                line.top,
                line.height,
                line.baseline,
                line.paragraph,
                line.text_start,
            )
        })
        .collect();
    assert_eq!(places, [(0.0, 10.0, 8.0, 0, 0), (10.0, 10.0, 18.0, 0, 3)]);
    // SAFETY: As above, with `link_count` links.
    let extents = unsafe { std::slice::from_raw_parts(contents.links, contents.link_count) };
    let edges: Vec<_> = extents
        .iter()
        .map(|extent| (extent.source, extent.line, extent.left, extent.right))
        .collect();
    assert_eq!(edges, [(0, 1, 0.0, 10.0)]);
    assert_eq!((contents.height, contents.advance), (20.0, 20.0));
    assert!(contents.is_decorated);
    assert!(contents.shapes.is_null() && contents.backgrounds.is_null());
    assert!(contents.byte_count >= size_of_val(lines));
    assert_eq!(contents.paragraph_count, 1);
    assert_eq!(paragraph(fragment, 0), (RMD_OK, Some((0, 5, 1))));
    assert_eq!(decorations(fragment, 2.0, 0), (RMD_OK, Vec::new(), 1));
    assert_eq!(
        decorations(fragment, 2.0, 1),
        (RMD_OK, vec![(0.0, 10.0)], 1)
    );
    // SAFETY: The test owns the fragment, and nothing reads it any more.
    let status = unsafe { rmd_layout_fragment_free(Some(&mut fragment)) };
    assert_eq!(status, RMD_OK);
}

#[test]
fn the_fragment_exports_reject_an_invalid_argument_and_empty_their_outputs() {
    let _exclusive = exclusive();
    let document = laid_out();
    let fragment = first(&document);
    let (status, empty) = contents(ptr::null_mut());
    assert_eq!(status, RMD_INVALID_ARGUMENT);
    assert!(empty.lines.is_null() && empty.line_count == 0);
    assert_eq!(paragraph(ptr::null_mut(), 0), (RMD_INVALID_ARGUMENT, None));
    assert_eq!(paragraph(fragment, 1), (RMD_INVALID_ARGUMENT, None));
    let rejected = (RMD_INVALID_ARGUMENT, 0.0);
    assert_eq!(right_of_lines(ptr::null_mut(), 1.0), rejected);
    let rejected = (RMD_INVALID_ARGUMENT, Vec::new(), 0);
    assert_eq!(decorations(ptr::null_mut(), 1.0, 1), rejected);
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(decorations(fragment, scale, 1), rejected);
    }
    // SAFETY: The fragment has not been freed, and each output can be null.
    unsafe {
        let fragment = fragment.as_ref();
        assert_eq!(
            rmd_layout_fragment_contents(fragment, None),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(
            rmd_layout_fragment_paragraph(fragment, 0, None),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(
            rmd_layout_fragment_right_of_lines(fragment, 0.0, None),
            RMD_INVALID_ARGUMENT
        );
        let mut count = MaybeUninit::new(usize::MAX);
        let status = rmd_layout_fragment_decorations(
            fragment,
            0,
            1,
            1.0,
            ptr::null_mut(),
            1,
            Some(&mut count),
        );
        assert_eq!((status, count.assume_init()), (RMD_INVALID_ARGUMENT, 0));
        assert_eq!(rmd_layout_fragment_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_layout_fragment_free(Some(&mut ptr::null_mut())), RMD_OK);
    }
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_in_a_fragment_export_empties_its_outputs() {
    let _exclusive = exclusive();
    let document = laid_out();
    let fragment = first(&document);
    let (status, empty) = inject(Function::LayoutFragmentContents, || contents(fragment));
    assert_eq!((status, empty.line_count), (RMD_PANIC, 0));
    let outcome = inject(Function::LayoutFragmentParagraph, || paragraph(fragment, 0));
    assert_eq!(outcome, (RMD_PANIC, None));
    let outcome = inject(Function::LayoutFragmentRightOfLines, || {
        right_of_lines(fragment, 1.0)
    });
    assert_eq!(outcome, (RMD_PANIC, 0.0));
    let outcome = inject(Function::LayoutFragmentDecorations, || {
        decorations(fragment, 1.0, 1)
    });
    assert_eq!(outcome, (RMD_PANIC, Vec::new(), 0));
    let mut taken = document.made()[0].fragment.replace(ptr::null_mut());
    // SAFETY: The fragment came from the document, and nothing reads it any more.
    let status = inject(Function::LayoutFragmentFree, || unsafe {
        rmd_layout_fragment_free(Some(&mut taken))
    });
    assert_eq!((status, taken), (RMD_PANIC, ptr::null_mut()));
}

#[test]
fn a_source_gives_the_outlines_that_the_tables_lack() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let host = TestHost::with_source(&RmdFontSource {
        copy_outline: Some(copy_outline),
        ..source.source()
    });
    let mut document = TestDocument::with_host(host);
    document.append("ab\\\ncd\n\nab\\\n[cd](x)\n");
    assert_eq!(document.layout_visible(EVERY_HEIGHT).0, RMD_OK);
    let made = document.made();
    let (_, contents) = contents(made[0].fragment.get());
    assert_eq!(contents.glyph_width.to_bits(), 1.25_f64.to_bits());
    assert_eq!((contents.drawn.start, contents.drawn.end), (1.0, 7.25));
    let (_, underlines, count) = decorations(made[1].fragment.get(), 2.0, 8);
    assert_eq!((underlines.first(), count), (Some(&(0.0, 0.5)), 3));
    drop(document);
    assert_eq!(source.contexts_released(), 1);
}
