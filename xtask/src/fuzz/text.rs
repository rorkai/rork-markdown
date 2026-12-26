//! Builds the text of the units and the cells of a reply, and checks that its runs and its
//! paragraphs cover it and that its links, formulas and images lie in it.

use rork_markdown_layout::block_text::{
    BlockText, BlockTextOptions, CodeColor, Host, ImageRequest,
};
use rork_markdown_layout::reply::LayoutUnit;
use rork_markdown_layout::style::{
    CodeSpanStyle, FontTraits, LayoutStyle, LineHeight, LinkStyle, Padding, StyleFont, TextStyle,
};

const TEXT: TextStyle = TextStyle {
    font: 0,
    point_size: 17.0,
    color: 0,
    line_height: LineHeight::Natural,
};

const PADDING: Padding = Padding {
    top: 12.0,
    left: 12.0,
    bottom: 12.0,
    right: 12.0,
};

const STYLE: LayoutStyle = LayoutStyle {
    body: TEXT,
    code: TEXT,
    thematic_break: TEXT,
    headings: [TEXT; 6],
    table: TEXT,
    table_header: TEXT,
    is_table_header_bold: true,
    code_span: CodeSpanStyle {
        font: None,
        color: Some(3),
        background: Some(4),
    },
    link: LinkStyle {
        color: Some(5),
        is_underlined: false,
    },
    inline_formula_color: Some(6),
    formula_font: None,
    formula_color: None,
    heading_padding: [PADDING; 6],
    code_padding: PADDING,
    formula_padding: PADDING,
    thematic_break_padding: PADDING,
    code_tab_interval: 40.0,
    tab_interval: 28.0,
    thematic_break_height: 1.0,
};

/// The lines of a code block that get colors.
const COLORED_LINES: u32 = 4;

/// A host with one font, which has a box for each image.
struct TestHost;

impl Host for TestHost {
    fn font(&mut self, _font: u32, traits: FontTraits) -> Option<StyleFont> {
        Some(StyleFont {
            index: u16::from(traits.is_bold) + 2 * u16::from(traits.is_italic),
            ascent: 16.0,
            descent: 4.0,
            leading: 0.0,
        })
    }

    fn formula_fonts(&mut self, _font: u32) -> Option<u32> {
        Some(0)
    }

    fn image_size(&mut self, image: &ImageRequest) -> Option<(f64, f64)> {
        Some((image.maximum_width, image.line_height))
    }
}

/// Checks the texts of a unit and of its cells, unless the host builds them.
pub fn check(unit: &LayoutUnit) -> Result<(), String> {
    let cells = (0..unit.records.len()).map(Some);
    for cell in cells.chain([None]) {
        if !BlockText::is_built(unit, cell) {
            continue;
        }
        let text = build(unit, cell).ok_or("a unit whose text the core builds has none")?;
        covers(&text).map_err(|problem| format!("{problem} in {text:?}"))?;
    }
    Ok(())
}

/// Builds the text of a unit or of a cell in it.
///
/// The colors of a code block start and end at the same places on each line, wherever the grapheme
/// clusters of the line lie.
fn build(unit: &LayoutUnit, cell: Option<usize>) -> Option<BlockText> {
    let colors: Vec<_> = (0..COLORED_LINES)
        .flat_map(|line| {
            [(1..2, 1), (3..6, 2)].map(|(range, color)| CodeColor { line, range, color })
        })
        .collect();
    let options = BlockTextOptions {
        cell,
        width: 370.0,
        wrapping_width: 370.0,
        inset: 0.0,
        code_colors: &colors,
        source_formulas: &[],
        shows_images: true,
        is_plain_text: false,
    };
    BlockText::new(unit, &STYLE, &options, &mut TestHost)
}

