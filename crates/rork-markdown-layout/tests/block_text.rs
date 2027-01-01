//! Builds the text of elements in a style, and checks the lines, the colors and the tab stops that
//! the text gets.
//!
//! The font has 10 points and lines that reach 8 points above the baseline and 2 points below it.

use std::sync::{Arc, LazyLock};

use rork_markdown_core::{MathDelimiters, Parser, RecordKind};
use rork_markdown_layout::block_text::{
    Attachment, BlockText, BlockTextOptions, Bounds, Bullet, CodeColor, Formula, FormulaKind,
    Heading, Host, ImageRequest, ListItemStart, MarkerWidths, MeasuredLine, Quote, QuotedText,
    TextMarker, TextMarkerKind, ThematicBreak, card_insets,
};
use rork_markdown_layout::content::{DocumentContent, TextElement};
use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::font_state::FormulaFonts;
use rork_markdown_layout::fragment::TextRun;
use rork_markdown_layout::style::{
    CodeSpanStyle, FontTraits, LIST_LEVELS, LayoutStyle, LineHeight, LinkStyle, ListStyle, Padding,
    QuoteStyle, StyleFont, TextStyle,
};
use rork_markdown_layout::table::{CellAlignment, MeasuredWords};
use rork_markdown_layout::typesetter::{DEFAULT_TAB_STOPS, ParagraphStyle};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const BODY: TextStyle = TextStyle {
    font: 0,
    point_size: 10.0,
    x_height: 5.0,
    color: 0,
    line_height: LineHeight::Natural,
};

const HEADING: TextStyle = TextStyle {
    font: 3,
    point_size: 20.0,
    ..BODY
};

const BULLETED: ListStyle = ListStyle {
    indent: None,
    marker_spacing: 4.0,
    paragraph_spacing: 6.0,
    number_color: 9,
    bullet_size: None,
    task_box_size: 12.0,
};

const STYLE: LayoutStyle = LayoutStyle {
    body: BODY,
    quote: QuoteStyle {
        text: TextStyle { color: 11, ..BODY },
        indent: 16.0,
        paragraph_spacing: 8.0,
        rule_width: 3.0,
    },
    bulleted_lists: [BULLETED; LIST_LEVELS],
    ordered_lists: [BULLETED; LIST_LEVELS],
    hidden_color: 10,
    code: TextStyle {
        font: 1,
        color: 1,
        ..BODY
    },
    thematic_break: TextStyle { font: 2, ..BODY },
    headings: [
        HEADING,
        BODY,
        BODY,
        BODY,
        BODY,
        TextStyle {
            color: 6,
            ..HEADING
        },
    ],
    table: TextStyle { color: 7, ..BODY },
    table_header: TextStyle { color: 8, ..BODY },
    is_table_header_bold: true,
    code_span: CodeSpanStyle {
        font: Some(1),
        color: None,
        background: Some(3),
    },
    link: LinkStyle {
        color: Some(4),
        is_underlined: true,
    },
    inline_formula_color: Some(5),
    formula_font: None,
    formula_color: Some(2),
    heading_padding: [Padding {
        top: 0.0,
        left: 3.0,
        bottom: 0.0,
        right: 5.0,
    }; 6],
    code_line_width: None,
    code_padding: Padding {
        top: 5.0,
        left: 12.0,
        bottom: 6.0,
        right: 7.0,
    },
    formula_padding: Padding {
        top: 0.0,
        left: 4.0,
        bottom: 0.0,
        right: 3.0,
    },
    thematic_break_padding: Padding {
        top: 9.0,
        left: 1.0,
        bottom: 9.0,
        right: 2.0,
    },
    code_tab_interval: 20.0,
    tab_interval: 30.0,
    thematic_break_height: 1.0,
    point_length: 1.0,
};

static WIDTHS: LazyLock<MarkerWidths> = LazyLock::new(MarkerWidths::new);

static OPTIONS: LazyLock<BlockTextOptions<'_>> = LazyLock::new(|| BlockTextOptions {
    width: 100.0,
    wrapping_width: 100.0,
    inset: 0.0,
    cell: None,
    code_colors: &[],
    source_formulas: &[],
    shows_images: true,
    cell_room: None,
    is_plain_text: false,
    locates_records: false,
    marker_widths: &WIDTHS,
});

/// Returns the elements of the first part of a document.
fn elements(markdown: &str) -> Vec<Arc<TextElement>> {
    let mut parser = Parser::with_math(MathDelimiters::ALL);
    let _ = parser.push(markdown.as_bytes());
    let mut content = DocumentContent::new();
    content.update(&mut parser);
    content
        .part(0)
        .map_or_default(|(_, elements)| elements.elements().to_vec())
}

/// A host that finds the font of the style with a number at an index of the state that is 10 more,
/// or 110 more for the bold face, 210 more for the italic one and 410 more for that of numbers.
///
/// Each character is 5 points wide, and the ink of a bullet 4 points.
#[derive(Default)]
struct TestHost {
    /// The size of each image, or `None` to show its alternative text.
    image: Option<(f64, f64)>,
    requests: Vec<ImageRequest>,
    lacks_fonts: bool,
    /// The number of texts that the host laid out.
    measured: usize,
}

