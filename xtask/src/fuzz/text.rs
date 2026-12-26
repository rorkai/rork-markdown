//! Builds the text of the units of a reply, and checks that its runs and its paragraphs cover it.

use rork_markdown_layout::block_text::{BlockText, BlockTextOptions, CodeColor};
use rork_markdown_layout::reply::LayoutUnit;
use rork_markdown_layout::style::{LayoutStyle, LineHeight, Padding, StyleFont, TextStyle};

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
    formula_color: None,
    code_padding: PADDING,
    formula_padding: PADDING,
    thematic_break_padding: PADDING,
    code_tab_interval: 40.0,
    tab_interval: 28.0,
    thematic_break_height: 1.0,
};

/// The lines of a code block that get colors.
const COLORED_LINES: u32 = 4;

/// Checks the text of a unit, unless the host builds it.
pub fn check(unit: &LayoutUnit) -> Result<(), String> {
    if !BlockText::is_built(unit) {
        return Ok(());
    }
    let text = build(unit).ok_or("a unit whose text the core builds has none")?;
    covers(&text).map_err(|problem| format!("{problem} in {text:?}"))
}

/// Builds the text of a unit.
///
/// The colors of a code block start and end at the same places on each line, wherever the grapheme
/// clusters of the line lie.
fn build(unit: &LayoutUnit) -> Option<BlockText> {
    let colors: Vec<_> = (0..COLORED_LINES)
        .flat_map(|line| {
            [(1..2, 1), (3..6, 2)].map(|(range, color)| CodeColor { line, range, color })
        })
        .collect();
    let options = BlockTextOptions {
        width: 370.0,
        wrapping_width: 370.0,
        inset: 0.0,
        code_colors: &colors,
        is_plain_text: false,
    };
    let mut find_font = |_| {
        Some(StyleFont {
            index: 0,
            ascent: 16.0,
            descent: 4.0,
            leading: 0.0,
        })
    };
    BlockText::new(unit, &STYLE, &options, &mut find_font)
}

/// Checks that the runs and the paragraphs cover a text in order, and that no run ends between two
/// surrogates.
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use rork_markdown_core::Parser;
    use rork_markdown_layout::reply::ReplyLayout;
    use rork_markdown_layout::unit::TextRun;

    use super::*;

    /// Returns the text of a code block whose colors start and end inside its characters.
    fn code() -> Option<BlockText> {
        let mut parser = Parser::new();
        let _ = parser.push("```\n\u{1F469}\u{1F680}\u{1F680}\r\n\r\na\n```\n".as_bytes());
        let mut layout = ReplyLayout::new();
        let _ = layout.update(&mut parser);
        let (_, units) = layout.part(0)?;
        check(&units.units()[0]).ok()?;
        build(&units.units()[0])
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
}
