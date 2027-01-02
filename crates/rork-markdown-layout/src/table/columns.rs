//! Where the columns of a table lie.

use super::{CellWidths, TableMetrics, column_widths};
use crate::display_list::WritingDirection;
use crate::shape::narrow;

/// How far in points rounding can move the sum of the single-precision widths past the width that
/// they fit.
const TOLERANCE: f64 = 0.01;

/// The least width in em that the padding of a cell leaves to the text of a column.
const LEAST_TEXT_EMS: f64 = 6.0;

/// The part of the width of a document that a table can take, from the left edge of the
/// document.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AvailableTableWidth {
    /// The left edge of the room.
    pub left: f64,
    /// The right edge of the room, which does not lie left of the left one.
    pub right: f64,
    /// The direction of the text around the table, which decides the side that a table narrower
    /// than the room lies at.
    ///
    /// It is `None` when the direction of the table itself decides, as outside lists and quotes.
    pub direction: Option<WritingDirection>,
}

impl AvailableTableWidth {
    /// Returns the width of the room.
    #[must_use]
    pub fn width(&self) -> f64 {
        self.right - self.left
    }
}

/// The size of a table's text and the space beside it, in points or in another unit of the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellMetrics {
    /// The point size of the text, which is one em.
    pub point_size: f64,
    /// The space between the left edge of a cell and its text.
    pub left_padding: f64,
    /// The space between the text of a cell and its right edge.
    pub right_padding: f64,
    /// The length of a point in the units of the other sizes.
    pub point_length: f64,
}

impl Default for CellMetrics {
    /// Returns sizes of 0 that count points.
    fn default() -> Self {
        Self {
            point_size: 0.0,
            left_padding: 0.0,
            right_padding: 0.0,
            point_length: 1.0,
        }
    }
}

/// Where the text of a column lies, in the unit of the [`CellMetrics`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColumnPlace {
    /// The distance from the left edge of the text around the table.
    pub left: f64,
    /// The width that the lines of the column's cells wrap at.
    pub width: f64,
}

/// Where the columns of a table lie, from the left edge of the text around it.
///
/// The places are in the unit of the [`CellMetrics`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableColumns {
    /// The places of the columns in the order of the source.
    ///
    /// In a right-to-left table the first column is the rightmost one.
    pub columns: Box<[ColumnPlace]>,
    /// The left edge of the leftmost column with its padding.
    pub left: f64,
    /// The right edge of the rightmost column with its padding.
    pub right: f64,
    /// Whether the columns are wider together than their room, so that the table scrolls sideways.
    ///
    /// They go on past the right edge of the room, or past its left edge in a right-to-left table.
    pub scrolls: bool,
    /// Whether the columns run from right to left.
    pub is_right_to_left: bool,
}

impl TableColumns {
    /// Sets the widths of columns from the text of their cells, as [`column_widths`] does, and
    /// places them in their room.
    ///
    /// When some text has to wrap and the padding leaves less than 6 em beside it, the columns fit
    /// more room than they have. They then keep space for text, and the table scrolls. Measures that
    /// [`column_widths`] refuses, such as a negative padding, give columns that share the room
    /// equally, but none is narrower than a piece of a formula.
    #[must_use]
    pub fn new(
        cells: &[CellWidths],
        count: usize,
        is_right_to_left: bool,
        metrics: &CellMetrics,
        room: &AvailableTableWidth,
    ) -> Self {
        let mut texts = vec![0.0_f64; count];
        let mut pieces = texts.clone();
        for cell in cells {
            if let (Some(text), Some(piece)) =
                (texts.get_mut(cell.column), pieces.get_mut(cell.column))
            {
                *text = text.max(f64::from(cell.text));
                *piece = piece.max(f64::from(cell.piece));
            }
        }
        let sides = metrics.left_padding + metrics.right_padding;
        let fits = total(texts, sides) <= room.width() + TOLERANCE;
        let least = if fits {
            0.0
        } else {
            sides + LEAST_TEXT_EMS * metrics.point_size
        };
        let width = room.width().max(least);
        let table = TableMetrics {
            width: narrow(width + TOLERANCE / 2.0),
            point_size: narrow(metrics.point_size),
            cell_padding: narrow(sides),
            point_length: narrow(metrics.point_length),
        };
        let widths = column_widths(cells, count, &table).map_or_else(
            |_| {
                let count: f64 = pieces.iter().map(|_| 1.0).sum();
                let equal = (width / count - sides).max(0.0);
                pieces.iter().map(|piece| piece.max(equal)).collect()
            },
            |widths| widths.into_iter().map(f64::from).collect(),
        );
        Self::placing(widths, is_right_to_left, metrics, room)
    }

