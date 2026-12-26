//! Builds the text of units in a style, and checks the lines, the colors and the tab stops that
//! the text gets.
//!
//! The font has 10 points and lines that reach 8 points above the baseline and 2 points below it.

use std::collections::HashMap;
use std::sync::Arc;

use rork_markdown_core::{MathDelimiters, Parser};
use rork_markdown_layout::block_text::{BlockText, BlockTextOptions, CodeColor, ThematicBreak};
use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::font::{Font, TableData};
use rork_markdown_layout::reply::{LayoutUnit, ReplyLayout};
use rork_markdown_layout::shape::{FontInstance, FontMetrics};
use rork_markdown_layout::style::{LayoutStyle, LineHeight, Padding, StyleFont, TextStyle};
use rork_markdown_layout::typesetter::{DEFAULT_TAB_STOPS, ParagraphStyle};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const BODY: TextStyle = TextStyle {
    font: 0,
    point_size: 10.0,
    color: 0,
    line_height: LineHeight::Natural,
};

const STYLE: LayoutStyle = LayoutStyle {
    body: BODY,
    code: TextStyle {
        font: 1,
        color: 1,
        ..BODY
    },
    thematic_break: TextStyle { font: 2, ..BODY },
    formula_color: Some(2),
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
    code_colors: &[],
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

/// Returns the font of the style with an index in the state that is 10 more than its number.
fn style_font(number: u32) -> Result<StyleFont> {
    let mut cmap = [0_u16, 1, 3, 10].map(u16::to_be_bytes).concat();
    cmap.extend(12_u32.to_be_bytes());
    cmap.extend([12_u16, 0].map(u16::to_be_bytes).concat());
    cmap.extend([16_u32, 0, 0].map(u32::to_be_bytes).concat());
    let tables = HashMap::from([(*b"cmap", TableData::from_owner(cmap))]);
    let font = Font::from_tables(move |tag| tables.get(&tag).cloned())?;
    let instance = FontInstance {
        metrics: Some(FontMetrics {
            ascent: 8.0,
            descent: 2.0,
            ..FontMetrics::default()
        }),
        ..FontInstance::with_point_size(font, 10.0)
    };
    Ok(StyleFont::new(u16::try_from(number)? + 10, &instance))
}

fn block_with(
    unit: &LayoutUnit,
    style: &LayoutStyle,
    options: &BlockTextOptions<'_>,
) -> Result<BlockText> {
    let mut find_font = |number| style_font(number).ok();
    BlockText::new(unit, style, options, &mut find_font).ok_or_else(|| "no text".into())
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
            ascent: 3.5,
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
    Ok(())
}

#[test]
fn the_host_builds_the_text_of_other_blocks() {
    for markdown in ["Text", "# Title", "- Item", "> Quote", "$$\nx\n$$\n"] {
        let units = units(markdown);
        assert!(!BlockText::is_built(&units[0]), "{markdown}");
        let mut find_font = |number| style_font(number).ok();
        let block = BlockText::new(&units[0], &STYLE, &OPTIONS, &mut find_font);
        assert_eq!(block, None, "{markdown}");
    }
}

#[test]
fn a_font_that_the_state_lacks_leaves_no_text() {
    let units = units("```\na\n```\n");
    let block = BlockText::new(&units[0], &STYLE, &OPTIONS, &mut |_| None);
    assert_eq!(block, None);
}
