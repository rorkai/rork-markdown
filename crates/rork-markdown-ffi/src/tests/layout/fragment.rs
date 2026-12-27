//! Tests that lay out inputs through the exports of layout fragments.

use super::*;

/// An input of the paragraphs `ab` and `cd`, with a link and an underline over the second one, in
/// the font that [`tables`] describes at 10 points.
struct TestInput {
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

impl TestInput {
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

    fn input<'a>(&'a self, runs: &'a [RmdTextRun]) -> RmdLayoutInput {
        RmdLayoutInput {
            text: self.text.as_ptr(),
            text_length: self.text.len(),
            runs: runs.as_ptr(),
            run_count: runs.len(),
            styled_paragraphs: self.paragraphs.as_ptr(),
            styled_paragraph_count: self.paragraphs.len(),
            ..EMPTY
        }
    }

    fn layout(&self, runs: &[RmdTextRun]) -> (RmdStatus, *mut RmdLayoutFragment) {
        create(self.fonts.state(), Some(&self.input(runs)))
    }
}

pub(super) const EMPTY: RmdLayoutInput = RmdLayoutInput {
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

/// Calls `rmd_layout_fragment_create` with an output that holds a stale pointer.
pub(super) fn create(
    state: Option<&RmdFontState>,
    input: Option<&RmdLayoutInput>,
) -> (RmdStatus, *mut RmdLayoutFragment) {
    let mut fragment = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: The input's arrays hold as many readable values as their counts say, unless they are
    // null.
    let status = unsafe { rmd_layout_fragment_create(state, input, Some(&mut fragment)) };
    // SAFETY: `rmd_layout_fragment_create` writes its output before anything else.
    (status, unsafe { fragment.assume_init() })
}

pub(super) fn contents(fragment: *mut RmdLayoutFragment) -> (RmdStatus, RmdLayoutFragmentContents) {
    let mut contents = MaybeUninit::uninit();
    // SAFETY: The fragment is null or came from `rmd_layout_fragment_create` and has not been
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
        // SAFETY: The fragment is null or came from `rmd_layout_fragment_create` and has not been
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

/// Returns the left and right edges of the strikethroughs and underlines, and their number.
fn decorations(
    fragment: *mut RmdLayoutFragment,
    scale: f64,
    capacity: usize,
) -> (RmdStatus, Vec<(f64, f64)>, usize) {
    let mut rectangles = Vec::with_capacity(capacity);
    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: The fragment is null or came from `rmd_layout_fragment_create` and has not been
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

pub(super) fn free(mut fragment: *mut RmdLayoutFragment) {
    // SAFETY: The fragment came from `rmd_layout_fragment_create`, and nothing reads it any more.
    let status = unsafe { rmd_layout_fragment_free(Some(&mut fragment)) };
    assert_eq!((status, fragment), (RMD_OK, ptr::null_mut()));
}

#[test]
fn a_layout_fragment_outlives_its_font_state_and_its_text() {
    let _exclusive = exclusive();
    let input = TestInput::new();
    let (status, fragment) = input.layout(&[PLAIN, LINK]);
    assert_eq!(status, RMD_OK);
    drop(input);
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
    assert_eq!(paragraph(fragment, 0), (RMD_OK, Some((0, 3, 1))));
    assert_eq!(paragraph(fragment, 1), (RMD_OK, Some((3, 2, 1))));
    assert_eq!(decorations(fragment, 2.0, 0), (RMD_OK, Vec::new(), 1));
    assert_eq!(
        decorations(fragment, 2.0, 1),
        (RMD_OK, vec![(0.0, 10.0)], 1)
    );
    free(fragment);
}

#[test]
fn an_input_without_paragraphs_has_no_lines() {
    let _exclusive = exclusive();
    let fonts = Fonts::new();
    let (status, fragment) = create(fonts.state(), Some(&EMPTY));
    assert_eq!(status, RMD_OK);
    let (status, contents) = contents(fragment);
    assert_eq!((status, contents.line_count), (RMD_OK, 0));
    assert!(contents.lines.is_null() && !contents.is_decorated);
    free(fragment);
}

#[test]
fn an_input_with_an_invalid_argument_returns_no_fragment() {
    let _exclusive = exclusive();
    let input = TestInput::new();
    let state = input.fonts.state();
    let invalid = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    let plain = [PLAIN, LINK];
    assert_eq!(create(None, Some(&input.input(&plain))), invalid);
    assert_eq!(create(state, None), invalid);
    // SAFETY: The input is valid, and an output can be null.
    let status = unsafe { rmd_layout_fragment_create(state, Some(&input.input(&plain)), None) };
    assert_eq!(status, RMD_INVALID_ARGUMENT);
    let lone_surrogate = [0xD800, 0x20, 0x20, 0x20, 0x20];
    let short = [RmdStyledParagraphs {
        style: STYLE,
        end: 4,
    }];
    for input in [
        RmdLayoutInput {
            text: ptr::null(),
            ..input.input(&plain)
        },
        RmdLayoutInput {
            text: lone_surrogate.as_ptr(),
            ..input.input(&plain)
        },
        RmdLayoutInput {
            runs: ptr::null(),
            ..input.input(&plain)
        },
        RmdLayoutInput {
            styled_paragraphs: ptr::null(),
            ..input.input(&plain)
        },
        RmdLayoutInput {
            styled_paragraphs: short.as_ptr(),
            ..input.input(&plain)
        },
        RmdLayoutInput {
            cell_count: 1,
            ..input.input(&plain)
        },
        input.input(&plain[..1]),
        input.input(&[LINK, PLAIN, LINK]),
        input.input(&[PLAIN, RmdTextRun { font: 1, ..LINK }]),
    ] {
        assert_eq!(create(state, Some(&input)), invalid);
    }
}

#[test]
fn an_input_with_something_out_of_place_returns_no_fragment() {
    let _exclusive = exclusive();
    let input = TestInput::new();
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
        let whole = input.input(runs);
        let style = RmdStyledParagraphs { end, style: STYLE };
        let split = RmdLayoutInput {
            text: text.as_ptr(),
            text_length: text.len(),
            styled_paragraphs: &raw const style,
            styled_paragraph_count: 1,
            is_plain_text,
            ..whole
        };
        let outcome = create(input.fonts.state(), Some(&split));
        assert_eq!(outcome, (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    }
    for shape in [
        nan,
        RmdTextShape { end: 0, ..SHAPE },
        RmdTextShape { end: 6, ..SHAPE },
    ] {
        let input_with_shape = RmdLayoutInput {
            shapes: &raw const shape,
            shape_count: 1,
            ..input.input(&runs)
        };
        let outcome = create(input.fonts.state(), Some(&input_with_shape));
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
        let input_with_formula = RmdLayoutInput {
            formulas: &raw const formula,
            formula_count: 1,
            ..input.input(&runs)
        };
        let outcome = create(input.fonts.state(), Some(&input_with_formula));
        assert_eq!(outcome, (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    }
    let attachment = RmdTextAttachment {
        offset: 5,
        ..RmdTextAttachment::default()
    };
    let input_with_attachment = RmdLayoutInput {
        attachments: &raw const attachment,
        attachment_count: 1,
        ..input.input(&runs)
    };
    let outcome = create(input.fonts.state(), Some(&input_with_attachment));
    assert_eq!(outcome, (RMD_INVALID_ARGUMENT, ptr::null_mut()));
}

#[test]
fn overlapping_shapes_keep_their_extents_and_a_formula_without_fonts_shows_its_source() {
    let _exclusive = exclusive();
    let input = TestInput::new();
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
    let input_with_shapes = RmdLayoutInput {
        shapes: shapes.as_ptr(),
        shape_count: shapes.len(),
        formulas: &raw const formula,
        formula_count: 1,
        ..input.input(&runs)
    };
    let (status, fragment) = create(input.fonts.state(), Some(&input_with_shapes));
    assert_eq!(status, RMD_OK);
    let (_, contents) = contents(fragment);
    // SAFETY: The fragment has not been freed, and it holds `shape_count` extents.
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
    free(fragment);
}

#[test]
fn the_other_fragment_exports_reject_an_invalid_argument_and_empty_their_outputs() {
    let _exclusive = exclusive();
    let input = TestInput::new();
    let (_, fragment) = input.layout(&[PLAIN, LINK]);
    let (status, empty) = contents(ptr::null_mut());
    assert_eq!(status, RMD_INVALID_ARGUMENT);
    assert!(empty.lines.is_null() && empty.line_count == 0);
    assert_eq!(paragraph(ptr::null_mut(), 0), (RMD_INVALID_ARGUMENT, None));
    assert_eq!(paragraph(fragment, 2), (RMD_INVALID_ARGUMENT, None));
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
    free(fragment);
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_in_a_fragment_export_empties_its_outputs() {
    let _exclusive = exclusive();
    let input = TestInput::new();
    let runs = [PLAIN, LINK];
    let outcome = inject(Function::LayoutFragmentCreate, || input.layout(&runs));
    assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    let (status, mut fragment) = input.layout(&runs);
    assert_eq!(status, RMD_OK);
    let (status, empty) = inject(Function::LayoutFragmentContents, || contents(fragment));
    assert_eq!((status, empty.line_count), (RMD_PANIC, 0));
    let outcome = inject(Function::LayoutFragmentParagraph, || paragraph(fragment, 0));
    assert_eq!(outcome, (RMD_PANIC, None));
    let outcome = inject(Function::LayoutFragmentDecorations, || {
        decorations(fragment, 1.0, 1)
    });
    assert_eq!(outcome, (RMD_PANIC, Vec::new(), 0));
    // SAFETY: The fragment came from `rmd_layout_fragment_create`, and nothing reads it any more.
    let status = inject(Function::LayoutFragmentFree, || unsafe {
        rmd_layout_fragment_free(Some(&mut fragment))
    });
    assert_eq!((status, fragment), (RMD_PANIC, ptr::null_mut()));
}

#[test]
fn a_source_gives_the_outlines_that_the_tables_lack() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let input = TestInput::with_source(&RmdFontSource {
        copy_outline: Some(copy_outline),
        ..source.source()
    });
    let (status, fragment) = input.layout(&[PLAIN, RmdTextRun { end: 5, ..PLAIN }]);
    assert_eq!(status, RMD_OK);
    let (_, contents) = contents(fragment);
    assert_eq!(contents.glyph_width.to_bits(), 1.25_f64.to_bits());
    assert_eq!((contents.drawn.start, contents.drawn.end), (1.0, 7.25));
    free(fragment);
    let (_, fragment) = input.layout(&[PLAIN, LINK]);
    let (_, underlines, count) = decorations(fragment, 2.0, 8);
    assert_eq!((underlines.first(), count), (Some(&(0.0, 0.5)), 3));
    free(fragment);
    drop(input);
    assert_eq!(source.contexts_released(), 1);
}
