//! The widths of the text of a table's rows, and the rows that decide the columns of a long table.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{Record, RecordKind};

use super::{AvailableTableWidth, CellMetrics, CellWidths, TableColumns};
use crate::block_text::{children, descendants, is_break, size};
use crate::content::{FirstLetter, TextElement};
use crate::display_list::WritingDirection;
use crate::shape::narrow;

/// The most cells that a layout measures when it can estimate the columns instead, and the most
/// that a frame lays out.
///
/// The rows at the top and the longest texts count too. A screen of a phone shows about 20 rows, so
/// an estimate of up to 9 columns has room for every row that shows, unless their source is too
/// long.
const LARGEST_SAMPLE: usize = 256;

/// The number of rows at the top that an estimate measures first.
///
/// The header row and the start of the table decide on which side the first column lies.
const SAMPLED_TOP_ROWS: usize = 4;

/// The most cells that an estimate measures in each column because their text is the longest.
///
/// The length counts half ems, so the longest text by that count need not be the widest one.
const LONGEST_TEXTS: usize = 4;

/// The most rows whose cells an estimate compares by the length of their text.
const COMPARED_ROWS: usize = 2_048;

/// The most records of those rows that an estimate reads.
///
/// One row can hold any number of links and emphasized words. An estimate passes over a row that
/// would exceed the limit.
const COMPARED_RECORDS: usize = 65_536;

/// The most UTF-16 code units of an HTML tag that counts as a line break when an estimate compares
/// texts.
const LONGEST_BREAK: u32 = 16;

/// The widths of the text in the cells of a row on lines that do not wrap.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowWidths {
    /// The widths of the cells in the order of their columns.
    pub cells: Vec<CellWidths>,
    /// The direction that the first letter of the row gives it, or `None` for a row without
    /// letters.
    pub direction: Option<WritingDirection>,
}

/// Returns the direction that the first letter of a row gives it, or `None` for a row without
/// letters.
///
/// `cells` holds the text of each cell in UTF-16 code units. A letter inside directional isolates
/// does not count.
pub fn row_direction<'a>(cells: impl IntoIterator<Item = &'a [u16]>) -> Option<WritingDirection> {
    cells.into_iter().find_map(|cell| {
        let text = String::from_utf16_lossy(cell);
        FirstLetter::default().direction(&text)
    })
}

/// Lays out the cells of a table on lines that do not wrap.
pub trait MeasureCells {
    /// Returns the widths of the text in every cell of a row, or `None` when it cannot lay out.
    fn row(&mut self, row: usize) -> Option<RowWidths>;

    /// Returns the widths of the text in one cell, or `None` when it cannot lay out.
    fn cell(&mut self, row: usize, column: usize) -> Option<CellWidths>;

    /// Returns whether to go on, which a table that measures all its rows asks before each of them.
    fn should_continue(&mut self) -> bool;
}

/// What the measures of a table depend on besides its rows.
#[derive(Clone, Debug, Default)]
pub struct TableOptions<'a> {
    /// The measures of the table's latest layout in the same style, or `None` to measure every row.
    pub earlier: Option<&'a Arc<TableMeasures>>,
    /// The rows that changed since `earlier`, or `None` when none did.
    ///
    /// The range can end past the last row, as when a change reached the end of the table.
    pub changed_rows: Option<Range<usize>>,
    /// The part of the width of the text that the columns can take.
    pub room: AvailableTableWidth,
    /// The size of the text and the space beside it.
    pub metrics: CellMetrics,
    /// The most UTF-16 code units of source in a row to measure, or `None` to measure every row
    /// however long that takes.
    pub longest_row: Option<usize>,
    /// The rows that show, the most important first, or `None` to get no estimate.
    pub shown_rows: Option<&'a [usize]>,
}

