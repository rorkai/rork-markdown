//! The layout of a table row with the fonts of a font state.

mod cell;

use std::sync::Arc;

use self::cell::Cell;
use super::element::{ElementLayout, ElementText, ParagraphLayout, line_groups, paragraphs};
use super::{Error, FontState, Host};
use crate::display_list::WritingDirection;
use crate::fragment::{RowCell, RowMetrics, TextWidths, layout_row};
use crate::table::{CellWidths, RowWidths, row_direction};

/// Where a cell lies in its row, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CellPlacement {
    /// The left edge of the column's text.
    pub left: f64,
    /// The width of the column's text, at which the lines of the cell wrap. In a column without
    /// width they do not wrap.
    pub width: f64,
    /// The width of the cell's text on lines that do not wrap, or infinity when the caller does not
    /// know it.
    ///
    /// A cell that fits its column by this width lays out without wrapping first. A
    /// [`MeasuredRow`] knows the width itself.
    pub text_width: f64,
}

/// The columns that a table row lies in and the space around its cells.
#[derive(Clone, Copy, Debug, Default)]
pub struct RowPlacement<'a> {
    /// The places of the cells in the order of the text, at least as many as the row has.
    pub cells: &'a [CellPlacement],
    /// The space around the cells.
    pub metrics: RowMetrics,
    /// The least width of a column in points in which text may wrap, or 0 for columns that fit the
    /// text of the row.
    ///
    /// A host that estimates the columns of a long table from some of its rows sets it, so that a
    /// wide character does not lie over the next column.
    pub least_wrapping_width: f64,
}

impl RowPlacement<'_> {
    fn is_valid(&self) -> bool {
        let is_width = |width: f64| width.is_finite() && width >= 0.0;
        self.metrics.top_padding.is_finite()
            && self.metrics.bottom_padding.is_finite()
            && is_width(self.metrics.border_width)
            && is_width(self.least_wrapping_width)
            && self
                .cells
                .iter()
                .all(|cell| cell.left.is_finite() && is_width(cell.width) && cell.text_width >= 0.0)
    }
}

/// The cells of a table row on lines that do not wrap.
///
/// It never changes and stays valid after the font state that it came from is gone.
#[derive(Debug)]
pub struct MeasuredRow {
    cells: Box<[Arc<ElementLayout>]>,
    /// The direction that the first letter of the row gives it, or `None` for a row without
    /// letters.
    direction: Option<WritingDirection>,
}

impl MeasuredRow {
    /// Returns the widths of the text in the cells.
    #[must_use]
    pub fn widths(&self) -> RowWidths {
        let cells = self.cells.iter().enumerate().map(|(column, cell)| {
            let TextWidths { text, word, piece } = cell.widths;
            CellWidths {
                column,
                text: whole(text),
                word: whole(word),
                piece: whole(piece),
            }
        });
        RowWidths {
            cells: cells.collect(),
            direction: self.direction,
        }
    }
}

impl FontState {
    /// Lays out the cells of a table row on lines that do not wrap.
    ///
    /// `text` has [cells](ElementText::cells) or is empty. Each cell lays out alone, as
    /// [`Self::layout_element`] does it, and the widths and the tail indents above 0 in the styles
    /// of the text do not count.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::layout_element`]. It also returns [`Error::InvalidText`] for
    /// text without cells, for cells that do not come in the order of the text, for a formula or an
    /// attachment that lies in no cell, and for text with a shape.
    pub fn measure_row(
        &self,
        text: &ElementText<'_>,
        host: &dyn Host,
    ) -> Result<MeasuredRow, Error> {
        let cells = self.cells(text)?;
        let layouts = cells.iter().map(|cell| {
            self.layout_text(&cell.text(), cell.measured_words(), host)
                .map(Arc::new)
        });
        Ok(MeasuredRow {
            cells: layouts.collect::<Result<_, _>>()?,
            direction: row_direction(cells.iter().map(|cell| cell.text().text)),
        })
    }

