//! The sizes that place an element among the others of its document.

use rork_markdown_core::RecordKind;

use super::LaidOutElement;
use crate::block_text::{BlockText, DrawnShape};
use crate::collection::Extent;
use crate::document::FragmentMetrics;
use crate::font_state::ElementLayout;
use crate::fragment::Line;
use crate::style::LayoutStyle;

/// The most that antialiasing and placing glyphs on whole pixels move what a line draws sideways.
const DRAWING_REACH: f64 = 2.0;

/// Returns the sizes of an element that is not a table row, in a block of a width.
///
/// The line spacing of the first paragraph lies above the element, so that the items of a list are
/// as far apart as the lines of an item. An element without ink keeps the elements around it clear
/// of its lines.
pub(super) fn of_element(
    kind: Option<RecordKind>,
    text: &BlockText,
    layout: &ElementLayout,
    style: &LayoutStyle,
    width: f64,
) -> FragmentMetrics {
    let fragment = &layout.fragment;
    let lines = &fragment.lines;
    let glyphs = lines.iter().filter_map(|line| line.ink).reduce(joined);
    let boxes = lines
        .iter()
        .map(|line| (line.top, line.bottom()))
        .reduce(joined);
    let clear_ink = if glyphs.is_some() {
        fragment.clear_ink
    } else {
        boxes
    };
    let ink = glyphs.or(boxes).map(|ink| {
        let painted = lines.iter().filter_map(|line| line.painted);
        painted
            .chain(quote_rules(text, layout, style))
            .chain(thematic_breaks(text, layout, style, width))
            .fold(ink, joined)
    });
    let ink_and_room = ink.map(|(top, bottom)| {
        let ends = lines
            .iter()
            .filter_map(|line| Some(line.painted?.1 + line.room));
        (top, ends.fold(bottom, f64::max))
    });
    let line_spacing = text
        .paragraphs()
        .next()
        .map(|first| first.style.line_spacing);
    let joins_lines = matches!(kind, Some(RecordKind::Code | RecordKind::Html));
    let is_wide = kind == Some(RecordKind::Math) && is_wide(lines, text.padding.right, width);
    let fills_width = is_wide
        || kind == Some(RecordKind::Code)
        || thematic_breaks(text, layout, style, width).next().is_some();
    FragmentMetrics {
        height: fragment.height,
        advance: fragment.advance,
        leading_spacing: text.leading_spacing + line_spacing.unwrap_or(0.0),
        ink,
        clear_ink: if joins_lines { clear_ink } else { ink_and_room },
        can_overflow: true,
        first_baseline: lines.first().map(|line| line.baseline),
        extent: if fills_width {
            None
        } else {
            extent(
                lines,
                kind == Some(RecordKind::Math),
                !text.quotes.is_empty(),
                width,
            )
        },
        is_wide,
        open_formulas: open_formulas(text, layout),
    }
}

/// Returns the sizes of a table row, whose height holds the ink of its cells.
pub(super) fn of_row(row: Option<&LaidOutElement>, minimum_height: f64) -> FragmentMetrics {
    let fragment = row.map(|row| &row.layout.fragment);
    let height = fragment.map_or(minimum_height, |fragment| {
        fragment.height.max(minimum_height)
    });
    let ink = Some((0.0, height));
    let first = fragment.and_then(|fragment| fragment.lines.first());
    FragmentMetrics {
        height,
        advance: height,
        leading_spacing: 0.0,
        ink,
        clear_ink: ink,
        can_overflow: false,
        first_baseline: first.map(|line| line.baseline),
        extent: None,
        is_wide: false,
        open_formulas: row.map_or_else(Box::default, |row| open_formulas(&row.text, &row.layout)),
    }
}

/// Returns from where to where some lines reach, or `None` without lines.
///
/// A line starts at the leading edge of its paragraph, so that the text keeps its indents in a
/// narrower box. A formula on lines of its own has no such edge and lies in the middle. A line
/// without a width, as for an image without a description, shows nothing and has no edges, except in
/// a quote, whose rule goes beside it.
fn extent(lines: &[Line], is_centered: bool, is_quoted: bool, width: f64) -> Option<Extent> {
    let extents = lines.iter().map(|line| {
        let (left, right) = (line.left, line.left + line.width);
        if line.width <= 0.0 && !is_quoted {
            Extent::EMPTY
        } else if is_centered {
            Extent { left, right }
        } else if line.is_right_to_left {
            Extent { left, right: width }
        } else {
            Extent { left: 0.0, right }
        }
    });
    extents.reduce(Extent::joined)
}