/// The widths of the text in a table's cells and the columns that fit them.
///
/// A host keeps this value with the rows that it shows. A change to the table then measures only the
/// rows that it changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableMeasures {
    /// The widths of the rows from the header row on.
    ///
    /// A row whose text got narrower keeps its widest widths until its room gets another width.
    rows: Rows,
    /// The widths of the text of those narrower rows, by the index of the row.
    narrower_rows: HashMap<usize, RowWidths>,
    /// The number of rows from the header row on whose widths belong to their text.
    ///
    /// An estimate also keeps the widths that later rows had before their text changed. They are
    /// the least widths of those rows, so that a column does not move back when text such as the
    /// source of a link gets shorter.
    current_rows: usize,
    /// The columns that fit the rows.
    columns: TableColumns,
    /// The room that the columns were fitted to.
    room: AvailableTableWidth,
    is_estimate: bool,
}

/// The widths of the cells of several rows.
#[derive(Clone, Debug, Default, PartialEq)]
struct Rows {
    cells: Vec<CellWidths>,
    rows: Vec<Row>,
}

/// One row of [`Rows`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Row {
    /// The number of cells from the first row to this one.
    end: usize,
    direction: Option<WritingDirection>,
}

impl TableMeasures {
    /// Measures the rows of a table that have no widths yet and fits the columns to all rows.
    ///
    /// `rows` holds every element of the table, each with one row. In a room of another width, the
    /// columns fit the text of the rows as if the table had never been wider. The time grows with
    /// the text of the rows to measure and with the number of all cells.
    ///
    /// With a [`longest_row`](TableOptions::longest_row), a table with too much to measure gets an
    /// estimate of its columns instead. That is a table with a longer row to measure, with more
    /// than twice as much source in all of them, or with more than 256 cells to measure if each row
    /// had one for every column. An estimate in `earlier` stays while the table has the same room
    /// and as many columns, so that new rows lie in line with those that show already. Otherwise
    /// the estimate comes from the rows at the top, the rows that show and the cells with the
    /// longest text in each column. If the table has too many rows to look at, each column is at
    /// least 1 em wide, because a row that the estimate passed over can hold text in a column that
    /// seemed empty.
    ///
    /// The result is `None` when an estimate needs a header row that holds more source than
    /// `longest_row` or more than 128 cells. A table that needs an estimate also gives `None`
    /// without `shown_rows`. With a `longest_row`, a header row of more than 256 cells makes the
    /// result `None`, even if every row has widths. For a table that needs no estimate, it is
    /// `None` when `cells` stops before a row.
    pub fn new(
        rows: &[&TextElement],
        options: &TableOptions<'_>,
        cells: &mut impl MeasureCells,
    ) -> Option<Arc<Self>> {
        let columns = rows.first().map_or(0, |header| cell_count(header));
        if options.longest_row.is_some() && columns > LARGEST_SAMPLE {
            return None;
        }
        let earlier = options.earlier;
        let known = earlier.map_or(0, |earlier| {
            let changed = options.changed_rows.as_ref();
            let unchanged = changed.map_or(rows.len(), |changed| changed.start.min(rows.len()));
            unchanged.min(earlier.current_rows)
        });
        let placed = earlier.filter(|earlier| earlier.room == options.room);
        if let Some(placed) = placed
            && !placed.is_estimate
            && known == rows.len()
            && known == placed.current_rows
        {
            return Some(Arc::clone(placed));
        }
        let has_known_end = |earlier: &&Arc<Self>| earlier.current_rows == rows.len();
        let known_end = earlier.filter(has_known_end).map_or(rows.len(), |_| {
            let changed = options.changed_rows.as_ref();
            changed.map_or(rows.len(), |changed| changed.end.clamp(known, rows.len()))
        });
        let table = Table {
            rows,
            known,
            known_end,
            columns,
            options,
        };
        let Some(longest_row) = options
            .longest_row
            .filter(|&longest_row| table.holds_more(longest_row))
        else {
            return table.measure(cells).map(Arc::new);
        };
        let shown = options.shown_rows?;
        if rows.first()?.text.len() > longest_row || columns > LARGEST_SAMPLE / 2 {
            return None;
        }
        if let Some(placed) = placed
            && placed.is_estimate
            && placed.columns.columns.len() == columns
        {
            let mut placed = Arc::clone(placed);
            if known < placed.current_rows {
                Arc::make_mut(&mut placed).current_rows = known;
            }
            return Some(placed);
        }
        Some(Arc::new(table.estimate(shown, longest_row, cells)))
    }