    /// Returns how far to scroll the table so that its text stays where the reader sees it, once
    /// these columns take the place of the `earlier` ones.
    ///
    /// An offset is how far the reader scrolled the table to the right from its start, which makes
    /// it negative in a right-to-left table. The reader sees `visible_width` of the table from there
    /// on. The result can lie past the end of the table, so the caller limits it to what the table
    /// can scroll.
    ///
    /// The first column that shows at least half of its width keeps its place, so columns before it
    /// that get wider or narrower move nothing after them. A column that covers the view keeps its
    /// place too. A table that is not scrolled stays at its start, and one that turned its
    /// direction keeps the offset.
    #[must_use]
    pub fn adjusted_offset(&self, offset: f64, visible_width: f64, earlier: &Self) -> f64 {
        let sign = if earlier.is_right_to_left { -1.0 } else { 1.0 };
        let distance = offset * sign;
        if distance <= 0.0 || self.is_right_to_left != earlier.is_right_to_left {
            return offset;
        }
        let mut moved = 0.0;
        for (column, latest) in earlier.columns.iter().zip(&self.columns) {
            let start = earlier.distance_to(column);
            if start >= distance + visible_width {
                break;
            }
            moved = self.distance_to(latest) - start;
            if start + column.width / 2.0 >= distance {
                break;
            }
        }
        (distance + moved).max(0.0) * sign
    }

    /// Returns the distance from the edge where the table starts to where a column's text starts.
    fn distance_to(&self, column: &ColumnPlace) -> f64 {
        if self.is_right_to_left {
            self.right - (column.left + column.width)
        } else {
            column.left - self.left
        }
    }

    /// Places columns side by side.
    ///
    /// Columns that are wider than their room start at its left edge, or at its right edge in a
    /// right-to-left table. The text of each column starts at a whole point, so that the edges of
    /// the columns stay sharp. That point lies at the exact place or left of it, because a point to
    /// the right could push the text of the last column under the border. When the padding is too
    /// small for such a step to the left, a column starts right where its own padding or the text
    /// beside it ends.
    fn placing(
        widths: Vec<f64>,
        is_right_to_left: bool,
        metrics: &CellMetrics,
        room: &AvailableTableWidth,
    ) -> Self {
        let sides = metrics.left_padding + metrics.right_padding;
        let total = total(widths.iter().copied(), sides);
        let scrolls = total > room.width() + TOLERANCE;
        let whole = (total - TOLERANCE).ceil();
        let size = if scrolls {
            whole
        } else {
            whole.min(room.width())
        }
        .max(0.0);
        let is_at_right = match room.direction {
            Some(direction) if !scrolls => direction == WritingDirection::RightToLeft,
            _ => is_right_to_left,
        };
        let (left, right) = if is_at_right {
            (room.right - size, room.right)
        } else {
            (room.left, room.left + size)
        };
        let start = if is_at_right {
            room.right - total
        } else {
            room.left
        };
        let mut edge = start + metrics.left_padding + TOLERANCE;
        let mut end = left + metrics.left_padding;
        let mut columns: Vec<ColumnPlace> = widths
            .into_iter()
            .map(|width| ColumnPlace { left: 0.0, width })
            .collect();
        let mut place = |column: &mut ColumnPlace| {
            column.left = end.max(edge.floor());
            end = column.left + column.width;
            edge += column.width + sides;
        };
        if is_right_to_left {
            columns.iter_mut().rev().for_each(&mut place);
        } else {
            columns.iter_mut().for_each(&mut place);
        }
        Self {
            columns: columns.into(),
            left,
            right,
            scrolls,
            is_right_to_left,
        }
    }
}

/// Returns the width of columns with their padding.
fn total(widths: impl IntoIterator<Item = f64>, sides: f64) -> f64 {
    let widths = widths.into_iter();
    widths.fold(0.0, |total, width| total + width + sides)
}