impl Host for TestHost {
    fn font(&mut self, font: u32, traits: FontTraits) -> Option<StyleFont> {
        let bold = if traits.is_bold { 100 } else { 0 };
        let italic = if traits.is_italic { 200 } else { 0 };
        let digits = if traits.has_monospaced_digits { 400 } else { 0 };
        let index = u16::try_from(font).ok()? + 10 + bold + italic + digits;
        (!self.lacks_fonts).then_some(StyleFont::with_metrics(index, 8.5, 1.5, 0.0))
    }

    fn formula_fonts(&mut self, font: u32) -> Option<FormulaFonts> {
        Some(FormulaFonts {
            math: u16::try_from(font + 50).ok()?,
            ..FormulaFonts::default()
        })
    }

    fn image_size(&mut self, image: &ImageRequest) -> Option<(f64, f64)> {
        self.requests.push(*image);
        self.image
    }

    fn measure(&mut self, text: &str, _font: u16) -> Option<MeasuredLine> {
        self.measured += 1;
        let characters = u16::try_from(text.encode_utf16().count()).ok()?;
        Some(MeasuredLine {
            positions: (0..characters)
                .map(|index| Some(5.0 * f64::from(index)))
                .collect(),
            width: 5.0 * f64::from(characters),
        })
    }

    fn bullet_bounds(&mut self, _font: u32) -> Bounds {
        Bounds {
            x: 1.0,
            y: 2.0,
            width: 4.0,
            height: 4.0,
        }
    }
}

fn block_with(
    element: &TextElement,
    style: &LayoutStyle,
    options: &BlockTextOptions<'_>,
) -> Result<BlockText> {
    let mut host = TestHost::default();
    BlockText::new(element, style, options, &mut host).ok_or_else(|| "no text".into())
}

/// Returns the text of the first element of a document.
fn block(markdown: &str, options: &BlockTextOptions<'_>) -> Result<BlockText> {
    block_with(
        elements(markdown).first().ok_or("no element")?,
        &STYLE,
        options,
    )
}

fn text(block: &BlockText) -> String {
    String::from_utf16_lossy(&block.text)
}

/// Returns the end, the font and the color of each run.
fn runs(block: &BlockText) -> Vec<(u32, u16, u32)> {
    let runs = block.runs.iter();
    runs.map(|run| (run.end, run.font, run.color)).collect()
}

/// Returns the locations of the tab stops of a text whose paragraphs share one style.
fn tab_locations(block: &BlockText) -> Vec<f64> {
    let mut paragraphs = block.paragraphs();
    assert_eq!(paragraphs.len(), 1);
    let stops = paragraphs
        .next()
        .map(|paragraphs| paragraphs.style.tab_stops);
    let stops = stops.unwrap_or_default().iter();
    stops.map(|stop| stop.location).collect()
}

fn colored(line: u32, range: std::ops::Range<u32>, color: u32) -> CodeColor {
    CodeColor { line, range, color }
}

#[test]
fn each_line_of_code_is_a_paragraph_and_an_empty_one_holds_a_zero_width_space() -> Result {
    let code = block("```\na\r\n\n  b\n```\n", &OPTIONS)?;
    assert_eq!(text(&code), "a\n\u{200B}\n  b");
    assert_eq!(runs(&code), [(7, 11, 1)]);
    assert_eq!(text(&block("```\n```\n", &OPTIONS)?), "\u{200B}");
    assert_eq!(
        text(&block("```\n\n\n```\n", &OPTIONS)?),
        "\u{200B}\n\u{200B}"
    );
    Ok(())
}

#[test]
fn a_block_of_code_puts_its_padding_into_the_indents_and_runs_left_to_right() -> Result {
    let options = BlockTextOptions {
        wrapping_width: 5_000.0,
        inset: 3.0,
        ..*OPTIONS
    };
    let code = block("```\na\n```\n", &options)?;
    let paragraphs = code.paragraphs().next().ok_or("no paragraph")?;
    assert_eq!(paragraphs.end, 1);
    assert_eq!(
        ParagraphStyle {
            tab_stops: &[],
            ..paragraphs.style
        },
        ParagraphStyle {
            width: 5_000.0,
            direction: Some(WritingDirection::LeftToRight),
            first_line_head_indent: 15.0,
            head_indent: 15.0,
            tail_indent: -7.0,
            tab_stops: &[],
            default_tab_interval: 20.0,
            minimum_line_height: 10.0,
            ..ParagraphStyle::default()
        }
    );
    assert_eq!(
        code.padding,
        Padding {
            left: 15.0,
            ..STYLE.code_padding
        }
    );
    Ok(())
}

#[test]
fn a_line_height_above_that_of_the_font_goes_half_above_and_half_below_the_text() -> Result {
    let element = &elements("<div>")[0];
    for (line_height, spacing) in [
        (LineHeight::Natural, 0.0),
        (LineHeight::Exact(9.0), 0.0),
        (LineHeight::Exact(14.0), 2.0),
        (LineHeight::Multiple(1.5), 2.5),
        (LineHeight::Leading(3.0), 1.5),
    ] {
        let mut style = STYLE;
        style.body.line_height = line_height;
        let html = block_with(element, &style, &OPTIONS)?;
        let paragraphs = html.paragraphs().next().ok_or("no paragraph")?;
        assert_eq!(
            (
                paragraphs.style.minimum_line_height,
                paragraphs.style.line_spacing
            ),
            (10.0 + spacing, spacing),
            "{line_height:?}"
        );
    }
    Ok(())
}

