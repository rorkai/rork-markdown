//! Builds the text of units in a style, and checks the lines, the colors and the tab stops that
//! the text gets.
//!
//! The font has 10 points and lines that reach 8 points above the baseline and 2 points below it.

use std::sync::Arc;

use rork_markdown_core::{MathDelimiters, Parser, RecordKind};
use rork_markdown_layout::block_text::{
    Attachment, BlockText, BlockTextOptions, CodeColor, Formula, FormulaKind, Heading, Host,
    ImageRequest, ThematicBreak,
};
use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::reply::{LayoutUnit, ReplyLayout};
use rork_markdown_layout::style::{
    CodeSpanStyle, FontTraits, LayoutStyle, LineHeight, LinkStyle, Padding, StyleFont, TextStyle,
};
use rork_markdown_layout::typesetter::{DEFAULT_TAB_STOPS, ParagraphStyle};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const BODY: TextStyle = TextStyle {
    font: 0,
    point_size: 10.0,
    color: 0,
    line_height: LineHeight::Natural,
};

const HEADING: TextStyle = TextStyle {
    font: 3,
    point_size: 20.0,
    ..BODY
};

const STYLE: LayoutStyle = LayoutStyle {
    body: BODY,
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
};

const OPTIONS: BlockTextOptions<'_> = BlockTextOptions {
    width: 100.0,
    wrapping_width: 100.0,
    inset: 0.0,
    cell: None,
    code_colors: &[],
    source_formulas: &[],
    shows_images: true,
    is_plain_text: false,
};

/// Returns the units of the first part of a reply.
fn units(markdown: &str) -> Vec<Arc<LayoutUnit>> {
    let mut parser = Parser::with_math(MathDelimiters::ALL);
    let _ = parser.push(markdown.as_bytes());
    let mut layout = ReplyLayout::new();
    layout.update(&mut parser);
    layout
        .part(0)
        .map_or_default(|(_, units)| units.units().to_vec())
}

/// A host that finds the font of the style with a number at an index of the state that is 10 more,
/// or 110 more for the bold face and 210 more for the italic one.
#[derive(Default)]
struct TestHost {
    /// The size of each image, or `None` to show its alternative text.
    image: Option<(f64, f64)>,
    requests: Vec<ImageRequest>,
    lacks_fonts: bool,
}

impl Host for TestHost {
    fn font(&mut self, font: u32, traits: FontTraits) -> Option<StyleFont> {
        let bold = if traits.is_bold { 100 } else { 0 };
        let italic = if traits.is_italic { 200 } else { 0 };
        let index = u16::try_from(font).ok()? + 10 + bold + italic;
        (!self.lacks_fonts).then_some(StyleFont::with_metrics(index, 8.5, 1.5, 0.0))
    }

    fn formula_fonts(&mut self, font: u32) -> Option<u32> {
        Some(font + 50)
    }

    fn image_size(&mut self, image: &ImageRequest) -> Option<(f64, f64)> {
        self.requests.push(*image);
        self.image
    }
}

fn block_with(
    unit: &LayoutUnit,
    style: &LayoutStyle,
    options: &BlockTextOptions<'_>,
) -> Result<BlockText> {
    let mut host = TestHost::default();
    BlockText::new(unit, style, options, &mut host).ok_or_else(|| "no text".into())
}

