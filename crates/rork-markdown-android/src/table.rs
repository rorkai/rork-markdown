//! What a table draws besides text.

use rork_markdown_layout::table::TableColumns;

use crate::card::{Card, CardId};
use crate::drawing::{Drawing, Frame};
use crate::style::{Color, Sizes};

/// Draws the background and the border of a table and returns the card inside it.
///
/// The color of the header row goes over the smooth edge of the border at the round corners.
///
/// The card is as wide as the columns, and at most as wide as `room`, which is the part of the
/// document that the table can take. The rows of a wider table reach out of it.
pub fn draw_card(
    drawing: &mut Drawing,
    block: u64,
    columns: &TableColumns,
    room: Frame,
    sizes: &Sizes,
) -> Card {
    let outside = Frame {
        left: columns.left.max(room.left),
        right: columns.right.min(room.right),
        ..room
    }
    .on_pixels();
    let (radius, border) = (sizes.table_radius, sizes.table_border);
    drawing.in_background(|drawing| {
        drawing.fill(Color::TableBackground.number(), radius, outside);
        drawing.outline(Color::TableBorder.number(), radius, border, outside);
    });
    let radius = (radius - border).max(0.0);
    Card {
        id: CardId {
            block,
            formula: None,
        },
        outside,
        frame: outside.inset(border),
        radius,
        top_radius: radius,
        offsets: (columns.left - outside.left).min(0.0)..(columns.right - outside.right).max(0.0),
        lacks_lines: false,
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
    let line = sizes.table_border;
    let row = Frame {
        left: columns.left,
        top: 0.0,
        right: columns.right,
        bottom: height,
    }
    .on_pixels();
    if is_header {
        let color = Color::TableHeaderBackground.number();
        drawing.in_background(|drawing| drawing.fill(color, 0.0, row));
    } else {
        let above = Frame {
            bottom: line,
            ..row
        };
        drawing.fill(Color::TableBorder.number(), 0.0, above);
    }
    let columns = columns.columns.iter();
    let edges = columns.map(|column| (column.left - sizes.table_block.padding.left).round());
    let between: Vec<_> = edges.filter(|left| *left >= row.left + line).collect();
    drawing.upright_lines(
        Color::TableBorder.number(),
        line,
        line..row.bottom,
        &between,
    );
}