#[test]
fn a_font_whose_descent_is_above_the_baseline_asks_for_lines_down_to_the_baseline() {
    let font = StyleFont::with_metrics(3, 8.0, -2.0, 5.0);
    assert_eq!(font.index(), 3);
    assert_eq!((font.ascent(), font.descent()), (8.0, 0.0));
    assert_eq!(font.leading(), 3.0);
    let font = StyleFont::with_metrics(3, -1.0, 2.0, 0.0);
    assert_eq!((font.ascent(), font.descent()), (0.0, 2.0));
}

#[test]
fn code_colors_go_to_their_lines_and_never_cut_a_grapheme_cluster() -> Result {
    let colors = [
        colored(0, 0..2, 5),
        colored(0, 2..4, 5),
        colored(2, 0..2, 6),
        colored(2, 4..90, 7),
        colored(9, 0..1, 8),
    ];
    let options = BlockTextOptions {
        code_colors: &colors,
        ..*OPTIONS
    };
    let code = block(
        "```\nlet a\n\n\u{1F469}\u{200D}\u{1F680}bc\n```\n",
        &options,
    )?;
    assert_eq!(text(&code), "let a\n\u{200B}\n\u{1F469}\u{200D}\u{1F680}bc");
    assert_eq!(
        runs(&code),
        [(4, 11, 5), (8, 11, 1), (13, 11, 6), (15, 11, 7)],
        "a cluster goes with its first character, and a separator with the one before it"
    );
    Ok(())
}

#[test]
fn a_color_that_ends_with_its_line_colors_the_separator() -> Result {
    let colors = [colored(0, 0..1, 5)];
    let options = BlockTextOptions {
        code_colors: &colors,
        ..*OPTIONS
    };
    let code = block("```\na\nb\n```\n", &options)?;
    assert_eq!(runs(&code), [(2, 11, 5), (3, 11, 1)]);
    assert_eq!(runs(&block("<div>", &options)?), [(5, 10, 0)], "raw HTML");
    Ok(())
}

#[test]
fn code_has_64_tab_stops_and_other_text_has_those_that_its_width_holds() -> Result {
    let code = tab_locations(&block("```\na\n```\n", &OPTIONS)?);
    assert_eq!((code.len(), code[0], code[63]), (64, 32.0, 1_292.0));
    let html = |inset| {
        let options = BlockTextOptions { inset, ..*OPTIONS };
        block("<div>", &options).map(|html| tab_locations(&html))
    };
    assert_eq!(
        html(0.0)?,
        [0.0],
        "text at the edge moves to the default stops"
    );
    assert_eq!(html(10.0)?, [40.0, 70.0, 100.0]);
    assert_eq!(html(90.0)?, [120.0], "the first stop is there in any width");
    Ok(())
}

#[test]
fn a_thematic_break_lies_on_a_zero_width_space_halfway_up_its_line() -> Result {
    let options = BlockTextOptions {
        inset: 3.0,
        ..*OPTIONS
    };
    let rule = block("---\n", &options)?;
    assert_eq!(text(&rule), "\u{200B}");
    assert_eq!(runs(&rule), [(1, 12, 0)]);
    assert_eq!(
        rule.thematic_breaks,
        [ThematicBreak {
            offset: 0,
            inset: 4.0,
            trailing_inset: 2.0,
            ascent: 4.0,
        }]
    );
    Ok(())
}

#[test]
fn a_formula_that_takes_several_elements_shows_its_source_in_the_font_of_code() -> Result {
    let formula = format!("$$\n{}$$\n", "x + \\text{one}\n".repeat(600));
    let elements = elements(&formula);
    assert!(elements.len() > 1);
    let source = block_with(&elements[0], &STYLE, &OPTIONS)?;
    assert!(text(&source).starts_with("x + \\text{one}\nx"));
    assert_eq!(runs(&source), [(source.text.len().try_into()?, 11, 2)]);
    let unset = LayoutStyle {
        formula_color: None,
        ..STYLE
    };
    assert_eq!(block_with(&elements[0], &unset, &OPTIONS)?.runs[0].color, 0);
    Ok(())
}

#[test]
fn plain_text_gives_up_the_style_of_its_paragraphs() -> Result {
    let options = BlockTextOptions {
        is_plain_text: true,
        ..*OPTIONS
    };
    let code = block("```\na\nb\n```\n", &options)?;
    let paragraphs = code.paragraphs().next().ok_or("no paragraph")?;
    assert_eq!(
        paragraphs.style,
        ParagraphStyle {
            width: 100.0,
            tab_stops: &DEFAULT_TAB_STOPS,
            ..ParagraphStyle::default()
        }
    );
    assert_eq!(text(&code), "a\nb");
    let pixels = LayoutStyle {
        point_length: 3.0,
        ..STYLE
    };
    let code = block_with(&elements("a")[0], &pixels, &options)?;
    let paragraphs = code.paragraphs().next().ok_or("no paragraph")?;
    assert_eq!(paragraphs.style.tab_stops[0].location, 84.0);
    let image = elements("![Rain](u)");
    let mut host = TestHost {
        image: Some((20.0, 10.0)),
        ..TestHost::default()
    };
    let block = BlockText::new(&image[0], &STYLE, &options, &mut host).ok_or("no text")?;
    assert_eq!(text(&block), "Rain");
    assert_eq!(host.requests, []);
    Ok(())
}