/// Returns the text of the first unit of a reply.
fn block(markdown: &str, options: &BlockTextOptions<'_>) -> Result<BlockText> {
    block_with(units(markdown).first().ok_or("no unit")?, &STYLE, options)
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
        ..OPTIONS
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
    let unit = &units("<div>")[0];
    for (line_height, spacing) in [
        (LineHeight::Natural, 0.0),
        (LineHeight::Exact(9.0), 0.0),
        (LineHeight::Exact(14.0), 2.0),
        (LineHeight::Multiple(1.5), 2.5),
        (LineHeight::Leading(3.0), 1.5),
    ] {
        let mut style = STYLE;
        style.body.line_height = line_height;
        let html = block_with(unit, &style, &OPTIONS)?;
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
        ..OPTIONS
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
        ..OPTIONS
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
        let options = BlockTextOptions { inset, ..OPTIONS };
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
        ..OPTIONS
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
fn a_formula_that_takes_several_units_shows_its_source_in_the_font_of_code() -> Result {
    let formula = format!("$$\n{}$$\n", "x + \\text{one}\n".repeat(600));
    let units = units(&formula);
    assert!(units.len() > 1);
    let source = block_with(&units[0], &STYLE, &OPTIONS)?;
    assert!(text(&source).starts_with("x + \\text{one}\nx"));
    assert_eq!(runs(&source), [(source.text.len().try_into()?, 11, 2)]);
    let unset = LayoutStyle {
        formula_color: None,
        ..STYLE
    };
    assert_eq!(block_with(&units[0], &unset, &OPTIONS)?.runs[0].color, 0);
    Ok(())
}

#[test]
fn plain_text_gives_up_the_style_of_its_paragraphs() -> Result {
    let options = BlockTextOptions {
        is_plain_text: true,
        ..OPTIONS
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
    let image = units("![Rain](u)");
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
    let units = units(&format!("{quote}| A |\n{quote}| --- |\n{quote}| b |\n"));
    let cells = (0..units[0].records.len())
        .filter(|&index| units[0].records[index].kind == RecordKind::Cell);
    let built: Vec<_> = cells
        .map(|cell| BlockText::is_built(&units[0], Some(cell)))
        .collect();
    assert_eq!(built, [false, false]);
}

#[test]
fn the_host_builds_the_text_of_other_blocks() {
    for markdown in ["- Item", "> Quote", "| Table |\n| --- |\n"] {
        let units = units(markdown);
        assert!(!BlockText::is_built(&units[0], None), "{markdown}");
        let mut host = TestHost::default();
        let block = BlockText::new(&units[0], &STYLE, &OPTIONS, &mut host);
        assert_eq!(block, None, "{markdown}");
    }
}

#[test]
fn a_font_that_the_state_lacks_leaves_no_text() {
    let units = units("```\na\n```\n");
    let mut host = TestHost {
        lacks_fonts: true,
        ..TestHost::default()
    };
    let block = BlockText::new(&units[0], &STYLE, &OPTIONS, &mut host);
    assert_eq!(block, None);
}

/// Returns the text of each run with its font, its color and its link.
fn looks(block: &BlockText) -> Vec<(String, u16, u32, Option<u32>)> {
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
fn links(block: &BlockText, unit: &LayoutUnit) -> Vec<(String, String)> {
    let links = block.links.iter().map(|link| {
        let text = &block.text[link.range.start as usize..link.range.end as usize];
        let destination = unit.string(link.destination).unwrap_or("none");
        (destination.into(), String::from_utf16_lossy(text))
    });
    links.collect()
}

/// Returns the first unit of a reply with its text, for a host that shows images of a size.
fn built(markdown: &str, image: Option<(f64, f64)>) -> Result<(Arc<LayoutUnit>, BlockText)> {
    let unit = units(markdown).first().cloned().ok_or("no unit")?;
    let mut host = TestHost {
        image,
        ..TestHost::default()
    };
    let block = BlockText::new(&unit, &STYLE, &OPTIONS, &mut host).ok_or("no text")?;
    Ok((unit, block))
}

/// Returns the text of the cell of a row that comes after `before` others.
fn cell(row: &str, before: usize) -> Result<BlockText> {
    let units = units(&format!("{row}\n| --- | --- |\n{row}\n"));
    let unit = units.get(before / 2).ok_or("no row")?;
    let mut cells = (0..unit.records.len()).filter(|&index| BlockText::is_built(unit, Some(index)));
    let options = BlockTextOptions {
        cell: cells.nth(before % 2),
        ..OPTIONS
    };
    block_with(unit, &STYLE, &options)
}

#[test]
fn emphasis_code_spans_and_links_change_the_look_of_their_text() -> Result {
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
    let looks = looks(&block);
    assert_eq!(
        looks,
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
    let (unit, block) = built("[a](x)[b](x)[c](y) [d](y) [e]()\n", None)?;
    let expected = [("x", "ab"), ("y", "c"), ("y", "d")];
    assert_eq!(
        links(&block, &unit),
        expected.map(|(address, text)| (address.into(), text.into()))
    );
    let last = block.runs.last().ok_or("no run")?;
    assert_eq!((last.color, last.link), (4, None));
    Ok(())
}

#[test]
fn a_mark_after_a_link_belongs_to_the_letter_at_its_end() -> Result {
    let (unit, block) = built("[e](x)\u{301}f\n", None)?;
    assert_eq!(links(&block, &unit), [("x".into(), "e\u{301}".into())]);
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
    let (unit, block) = built(markdown, Some((30.0, 20.0)))?;
    assert_eq!(text(&block), "a \u{FFFC}");
    let attachment = Attachment {
        offset: 2,
        identity: 5,
        width: 30.0,
        height: 19.0,
        depth: 1.0,
    };
    assert_eq!(block.attachments, [attachment]);
    assert_eq!(links(&block, &unit), [("y".into(), "\u{FFFC}".into())]);
    let run = block.runs.last().ok_or("no run")?;
    assert!(!run.is_struck && !run.is_underlined);
    let (_, low) = built(markdown, Some((30.0, 5.0)))?;
    assert_eq!(
        (low.attachments[0].height, low.attachments[0].depth),
        (6.0, -1.0)
    );
    let (_, without_size) = built(markdown, None)?;
    assert_eq!(text(&without_size), "a b");
    let (_, waiting) = built("a ![b](", Some((30.0, 20.0)))?;
    assert_eq!(text(&waiting), "a ");
    Ok(())
}

#[test]
fn an_image_in_the_alternative_text_of_another_shows_its_own_text() -> Result {
    let units = units("![a ![b](x) c](y)\n");
    let mut host = TestHost::default();
    let block = BlockText::new(&units[0], &STYLE, &OPTIONS, &mut host).ok_or("no text")?;
    assert_eq!(text(&block), "a b c");
    assert_eq!(host.requests.len(), 1);
    Ok(())
}

#[test]
fn the_host_gets_the_width_of_the_lines_and_whole_heights_for_an_image() -> Result {
    let units = units("# ![a](x)\n");
    let mut host = TestHost::default();
    let _ = BlockText::new(&units[0], &STYLE, &OPTIONS, &mut host).ok_or("no text")?;
    let request = ImageRequest {
        record: 1,
        maximum_width: 92.0,
        line_height: 9.0,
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
    let (inline, _) = formula(&inline)?;
    assert_eq!((inline.fonts, inline.source_font), (Some(53), 11));
    assert_eq!((inline.kind, inline.identity), (FormulaKind::Inline, 6));
    let options = BlockTextOptions {
        source_formulas: &[0],
        ..OPTIONS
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
