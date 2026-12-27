//! Tests of the exports that build the text of a block with the attributes of a style.

use super::fragment::{contents as fragment_contents, create, free as free_fragment};
use super::*;
use crate::tests::content::{TestContent, free as free_element, take_patch};

const PADDING: RmdPadding = RmdPadding {
    top: 1.0,
    left: 2.0,
    bottom: 3.0,
    right: 4.0,
};

const TEXT: RmdTextStyle = RmdTextStyle {
    point_size: 10.0,
    x_height: 5.0,
    line_height: 0.0,
    line_height_rule: RMD_LINE_HEIGHT_NATURAL,
    font: 0,
    color: 0,
};

const LIST: RmdListStyle = RmdListStyle {
    indent: -1.0,
    marker_spacing: 4.0,
    paragraph_spacing: 6.0,
    bullet_size: -1.0,
    task_box_size: 12.0,
    number_color: 9,
};

const VALUES: RmdLayoutStyleValues = RmdLayoutStyleValues {
    quote: RmdQuoteStyle {
        text: RmdTextStyle { color: 11, ..TEXT },
        indent: 16.0,
        paragraph_spacing: 8.0,
    },
    bulleted_lists: [LIST; 10],
    ordered_lists: [LIST; 10],
    hidden_color: 10,
    body: TEXT,
    code: RmdTextStyle {
        font: 7,
        color: 1,
        ..TEXT
    },
    thematic_break: TEXT,
    headings: [TEXT; 6],
    table: TEXT,
    table_header: TEXT,
    heading_padding: [PADDING; 6],
    code_padding: PADDING,
    formula_padding: PADDING,
    thematic_break_padding: PADDING,
    code_tab_interval: 20.0,
    tab_interval: 30.0,
    thematic_break_height: 1.0,
    code_span_font: RMD_NO_INDEX,
    code_span_color: RMD_NO_INDEX,
    code_span_background: RMD_NO_INDEX,
    link_color: 2,
    inline_formula_color: RMD_NO_INDEX,
    formula_font: RMD_NO_INDEX,
    formula_color: RMD_NO_INDEX,
    is_link_underlined: true,
    is_table_header_bold: true,
};

const OPTIONS: RmdAttributedTextOptions = RmdAttributedTextOptions {
    width: 100.0,
    wrapping_width: 100.0,
    inset: 0.0,
    code_colors: ptr::null(),
    code_color_count: 0,
    source_formulas: ptr::null(),
    source_formula_count: 0,
    context: ptr::null_mut(),
    font: Some(find_font),
    formula_fonts: None,
    image_size: None,
    bullet_bounds: Some(bounds_of_bullet),
    cell: RMD_NO_INDEX,
    is_plain_text: false,
    locates_records: false,
};