#[test]
fn a_cell_of_a_table_that_lies_in_text_has_no_text_of_its_own() {
    let quote = "> ".repeat(32);
    let elements = elements(&format!("{quote}| A |\n{quote}| --- |\n{quote}| b |\n"));
    let cells = (0..elements[0].records.len())
        .filter(|&index| elements[0].records[index].kind == RecordKind::Cell);
    let built: Vec<_> = cells
        .map(|cell| BlockText::is_built(&elements[0], Some(cell)))
        .collect();
    assert_eq!(built, [false, false]);
}

#[test]
fn a_row_joins_the_texts_of_its_cells_with_tabs() -> Result {
    let table = "| [a](x) | | **b** `c`<br> | $d$ |\n| - | :- | :-: | -: |\n| [e](x)<br> | [f](x) | | g |\n";
    let words = [MeasuredWords::Every, MeasuredWords::First];
    for (element, words) in elements(table).iter().zip(words) {
        let records = 0..element.records.len();
        let cells: Vec<_> = records
            .filter(|&index| BlockText::is_built(element, Some(index)))
            .map(|cell| {
                let options = BlockTextOptions {
                    cell: Some(cell),
                    ..*OPTIONS
                };
                block_with(element, &STYLE, &options)
            })
            .collect::<Result<_>>()?;
        let row = block_with(element, &STYLE, &OPTIONS)?;
        let alignments: Vec<_> = row.cells.iter().map(|cell| cell.alignment).collect();
        let (start, left) = (CellAlignment::Start, CellAlignment::Left);
        let (center, right) = (CellAlignment::Center, CellAlignment::Right);
        assert_eq!(alignments, [start, left, center, right]);
        assert!(row.cells.iter().all(|cell| cell.measured_words == words));
        let mut joined = Vec::new();
        for (cell, own) in row.cells.iter().zip(&cells) {
            assert_eq!(own.cells.len(), 1);
            assert_eq!(own.cells[0].range.end as usize, own.text.len());
            let shown = if text(own) == "\u{200B}" {
                let run = own.runs.first().ok_or("no run")?;
                assert_eq!(cell.run, TextRun { end: 0, ..*run });
                &[]
            } else {
                &own.text[..]
            };
            if cell.range.start > 0 {
                joined.push(9);
            }
            assert_eq!(cell.range.start as usize, joined.len());
            joined.extend(shown);
            assert_eq!(cell.range.end as usize, joined.len());
        }
        assert_eq!(row.text, joined);
        assert_eq!(
            row.runs.last().map(|run| run.end as usize),
            Some(joined.len())
        );
        assert_eq!(
            row.paragraphs().last().map(|last| last.end as usize),
            Some(joined.len())
        );
        let links: usize = cells.iter().map(|cell| cell.links.len()).sum();
        assert_eq!(row.links.len(), links);
        assert!(row.links.iter().all(|link| {
            let range = link.range.start as usize..link.range.end as usize;
            !row.text[range].contains(&9)
        }));
    }
    Ok(())
}

#[test]
fn a_font_that_the_state_lacks_leaves_no_text() {
    let elements = elements("```\na\n```\n");
    let mut host = TestHost {
        lacks_fonts: true,
        ..TestHost::default()
    };
    let block = BlockText::new(&elements[0], &STYLE, &OPTIONS, &mut host);
    assert_eq!(block, None);
}

/// Returns the text of each run with its font, its color and its link.
fn attributes(block: &BlockText) -> Vec<(String, u16, u32, Option<u32>)> {
    let mut start = 0;
    let runs = block.runs.iter().map(|run| {
        let text = &block.text[start..run.end as usize];
        start = run.end as usize;
        let text = String::from_utf16_lossy(text);
        (text, run.font, run.color, run.link)
    });
    runs.collect()
}

/// Returns the address and the text of each link.
fn links(block: &BlockText, element: &TextElement) -> Vec<(String, String)> {
    let links = block.links.iter().map(|link| {
        let text = &block.text[link.range.start as usize..link.range.end as usize];
        let destination = element.string(link.destination).unwrap_or("none");
        (destination.into(), String::from_utf16_lossy(text))
    });
    links.collect()
}

/// Returns the first element of a document with its text, for a host that shows images of a size.
fn built(markdown: &str, image: Option<(f64, f64)>) -> Result<(Arc<TextElement>, BlockText)> {
    let element = elements(markdown).first().cloned().ok_or("no element")?;
    let mut host = TestHost {
        image,
        ..TestHost::default()
    };
    let block = BlockText::new(&element, &STYLE, &OPTIONS, &mut host).ok_or("no text")?;
    Ok((element, block))
}

/// Returns the text of the cell of a row that comes after `before` others.
fn cell(row: &str, before: usize) -> Result<BlockText> {
    let elements = elements(&format!("{row}\n| --- | --- |\n{row}\n"));
    let element = elements.get(before / 2).ok_or("no row")?;
    let mut cells =
        (0..element.records.len()).filter(|&index| BlockText::is_built(element, Some(index)));
    let options = BlockTextOptions {
        cell: cells.nth(before % 2),
        ..*OPTIONS
    };
    block_with(element, &STYLE, &options)
}

