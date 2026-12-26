//! Tests of the exports that build the text of a block in the look of a style.

use super::unit::{contents as layout_contents, create, free as free_layout};
use super::*;
use crate::tests::reply::{Reply, free as free_unit, take_patch};

const PADDING: RmdPadding = RmdPadding {
    top: 1.0,
    left: 2.0,
    bottom: 3.0,
    right: 4.0,
};

const TEXT: RmdTextStyle = RmdTextStyle {
    point_size: 10.0,
    line_height: 0.0,
    line_height_rule: RMD_LINE_HEIGHT_NATURAL,
    font: 0,
    color: 0,
};

const VALUES: RmdLayoutStyleValues = RmdLayoutStyleValues {
    body: TEXT,
    code: RmdTextStyle {
        font: 7,
        color: 1,
        ..TEXT
    },
    thematic_break: TEXT,
    code_padding: PADDING,
    formula_padding: PADDING,
    thematic_break_padding: PADDING,
    code_tab_interval: 20.0,
    tab_interval: 30.0,
    thematic_break_height: 1.0,
    formula_color: RMD_NO_INDEX,
};

const OPTIONS: RmdUnitTextOptions = RmdUnitTextOptions {
    width: 100.0,
    wrapping_width: 100.0,
    inset: 0.0,
    code_colors: ptr::null(),
    code_color_count: 0,
    context: ptr::null_mut(),
    font: Some(find_font),
    is_plain_text: false,
};

/// Finds the only font of a state, and adds the numbers that the core asks for to the vector that
/// `context` points to, unless it is null.
unsafe extern "C" fn find_font(context: *mut c_void, font: u32, _out_font: *mut u16) -> bool {
    // SAFETY: The context is null or points to a vector that nothing else uses during the call.
    if let Some(numbers) = unsafe { context.cast::<Vec<u32>>().as_mut() } {
        numbers.push(font);
    }
    true
}

unsafe extern "C" fn find_no_font(_: *mut c_void, _: u32, _: *mut u16) -> bool {
    false
}

/// A font state with one font, a style, and the first unit of a reply.
struct Block {
    fonts: Fonts,
    style: *mut RmdLayoutStyle,
    unit: *mut RmdLayoutUnit,
}

impl Block {
    fn new(markdown: &str) -> Self {
        let fonts = Fonts::new();
        let source = TestSource::new(tables());
        assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
        let (status, style) = create_style(Some(&VALUES));
        assert_eq!(status, RMD_OK);
        let mut host = Host::new();
        let mut reply = Reply::new();
        take_patch(host.append(markdown.as_bytes()));
        assert_eq!(reply.update(&mut host).0, RMD_OK);
        let (status, unit) = reply.unit(0, 0);
        assert_eq!(status, RMD_OK);
        Self { fonts, style, unit }
    }

    fn text(&self, options: &RmdUnitTextOptions) -> (RmdStatus, *mut RmdUnitText) {
        // SAFETY: Both objects are valid, and only `drop` frees them.
        let (style, unit) = unsafe { (self.style.as_ref(), self.unit.as_ref()) };
        create_text(self.fonts.state(), style, unit, Some(options))
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: The style came from `rmd_layout_style_create`, and nothing reads it any more.
        let status = unsafe { rmd_layout_style_free(Some(&mut self.style)) };
        free_unit(self.unit);
        if !thread::panicking() {
            assert_eq!((status, self.style), (RMD_OK, ptr::null_mut()));
        }
    }
}

fn create_style(values: Option<&RmdLayoutStyleValues>) -> (RmdStatus, *mut RmdLayoutStyle) {
    let mut style = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: `style` is aligned storage for a pointer.
    let status = unsafe { rmd_layout_style_create(values, Some(&mut style)) };
    // SAFETY: `rmd_layout_style_create` writes its output before anything else.
    (status, unsafe { style.assume_init() })
}