    /// Lays out a table row in its columns, or returns `None` when they are too narrow for it.
    ///
    /// `measured` holds the cells of the same row on lines that do not wrap, as this state measured
    /// them. Those which fit their columns do not lay out again and keep the fonts that they took
    /// then. The columns can only be too narrow when `placement` has a
    /// [least wrapping width](RowPlacement::least_wrapping_width).
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::measure_row`], and [`Error::InvalidPlacement`] when
    /// `placement` has fewer places than the row has cells or a value that is no place or width.
    /// `measured` of a row with another number of cells gives [`Error::InvalidText`]. The layout
    /// stops at the first cell that is too wide for its column, so `None` says nothing about the
    /// cells after it.
    pub fn layout_row(
        &self,
        text: &ElementText<'_>,
        measured: Option<&MeasuredRow>,
        placement: &RowPlacement<'_>,
        host: &dyn Host,
    ) -> Result<Option<ElementLayout>, Error> {
        if !placement.is_valid() {
            return Err(Error::InvalidPlacement);
        }
        let cells = self.cells(text)?;
        if placement.cells.len() < cells.len() {
            return Err(Error::InvalidPlacement);
        }
        if measured.is_some_and(|row| row.cells.len() != cells.len()) {
            return Err(Error::InvalidText);
        }
        let mut layouts = Vec::with_capacity(cells.len());
        for (column, (cell, place)) in cells.into_iter().zip(placement.cells).enumerate() {
            let known = measured.map(|row| Arc::clone(&row.cells[column]));
            let least = placement.least_wrapping_width;
            let Some(layout) = self.layout_cell(cell, known, place, least, host)? else {
                return Ok(None);
            };
            layouts.push(layout);
        }
        Ok(Some(join(text, &layouts, placement)))
    }

    /// Returns the cells of a row whose text [`Self::check`] accepts, so they need no check of
    /// their own.
    fn cells<'a>(&self, text: &'a ElementText<'a>) -> Result<Vec<Cell<'a>>, Error> {
        self.check(text)?;
        Cell::all(text).ok_or(Error::InvalidText)
    }

    /// Lays out a cell in its column, or returns `None` when the column is too narrow for it.
    ///
    /// `known` is the cell on lines that do not wrap. Without it, the cell lays out so only when it
    /// may fit its column or can need a wider one.
    fn layout_cell(
        &self,
        mut cell: Cell<'_>,
        known: Option<Arc<ElementLayout>>,
        place: &CellPlacement,
        least_wrapping_width: f64,
        host: &dyn Host,
    ) -> Result<Option<Arc<ElementLayout>>, Error> {
        let is_estimate = least_wrapping_width > 0.0;
        let can_wrap = place.width >= least_wrapping_width;
        let has_pieces = !cell.text().formulas.is_empty() || !cell.text().attachments.is_empty();
        let can_need_room = is_estimate && (!can_wrap || has_pieces);
        let unwrapped = match known {
            None if can_need_room || place.text_width <= place.width => {
                let layout = self.layout_text(&cell.text(), cell.measured_words(), host)?;
                Some(Arc::new(layout))
            }
            known => known,
        };
        if let Some(layout) = unwrapped {
            let fits = layout.widths.text <= place.width;
            if is_estimate && (layout.widths.piece > place.width || !fits && !can_wrap) {
                return Ok(None);
            }
            if fits {
                return Ok(Some(layout));
            }
        }
        cell.wrap(if place.width > 0.0 {
            place.width
        } else {
            f64::INFINITY
        });
        let layout = self.layout_text(&cell.text(), None, host)?;
        Ok(Some(Arc::new(layout)))
    }
}

/// Joins the cells of a row that are laid out in their columns.
fn join(
    text: &ElementText<'_>,
    layouts: &[Arc<ElementLayout>],
    placement: &RowPlacement<'_>,
) -> ElementLayout {
    let groups: Vec<_> = layouts
        .iter()
        .map(|cell| line_groups(&cell.paragraphs))
        .collect();
    let own_paragraphs: Vec<_> = layouts
        .iter()
        .zip(&groups)
        .map(|(cell, groups)| paragraphs(&cell.paragraphs, groups))
        .collect();
    let row_cells: Vec<_> = layouts
        .iter()
        .zip(&own_paragraphs)
        .zip(text.cells.iter().zip(placement.cells))
        .map(|((cell, paragraphs), (text, place))| RowCell {
            fragment: &cell.fragment,
            paragraphs,
            range: text.range.clone(),
            alignment: text.alignment,
            left: place.left,
            width: place.width,
        })
        .collect();
    let mut row = ElementLayout {
        fragment: layout_row(&row_cells, &placement.metrics),
        ..ElementLayout::default()
    };
    for (cell, text) in layouts.iter().zip(text.cells) {
        let in_row = |offset: u32| (text.range.start + offset).min(text.range.end);
        row.paragraphs
            .extend(cell.paragraphs.iter().map(|paragraph| ParagraphLayout {
                display_list: Arc::clone(&paragraph.display_list),
                range: in_row(paragraph.range.start)..in_row(paragraph.range.end),
            }));
        row.formulas_shown_as_source
            .extend_from_slice(&cell.formulas_shown_as_source);
    }
    row
}

/// Returns a width in whole points as [`CellWidths`] holds it, which is exact up to 16,777,216
/// points.
#[expect(
    clippy::cast_possible_truncation,
    reason = "No column is as wide as the widths that an f32 rounds."
)]
fn whole(width: f64) -> f32 {
    width as f32
}
