//! Tests that stack paragraphs through the unit exports.

use super::*;

/// A unit of the paragraphs `ab` and `cd`, with a link and an underline over the second one, in the
/// font that [`tables`] describes at 10 points.
struct TestUnit {
    fonts: Fonts,
    paragraphs: [*mut RmdDisplayList; 2],
}

const PLAIN: RmdTextRun = RmdTextRun {
    shape_ascent: 0.0,
    shape_height: 0.0,
    end: 3,
    color: 0,
    background: RMD_NO_INDEX,
    link: RMD_NO_INDEX,
    font: 0,
    is_struck: false,
    is_underlined: false,
    is_formula: false,
    has_shape: false,
    is_shape_aligned: false,
};

const LINK: RmdTextRun = RmdTextRun {
    end: 5,
    color: 1,
    link: 4,
    is_underlined: true,
    ..PLAIN
};

impl TestUnit {
    fn new() -> Self {
        Self::with_source(&TestSource::new(tables()).source())
    }

    fn with_source(source: &RmdFontSource) -> Self {
        let fonts = Fonts::new();
        assert_eq!(fonts.add(source, &[]), (RMD_OK, 0));
        let paragraphs = ["ab\n", "cd"].map(|text| {
            let end = u32::try_from(text.len()).unwrap_or(0);
            let (status, display_list) = fonts.lay_out(text, &[run(0..end, 0, 0)]);
            assert_eq!(status, RMD_OK);
            display_list
        });
        Self { fonts, paragraphs }
    }

    fn unit<'a>(&'a self, runs: &'a [RmdTextRun]) -> RmdUnit {
        RmdUnit {
            paragraphs: self.paragraphs.as_ptr().cast(),
            paragraph_count: self.paragraphs.len(),
            runs: runs.as_ptr(),
            run_count: runs.len(),
            scrolls_formulas: false,
        }
    }

    fn lay_out(&self, runs: &[RmdTextRun]) -> (RmdStatus, *mut RmdUnitLayout) {
        create(self.fonts.state(), Some(&self.unit(runs)))
    }
}

impl Drop for TestUnit {
    fn drop(&mut self) {
        for paragraph in &mut self.paragraphs {
            // SAFETY: The display list came from `rmd_display_list_create`, and nothing else frees
            // it.
            let status = unsafe { rmd_display_list_free(Some(paragraph)) };
            assert_eq!(status, RMD_OK);
        }
    }
}

/// Calls `rmd_unit_layout_create` with an output that holds a stale pointer.
fn create(state: Option<&RmdFontState>, unit: Option<&RmdUnit>) -> (RmdStatus, *mut RmdUnitLayout) {
    let mut layout = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: The unit's arrays hold as many readable values as their counts say, and its display
    // lists were laid out with the state.
    let status = unsafe { rmd_unit_layout_create(state, unit, Some(&mut layout)) };
    // SAFETY: `rmd_unit_layout_create` writes its output before anything else.
    (status, unsafe { layout.assume_init() })
}

fn contents(layout: *mut RmdUnitLayout) -> (RmdStatus, RmdUnitContents) {
    let mut contents = MaybeUninit::uninit();
    // SAFETY: The layout is null or came from `rmd_unit_layout_create` and has not been freed.
    let status = unsafe { rmd_unit_layout_contents(layout.as_ref(), Some(&mut contents)) };
    // SAFETY: `rmd_unit_layout_contents` writes its output before anything else.
    (status, unsafe { contents.assume_init() })
}