fn create_text(
    state: Option<&RmdFontState>,
    style: Option<&RmdLayoutStyle>,
    unit: Option<&RmdLayoutUnit>,
    options: Option<&RmdUnitTextOptions>,
) -> (RmdStatus, *mut RmdUnitText) {
    let mut text = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: The colors of the options hold as many readable values as their count says, unless
    // they are null.
    let status = unsafe { rmd_unit_text_create(state, style, unit, options, Some(&mut text)) };
    // SAFETY: `rmd_unit_text_create` writes its output before anything else.
    (status, unsafe { text.assume_init() })
}

fn contents(text: *mut RmdUnitText) -> (RmdStatus, RmdUnitTextContents) {
    let mut contents = MaybeUninit::uninit();
    // SAFETY: The text is null or came from `rmd_unit_text_create` and has not been freed.
    let status = unsafe { rmd_unit_text_contents(text.as_ref(), Some(&mut contents)) };
    // SAFETY: `rmd_unit_text_contents` writes its output before anything else.
    (status, unsafe { contents.assume_init() })
}

/// Returns the values that a text lends, which stay valid until it is freed.
unsafe fn lent<'a, T>(values: *const T, count: usize) -> &'a [T] {
    if values.is_null() {
        assert_eq!(count, 0);
        return &[];
    }
    // SAFETY: The caller guarantees that `values` points to `count` readable values.
    unsafe { std::slice::from_raw_parts(values, count) }
}

fn free(mut text: *mut RmdUnitText) {
    // SAFETY: The text came from `rmd_unit_text_create`, and nothing reads it any more.
    assert_eq!(unsafe { rmd_unit_text_free(Some(&mut text)) }, RMD_OK);
    assert!(text.is_null());
}

#[test]
fn a_block_of_code_lends_its_text_to_the_unit_layout() {
    let _exclusive = exclusive();
    let block = Block::new("```\nab\n\ta\n```\n");
    let colors = [RmdCodeColor {
        line: 1,
        start: 1,
        end: 9,
        color: 5,
    }];
    let mut numbers: Vec<u32> = Vec::new();
    let (status, text) = block.text(&RmdUnitTextOptions {
        code_colors: colors.as_ptr(),
        code_color_count: colors.len(),
        context: (&raw mut numbers).cast(),
        ..OPTIONS
    });
    assert_eq!((status, numbers), (RMD_OK, vec![7]));
    let (status, held) = contents(text);
    assert_eq!((status, held.thematic_break_count), (RMD_OK, 0));
    let unit = held.unit;
    // SAFETY: The text keeps what it lends until it is freed below.
    let (characters, runs, paragraphs) = unsafe {
        (
            lent(unit.text, unit.text_length),
            lent(unit.runs, unit.run_count),
            lent(unit.styled_paragraphs, unit.styled_paragraph_count),
        )
    };
    assert_eq!(String::from_utf16_lossy(characters), "ab\n\ta");
    let runs: Vec<_> = runs.iter().map(|run| (run.end, run.color)).collect();
    assert_eq!(runs, [(4, 1), (5, 5)]);
    assert_eq!((unit.left_padding, unit.right_padding), (2.0, 4.0));
    let style = &paragraphs[0].style;
    assert_eq!((paragraphs.len(), paragraphs[0].end), (1, 5));
    // SAFETY: The tab stops belong to the text too.
    let stops = unsafe { lent(style.tab_stops, style.tab_stop_count) };
    assert_eq!((stops.len(), stops[0].location), (64, 22.0));
    let (status, layout) = create(block.fonts.state(), Some(&unit));
    assert_eq!(status, RMD_OK);
    free(text);
    let (status, laid_out) = layout_contents(layout);
    assert_eq!((status, laid_out.line_count), (RMD_OK, 2));
    free_layout(layout);
}

#[test]
fn a_thematic_break_comes_with_the_shape_that_keeps_room_for_it() {
    let _exclusive = exclusive();
    let block = Block::new("---\n");
    let (status, text) = block.text(&OPTIONS);
    assert_eq!(status, RMD_OK);
    let (_, held) = contents(text);
    // SAFETY: The text keeps what it lends until it is freed below.
    let (breaks, shapes) = unsafe {
        (
            lent(held.thematic_breaks, held.thematic_break_count),
            lent(held.unit.shapes, held.unit.shape_count),
        )
    };
    let places: Vec<_> = breaks
        .iter()
        .map(|rule| (rule.offset, rule.inset, rule.trailing_inset))
        .collect();
    assert_eq!(places, [(0, 2.0, 4.0)]);
    let shapes: Vec<_> = shapes
        .iter()
        .map(|shape| (shape.start, shape.end, shape.height, shape.is_aligned))
        .collect();
    assert_eq!(shapes, [(0, 1, 1.0, true)]);
    free(text);
}

