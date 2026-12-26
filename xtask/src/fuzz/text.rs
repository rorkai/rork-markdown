//! Builds the text of the units and the cells of a reply, and checks that its runs and its
//! paragraphs cover it and that its links, formulas, images, markers and records lie in it.

use std::ops::Range;

use rork_markdown_layout::block_text::{
    BlockText, BlockTextOptions, Bounds, CodeColor, Host, ImageRequest, MarkerWidths, MeasuredLine,
    card_insets,
};
use rork_markdown_layout::reply::LayoutUnit;
use rork_markdown_layout::style::{
    CodeSpanStyle, FontTraits, LIST_LEVELS, LayoutStyle, LineHeight, LinkStyle, ListStyle, Padding,
    QuoteStyle, StyleFont, TextStyle,
};

const TEXT: TextStyle = TextStyle {
    font: 0,
    point_size: 17.0,
    x_height: 9.0,
    color: 0,
    line_height: LineHeight::Natural,
};

const PADDING: Padding = Padding {
    top: 12.0,
    left: 12.0,
    bottom: 12.0,
    right: 12.0,
};

const LIST: ListStyle = ListStyle {
    indent: None,
    marker_spacing: 8.0,
    paragraph_spacing: 8.0,
    number_color: 7,
    bullet_size: Some(6.0),
    task_box_size: 16.0,
};

const STYLE: LayoutStyle = LayoutStyle {
    body: TEXT,
    quote: QuoteStyle {
        text: TextStyle { color: 8, ..TEXT },
        indent: 16.0,
        paragraph_spacing: 8.0,
    },
    bulleted_lists: [LIST; LIST_LEVELS],
    ordered_lists: [LIST; LIST_LEVELS],
    hidden_color: 9,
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

/// The width of the reply.
const WIDTH: f64 = 370.0;

/// The lines of a code block that get colors.
const COLORED_LINES: u32 = 4;

/// A host with one font, which has a box for each image.
struct TestHost;

impl Host for TestHost {
    fn font(&mut self, _font: u32, traits: FontTraits) -> Option<StyleFont> {
        let index = u16::from(traits.is_bold) + 2 * u16::from(traits.is_italic);
        Some(StyleFont::with_metrics(index, 16.0, 4.0, 0.0))
    }

    fn formula_fonts(&mut self, _font: u32) -> Option<u32> {
        Some(0)
    }

    fn image_size(&mut self, image: &ImageRequest) -> Option<(f64, f64)> {
        Some((image.maximum_width, image.line_height))
    }

    fn measure(&mut self, text: &str, _font: u16) -> Option<MeasuredLine> {
        let length = u16::try_from(text.encode_utf16().count()).ok()?;
        let position = |offset| Some(9.0 * f64::from(offset));
        Some(MeasuredLine {
            positions: (0..length).map(position).collect(),
            width: 9.0 * f64::from(length),
        })
    }

    fn bullet_bounds(&mut self, _font: u32) -> Bounds {
        Bounds {
            x: 1.0,
            y: 3.0,
            width: 6.0,
            height: 6.0,
        }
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
    let widths = MarkerWidths::new();
    let insets = card_insets(unit, &STYLE, WIDTH, &widths, &mut TestHost);
    let insets = insets.ok_or("a card without insets")?;
    is_nested(&insets).map_err(|problem| format!("{problem} in {insets:?}"))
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
        width: WIDTH,
        wrapping_width: WIDTH,
        inset: 0.0,
        code_colors: &colors,
        source_formulas: &[],
        shows_images: true,
        is_plain_text: false,
        locates_records: true,
        marker_widths: &MarkerWidths::new(),
    };
    BlockText::new(unit, &STYLE, &options, &mut TestHost)
}

/// Checks that the runs and the paragraphs cover a text in order, that no run ends between two
/// surrogates, that links, formulas, images and markers lie in the text one after the other, and
/// that quotes, list items and records lie inside it.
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
    let markers = text.markers.iter().map(|marker| marker.range.clone());
    let end = u32::try_from(text.text.len()).unwrap_or(u32::MAX);
    for (mut ranges, name) in [
        (links.collect::<Vec<_>>(), "links"),
        (formulas.collect(), "formulas"),
        (images.collect(), "images"),
        (markers.collect(), "markers"),
    ] {
        ranges.push(end..u32::MAX);
        if !ranges.is_sorted_by(|range, next| range.start < range.end && range.end <= next.start) {
            return Err(format!("the {name} do not lie in the text in order"));
        }
    }
    let quotes = text.quotes.iter().map(|quote| &quote.range);
    let quoted_text = text.quoted_text.iter().map(|quoted| &quoted.range);
    let is_outside = |range: &&Range<u32>| range.start > range.end || range.end > end;
    let mut ranges = quotes.chain(quoted_text).chain(&text.record_ranges);
    if let Some(range) = ranges.find(is_outside) {
        return Err(format!(
            "a quote or a record at {range:?} lies outside the text"
        ));
    }
    let starts = &text.list_item_starts;
    if starts.iter().any(|start| start.offset >= end)
        || !starts.is_sorted_by(|start, next| start.offset < next.offset)
    {
        return Err("the list items do not start in the text in order".into());
    }
    Ok(())
}

/// Checks that each list, item and quote around a card starts inside the one around it, and that
/// they leave the card at least two fifths of the width.
fn is_nested(insets: &[f64]) -> Result<(), String> {
    let is_inside = |inset: &f64| (0.0..=WIDTH * 3.0 / 5.0).contains(inset);
    if insets.is_sorted() && insets.iter().all(is_inside) {
        Ok(())
    } else {
        Err("the insets of a card are not nested".into())
    }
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
    fn a_list_in_a_quote_passes_and_one_whose_parts_lie_elsewhere_is_refused() {
        let markdown = "> - a\n> - b\n";
        assert_eq!(text(markdown).as_ref().map(covers), Some(Ok(())));
        let refusal = |change: fn(&mut BlockText)| {
            let mut text = text(markdown)?;
            change(&mut text);
            covers(&text).err()
        };
        assert_eq!(
            refusal(|text| text.markers.reverse()).as_deref(),
            Some("the markers do not lie in the text in order")
        );
        assert_eq!(
            refusal(|text| text.list_item_starts.reverse()).as_deref(),
            Some("the list items do not start in the text in order")
        );
        assert_eq!(
            refusal(|text| text.quotes[0].range.end = 99).as_deref(),
            Some("a quote or a record at 0..99 lies outside the text")
        );
    }

    #[test]
    fn insets_that_grow_pass_and_others_are_refused() {
        assert_eq!(is_nested(&[0.0, 24.0, 24.0, 40.0]), Ok(()));
        assert!(is_nested(&[24.0, 0.0]).is_err());
        assert!(is_nested(&[0.0, 300.0]).is_err());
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