/// Returns the left and right edges of the strikethroughs and underlines, and their number.
fn decorations(
    layout: *mut RmdUnitLayout,
    scale: f64,
    capacity: usize,
) -> (RmdStatus, Vec<(f64, f64)>, usize) {
    let mut rectangles = Vec::with_capacity(capacity);
    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: The layout is null or came from `rmd_unit_layout_create` and has not been freed, and
    // the vector has room for `capacity` values.
    let status = unsafe {
        rmd_unit_layout_decorations(
            layout.as_ref(),
            0,
            usize::MAX,
            scale,
            rectangles.as_mut_ptr(),
            capacity,
            Some(&mut count),
        )
    };
    // SAFETY: `rmd_unit_layout_decorations` writes `*out_count` before anything else.
    let count = unsafe { count.assume_init() };
    // SAFETY: The call wrote as many values as it counted, up to the capacity.
    unsafe { rectangles.set_len(count.min(capacity)) };
    let edges = rectangles
        .iter()
        .map(|it: &RmdUnitRectangle| (it.x, it.x + it.width))
        .collect();
    (status, edges, count)
}

fn free(mut layout: *mut RmdUnitLayout) {
    // SAFETY: The layout came from `rmd_unit_layout_create`, and nothing reads it any more.
    let status = unsafe { rmd_unit_layout_free(Some(&mut layout)) };
    assert_eq!((status, layout), (RMD_OK, ptr::null_mut()));
}

#[test]
fn a_unit_layout_outlives_its_font_state_and_display_lists() {
    let _exclusive = exclusive();
    let unit = TestUnit::new();
    let (status, layout) = unit.lay_out(&[PLAIN, LINK]);
    assert_eq!(status, RMD_OK);
    drop(unit);
    let (status, contents) = contents(layout);
    assert_eq!(status, RMD_OK);
    // SAFETY: The layout has not been freed, and it holds `line_count` lines.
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
    assert_eq!(places, [(0.0, 10.0, 8.0, 0, 0), (10.0, 10.0, 18.0, 1, 3)]);
    // SAFETY: As above, with `link_count` links.
    let extents = unsafe { std::slice::from_raw_parts(contents.links, contents.link_count) };
    let edges: Vec<_> = extents
        .iter()
        .map(|extent| (extent.source, extent.line, extent.left, extent.right))
        .collect();
    assert_eq!(edges, [(4, 1, 0.0, 10.0)]);
    assert_eq!((contents.height, contents.advance), (20.0, 20.0));
    assert!(contents.is_decorated);
    assert!(contents.shapes.is_null() && contents.backgrounds.is_null());
    assert!(contents.byte_count >= size_of_val(lines));
    assert_eq!(decorations(layout, 2.0, 0), (RMD_OK, Vec::new(), 1));
    assert_eq!(decorations(layout, 2.0, 1), (RMD_OK, vec![(0.0, 10.0)], 1));
    free(layout);
}

#[test]
fn a_unit_without_paragraphs_has_no_lines() {
    let _exclusive = exclusive();
    let fonts = Fonts::new();
    let unit = RmdUnit {
        paragraphs: ptr::null(),
        paragraph_count: 0,
        runs: ptr::null(),
        run_count: 0,
        scrolls_formulas: true,
    };
    let (status, layout) = create(fonts.state(), Some(&unit));
    assert_eq!(status, RMD_OK);
    let (status, contents) = contents(layout);
    assert_eq!((status, contents.line_count), (RMD_OK, 0));
    assert!(contents.lines.is_null() && !contents.is_decorated);
    free(layout);
}

#[test]
fn a_unit_with_an_invalid_argument_returns_no_layout() {
    let _exclusive = exclusive();
    let unit = TestUnit::new();
    let state = unit.fonts.state();
    let invalid = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    let plain = [PLAIN, LINK];
    assert_eq!(create(None, Some(&unit.unit(&plain))), invalid);
    assert_eq!(create(state, None), invalid);
    // SAFETY: The unit is valid, and an output can be null.
    let status = unsafe { rmd_unit_layout_create(state, Some(&unit.unit(&plain)), None) };
    assert_eq!(status, RMD_INVALID_ARGUMENT);
    let missing = [ptr::null::<RmdDisplayList>(); 1];
    for unit in [
        RmdUnit {
            paragraphs: ptr::null(),
            ..unit.unit(&plain)
        },
        RmdUnit {
            runs: ptr::null(),
            ..unit.unit(&plain)
        },
        RmdUnit {
            paragraphs: missing.as_ptr(),
            paragraph_count: 1,
            ..unit.unit(&plain)
        },
        unit.unit(&plain[..1]),
        unit.unit(&[LINK, PLAIN, LINK]),
        unit.unit(&[PLAIN, RmdTextRun { font: 1, ..LINK }]),
        unit.unit(&[
            PLAIN,
            RmdTextRun {
                shape_ascent: f64::NAN,
                ..LINK
            },
        ]),
    ] {
        assert_eq!(create(state, Some(&unit)), invalid);
    }
}