#[test]
fn a_text_that_the_core_does_not_build_or_a_wrong_argument_gives_no_text() {
    let _exclusive = exclusive();
    let invalid = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    let paragraph = Block::new("Text");
    assert_eq!(paragraph.text(&OPTIONS), (RMD_UNSUPPORTED, ptr::null_mut()));
    let block = Block::new("```\nab\n```\n");
    let refused = RmdUnitTextOptions {
        font: Some(find_no_font),
        ..OPTIONS
    };
    assert_eq!(block.text(&refused), (RMD_LAYOUT_FAILED, ptr::null_mut()));
    for options in [
        RmdUnitTextOptions {
            font: None,
            ..OPTIONS
        },
        RmdUnitTextOptions {
            code_color_count: 1,
            ..OPTIONS
        },
    ] {
        assert_eq!(block.text(&options), invalid, "{options:?}");
    }
    let state = block.fonts.state();
    // SAFETY: Both objects are valid until `block` is dropped.
    let (style, unit) = unsafe { (block.style.as_ref(), block.unit.as_ref()) };
    assert_eq!(create_text(None, style, unit, Some(&OPTIONS)), invalid);
    assert_eq!(create_text(state, None, unit, Some(&OPTIONS)), invalid);
    assert_eq!(create_text(state, style, None, Some(&OPTIONS)), invalid);
    assert_eq!(create_text(state, style, unit, None), invalid);
    let (status, empty) = contents(ptr::null_mut());
    assert_eq!(
        (status, empty.unit.text_length, empty.thematic_break_count),
        (RMD_INVALID_ARGUMENT, 0, 0)
    );
    // SAFETY: Null arguments need nothing else.
    unsafe {
        assert_eq!(
            rmd_unit_text_create(state, style, unit, Some(&OPTIONS), None),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(rmd_unit_text_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_unit_text_free(Some(&mut ptr::null_mut())), RMD_OK);
    }
}

#[test]
fn a_style_with_an_unknown_line_height_rule_is_refused() {
    let _exclusive = exclusive();
    let mut values = VALUES;
    values.thematic_break.line_height_rule = 4;
    let invalid = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    assert_eq!(create_style(Some(&values)), invalid);
    assert_eq!(create_style(None), invalid);
    // SAFETY: Null arguments need nothing else.
    unsafe {
        assert_eq!(
            rmd_layout_style_create(Some(&VALUES), None),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(rmd_layout_style_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_layout_style_free(Some(&mut ptr::null_mut())), RMD_OK);
    }
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_in_a_text_export_empties_its_outputs() {
    let _exclusive = exclusive();
    let block = Block::new("```\nab\n```\n");
    let outcome = inject(Function::LayoutStyleCreate, || create_style(Some(&VALUES)));
    assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    let outcome = inject(Function::UnitTextCreate, || block.text(&OPTIONS));
    assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    let (_, mut text) = block.text(&OPTIONS);
    let (status, empty) = inject(Function::UnitTextContents, || contents(text));
    assert_eq!((status, empty.unit.text_length), (RMD_PANIC, 0));
    // SAFETY: The text came from `rmd_unit_text_create`, and nothing reads it any more.
    let status = inject(Function::UnitTextFree, || unsafe {
        rmd_unit_text_free(Some(&mut text))
    });
    assert_eq!((status, text), (RMD_PANIC, ptr::null_mut()));
    let (_, mut style) = create_style(Some(&VALUES));
    // SAFETY: The style came from `rmd_layout_style_create`, and nothing reads it any more.
    let status = inject(Function::LayoutStyleFree, || unsafe {
        rmd_layout_style_free(Some(&mut style))
    });
    assert_eq!((status, style), (RMD_PANIC, ptr::null_mut()));
}