#[test]
fn emphasis_code_spans_and_links_change_the_attributes_of_their_text() -> Result {
    let (_, block) = built("a **b *c*** `d` [e *f*](x)\n", None)?;
    let expected = [
        ("a ", 10, 0, None),
        ("b ", 110, 0, None),
        ("c", 310, 0, None),
        (" ", 10, 0, None),
        ("d", 11, 0, None),
        (" ", 10, 0, None),
        ("e ", 10, 4, Some(0)),
        ("f", 210, 4, Some(0)),
    ];
    let attributes = attributes(&block);
    assert_eq!(
        attributes,
        expected.map(|(text, font, color, link)| (text.into(), font, color, link))
    );
    assert_eq!(block.runs[4].background, Some(3));
    let underlined: Vec<_> = block.runs.iter().map(|run| run.is_underlined).collect();
    assert_eq!(
        underlined,
        [false, false, false, false, false, false, true, true]
    );
    let (_, struck) = built("~~a~~ b\n", None)?;
    let struck: Vec<_> = struck
        .runs
        .iter()
        .map(|run| (run.end, run.is_struck))
        .collect();
    assert_eq!(struck, [(1, true), (3, false)]);
    Ok(())
}

#[test]
fn links_beside_each_other_join_when_they_lead_to_the_same_address() -> Result {
    let (element, block) = built("[a](x)[b](x)[c](y) [d](y) [e]()\n", None)?;
    let expected = [("x", "ab"), ("y", "c"), ("y", "d")];
    assert_eq!(
        links(&block, &element),
        expected.map(|(address, text)| (address.into(), text.into()))
    );
    let last = block.runs.last().ok_or("no run")?;
    assert_eq!((last.color, last.link), (4, None));
    Ok(())
}

#[test]
fn a_mark_after_a_link_belongs_to_the_letter_at_its_end() -> Result {
    let (element, block) = built("[e](x)\u{301}f\n", None)?;
    assert_eq!(links(&block, &element), [("x".into(), "e\u{301}".into())]);
    assert_eq!(runs(&block), [(2, 10, 4), (3, 10, 0)]);
    Ok(())
}

#[test]
fn a_line_break_in_a_paragraph_is_a_line_separator() -> Result {
    let (_, block) = built("a\nb  \r\nc\n", None)?;
    assert_eq!(text(&block), "a\u{2028}b\u{2028}c");
    assert_eq!(block.paragraphs().len(), 1);
    Ok(())
}

#[test]
fn a_heading_takes_the_style_and_the_padding_of_its_level() -> Result {
    let (_, block) = built("###### a *b*\n", None)?;
    assert_eq!(runs(&block), [(2, 13, 6), (3, 213, 6)]);
    assert_eq!(
        block.headings,
        [Heading {
            range: 0..3,
            level: 6
        }]
    );
    let paragraphs = block.paragraphs().next().ok_or("no paragraph")?;
    assert_eq!(paragraphs.style.head_indent, 3.0);
    assert_eq!(paragraphs.style.tail_indent, -5.0);
    assert_eq!(tab_locations(&block), [33.0, 63.0, 93.0]);
    Ok(())
}

#[test]
fn a_cell_breaks_lines_at_its_tags_but_not_at_its_end() -> Result {
    let row = "| a<br>**b**<BR /><br> | ![c](x) |";
    let header = cell(row, 0)?;
    assert_eq!(text(&header), "a\u{2028}b");
    assert_eq!(runs(&header), [(3, 110, 8)]);
    let first = cell(row, 2)?;
    assert_eq!(runs(&first), [(2, 10, 7), (3, 110, 7)]);
    assert_eq!(text(&cell(row, 3)?), "c");
    Ok(())
}

#[test]
fn a_header_of_only_line_breaks_holds_a_space_in_the_font_of_the_header() -> Result {
    let header = cell("| <br> | a |", 0)?;
    assert_eq!(text(&header), "\u{200B}");
    assert_eq!(runs(&header), [(1, 10, 8)]);
    Ok(())
}

#[test]
fn an_image_takes_a_box_that_reaches_as_low_as_the_letters_or_lies_between_them() -> Result {
    let markdown = "a [~~![b](x)~~](y)\n";
    let (element, block) = built(markdown, Some((30.0, 20.0)))?;
    assert_eq!(text(&block), "a \u{FFFC}");
    let attachment = Attachment {
        offset: 2,
        identity: 5,
        width: 30.0,
        height: 19.0,
        depth: 1.0,
    };
    assert_eq!(block.attachments, [attachment]);
    assert_eq!(links(&block, &element), [("y".into(), "\u{FFFC}".into())]);
    let run = block.runs.last().ok_or("no run")?;
    assert!(!run.is_struck && !run.is_underlined);
    let (_, low) = built(markdown, Some((30.0, 5.0)))?;
    assert_eq!(
        (low.attachments[0].height, low.attachments[0].depth),
        (6.0, -1.0)
    );
    let sizes = [(f64::INFINITY, 20.0), (30.0, f64::NAN), (0.0, 20.0)];
    for size in sizes.map(Some).into_iter().chain([None]) {
        let (_, without_size) = built(markdown, size)?;
        assert_eq!(text(&without_size), "a b");
    }
    let (_, waiting) = built("a ![b](", Some((30.0, 20.0)))?;
    assert_eq!(text(&waiting), "a ");
    Ok(())
}

