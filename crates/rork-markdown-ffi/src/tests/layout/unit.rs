//! Tests that lay out units through the unit exports.

use super::*;

/// A unit of the paragraphs `ab` and `cd`, with a link and an underline over the second one, in the
/// font that [`tables`] describes at 10 points.
struct TestUnit {
    fonts: Fonts,
    text: Vec<u16>,
    paragraphs: [RmdStyledParagraphs; 1],
}

pub(super) const PLAIN: RmdTextRun = RmdTextRun {
    end: 3,
    color: 0,
    background: RMD_NO_INDEX,
    link: RMD_NO_INDEX,
    font: 0,
    is_struck: false,
    is_underlined: false,
};

const LINK: RmdTextRun = RmdTextRun {
    end: 5,
    color: 1,
    link: 4,
    is_underlined: true,
    ..PLAIN
};

const SHAPE: RmdTextShape = RmdTextShape {
    ascent: 6.0,
    height: 4.0,
    start: 0,
    end: 1,
    is_aligned: false,
};

impl TestUnit {
    fn new() -> Self {
        Self::with_source(&TestSource::new(tables()).source())
    }

    fn with_source(source: &RmdFontSource) -> Self {
        let fonts = Fonts::new();
        assert_eq!(fonts.add(source, &[]), (RMD_OK, 0));
        Self {
            fonts,
            text: "ab\ncd".encode_utf16().collect(),
            paragraphs: [RmdStyledParagraphs {
                style: STYLE,
                end: 5,
            }],
        }
    }

    fn unit<'a>(&'a self, runs: &'a [RmdTextRun]) -> RmdUnit {
        RmdUnit {
            text: self.text.as_ptr(),
            text_length: self.text.len(),
            runs: runs.as_ptr(),
            run_count: runs.len(),
            styled_paragraphs: self.paragraphs.as_ptr(),
            styled_paragraph_count: self.paragraphs.len(),
            ..EMPTY
        }
    }

    fn lay_out(&self, runs: &[RmdTextRun]) -> (RmdStatus, *mut RmdUnitLayout) {
        create(self.fonts.state(), Some(&self.unit(runs)))
    }
}

pub(super) const EMPTY: RmdUnit = RmdUnit {
    text: ptr::null(),
    text_length: 0,
    runs: ptr::null(),
    run_count: 0,
    styled_paragraphs: ptr::null(),
    styled_paragraph_count: 0,
    formulas: ptr::null(),
    formula_count: 0,
    formula_fonts: ptr::null(),
    formula_font_count: 0,
    attachments: ptr::null(),
    attachment_count: 0,
    shapes: ptr::null(),
    shape_count: 0,
    cells: ptr::null(),
    cell_count: 0,
    left_padding: 0.0,
    right_padding: 0.0,
    context: ptr::null_mut(),
    sized_font: None,
    splits_ligature: None,
    scrolls_formulas: false,
    is_plain_text: false,
};

/// Calls `rmd_unit_layout_create` with an output that holds a stale pointer.
pub(super) fn create(
    state: Option<&RmdFontState>,
    unit: Option<&RmdUnit>,
) -> (RmdStatus, *mut RmdUnitLayout) {
    let mut layout = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: The unit's arrays hold as many readable values as their counts say, unless they are
    // null.
    let status = unsafe { rmd_unit_layout_create(state, unit, Some(&mut layout)) };
    // SAFETY: `rmd_unit_layout_create` writes its output before anything else.
    (status, unsafe { layout.assume_init() })
}

pub(super) fn contents(layout: *mut RmdUnitLayout) -> (RmdStatus, RmdUnitContents) {
    let mut contents = MaybeUninit::uninit();
    // SAFETY: The layout is null or came from `rmd_unit_layout_create` and has not been freed.
    let status = unsafe { rmd_unit_layout_contents(layout.as_ref(), Some(&mut contents)) };
    // SAFETY: `rmd_unit_layout_contents` writes its output before anything else.
    (status, unsafe { contents.assume_init() })
}