    /// Returns the columns that fit the rows.
    #[must_use]
    pub const fn columns(&self) -> &TableColumns {
        &self.columns
    }

    /// Returns whether the columns were fitted to only some of the rows.
    ///
    /// A row can then be taller in them than it ends up.
    #[must_use]
    pub const fn is_estimate(&self) -> bool {
        self.is_estimate
    }

    /// Returns the widths of the cells of a row, or `None` when the row was measured only for an
    /// estimate, or not at all.
    ///
    /// A row whose text got narrower keeps its widest widths until its room gets another width.
    #[must_use]
    pub fn cells(&self, row: usize) -> Option<&[CellWidths]> {
        let is_current = row < self.current_rows;
        is_current.then(|| self.rows.cells(row)).flatten()
    }

    /// Returns the most rows that a frame lays out at once, which is at least 1.
    ///
    /// Without a limit, the many cells of a wide table could stall the frame.
    #[must_use]
    pub fn largest_frame_row_count(&self) -> usize {
        (LARGEST_SAMPLE / self.columns.columns.len().max(1)).max(1)
    }
}

/// The rows of a table to measure.
struct Table<'a> {
    rows: &'a [&'a TextElement],
    /// The number of rows from the top that have widths already.
    known: usize,
    /// The index of the first row after the changed ones that has widths already.
    known_end: usize,
    /// The number of columns, which is that of the cells in the header row.
    columns: usize,
    options: &'a TableOptions<'a>,
}

impl Table<'_> {
    /// Returns whether the rows to measure hold more cells or more source than a frame measures.
    fn holds_more(&self, longest_row: usize) -> bool {
        let rows = &self.rows[self.known..self.known_end];
        let mut total = 0;
        rows.len() * self.columns > LARGEST_SAMPLE
            || rows.iter().any(|row| {
                let length = row.text.len();
                total += length;
                length > longest_row || total > longest_row.saturating_mul(2)
            })
    }

    /// Measures every row without widths, or returns `None` when `cells` stops before one.
    fn measure(&self, cells: &mut impl MeasureCells) -> Option<TableMeasures> {
        let mut known = KnownRows::new(self);
        for (row, element) in self.rows.iter().enumerate().skip(self.known) {
            if row >= self.known_end {
                known.keep(row);
                continue;
            }
            if !cells.should_continue() {
                return None;
            }
            let widths = known.measure(row, element, cells);
            known.rows.push(&widths);
        }
        Some(TableMeasures {
            columns: self.fit(&known.rows),
            current_rows: self.rows.len(),
            rows: known.rows,
            narrower_rows: known.narrower,
            room: self.options.room,
            is_estimate: false,
        })
    }

    /// Fits the columns to the rows at the top, those that show and the longest texts.
    fn estimate(
        &self,
        shown: &[usize],
        longest_row: usize,
        cells: &mut impl MeasureCells,
    ) -> TableMeasures {
        let options = self.options;
        let mut known = KnownRows::new(self);
        let mut fitted = known.rows.clone();
        let sample = Sample::new(self, shown, longest_row);
        let half_em = options.metrics.point_size / 2.0;
        let mut remaining = longest_row.saturating_mul(2);
        for (row, columns) in sample.rows {
            let element = self.rows[row];
            let SampledRow::Cells(lengths) = columns else {
                fitted.push(&known.measure(row, element, cells));
                continue;
            };
            let mut widths = self.same_cells(0.0);
            for (column, length) in lengths {
                let estimate = f64::from(length) * half_em;
                let source_length = source_length(element, column);
                widths[column] = CellWidths {
                    column,
                    text: narrow(estimate),
                    ..CellWidths::default()
                };
                if estimate <= 2.0 * options.room.width()
                    && source_length <= longest_row.min(remaining)
                {
                    remaining -= source_length;
                    widths[column] = CellWidths {
                        column,
                        ..cells.cell(row, column).unwrap_or_default()
                    };
                }
            }
            fitted.push(&RowWidths {
                cells: widths,
                direction: None,
            });
        }
        if !sample.compares_every_row {
            fitted.push(&RowWidths {
                cells: self.same_cells(options.metrics.point_size),
                direction: None,
            });
        }
        let earlier = options.earlier.filter(|_| !known.is_resized);
        TableMeasures {
            columns: self.fit(&fitted),
            current_rows: self.known,
            rows: earlier.map_or(known.rows, |earlier| earlier.rows.clone()),
            narrower_rows: known.narrower,
            room: options.room,
            is_estimate: true,
        }
    }

    /// Returns a cell for each column whose text has the same width.
    fn same_cells(&self, text: f64) -> Vec<CellWidths> {
        let columns = 0..self.columns;
        columns
            .map(|column| CellWidths {
                column,
                text: narrow(text),
                ..CellWidths::default()
            })
            .collect()
    }

    /// Fits the columns to rows.
    ///
    /// They run from right to left when the first letter of the table belongs to right-to-left
    /// text.
    fn fit(&self, rows: &Rows) -> TableColumns {
        let direction = rows.rows.iter().find_map(|row| row.direction);
        TableColumns::new(
            &rows.cells,
            self.columns,
            direction == Some(WritingDirection::RightToLeft),
            &self.options.metrics,
            &self.options.room,
        )
    }
}