#[test]
fn an_image_in_the_alternative_text_of_another_shows_its_own_text() -> Result {
    let elements = elements("![a ![b](x) c](y)\n");
    let mut host = TestHost::default();
    let block = BlockText::new(&elements[0], &STYLE, &OPTIONS, &mut host).ok_or("no text")?;
    assert_eq!(text(&block), "a b c");
    assert_eq!(host.requests.len(), 1);
    Ok(())
}

#[test]
fn the_host_gets_the_width_of_the_lines_and_whole_heights_for_an_image() -> Result {
    let elements = elements("# ![a](x)\n");
    let mut host = TestHost::default();
    let _ = BlockText::new(&elements[0], &STYLE, &OPTIONS, &mut host).ok_or("no text")?;
    let request = ImageRequest {
        record: 1,
        maximum_width: 92.0,
        line_height: 9.0,
        cell: None,
    };
    assert_eq!(host.requests, [request]);
    Ok(())
}

/// Returns the text of a formula with the source around it.
fn formula(block: &BlockText) -> Result<(Formula, [String; 3])> {
    let formula = block.formulas.first().ok_or("no formula")?;
    let range = formula.range.start as usize..formula.range.end as usize;
    let parts = [&formula.opening, &block.text[range], &formula.closing];
    Ok((formula.clone(), parts.map(String::from_utf16_lossy)))
}

#[test]
fn a_formula_keeps_the_source_around_its_text() -> Result {
    for (markdown, expected) in [
        ("$x$\n", ["$", "\u{2066}x\u{2069}", "$"]),
        ("\\(x \\al", ["\\(", "\u{2066}x ", "\\al"]),
        ("```math\n\nx\n```\n", ["```math\n\n", "x", "\n```"]),
        ("$$x\ny$$\n", ["$$", "x\u{2028}y", "$$"]),
        (
            "```math\nx ``` y\n```\n",
            ["````math\n", "x ``` y", "\n````"],
        ),
        ("$$\nx\n\\al", ["$$\n", "x", "\n\\al"]),
    ] {
        let (_, block) = built(markdown, None)?;
        assert_eq!(formula(&block)?.1, expected, "{markdown}");
    }
    Ok(())
}

#[test]
fn a_formula_names_its_fonts_and_takes_the_color_of_formulas() -> Result {
    let (_, inline) = built("# **a $x$**\n", None)?;
    assert_eq!(runs(&inline), [(2, 113, 0), (5, 13, 5)]);
    let fonts: Vec<_> = inline
        .formula_fonts
        .iter()
        .map(|fonts| fonts.math)
        .collect();
    let (inline, _) = formula(&inline)?;
    assert_eq!((inline.fonts, inline.source_font), (Some(0), 11));
    assert_eq!(fonts, [53]);
    assert_eq!((inline.kind, inline.identity), (FormulaKind::Inline, 6));
    let options = BlockTextOptions {
        source_formulas: &[0],
        ..*OPTIONS
    };
    let display = block("$$\nx\n", &options)?;
    assert_eq!(runs(&display), [(1, 10, 2)]);
    let (display, _) = formula(&display)?;
    assert_eq!(display.kind, FormulaKind::Display);
    assert!(display.shows_source && !display.is_closed);
    Ok(())
}

#[test]
fn text_that_can_turn_out_to_be_a_formula_stays_hidden() -> Result {
    let (_, block) = built("a $x", None)?;
    assert_eq!(text(&block), "a ");
    assert_eq!(block.formulas, []);
    Ok(())
}

/// Returns where the first line and the other lines of each paragraph style start, and where its
/// tabs go.
fn indents(block: &BlockText) -> Vec<(f64, f64, Vec<f64>)> {
    let styles = block.paragraphs().map(|paragraphs| {
        let style = paragraphs.style;
        let stops = style.tab_stops.iter().map(|stop| stop.location).collect();
        (style.first_line_head_indent, style.head_indent, stops)
    });
    styles.collect()
}

/// Returns the space above each paragraph style of a text.
fn spacings(block: &BlockText) -> Vec<f64> {
    let styles = block.paragraphs();
    styles
        .map(|paragraphs| paragraphs.style.paragraph_spacing_before)
        .collect()
}

/// Returns the text of each element of a document.
fn blocks(markdown: &str) -> Result<Vec<BlockText>> {
    let elements = elements(markdown);
    let blocks = elements
        .iter()
        .map(|element| block_with(element, &STYLE, &OPTIONS));
    blocks.collect()
}

#[test]
fn a_bullet_draws_nothing_and_ends_before_the_room_of_two_digits() -> Result {
    let item = block("- a\n", &OPTIONS)?;
    assert_eq!(text(&item), "\u{2022}\ta");
    assert_eq!(runs(&item), [(2, 410, 10), (3, 10, 0)]);
    assert_eq!(indents(&item), [(11.0, 19.0, vec![19.0])]);
    assert_eq!(
        item.markers,
        [TextMarker {
            range: 0..1,
            kind: TextMarkerKind::Bullet {
                bullet: Bullet::Disc,
                bounds: Bounds {
                    x: 0.0,
                    y: 2.0,
                    width: 4.0,
                    height: 4.0,
                },
            },
            level: 1,
            is_ordered: false,
            font: 0,
            ascent: 6.0,
            height: 4.0,
        }]
    );
    let start = ListItemStart {
        offset: 0,
        level: Some(1),
        item: Some(1),
    };
    assert_eq!(item.list_item_starts, [start]);
    Ok(())
}