/// Returns the offset and the length of a paragraph's text and the number of its line groups.
pub(super) fn paragraph(
    layout: *mut RmdUnitLayout,
    index: usize,
) -> (RmdStatus, Option<(u32, u32, usize)>) {
    let mut paragraph = MaybeUninit::uninit();
    // SAFETY: The layout is null or came from `rmd_unit_layout_create` and has not been freed.
    let status = unsafe { rmd_unit_layout_paragraph(layout.as_ref(), index, Some(&mut paragraph)) };
    // SAFETY: `rmd_unit_layout_paragraph` writes its output before anything else.
    let paragraph = unsafe { paragraph.assume_init() };
    // SAFETY: The display list is null or belongs to the layout.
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

pub(super) fn free(mut layout: *mut RmdUnitLayout) {
    // SAFETY: The layout came from `rmd_unit_layout_create`, and nothing reads it any more.
    let status = unsafe { rmd_unit_layout_free(Some(&mut layout)) };
    assert_eq!((status, layout), (RMD_OK, ptr::null_mut()));
}

#[test]
fn a_unit_layout_outlives_its_font_state_and_its_text() {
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
    assert_eq!(contents.paragraph_count, 2);
    assert_eq!(paragraph(layout, 0), (RMD_OK, Some((0, 3, 1))));
    assert_eq!(paragraph(layout, 1), (RMD_OK, Some((3, 2, 1))));
    assert_eq!(decorations(layout, 2.0, 0), (RMD_OK, Vec::new(), 1));
    assert_eq!(decorations(layout, 2.0, 1), (RMD_OK, vec![(0.0, 10.0)], 1));
    free(layout);
}

#[test]
fn a_unit_without_paragraphs_has_no_lines() {
    let _exclusive = exclusive();
    let fonts = Fonts::new();
    let (status, layout) = create(fonts.state(), Some(&EMPTY));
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
    let lone_surrogate = [0xD800, 0x20, 0x20, 0x20, 0x20];
    let short = [RmdStyledParagraphs {
        style: STYLE,
        end: 4,
    }];
    for unit in [
        RmdUnit {
            text: ptr::null(),
            ..unit.unit(&plain)
        },
        RmdUnit {
            text: lone_surrogate.as_ptr(),
            ..unit.unit(&plain)
        },
        RmdUnit {
            runs: ptr::null(),
            ..unit.unit(&plain)
        },
        RmdUnit {
            styled_paragraphs: ptr::null(),
            ..unit.unit(&plain)
        },
        RmdUnit {
            styled_paragraphs: short.as_ptr(),
            ..unit.unit(&plain)
        },
        RmdUnit {
            cell_count: 1,
            ..unit.unit(&plain)
        },
        unit.unit(&plain[..1]),
        unit.unit(&[LINK, PLAIN, LINK]),
        unit.unit(&[PLAIN, RmdTextRun { font: 1, ..LINK }]),
    ] {
        assert_eq!(create(state, Some(&unit)), invalid);
    }
}

#[test]
fn a_unit_with_something_out_of_place_returns_no_layout() {
    let _exclusive = exclusive();
    let unit = TestUnit::new();
    let runs = [PLAIN, LINK];
    let nan = RmdTextShape {
        ascent: f64::NAN,
        ..SHAPE
    };
    let emoji: Vec<u16> = "\u{1F600}".encode_utf16().collect();
    let halves = [
        RmdTextRun { end: 1, ..PLAIN },
        RmdTextRun { end: 2, ..PLAIN },
    ];
    for (text, runs, is_plain_text) in [
        (&emoji[..], &halves[..], false),
        (&emoji[..1], &halves[..1], true),
    ] {
        let end = u32::try_from(text.len()).unwrap();
        let whole = unit.unit(runs);
        let style = RmdStyledParagraphs { end, style: STYLE };
        let split = RmdUnit {
            text: text.as_ptr(),
            text_length: text.len(),
            styled_paragraphs: &raw const style,
            styled_paragraph_count: 1,
            is_plain_text,
            ..whole
        };
        let outcome = create(unit.fonts.state(), Some(&split));
        assert_eq!(outcome, (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    }
    for shape in [
        nan,
        RmdTextShape { end: 0, ..SHAPE },
        RmdTextShape { end: 6, ..SHAPE },
    ] {
        let unit_with_shape = RmdUnit {
            shapes: &raw const shape,
            shape_count: 1,
            ..unit.unit(&runs)
        };
        let outcome = create(unit.fonts.state(), Some(&unit_with_shape));
        assert_eq!(outcome, (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    }
    let formula = RmdTextFormula {
        start: 0,
        end: 2,
        fonts: RMD_NO_INDEX,
        ..RmdTextFormula::default()
    };
    for formula in [
        RmdTextFormula {
            fonts: 0,
            ..formula
        },
        RmdTextFormula { end: 4, ..formula },
        RmdTextFormula {
            start: 5,
            end: 6,
            ..formula
        },
        RmdTextFormula {
            source_font: 1,
            ..formula
        },
    ] {
        let unit_with_formula = RmdUnit {
            formulas: &raw const formula,
            formula_count: 1,
            ..unit.unit(&runs)
        };
        let outcome = create(unit.fonts.state(), Some(&unit_with_formula));
        assert_eq!(outcome, (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    }
    let attachment = RmdTextAttachment {
        offset: 5,
        ..RmdTextAttachment::default()
    };
    let unit_with_attachment = RmdUnit {
        attachments: &raw const attachment,
        attachment_count: 1,
        ..unit.unit(&runs)
    };
    let outcome = create(unit.fonts.state(), Some(&unit_with_attachment));
    assert_eq!(outcome, (RMD_INVALID_ARGUMENT, ptr::null_mut()));
}

#[test]
fn overlapping_shapes_keep_their_extents_and_a_formula_without_fonts_shows_its_source() {
    let _exclusive = exclusive();
    let unit = TestUnit::new();
    let runs = [PLAIN, LINK];
    let last = RmdTextShape {
        start: 3,
        end: 4,
        ..SHAPE
    };
    let shapes = [SHAPE, RmdTextShape { end: 2, ..SHAPE }, last];
    let formula = RmdTextFormula {
        start: 3,
        end: 5,
        identity: 7,
        fonts: RMD_NO_INDEX,
        ..RmdTextFormula::default()
    };
    let unit_with_shapes = RmdUnit {
        shapes: shapes.as_ptr(),
        shape_count: shapes.len(),
        formulas: &raw const formula,
        formula_count: 1,
        ..unit.unit(&runs)
    };
    let (status, layout) = create(unit.fonts.state(), Some(&unit_with_shapes));
    assert_eq!(status, RMD_OK);
    let (_, contents) = contents(layout);
    // SAFETY: The layout has not been freed, and it holds `shape_count` extents.
    let extents = unsafe { std::slice::from_raw_parts(contents.shapes, contents.shape_count) };
    let places: Vec<_> = extents
        .iter()
        .map(|extent| (extent.source, extent.line, extent.left, extent.right))
        .collect();
    assert_eq!(
        places,
        [(0, 0, 0.0, 5.0), (1, 0, 0.0, 10.0), (2, 1, 0.0, 5.0)]
    );
    // SAFETY: As above, with `source_formula_count` identities.
    let formulas = unsafe {
        std::slice::from_raw_parts(contents.source_formulas, contents.source_formula_count)
    };
    assert_eq!(formulas, [7]);
    free(layout);
}

#[test]
fn the_other_unit_exports_reject_an_invalid_argument_and_empty_their_outputs() {
    let _exclusive = exclusive();
    let unit = TestUnit::new();
    let (_, layout) = unit.lay_out(&[PLAIN, LINK]);
    let (status, empty) = contents(ptr::null_mut());
    assert_eq!(status, RMD_INVALID_ARGUMENT);
    assert!(empty.lines.is_null() && empty.line_count == 0);
    assert_eq!(paragraph(ptr::null_mut(), 0), (RMD_INVALID_ARGUMENT, None));
    assert_eq!(paragraph(layout, 2), (RMD_INVALID_ARGUMENT, None));
    let rejected = (RMD_INVALID_ARGUMENT, Vec::new(), 0);
    assert_eq!(decorations(ptr::null_mut(), 1.0, 1), rejected);
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(decorations(layout, scale, 1), rejected);
    }
    // SAFETY: The layout has not been freed, and each output can be null.
    unsafe {
        let layout = layout.as_ref();
        assert_eq!(rmd_unit_layout_contents(layout, None), RMD_INVALID_ARGUMENT);
        assert_eq!(
            rmd_unit_layout_paragraph(layout, 0, None),
            RMD_INVALID_ARGUMENT
        );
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
    let outcome = inject(Function::UnitLayoutParagraph, || paragraph(layout, 0));
    assert_eq!(outcome, (RMD_PANIC, None));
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
    assert_eq!(contents.glyph_width.to_bits(), 1.25_f64.to_bits());
    assert_eq!((contents.drawn.start, contents.drawn.end), (1.0, 7.25));
    free(layout);
    let (_, layout) = unit.lay_out(&[PLAIN, LINK]);
    let (_, underlines, count) = decorations(layout, 2.0, 8);
    assert_eq!((underlines.first(), count), (Some(&(0.0, 0.5)), 3));
    free(layout);
    drop(unit);
    assert_eq!(source.contexts_released(), 1);
}