/// The widths that a table keeps from its earlier measures.
struct KnownRows<'a> {
    /// The widths of the rows that did not change, and of those measured since.
    rows: Rows,
    /// The widths of the text of the rows that were wider before.
    narrower: HashMap<usize, RowWidths>,
    earlier: Option<&'a TableMeasures>,
    /// Whether the table has another width than its room had before.
    is_resized: bool,
}

impl<'a> KnownRows<'a> {
    fn new(table: &Table<'a>) -> Self {
        let earlier = table.options.earlier.map(Arc::as_ref);
        let is_resized = earlier.is_some_and(|earlier| {
            let width = earlier.room.width();
            width.total_cmp(&table.options.room.width()).is_ne()
        });
        let mut known = Self {
            rows: earlier.map_or_else(Rows::default, |earlier| {
                earlier.rows.first(table.known, table.rows.len())
            }),
            narrower: earlier.map_or_else(HashMap::new, |earlier| {
                let rows = earlier.narrower_rows.iter();
                rows.filter(|&(&row, _)| row < table.known)
                    .map(|(&row, widths)| (row, widths.clone()))
                    .collect()
            }),
            earlier,
            is_resized,
        };
        if is_resized {
            for (row, narrower) in known.narrower.drain() {
                let cells = known.rows.range(row).unwrap_or_default();
                for (cell, narrower) in known.rows.cells[cells].iter_mut().zip(narrower.cells) {
                    *cell = narrower;
                }
            }
        }
        known
    }

    /// Adds the widths that a row after the changed ones had before.
    fn keep(&mut self, row: usize) {
        let Some(earlier) = self.earlier else {
            return;
        };
        let narrower = earlier.narrower_rows.get(&row);
        if let Some(narrower) = narrower.filter(|_| self.is_resized) {
            self.rows.push(narrower);
            return;
        }
        self.rows.push_from(&earlier.rows, row);
        if let Some(narrower) = narrower {
            self.narrower.insert(row, narrower.clone());
        }
    }