#[test]
fn numbers_end_before_the_text_and_only_the_items_of_a_loose_list_lie_apart() -> Result {
    let expected = |start, text| vec![(start, text, vec![text])];
    let items = blocks("9) a\n10) b\n")?;
    assert_eq!(
        (text(&items[0]), text(&items[1])),
        ("9)\ta".into(), "10)\tb".into())
    );
    assert_eq!(runs(&items[0]), [(3, 410, 9), (4, 10, 0)]);
    assert_eq!(indents(&items[0]), expected(5.0, 19.0));
    assert_eq!(indents(&items[1]), expected(0.0, 19.0));
    assert_eq!((items[1].leading_spacing, items[1].markers.len()), (0.0, 0));
    let items = blocks("999. a\n\n1000. b\n\n       c\n")?;
    assert_eq!(indents(&items[0]), expected(5.0, 29.0));
    assert_eq!(indents(&items[1])[0], (0.0, 29.0, vec![29.0]));
    let leading: Vec<_> = items.iter().map(|item| item.leading_spacing).collect();
    assert_eq!(
        (leading, spacings(&items[1])),
        (vec![0.0, 6.0], vec![0.0, 6.0])
    );
    Ok(())
}

#[test]
fn a_task_holds_the_place_of_its_box_with_a_tab() -> Result {
    let items = blocks("- [x] a\n- [ ] b\n")?;
    assert_eq!(
        (text(&items[0]), runs(&items[0])),
        ("\ta".into(), vec![(2, 10, 0)])
    );
    assert_eq!(indents(&items[0]), [(3.0, 19.0, vec![19.0])]);
    for (item, (is_checked, source_start)) in items.iter().zip([(true, 2), (false, 10)]) {
        let marker = TextMarker {
            range: 0..1,
            kind: TextMarkerKind::TaskBox {
                is_checked,
                source_start,
            },
            level: 1,
            is_ordered: false,
            font: 0,
            ascent: 8.5,
            height: 12.0,
        };
        assert_eq!(item.markers, [marker]);
    }
    Ok(())
}

#[test]
fn the_markers_of_items_that_start_with_a_list_share_a_line() -> Result {
    let list = block("- 1. a\n  2. b\n\n  c\n", &OPTIONS)?;
    assert_eq!(text(&list), "\u{2022}\t1.\ta\n2.\tb\nc");
    assert_eq!(
        indents(&list),
        [
            (11.0, 38.0, vec![24.0, 38.0]),
            (24.0, 38.0, vec![38.0]),
            (19.0, 19.0, vec![19.0]),
        ]
    );
    let starts: Vec<_> = list.list_item_starts.iter().collect();
    let starts: Vec<_> = starts
        .iter()
        .map(|item| (item.offset, item.level))
        .collect();
    assert_eq!(starts, [(0, Some(2)), (7, Some(2)), (12, None)]);
    Ok(())
}

#[test]
fn a_quote_moves_its_text_and_has_a_rule_where_the_text_around_it_starts() -> Result {
    let quote = block("> a\n>\n> > b\n", &OPTIONS)?;
    assert_eq!(text(&quote), "a\nb");
    assert_eq!(runs(&quote), [(3, 10, 11)]);
    let expected = [(16.0, 16.0, vec![16.0]), (32.0, 32.0, vec![32.0])];
    assert_eq!(indents(&quote), expected);
    assert_eq!(spacings(&quote), [0.0, 8.0]);
    let rule = |range, inset| Quote {
        range,
        inset,
        is_open: false,
    };
    assert_eq!(quote.quotes, [rule(2..3, 16.0), rule(0..3, 0.0)]);
    let part = |range| QuotedText {
        range,
        is_start: true,
    };
    assert_eq!(quote.quoted_text, [part(2..3), part(0..3)]);
    Ok(())
}

#[test]
fn a_thematic_break_and_a_formula_start_an_item_after_its_marker() -> Result {
    let item = block("- ***\n", &OPTIONS)?;
    assert_eq!(text(&item), "\u{2022}\t");
    assert_eq!(
        item.thematic_breaks,
        [ThematicBreak {
            offset: 1,
            inset: 19.0,
            trailing_inset: 0.0,
            ascent: 4.0,
        }]
    );
    let item = block("- $$x$$\n", &OPTIONS)?;
    assert_eq!(text(&item), "\u{2022}\t\u{2066}x\u{2069}");
    let formulas: Vec<_> = item
        .formulas
        .iter()
        .map(|formula| (formula.range.clone(), formula.kind))
        .collect();
    assert_eq!(formulas, [(2..5, FormulaKind::DisplayAfterMarker)]);
    Ok(())
}

