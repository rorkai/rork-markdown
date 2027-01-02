//! What a table draws besides text, and where its text stays when its columns change.

use rork_markdown_layout::table::{ColumnPlace, TableColumns};

use crate::call;
use crate::card::{Card, CardId};
use crate::drawing::{Drawing, Frame, whole};
use crate::jni::{NativeMethod, RawEnvironment, Reference};
use crate::style::{Color, Sizes};

/// Returns the function that `CoreLibrary` declares for the columns of a table.
pub fn functions() -> [NativeMethod; 1] {
    [NativeMethod::new(
        c"tableAdjustedOffset",
        c"(II[B[B)I",
        adjusted_offset as *const _,
    )]
}

/// Returns how far to scroll a table once it has other columns, as
/// [`TableColumns::adjusted_offset`] describes.
///
/// The columns are the ones that [`Card::columns`] had before and has now. A table that did not
/// scroll before or does not scroll now keeps the offset.
pub unsafe extern "system" fn adjusted_offset(
    environment: *mut RawEnvironment,
    _library: Reference,
    offset: i32,
    visible_width: i32,
    earlier: Reference,
    latest: Reference,
) -> i32 {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe {
        call(environment, |environment| {
            let earlier = read_columns(&environment.all_bytes(earlier)?);
            let latest = read_columns(&environment.all_bytes(latest)?);
            let (offset, width) = (offset.into(), visible_width.into());
            Ok(whole(latest.adjusted_offset(offset, width, &earlier)))
        })
    }
}

/// Describes columns in bytes for [`read_columns`].
fn write_columns(columns: &TableColumns) -> Vec<u8> {
    let places = columns.columns.iter();
    let places = places.flat_map(|column| [column.left, column.width]);
    let numbers = [columns.left, columns.right].into_iter().chain(places);
    let mut bytes = vec![columns.is_right_to_left.into()];
    bytes.extend(numbers.flat_map(f64::to_be_bytes));
    bytes
}

/// Returns the columns that [`write_columns`] described, or none for no bytes.
fn read_columns(bytes: &[u8]) -> TableColumns {
    let Some((direction, numbers)) = bytes.split_first() else {
        return TableColumns::default();
    };
    let (numbers, _) = numbers.as_chunks();
    let mut numbers = numbers.iter().copied().map(f64::from_be_bytes);
    let mut next = || numbers.next().unwrap_or_default();
    let (left, right) = (next(), next());
    let count = bytes.len() / (2 * size_of::<f64>()) - 1;
    let places = (0..count).map(|_| ColumnPlace {
        left: next(),
        width: next(),
    });
    TableColumns {
        columns: places.collect(),
        left,
        right,
        scrolls: true,
        is_right_to_left: *direction != 0,
    }
}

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
        columns: if columns.scrolls {
            write_columns(columns)
        } else {
            Vec::new()
        },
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