    /// Measures a row, which keeps the widest widths that it had in the same room.
    fn measure(
        &mut self,
        row: usize,
        element: &TextElement,
        cells: &mut impl MeasureCells,
    ) -> RowWidths {
        let current = cells.row(row).unwrap_or_else(|| RowWidths {
            cells: (0..cell_count(element))
                .map(|column| CellWidths {
                    column,
                    ..CellWidths::default()
                })
                .collect(),
            direction: None,
        });
        let earlier = self.earlier.filter(|_| !self.is_resized);
        let Some(earlier) = earlier.and_then(|earlier| earlier.rows.cells(row)) else {
            return current;
        };
        let mut widest = current.clone();
        for (cell, earlier) in widest.cells.iter_mut().zip(earlier) {
            cell.text = cell.text.max(earlier.text);
            cell.word = cell.word.max(earlier.word);
            cell.piece = cell.piece.max(earlier.piece);
        }
        if widest == current {
            self.narrower.remove(&row);
        } else {
            self.narrower.insert(row, current);
        }
        widest
    }
}

impl Rows {
    /// Returns the first `count` rows, with space for `capacity` rows.
    fn first(&self, count: usize, capacity: usize) -> Self {
        let rows = &self.rows[..count.min(self.rows.len())];
        let end = rows.last().map_or(0, |last| last.end);
        let mut first = Self {
            cells: Vec::with_capacity(end),
            rows: Vec::with_capacity(capacity),
        };
        first.cells.extend_from_slice(&self.cells[..end]);
        first.rows.extend_from_slice(rows);
        first
    }

    fn push(&mut self, row: &RowWidths) {
        self.cells.extend_from_slice(&row.cells);
        self.rows.push(Row {
            end: self.cells.len(),
            direction: row.direction,
        });
    }

    /// Adds a row of other ones.
    fn push_from(&mut self, others: &Self, row: usize) {
        if let Some((cells, other)) = others.cells(row).zip(others.rows.get(row)) {
            self.cells.extend_from_slice(cells);
            self.rows.push(Row {
                end: self.cells.len(),
                direction: other.direction,
            });
        }
    }

    /// Returns the indexes of the cells of a row.
    fn range(&self, row: usize) -> Option<Range<usize>> {
        let end = self.rows.get(row)?.end;
        let start = row.checked_sub(1).map_or(0, |before| self.rows[before].end);
        Some(start..end)
    }

    fn cells(&self, row: usize) -> Option<&[CellWidths]> {
        self.cells.get(self.range(row)?)
    }
}

/// What an estimate measures of a row.
enum SampledRow {
    /// Every cell.
    Whole,
    /// The cells whose text is one of the longest in their column, by the index of the column, with
    /// the length of the text in half ems.
    Cells(BTreeMap<usize, u32>),
}

/// The cells that an estimate of the columns measures, at most [`LARGEST_SAMPLE`].
struct Sample {
    /// The rows by their index in the table.
    ///
    /// Those at the top and those that show come whole, as far as the longest texts leave room.
    rows: BTreeMap<usize, SampledRow>,
    /// Whether the limits let the choice compare every row.
    compares_every_row: bool,
}

impl Sample {
    /// Chooses the cells of the rows that have no widths yet.
    fn new(table: &Table<'_>, shown: &[usize], longest_row: usize) -> Self {
        let cell_count = LARGEST_SAMPLE / table.columns.max(1);
        let count = LONGEST_TEXTS.min(cell_count / 2).max(1);
        let most_rows = cell_count.saturating_sub(count).max(1);
        let mut rows = BTreeMap::new();
        let mut total = 0;
        for row in (0..SAMPLED_TOP_ROWS).chain(shown.iter().copied()) {
            let is_new = (table.known..table.rows.len()).contains(&row) && !rows.contains_key(&row);
            let length = table.rows.get(row).map_or(0, |element| element.text.len());
            if is_new
                && rows.len() < most_rows
                && length <= longest_row
                && total + length <= longest_row.saturating_mul(2)
            {
                total += length;
                rows.insert(row, SampledRow::Whole);
            }
        }
        let (longest, compares_every_row) = longest_texts(table, shown, &rows, count);
        for (column, texts) in longest.into_iter().enumerate() {
            for (row, length) in texts {
                let sampled = rows
                    .entry(row)
                    .or_insert_with(|| SampledRow::Cells(BTreeMap::new()));
                if let SampledRow::Cells(lengths) = sampled {
                    lengths.insert(column, length);
                }
            }
        }
        Self {
            rows,
            compares_every_row,
        }
    }
}

