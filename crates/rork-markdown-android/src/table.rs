//! The cards of tables, and what their rows draw besides text.

use std::ops::Range;

use rork_markdown_layout::table::TableColumns;

use crate::drawing::{Drawing, Frame};
use crate::style::{Color, Sizes};

/// The card of a table without its border.
///
/// It is as wide as the columns of the table, and at most as wide as its room. The rows of a wider
/// table reach out of it and scroll sideways.
pub struct TableCard {
    /// The id of the block that holds the table.
    pub id: u64,
    /// The part of the document in which the rows show.
    pub frame: Frame,
    /// The radius of its corners.
    pub radius: f64,
    /// How far the rows can move to the left, where a negative distance moves them to the right.
    ///
    /// At 0 the first column shows, which is the rightmost one in a right-to-left table.
    pub offsets: Range<f64>,
}

impl TableCard {
    /// Draws the border of a table and returns the card inside it.
    ///
    /// `room` is the part of the document that the table can take.
    pub fn new(
        drawing: &mut Drawing,
        id: u64,
        columns: &TableColumns,
        room: Frame,
        sizes: &Sizes,
    ) -> Self {
        let card = Frame {
            left: columns.left.max(room.left),
            right: columns.right.min(room.right),
            ..room
        }
        .on_pixels();
        let (radius, border) = (sizes.table_radius, sizes.card_border);
        drawing.outline(Color::CardBorder.number(), radius, border, card);
        Self {
            id,
            frame: card.inset(border),
            radius: (radius - border).max(0.0),
            offsets: (columns.left - card.left).min(0.0)..(columns.right - card.right).max(0.0),
        }
    }
}

/// Draws the background of a header row, the line above any other row and the lines between the
/// columns.
///
/// A line lies at the top of its row and at the left of its column, so the last row that arrived
/// has none below it. No two lines overlap, because the colors behind them show through.
pub fn draw_row(
    drawing: &mut Drawing,
    columns: &TableColumns,
    height: f64,
    is_header: bool,
    sizes: &Sizes,
) {
    let line = sizes.card_border;
    let row = Frame {
        left: columns.left,
        top: 0.0,
        right: columns.right,
        bottom: height,
    }
    .on_pixels();
    if is_header {
        drawing.fill(Color::Card.number(), 0.0, row);
    } else {
        let above = Frame {
            bottom: line,
            ..row
        };
        drawing.fill(Color::CardBorder.number(), 0.0, above);
    }
    let columns = columns.columns.iter();
    let edges = columns.map(|column| (column.left - sizes.cell_padding.left).round());
    let between: Vec<_> = edges.filter(|left| *left >= row.left + line).collect();
    drawing.upright_lines(Color::CardBorder.number(), line, line..row.bottom, &between);
}