#[test]
fn a_thematic_break_runs_the_way_of_the_text_before_it() -> Result {
    let quote = block("> \u{5D0}\n>\n> ---\n>\n> b\n", &OPTIONS)?;
    let styles: Vec<_> = quote
        .paragraphs()
        .map(|paragraphs| (paragraphs.end, paragraphs.style.direction))
        .collect();
    assert_eq!(
        styles,
        [
            (2, None),
            (4, Some(WritingDirection::RightToLeft)),
            (5, None)
        ]
    );
    Ok(())
}

#[test]
fn the_space_above_raw_html_lies_only_above_its_first_line() -> Result {
    let quote = block("> a\n>\n> <div>\n> b\n> </div>\n", &OPTIONS)?;
    assert_eq!(text(&quote), "a\n<div>\nb\n</div>");
    let ends: Vec<_> = quote.paragraphs().map(|style| style.end).collect();
    assert_eq!(
        (ends, spacings(&quote)),
        (vec![2, 8, 16], vec![0.0, 8.0, 0.0])
    );
    Ok(())
}

#[test]
fn a_record_shows_its_text_after_the_markers_around_it() -> Result {
    let options = BlockTextOptions {
        locates_records: true,
        ..*OPTIONS
    };
    let markdown = "- 1. b\n  2. c\n\n  d\n";
    let list = block(markdown, &options)?;
    assert_eq!(text(&list), "\u{2022}\t1.\tb\n2.\tc\nd");
    let element = &elements(markdown)[0];
    let ranges: Vec<_> = element
        .records
        .iter()
        .zip(&list.record_ranges)
        .filter(|(record, _)| record.kind != RecordKind::Text)
        .map(|(record, range)| (record.kind, range.clone()))
        .collect();
    assert_eq!(
        ranges,
        [
            (RecordKind::List, 0..13),
            (RecordKind::Item, 0..13),
            (RecordKind::List, 2..11),
            (RecordKind::Item, 0..6),
            (RecordKind::Paragraph, 5..6),
            (RecordKind::Item, 7..11),
            (RecordKind::Paragraph, 10..11),
            (RecordKind::Paragraph, 12..13),
        ]
    );
    assert_eq!(block("- a\n", &OPTIONS)?.record_ranges, []);
    let narrow = BlockTextOptions {
        width: 53.0,
        wrapping_width: 53.0,
        ..options
    };
    let list = block("1. 1. b\n", &narrow)?;
    assert_eq!(text(&list), "1.\tb");
    assert_eq!(list.record_ranges[..3], [0..4, 0..4, 0..4]);
    Ok(())
}

#[test]
fn a_cell_tells_only_what_its_own_records_show() -> Result {
    let row = &elements("| a | **b** c |\n| --- | --- |\n")[0];
    let cell = row
        .records
        .iter()
        .rposition(|record| record.kind == RecordKind::Cell)
        .ok_or("no cell")?;
    let options = BlockTextOptions {
        cell: Some(cell),
        locates_records: true,
        ..*OPTIONS
    };
    let ranges = block_with(row, &STYLE, &options)?.record_ranges;
    assert_eq!(ranges, [0..3, 0..1, 0..1, 1..3]);
    Ok(())
}

#[test]
fn the_line_breaks_that_a_cell_leaves_out_show_nothing_of_the_next_cell() -> Result {
    let row = &elements("| a<br><br> | bc |\n| - | - |\n")[0];
    let options = BlockTextOptions {
        locates_records: true,
        ..*OPTIONS
    };
    let block = block_with(row, &STYLE, &options)?;
    assert_eq!(text(&block), "a\tbc");
    let ranges = row.records.iter().zip(&block.record_ranges);
    let breaks: Vec<_> = ranges
        .filter(|(record, _)| record.kind == RecordKind::InlineHtml)
        .map(|(_, range)| range.clone())
        .collect();
    assert_eq!(breaks, [1..1, 1..1]);
    Ok(())
}

#[test]
fn a_card_starts_where_the_text_of_the_lists_and_quotes_around_it_starts() -> Result {
    let mut parser = Parser::new();
    let _ = parser.push(b"- > 1. a\n  >\n  >    ```\n  >    b\n  >    ```\n");
    let mut content = DocumentContent::new();
    content.update(&mut parser);
    let cards = (0..).map_while(|part| content.part(part));
    let elements: Vec<_> = cards
        .flat_map(|(_, elements)| elements.elements().to_vec())
        .collect();
    let mut cards = elements
        .iter()
        .filter(|element| !element.card_containers.is_empty());
    let card = cards.next().ok_or("no card")?;
    let mut host = TestHost::default();
    let insets = card_insets(card, &STYLE, 100.0, &WIDTHS, &mut host).ok_or("no font")?;
    assert_eq!(insets, [0.0, 19.0, 35.0, 35.0, 54.0]);
    Ok(())
}

#[test]
fn a_set_of_marker_widths_measures_each_marker_once() -> Result {
    let widths = MarkerWidths::new();
    let options = BlockTextOptions {
        marker_widths: &widths,
        ..*OPTIONS
    };
    let element = &elements("1. a\n2. b\n")[0];
    let mut host = TestHost::default();
    let first = BlockText::new(element, &STYLE, &options, &mut host).ok_or("no text")?;
    let measured = host.measured;
    assert!(measured > 0);
    let second = BlockText::new(element, &STYLE, &options, &mut host).ok_or("no text")?;
    assert_eq!((host.measured, second), (measured, first));
    Ok(())
}