/// Checks that the runs and the paragraphs cover a text in order, that no run ends between two
/// surrogates, and that links, formulas and images lie in the text one after the other.
fn covers(text: &BlockText) -> Result<(), String> {
    let runs: Vec<_> = text.runs.iter().map(|run| run.end).collect();
    let paragraphs: Vec<_> = text.paragraphs().map(|paragraphs| paragraphs.end).collect();
    for (ends, name) in [(&runs, "runs"), (&paragraphs, "paragraphs")] {
        let last = ends.last().map(|&end| end as usize);
        if last != Some(text.text.len()) || !ends.is_sorted_by(|end, next| end < next) {
            return Err(format!("the {name} do not cover the text"));
        }
    }
    let is_low_surrogate = |unit: &u16| (0xDC00..0xE000).contains(unit);
    let splits = |end: &u32| text.text.get(*end as usize).is_some_and(is_low_surrogate);
    if runs.iter().any(splits) {
        return Err("a run ends inside a character".into());
    }
    let links = text.links.iter().map(|link| link.range.clone());
    let formulas = text.formulas.iter().map(|formula| formula.range.clone());
    let images = text
        .attachments
        .iter()
        .map(|image| image.offset..image.offset + 1);
    for (mut ranges, name) in [
        (links.collect::<Vec<_>>(), "links"),
        (formulas.collect(), "formulas"),
        (images.collect(), "images"),
    ] {
        let end = u32::try_from(text.text.len()).unwrap_or(u32::MAX);
        ranges.push(end..u32::MAX);
        if !ranges.is_sorted_by(|range, next| range.start < range.end && range.end <= next.start) {
            return Err(format!("the {name} do not lie in the text in order"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rork_markdown_core::{MathDelimiters, Parser};
    use rork_markdown_layout::reply::ReplyLayout;
    use rork_markdown_layout::unit::TextRun;

    use super::*;

    /// Returns the text of a code block whose colors start and end inside its characters.
    fn code() -> Option<BlockText> {
        text("```\n\u{1F469}\u{1F680}\u{1F680}\r\n\r\na\n```\n")
    }

    /// Returns the text of a reply of one block.
    fn text(markdown: &str) -> Option<BlockText> {
        let mut parser = Parser::with_math(MathDelimiters::ALL);
        let _ = parser.push(markdown.as_bytes());
        let mut layout = ReplyLayout::new();
        let _ = layout.update(&mut parser);
        let (_, units) = layout.part(0)?;
        check(&units.units()[0]).ok()?;
        build(&units.units()[0], None)
    }

    #[test]
    fn a_text_whose_colors_start_inside_a_character_passes() {
        assert_eq!(code().as_ref().map(covers), Some(Ok(())));
    }

    #[test]
    fn runs_that_leave_out_text_or_divide_a_character_are_refused() {
        let refusal = |change: fn(&mut BlockText)| {
            let mut text = code()?;
            change(&mut text);
            covers(&text).err()
        };
        assert_eq!(
            refusal(|text| text.runs.truncate(1)).as_deref(),
            Some("the runs do not cover the text")
        );
        assert_eq!(
            refusal(|text| {
                text.text.push(0x61);
                text.runs
                    .extend(text.runs.last().copied().map(|run| TextRun {
                        end: run.end + 1,
                        ..run
                    }));
            })
            .as_deref(),
            Some("the paragraphs do not cover the text")
        );
        assert_eq!(
            refusal(|text| text.runs[0].end = 1).as_deref(),
            Some("a run ends inside a character")
        );
    }

    #[test]
    fn links_formulas_and_images_outside_the_text_or_out_of_order_are_refused() {
        let markdown = "[a](b) $x$ ![c](d) [e](f) $y$\n";
        assert_eq!(text(markdown).as_ref().map(covers), Some(Ok(())));
        let refusal = |change: fn(&mut BlockText)| {
            let mut text = text(markdown)?;
            change(&mut text);
            covers(&text).err()
        };
        assert_eq!(
            refusal(|text| text.links.reverse()).as_deref(),
            Some("the links do not lie in the text in order")
        );
        assert_eq!(
            refusal(|text| text.formulas[1].range.end = 99).as_deref(),
            Some("the formulas do not lie in the text in order")
        );
        assert_eq!(
            refusal(|text| text.attachments[0].offset = 99).as_deref(),
            Some("the images do not lie in the text in order")
        );
    }
}
