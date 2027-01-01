//! The cells of a table row side by side.

use std::ops::Range;

use super::ink::GlyphInk;
use super::text::{Text, bounds, is_white_space};
use super::{LayoutFragment, LayoutInput, Line, Paragraph, Rectangle, TextExtent};
use crate::analysis::OBJECT_REPLACEMENT;
use crate::geometry::LineGroups;
use crate::table::CellAlignment;

/// A cell of a table row with the place of its column.
#[derive(Debug)]
pub struct RowCell<'a, G: ?Sized> {
    /// What [`layout`](super::layout) gave for the text of the cell alone.
    pub fragment: &'a LayoutFragment,
    /// The paragraphs of that text.
    pub paragraphs: &'a [Paragraph<'a, G>],
    /// The offsets of the cell in the text of the row.
    ///
    /// They are equal for a cell without text, whose paragraph holds a zero-width space.
    pub range: Range<u32>,
    /// Where the lines lie in the column.
    pub alignment: CellAlignment,
    /// The left edge of the column's text in the row.
    pub left: f64,
    /// The width of the column's text.
    pub width: f64,
}

/// What a table row leaves around its cells, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowMetrics {
    /// The space above the cell whose first line is the tallest, and above a picture that is higher.
    pub top_padding: f64,
    /// The space below the lowest cell.
    pub bottom_padding: f64,
    /// The width of the line above the row, which the ink of the cells stays clear of. So does that
    /// of the row below.
    pub border_width: f64,
    /// Whether the table starts at the right.
    pub is_right_to_left: bool,
    /// The most that drawing the row on whole pixels can move its ink down.
    pub drawing_shift: f64,
}

/// Lays out the cells of a table row side by side.
///
/// The first lines of all cells share a baseline. A first line with nothing but pictures shares it
/// only if they are no higher than the letters beside them. Higher ones start at the top of the row,
/// so that the text beside them does too. The row is as high as its tallest cell needs, and its
/// height holds the ink of every cell, so that the lines around two rows meet.
///
/// The lines count in the order of the text, so those of the second cell follow those of the first
/// one although they lie beside them. A cell moves each of its lines to where its alignment puts the
/// text of the line without the white space at its end. White space can reach past the column, and
/// the backgrounds and the links end at its edges.
///
/// Every other list of the fragment goes on from cell to cell too. The paragraphs of a cell count
/// from the last one of the cell before.
#[must_use]
pub fn layout_row<G: LineGroups + ?Sized>(
    cells: &[RowCell<'_, G>],
    metrics: &RowMetrics,
) -> LayoutFragment {
    let baseline_of = |cell: &RowCell<'_, G>| {
        let first = cell.fragment.lines.first();
        first.map_or(0.0, |line| line.baseline)
    };
    let with_text = cells.iter().filter(|cell| !starts_with_pictures(cell));
    let baseline = with_text.map(baseline_of).fold(0.0, f64::max);
    let ink: Vec<(f64, f64)> = cells
        .iter()
        .map(|cell| ink_heights(cell.fragment))
        .collect();
    let tops: Vec<f64> = cells
        .iter()
        .map(|cell| metrics.top_padding + (baseline - baseline_of(cell)).max(0.0))
        .collect();
    let highest_ink = tops
        .iter()
        .zip(&ink)
        .map(|(top, ink)| top + ink.0)
        .fold(metrics.border_width, f64::min);
    let room = (metrics.border_width - highest_ink).ceil();
    let mut row = LayoutFragment::default();
    let mut first_paragraph = 0;
    let mut bottom = 0.0_f64;
    for ((cell, top), ink) in cells.iter().zip(tops).zip(ink) {
        let top = top + room;
        let below = (cell.fragment.height + metrics.bottom_padding)
            .max(ink.1 + metrics.drawing_shift + metrics.border_width);
        bottom = bottom.max(top + below);
        let lines = line_places(cell, metrics.is_right_to_left);
        row.add_cell(cell, &lines, top, first_paragraph);
        first_paragraph += cell.paragraphs.len();
    }
    row.height = bottom.ceil();
    row.advance = row.height;
    row.clear_ink = (row.height > 0.0).then_some((0.0, row.height));
    row
}