/// Returns the heights that hold two others.
fn joined(first: (f64, f64), second: (f64, f64)) -> (f64, f64) {
    (first.0.min(second.0), first.1.max(second.1))
}

/// Returns the heights of the rules beside quotes, each from the top of the first line of the quote
/// to the bottom of its last one, or to that of the element when the quote goes on below it.
///
/// Lines in another direction have their rule on the other side.
fn quote_rules(
    text: &BlockText,
    layout: &ElementLayout,
    style: &LayoutStyle,
) -> impl Iterator<Item = (f64, f64)> {
    let fragment = &layout.fragment;
    let lines = &fragment.lines;
    let quotes = text
        .quotes
        .iter()
        .filter(|quote| style.quote.rule_width > 0.0 && !quote.range.is_empty());
    quotes.flat_map(move |quote| {
        let end = line_of(lines, quote.range.end - 1).map_or(0, |last| last + 1);
        let start = line_of(lines, quote.range.start).unwrap_or(end);
        let beside = &lines[start.min(end)..end];
        let stretches =
            beside.chunk_by(|line, next| line.is_right_to_left == next.is_right_to_left);
        let last = stretches.clone().count();
        stretches.zip(1..).filter_map(move |(stretch, index)| {
            let (first, end) = (stretch.first()?, stretch.last()?);
            let bottom = if quote.is_open && index == last {
                fragment.height
            } else {
                end.bottom()
            };
            let height = bottom - first.top;
            (height != 0.0).then_some((first.top, first.top + height))
        })
    })
}

/// Returns the heights of the rules of thematic breaks that have room on their lines.
fn thematic_breaks(
    text: &BlockText,
    layout: &ElementLayout,
    style: &LayoutStyle,
    width: f64,
) -> impl Iterator<Item = (f64, f64)> {
    let shapes = text.drawn_shapes();
    let lines = &layout.fragment.lines;
    let height = style.thematic_break_height;
    layout.shapes().into_iter().filter_map(move |extent| {
        let Some(DrawnShape::ThematicBreak(rule)) = shapes.get(extent.source as usize) else {
            return None;
        };
        let line = lines.get(extent.line)?;
        let marker_end = if line.is_right_to_left {
            width - extent.left
        } else {
            extent.right
        };
        let rule_width = width - rule.inset.max(marker_end) - rule.trailing_inset;
        let top = (line.baseline - rule.ascent).round();
        (rule_width > 0.0 && height > 0.0).then_some((top, top + height))
    })
}

/// Returns the index of the line that holds an offset, or `None` before the first line.
fn line_of(lines: &[Line], offset: u32) -> Option<usize> {
    lines
        .partition_point(|line| line.text_start <= offset)
        .checked_sub(1)
}

/// Returns whether the first formula that is wider than its line needs more than the width of the
/// block with the space to its right.
fn is_wide(lines: &[Line], right_padding: f64, width: f64) -> bool {
    let Some(line) = lines.iter().find(|line| line.has_wide_formula) else {
        return false;
    };
    let (left, right) = (line.left, line.left + line.width);
    let (drawn_left, drawn_right) = line.drawn.map_or((left, right), |(left, right)| {
        (
            (left - DRAWING_REACH).floor(),
            (right + DRAWING_REACH).ceil(),
        )
    });
    let right = right.max(left.min(drawn_left)).max(drawn_right);
    right + right_padding > width
}

/// Returns the formulas that show their source although they have not closed.
fn open_formulas(text: &BlockText, layout: &ElementLayout) -> Box<[u32]> {
    let shown = &layout.formulas_shown_as_source;
    let formulas = text.formulas.iter().filter(|formula| !formula.is_closed);
    formulas
        .map(|formula| formula.identity)
        .filter(|identity| shown.contains(identity))
        .collect()
}