/// Adds what the core asks for to the vector that a context points to, unless it is null.
unsafe fn note(context: *mut c_void, request: (&'static str, u32, u32)) {
    // SAFETY: The context is null or points to a vector that nothing else uses during the call.
    if let Some(requests) = unsafe { context.cast::<Vec<(&'static str, u32, u32)>>().as_mut() } {
        requests.push(request);
    }
}

/// Finds the only font of a state.
unsafe extern "C" fn find_font(
    context: *mut c_void,
    font: u32,
    traits: RmdFontTraits,
    _out_font: *mut u16,
) -> bool {
    // SAFETY: The tests pass a context that `note` takes.
    unsafe { note(context, ("font", font, traits)) };
    true
}

unsafe extern "C" fn find_no_font(_: *mut c_void, _: u32, _: RmdFontTraits, _: *mut u16) -> bool {
    false
}

unsafe extern "C" fn bounds_of_bullet(
    context: *mut c_void,
    font: u32,
    out_bounds: *mut RmdGlyphBounds,
) {
    let bounds = RmdGlyphBounds {
        x: 1.0,
        y: 2.0,
        width: 4.0,
        height: 4.0,
    };
    // SAFETY: The tests pass a context that `note` takes, and the core passes a valid output.
    unsafe {
        note(context, ("bullet", font, 0));
        out_bounds.write(bounds);
    }
}

unsafe extern "C" fn find_formula_fonts(
    context: *mut c_void,
    font: u32,
    _out_fonts: *mut RmdFormulaFonts,
) -> bool {
    // SAFETY: The tests pass a context that `note` takes.
    unsafe { note(context, ("formula fonts", font, 0)) };
    true
}

unsafe extern "C" fn size_of_image(
    context: *mut c_void,
    image: u32,
    _maximum_width: f64,
    _line_height: f64,
    out_width: *mut f64,
    out_height: *mut f64,
) -> bool {
    // SAFETY: The tests pass a context that `note` takes, and the core passes valid outputs.
    unsafe {
        note(context, ("image", image, 0));
        out_width.write(30.0);
        out_height.write(20.0);
    }
    true
}

/// A font state with one font, a style, and the first element of a part of a document.
struct Block {
    fonts: Fonts,
    style: *mut RmdLayoutStyle,
    element: *mut RmdTextElement,
}

impl Block {
    fn new(markdown: &str) -> Self {
        Self::of_part(markdown, 0)
    }

    fn of_part(markdown: &str, part: usize) -> Self {
        let fonts = Fonts::new();
        let source = TestSource::new(tables());
        assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
        let (status, style) = create_style(Some(&VALUES));
        assert_eq!(status, RMD_OK);
        let mut host = Host::with_flags(RMD_PARSER_MATH_ALL);
        let mut content = TestContent::new();
        take_patch(host.append(markdown.as_bytes()));
        assert_eq!(content.update(&mut host).0, RMD_OK);
        let (status, element) = content.element(part, 0);
        assert_eq!(status, RMD_OK);
        Self {
            fonts,
            style,
            element,
        }
    }

    fn text(&self, options: &RmdAttributedTextOptions) -> (RmdStatus, *mut RmdAttributedText) {
        // SAFETY: Both objects are valid, and only `drop` frees them.
        let (style, element) = unsafe { (self.style.as_ref(), self.element.as_ref()) };
        create_text(self.fonts.state(), style, element, Some(options))
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: The style came from `rmd_layout_style_create`, and nothing reads it any more.
        let status = unsafe { rmd_layout_style_free(Some(&mut self.style)) };
        free_element(self.element);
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
    element: Option<&RmdTextElement>,
    options: Option<&RmdAttributedTextOptions>,
) -> (RmdStatus, *mut RmdAttributedText) {
    let mut text = MaybeUninit::new(ptr::dangling_mut());
    let status =
        // SAFETY: The colors of the options hold as many readable values as their count says, unless
        // they are null.
        unsafe { rmd_attributed_text_create(state, style, element, options, Some(&mut text)) };
    // SAFETY: `rmd_attributed_text_create` writes its output before anything else.
    (status, unsafe { text.assume_init() })
}

fn contents(text: *mut RmdAttributedText) -> (RmdStatus, RmdAttributedTextContents) {
    let mut contents = MaybeUninit::uninit();
    // SAFETY: The text is null or came from `rmd_attributed_text_create` and has not been freed.
    let status = unsafe { rmd_attributed_text_contents(text.as_ref(), Some(&mut contents)) };
    // SAFETY: `rmd_attributed_text_contents` writes its output before anything else.
    (status, unsafe { contents.assume_init() })
}

/// Returns the values that a text lends, which stay valid until it is freed.
unsafe fn borrowed<'a, T>(values: *const T, count: usize) -> &'a [T] {
    if values.is_null() {
        assert_eq!(count, 0);
        return &[];
    }
    // SAFETY: The caller guarantees that `values` points to `count` readable values.
    unsafe { std::slice::from_raw_parts(values, count) }
}

fn free(mut text: *mut RmdAttributedText) {
    // SAFETY: The text came from `rmd_attributed_text_create`, and nothing reads it any more.
    assert_eq!(unsafe { rmd_attributed_text_free(Some(&mut text)) }, RMD_OK);
    assert!(text.is_null());
}

#[test]
fn a_block_of_code_gives_its_text_to_the_layout_fragment() {
    let _exclusive = exclusive();
    let block = Block::new("```\nab\n\ta\n```\n");
    let colors = [RmdCodeColor {
        line: 1,
        start: 1,
        end: 9,
        color: 5,
    }];
    let mut requests: Vec<(&str, u32, u32)> = Vec::new();
    let (status, text) = block.text(&RmdAttributedTextOptions {
        code_colors: colors.as_ptr(),
        code_color_count: colors.len(),
        context: (&raw mut requests).cast(),
        ..OPTIONS
    });
    assert_eq!((status, requests), (RMD_OK, vec![("font", 7, 0)]));
    let (status, held) = contents(text);
    assert_eq!((status, held.thematic_break_count), (RMD_OK, 0));
    let input = held.input;
    // SAFETY: The text keeps what it lends until it is freed below.
    let (characters, runs, paragraphs) = unsafe {
        (
            borrowed(input.text, input.text_length),
            borrowed(input.runs, input.run_count),
            borrowed(input.styled_paragraphs, input.styled_paragraph_count),
        )
    };
    assert_eq!(String::from_utf16_lossy(characters), "ab\n\ta");
    let runs: Vec<_> = runs.iter().map(|run| (run.end, run.color)).collect();
    assert_eq!(runs, [(4, 1), (5, 5)]);
    assert_eq!((input.left_padding, input.right_padding), (2.0, 4.0));
    let style = &paragraphs[0].style;
    assert_eq!((paragraphs.len(), paragraphs[0].end), (1, 5));
    // SAFETY: The tab stops belong to the text too.
    let stops = unsafe { borrowed(style.tab_stops, style.tab_stop_count) };
    assert_eq!((stops.len(), stops[0].location), (64, 22.0));
    let (status, fragment) = create(block.fonts.state(), Some(&input));
    assert_eq!(status, RMD_OK);
    free(text);
    let (status, contents) = fragment_contents(fragment);
    assert_eq!((status, contents.line_count), (RMD_OK, 2));
    free_fragment(fragment);
}

#[test]
fn a_row_gives_the_places_of_its_cells() {
    let _exclusive = exclusive();
    let table = Block::new("| ab | |\n| --- | :-: |\n");
    let (status, text) = table.text(&OPTIONS);
    assert_eq!(status, RMD_OK);
    let (_, held) = contents(text);
    // SAFETY: The text keeps what it lends until it is freed below.
    let cells = unsafe { borrowed(held.input.cells, held.input.cell_count) };
    let cell = |start, end, alignment| RmdCellText {
        start,
        end,
        color: VALUES.table_header.color,
        alignment,
        font: 0,
        measures_every_word: true,
    };
    let (start, center) = (RMD_CELL_ALIGNMENT_START, RMD_CELL_ALIGNMENT_CENTER);
    assert_eq!(cells, [cell(0, 2, start), cell(3, 3, center)]);
    free(text);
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
            borrowed(held.thematic_breaks, held.thematic_break_count),
            borrowed(held.input.shapes, held.input.shape_count),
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
fn a_heading_gives_its_links_formulas_and_images() {
    let _exclusive = exclusive();
    let block = Block::new("## **a** [b](c) \\(x\\) ![d](e)\n");
    let mut requests: Vec<(&str, u32, u32)> = Vec::new();
    let source_formulas = [16];
    let (status, text) = block.text(&RmdAttributedTextOptions {
        source_formulas: source_formulas.as_ptr(),
        source_formula_count: source_formulas.len(),
        context: (&raw mut requests).cast(),
        formula_fonts: Some(find_formula_fonts),
        image_size: Some(size_of_image),
        ..OPTIONS
    });
    assert_eq!(status, RMD_OK);
    let expected = [
        ("font", 0, RMD_FONT_TRAIT_BOLD),
        ("font", 0, 0),
        ("formula fonts", 0, 0),
        ("image", 12, 0),
    ];
    assert_eq!(requests, expected);
    let (_, held) = contents(text);
    let input = &held.input;
    // SAFETY: The text keeps what it lends until it is freed below.
    let (links, formulas, delimiters, attachments, headings) = unsafe {
        (
            borrowed(held.links, held.link_count),
            borrowed(input.formulas, input.formula_count),
            borrowed(held.delimiters, held.delimiter_count),
            borrowed(input.attachments, input.attachment_count),
            borrowed(held.headings, held.heading_count),
        )
    };
    let links: Vec<_> = links
        .iter()
        .map(|link| (link.start, link.end, link.destination))
        .collect();
    assert_eq!(links, [(2, 3, 0)]);
    let expected = RmdTextFormula {
        start: 4,
        end: 7,
        identity: 16,
        fonts: 0,
        source_font: 0,
        is_closed: true,
        is_display: false,
        shows_source: true,
    };
    assert_eq!((formulas, input.formula_font_count), (&[expected][..], 1));
    // SAFETY: The delimiters belong to the text too.
    let (opening, closing) = unsafe {
        (
            borrowed(delimiters[0].opening, delimiters[0].opening_length),
            borrowed(delimiters[0].closing, delimiters[0].closing_length),
        )
    };
    assert_eq!((opening, closing), (&[0x5C, 0x28][..], &[0x5C, 0x29][..]));
    assert_eq!((attachments.len(), attachments[0].offset), (1, 8));
    let box_height = attachments[0].height + attachments[0].depth;
    assert_eq!((attachments[0].width, box_height), (30.0, 20.0));
    let headings: Vec<_> = headings
        .iter()
        .map(|heading| (heading.start, heading.end, heading.level))
        .collect();
    assert_eq!(headings, [(0, 9, 2)]);
    free(text);
}

#[test]
fn without_callbacks_a_formula_shows_its_source_and_an_image_its_alternative_text() {
    let _exclusive = exclusive();
    let block = Block::new("$x$ ![d](e)\n");
    let (status, text) = block.text(&OPTIONS);
    assert_eq!(status, RMD_OK);
    let (_, held) = contents(text);
    let input = &held.input;
    // SAFETY: The text keeps what it lends until it is freed below.
    let (characters, formulas) = unsafe {
        (
            borrowed(input.text, input.text_length),
            borrowed(input.formulas, input.formula_count),
        )
    };
    let characters = String::from_utf16_lossy(characters);
    assert_eq!(characters, "\u{2066}x\u{2069} d");
    assert_eq!(formulas[0].fonts, RMD_NO_INDEX);
    let (status, fragment) = create(block.fonts.state(), Some(input));
    assert_eq!(status, RMD_OK);
    free_fragment(fragment);
    free(text);
}

#[test]
fn a_list_gives_its_markers_with_the_shapes_that_keep_room_for_them() {
    let _exclusive = exclusive();
    let block = Block::new("- > a\n");
    let mut requests: Vec<(&str, u32, u32)> = Vec::new();
    let options = RmdAttributedTextOptions {
        context: (&raw mut requests).cast(),
        locates_records: true,
        ..OPTIONS
    };
    let (status, text) = block.text(&options);
    assert_eq!(status, RMD_OK);
    let digits = RMD_FONT_TRAIT_MONOSPACED_DIGITS;
    let expected = [("font", 0, digits), ("font", 0, 0), ("bullet", 0, 0)];
    assert_eq!(requests, expected);
    let (_, held) = contents(text);
    // SAFETY: The text keeps what it lends until it is freed below.
    let (markers, shapes, quotes, quoted_text, items, ranges) = unsafe {
        (
            borrowed(held.list_markers, held.list_marker_count),
            borrowed(held.input.shapes, held.input.shape_count),
            borrowed(held.quotes, held.quote_count),
            borrowed(held.quoted_text, held.quoted_text_count),
            borrowed(held.list_item_starts, held.list_item_start_count),
            borrowed(held.record_ranges, held.record_range_count),
        )
    };
    let bounds = RmdGlyphBounds {
        x: 0.0,
        y: 2.0,
        width: 4.0,
        height: 4.0,
    };
    let marker = &markers[0];
    assert_eq!((markers.len(), marker.kind), (1, RMD_LIST_MARKER_DISC));
    assert_eq!((marker.start, marker.end, marker.level), (0, 1, 1));
    assert_eq!(
        (marker.bounds.y, marker.bounds.width),
        (bounds.y, bounds.width)
    );
    let shapes: Vec<_> = shapes
        .iter()
        .map(|shape| (shape.start, shape.end, shape.ascent, shape.is_aligned))
        .collect();
    assert_eq!(shapes, [(0, 1, 6.0, false)]);
    let quotes: Vec<_> = quotes
        .iter()
        .map(|quote| (quote.start, quote.end))
        .collect();
    assert_eq!((quotes, quoted_text.len()), (vec![(0, 3)], 1));
    assert_eq!((items[0].offset, items[0].level), (0, 1));
    let ranges: Vec<_> = ranges
        .iter()
        .map(|range| (range.start, range.end))
        .collect();
    assert_eq!(ranges, [(0, 3), (0, 3), (2, 3), (2, 3), (2, 3)]);
    let (status, fragment) = create(block.fonts.state(), Some(&held.input));
    assert_eq!(status, RMD_OK);
    free_fragment(fragment);
    free(text);
}

#[test]
fn a_card_gets_the_insets_of_the_lists_and_quotes_around_it() {
    let _exclusive = exclusive();
    let block = Block::of_part("- > a\n  >\n  > ```\n  > b\n  > ```\n", 1);
    let state = block.fonts.state();
    // SAFETY: Both objects are valid until `block` is dropped.
    let (style, element) = unsafe { (block.style.as_ref(), block.element.as_ref()) };
    let mut insets = [MaybeUninit::uninit(); 4];
    let mut count = MaybeUninit::uninit();
    // SAFETY: `insets` holds as many values as the capacity says.
    let status = unsafe {
        let insets = insets.as_mut_ptr().cast();
        rmd_text_element_card_insets(
            element,
            state,
            style,
            Some(&OPTIONS),
            insets,
            4,
            Some(&mut count),
        )
    };
    // SAFETY: The call wrote the count and as many values.
    let insets: Vec<f64> = unsafe {
        let count = count.assume_init();
        insets[..count]
            .iter()
            .map(|inset| inset.assume_init())
            .collect()
    };
    assert_eq!((status, insets.len()), (RMD_OK, 3));
    assert_eq!((insets[0], insets[2]), (0.0, insets[1] + 16.0));
    // SAFETY: A null array may have no capacity only.
    let status = unsafe {
        let options = Some(&OPTIONS);
        rmd_text_element_card_insets(
            element,
            state,
            style,
            options,
            ptr::null_mut(),
            1,
            Some(&mut count),
        )
    };
    assert_eq!(status, RMD_INVALID_ARGUMENT);
}

#[test]
fn a_wrong_argument_gives_no_text() {
    let _exclusive = exclusive();
    let invalid = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    let block = Block::new("```\nab\n```\n");
    let refused = RmdAttributedTextOptions {
        font: Some(find_no_font),
        ..OPTIONS
    };
    assert_eq!(block.text(&refused), (RMD_LAYOUT_FAILED, ptr::null_mut()));
    for options in [
        RmdAttributedTextOptions {
            font: None,
            ..OPTIONS
        },
        RmdAttributedTextOptions {
            bullet_bounds: None,
            ..OPTIONS
        },
        RmdAttributedTextOptions {
            code_color_count: 1,
            ..OPTIONS
        },
        RmdAttributedTextOptions {
            source_formula_count: 1,
            ..OPTIONS
        },
        RmdAttributedTextOptions { cell: 1, ..OPTIONS },
        RmdAttributedTextOptions { cell: 9, ..OPTIONS },
    ] {
        assert_eq!(block.text(&options), invalid, "{options:?}");
    }
    let state = block.fonts.state();
    // SAFETY: Both objects are valid until `block` is dropped.
    let (style, element) = unsafe { (block.style.as_ref(), block.element.as_ref()) };
    assert_eq!(create_text(None, style, element, Some(&OPTIONS)), invalid);
    assert_eq!(create_text(state, None, element, Some(&OPTIONS)), invalid);
    assert_eq!(create_text(state, style, None, Some(&OPTIONS)), invalid);
    assert_eq!(create_text(state, style, element, None), invalid);
    let (status, empty) = contents(ptr::null_mut());
    assert_eq!(
        (status, empty.input.text_length, empty.thematic_break_count),
        (RMD_INVALID_ARGUMENT, 0, 0)
    );
    // SAFETY: Null arguments need nothing else.
    unsafe {
        assert_eq!(
            rmd_attributed_text_create(state, style, element, Some(&OPTIONS), None),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(rmd_attributed_text_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_attributed_text_free(Some(&mut ptr::null_mut())), RMD_OK);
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
    let outcome = inject(Function::AttributedTextCreate, || block.text(&OPTIONS));
    assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    let (_, mut text) = block.text(&OPTIONS);
    let (status, empty) = inject(Function::AttributedTextContents, || contents(text));
    assert_eq!((status, empty.input.text_length), (RMD_PANIC, 0));
    // SAFETY: The text came from `rmd_attributed_text_create`, and nothing reads it any more.
    let status = inject(Function::AttributedTextFree, || unsafe {
        rmd_attributed_text_free(Some(&mut text))
    });
    assert_eq!((status, text), (RMD_PANIC, ptr::null_mut()));
    let (_, mut style) = create_style(Some(&VALUES));
    // SAFETY: The style came from `rmd_layout_style_create`, and nothing reads it any more.
    let status = inject(Function::LayoutStyleFree, || unsafe {
        rmd_layout_style_free(Some(&mut style))
    });
    assert_eq!((status, style), (RMD_PANIC, ptr::null_mut()));
}