impl LayoutFragment {
    /// Adds the lines of a cell whose top lies at `top`, each at its place in `lefts`.
    fn add_cell<G: ?Sized>(
        &mut self,
        cell: &RowCell<'_, G>,
        lefts: &[f64],
        top: f64,
        first_paragraph: usize,
    ) {
        let first_line = self.lines.len();
        let fragment = cell.fragment;
        let column = (cell.left, cell.left + cell.width);
        let within = |x: f64| x.max(column.0).min(column.1);
        let down = |(start, end): (f64, f64)| (start + top, end + top);
        for (line, &x) in fragment.lines.iter().zip(lefts) {
            let drawn = line.drawn.map(|(left, right)| (left + x, right + x));
            if let Some((left, right)) = drawn {
                self.glyph_ink.draw(left, right);
            }
            self.lines.push(Line {
                top: line.top + top,
                left: line.left + x,
                reach: line.reach + x,
                baseline: line.baseline + top,
                ink: line.ink.map(down),
                painted: line.painted.map(down),
                room: line.room,
                held: down(line.held),
                drawn,
                x_offset: x,
                y_offset: line.y_offset + top,
                paragraph: first_paragraph + line.paragraph,
                text_start: (cell.range.start + line.text_start).min(cell.range.end),
                ..*line
            });
        }
        let placed = |rectangle: &Rectangle| Rectangle {
            line: first_line + rectangle.line,
            x: rectangle.x + lefts[rectangle.line],
            y: rectangle.y + top,
            sign_baseline: rectangle.sign_baseline.map(|baseline| baseline + top),
            ..*rectangle
        };
        for background in &fragment.backgrounds {
            let placed = placed(background);
            let left = within(placed.x);
            let right = within(placed.x + placed.width).max(left);
            self.glyph_ink.draw(left, right);
            self.backgrounds.push(Rectangle {
                x: left,
                width: right - left,
                ..placed
            });
        }
        self.formula_rules
            .extend(fragment.formula_rules.iter().map(placed));
        self.links.extend(fragment.links.iter().map(|link| {
            let x = lefts[link.line];
            let left = within(link.left + x);
            TextExtent {
                line: first_line + link.line,
                left,
                right: within(link.right + x).max(left),
                ..*link
            }
        }));
        self.glyph_ink.join(&GlyphInk {
            drawn: None,
            ..fragment.glyph_ink
        });
        self.decorations
            .add_moved(&fragment.decorations, first_line, lefts, top);
    }
}

/// Returns whether the first line of a cell shows pictures and no text.
fn starts_with_pictures<G: ?Sized>(cell: &RowCell<'_, G>) -> bool {
    let text = cell.paragraphs.first().map_or(&[][..], |first| first.text);
    let second = cell
        .fragment
        .lines
        .get(1)
        .filter(|line| line.paragraph == 0);
    let first = second.and_then(|line| text.get(bounds(&(0..line.text_start))));
    let first = first.unwrap_or(text);
    let is_picture = |&unit: &u16| char::from_u32(u32::from(unit)) == Some(OBJECT_REPLACEMENT);
    first.iter().any(is_picture)
        && first
            .iter()
            .all(|unit| is_picture(unit) || is_white_space(*unit))
}

/// Returns the top and the bottom of what the lines of a cell draw, where the boxes of the lines
/// count when no line has ink.
fn ink_heights(fragment: &LayoutFragment) -> (f64, f64) {
    let hull = |spans: &mut dyn Iterator<Item = (f64, f64)>| {
        spans.reduce(|hull, span| (hull.0.min(span.0), hull.1.max(span.1)))
    };
    let boxes = || {
        let first = fragment.lines.first()?;
        let bottoms = fragment.lines.iter().map(Line::bottom);
        Some((first.top, bottoms.fold(first.top, f64::max)))
    };
    let ink = hull(&mut fragment.lines.iter().filter_map(|line| line.ink)).or_else(boxes);
    let painted = fragment.lines.iter().filter_map(|line| line.painted);
    hull(&mut ink.into_iter().chain(painted)).unwrap_or_default()
}

/// Returns the left edge in the row that the display list of each line of a cell takes.
fn line_places<G: LineGroups + ?Sized>(cell: &RowCell<'_, G>, is_right_to_left: bool) -> Vec<f64> {
    let lines = &cell.fragment.lines;
    let alignment = match cell.alignment {
        CellAlignment::Start if is_right_to_left => CellAlignment::Right,
        CellAlignment::Start => CellAlignment::Left,
        alignment => alignment,
    };
    let input = LayoutInput {
        paragraphs: cell.paragraphs,
        runs: &[],
        fonts: &[],
        scrolls_formulas: false,
        formulas_with_lower_row: &[],
    };
    let mut text = Text::new(&input, lines.len());
    (0..lines.len())
        .map(|index| {
            if alignment == CellAlignment::Left && !lines[index].is_right_to_left {
                return cell.left;
            }
            let (left, right) = text.trimmed_edges(lines, index);
            let room = (cell.width - (right - left)).max(0.0);
            cell.left
                + match alignment {
                    CellAlignment::Right => room - left,
                    CellAlignment::Center => room / 2.0 - left,
                    _ => -left,
                }
        })
        .collect()
}