#[test]
fn the_other_unit_exports_reject_an_invalid_argument_and_empty_their_outputs() {
    let _exclusive = exclusive();
    let unit = TestUnit::new();
    let (_, layout) = unit.lay_out(&[PLAIN, LINK]);
    let (status, empty) = contents(ptr::null_mut());
    assert_eq!(status, RMD_INVALID_ARGUMENT);
    assert!(empty.lines.is_null() && empty.line_count == 0);
    let rejected = (RMD_INVALID_ARGUMENT, Vec::new(), 0);
    assert_eq!(decorations(ptr::null_mut(), 1.0, 1), rejected);
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(decorations(layout, scale, 1), rejected);
    }
    // SAFETY: The layout has not been freed, and each output can be null.
    unsafe {
        let layout = layout.as_ref();
        assert_eq!(rmd_unit_layout_contents(layout, None), RMD_INVALID_ARGUMENT);
        let mut count = MaybeUninit::new(usize::MAX);
        let status =
            rmd_unit_layout_decorations(layout, 0, 1, 1.0, ptr::null_mut(), 1, Some(&mut count));
        assert_eq!((status, count.assume_init()), (RMD_INVALID_ARGUMENT, 0));
        assert_eq!(rmd_unit_layout_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_unit_layout_free(Some(&mut ptr::null_mut())), RMD_OK);
    }
    free(layout);
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_in_a_unit_export_empties_its_outputs() {
    let _exclusive = exclusive();
    let unit = TestUnit::new();
    let runs = [PLAIN, LINK];
    let outcome = inject(Function::UnitLayoutCreate, || unit.lay_out(&runs));
    assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    let (status, mut layout) = unit.lay_out(&runs);
    assert_eq!(status, RMD_OK);
    let (status, empty) = inject(Function::UnitLayoutContents, || contents(layout));
    assert_eq!((status, empty.line_count), (RMD_PANIC, 0));
    let outcome = inject(Function::UnitLayoutDecorations, || {
        decorations(layout, 1.0, 1)
    });
    assert_eq!(outcome, (RMD_PANIC, Vec::new(), 0));
    // SAFETY: The layout came from `rmd_unit_layout_create`, and nothing reads it any more.
    let status = inject(Function::UnitLayoutFree, || unsafe {
        rmd_unit_layout_free(Some(&mut layout))
    });
    assert_eq!((status, layout), (RMD_PANIC, ptr::null_mut()));
}

#[test]
fn a_source_gives_the_outlines_that_the_tables_lack() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let unit = TestUnit::with_source(&RmdFontSource {
        copy_outline: Some(copy_outline),
        ..source.source()
    });
    let (status, layout) = unit.lay_out(&[PLAIN, RmdTextRun { end: 5, ..PLAIN }]);
    assert_eq!(status, RMD_OK);
    let (_, contents) = contents(layout);
    let size = (contents.glyph_width, contents.glyph_height);
    assert_eq!((size, contents.outline_area), ((1.25, 8.0), 10.0));
    assert_eq!((contents.drawn.start, contents.drawn.end), (1.0, 7.25));
    free(layout);
    let (_, layout) = unit.lay_out(&[PLAIN, LINK]);
    let (_, underlines, count) = decorations(layout, 2.0, 8);
    assert_eq!((underlines.first(), count), (Some(&(0.0, 0.5)), 3));
    free(layout);
    drop(unit);
    assert_eq!(source.contexts_released(), 1);
}