/// Finds the longest texts of each column in rows that an estimate does not measure whole.
///
/// Returns the row and the length in half ems of up to `count` texts for each column, the longest
/// first, and whether the search compared every row.
fn longest_texts(
    table: &Table<'_>,
    shown: &[usize],
    whole: &BTreeMap<usize, SampledRow>,
    count: usize,
) -> (Vec<Vec<(usize, u32)>>, bool) {
    let mut longest: Vec<Vec<(usize, u32)>> = vec![Vec::new(); table.columns];
    let first_shown = shown.iter().copied().min().unwrap_or(0);
    let last_start = table.rows.len().saturating_sub(COMPARED_ROWS);
    let first = first_shown.min(last_start).max(table.known);
    let mut compares_every_row = first == table.known && table.rows.len() - first <= COMPARED_ROWS;
    let mut record_count = 0;
    let compared = table.rows.iter().enumerate();
    for (row, element) in compared.skip(first).take(COMPARED_ROWS) {
        if whole.contains_key(&row) {
            continue;
        }
        if record_count + element.records.len() > COMPARED_RECORDS {
            compares_every_row = false;
            continue;
        }
        record_count += element.records.len();
        for (texts, length) in longest.iter_mut().zip(text_lengths(element)) {
            let least = texts.get(count - 1).map_or(0, |&(_, length)| length);
            if length > least {
                let position = texts.partition_point(|&(_, longer)| longer >= length);
                texts.insert(position, (row, length));
                texts.truncate(count);
            }
        }
    }
    (longest, compares_every_row)
}

/// Returns the index of the row among the records of an element of a table.
fn row_index(element: &TextElement) -> Option<usize> {
    element
        .records
        .iter()
        .position(|record| record.kind == RecordKind::Row)
}

/// Returns the number of cells in a row.
pub(crate) fn cell_count(element: &TextElement) -> usize {
    let is_cell = |record: &&Record| record.kind == RecordKind::Cell;
    element.records.iter().filter(is_cell).count()
}

/// Returns the number of UTF-16 code units of source in a cell, or 0 when the row has no such cell.
fn source_length(element: &TextElement, column: usize) -> usize {
    let cell = row_index(element).and_then(|row| children(&element.records, row).nth(column));
    cell.map_or(0, |cell| {
        let cell = &element.records[cell];
        (cell.end - cell.start) as usize
    })
}

/// Returns the length of the text in each cell of a row, in half ems as the parser counts them.
///
/// The call reads only the records of the row and short HTML tags, so it is much faster than
/// measuring the text. A `<br>` of up to 16 UTF-16 code units has no length.
fn text_lengths(element: &TextElement) -> impl Iterator<Item = u32> + '_ {
    let cells = row_index(element).map(|row| children(&element.records, row));
    cells.into_iter().flatten().map(|cell| {
        let records = descendants(&element.records, cell);
        let mut length = 0_u32;
        let mut index = records.start;
        while index < records.end {
            let record = &element.records[index];
            let is_line_break = record.kind == RecordKind::InlineHtml
                && record.end - record.start <= LONGEST_BREAK
                && is_break(element, record);
            if is_line_break {
                index += size(record);
                continue;
            }
            if matches!(record.kind, RecordKind::Text | RecordKind::Replaced) {
                length = length.saturating_add(record.values[2]);
            }
            index += 1;
        }
        length
    })
}
