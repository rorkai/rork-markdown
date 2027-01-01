//! The widths of a table's columns, and the words of a cell that they depend on.
//!
//! Each cell is laid out on lines that do not wrap, where [`TextWidths`](crate::fragment::TextWidths)
//! measures its text, its words and the pieces of its formulas. [`column_widths`] takes these
//! widths in reading order and follows five rules.
//!
//! - A table whose cells all fit on one line within the width of the document takes just the width
//!   that its text needs.
//! - In a wider table, columns with little text keep the width of their text, and the others share
//!   the rest of the document's width equally and wrap.
//! - A column that wraps stays at least 8 em wide, and as wide as the words that
//!   [`CellWidths::word`] describes, but never wider than the document. Half the width of the
//!   document is enough when it holds 6 em, so that two columns fit side by side in larger text
//!   too.
//! - When even these least widths do not fit, the table is wider than the document and scrolls.
//!   Each column then takes the width of its text up to 16 em before it wraps, so that the cells
//!   stay short. The limit is lower in a narrow document, where at least 3 em of the next column
//!   stay in view beside such a column, but never below the least width.
//! - A column is at least as wide as each piece of a formula in its cells, which no line can break.
//!   A piece that is wider than the document makes the table scroll, so that no cell has to cut the
//!   formula off or scroll on its own.
//!
//! While a document streams, its cells arrive in reading order. Text that arrives at the end of the
//! table makes no column wider while an earlier cell of the column wraps, because a wider column
//! would put that cell back on fewer lines, and the table would get shorter while someone reads it.
//! There are two exceptions.
//!
//! - The cell that makes the table wider than the document changes the columns once, all together,
//!   because a table that scrolls and wraps all the same would cost its reader both. The rules for
//!   a table that scrolls then hold for its earlier cells too. No column of such a table gets
//!   narrower.
//! - A piece of a formula widens its column wherever it arrives, because it would not fit otherwise.
//!
//! A cell that is back on one line after either of them counts as one that never wrapped.
//!
//! So a word counts only when it starts its cell and no cell before it wraps in its column. The
//! words of the header all count, because the header row arrives as a whole. A word that does not
//! count ends up on several lines when its column is narrower.
//!
//! Text can also change after it arrived. A link shows its source until its end arrives. An opening
//! quotation mark can leave the first word once a Korean letter follows it, and a no-break space
//! after the first word joins it once a letter follows the space. The widths then follow the new
//! text, and a column can get wider.
//!
//! The rules and their lengths come from comparisons on tables of real documents, which
//! `docs/TextEngineMeasurements.md` describes.

mod columns;
mod measures;

use std::fmt;
use std::iter;
use std::mem;
use std::ops::Range;

use icu_properties::CodePointMapData;
use icu_properties::props::LineBreak;

use crate::analysis::Analysis;
use crate::shape::{decimal, narrow};
use crate::typesetter::is_tab_whitespace;

pub use columns::{AvailableTableWidth, CellMetrics, ColumnPlace, TableColumns};
pub(crate) use measures::cell_count;
pub use measures::{MeasureCells, RowWidths, TableMeasures, TableOptions, row_direction};

/// The widths of columns that show their whole text grow in steps of this many points, so that a
/// column does not move the ones after it with every letter that arrives.
const STEP: f64 = 8.0;

/// The least width of a column that wraps, in em.
const LEAST_EMS: f64 = 8.0;

/// The least width in em of a column that takes half the width of the document.
const LEAST_EMS_OF_HALF: f64 = 6.0;

/// The width in em that a column of a table that scrolls takes before its text wraps.
const SCROLLING_EMS: f64 = 16.0;

/// The width in em that such a column leaves of the document, which shows a part of the next column
/// and so tells the reader that the table goes on.
const NEXT_COLUMN_EMS: f64 = 3.0;

/// The column of a cell and the widths of its text on lines that do not wrap.
///
/// The widths are in points or in another unit of the host, as in the [`TableMetrics`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CellWidths {
    /// The index of the cell's column, from 0 for the first one of a row.
    pub column: usize,
    /// The width of the cell's widest line.
    pub text: f32,
    /// The width of the widest word in a cell of the header row. In any other cell, the width of
    /// the text from its start to the end of its first word, so that white space before the word
    /// counts too. The words are the ranges that [`word_ranges`] finds. A word that reaches into a
    /// formula ends where a line can break inside the formula, and each part of it counts as a
    /// word. The width is 0 for a cell without words.
    pub word: f32,
    /// The width of the widest piece of a formula in the cell, or 0 for a cell without formulas. A
    /// piece is a part that no line can break, such as a fraction.
    pub piece: f32,
}

/// The measures of a table that all its columns share, in points or in another unit of the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableMetrics {
    /// The width that the table can take without scrolling.
    pub width: f32,
    /// The point size of the table's text, which is one em.
    pub point_size: f32,
    /// The padding of a cell on its left and right sides together.
    pub cell_padding: f32,
    /// The length of a point in the units of the other measures.
    pub point_length: f32,
}

/// Why a table has no column widths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// A measure is negative or not finite, or a point has no length.
    InvalidMeasure,
    /// A cell lies in a column that the table does not have.
    InvalidColumn,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidMeasure => {
                "a measure of the table is negative or not finite, or a point has no length"
            }
            Self::InvalidColumn => "a cell lies in a column that the table does not have",
        })
    }
}

impl std::error::Error for Error {}

/// Returns the width of each of a table's columns in the unit of its metrics, without the padding
/// of its cells.
///
/// `cells` holds the cells in reading order. The first `columns` of them are the header row, and a
/// later row can leave out cells without text. The module docs describe the rules that the widths
/// follow.
///
/// The widths depend only on the arguments, so a table that streamed ends up with the widths that
/// it has when it is laid out at once. At a given width, the time grows in proportion to the number
/// of cells.
///
/// # Errors
///
/// Returns [`Error::InvalidMeasure`] when a measure is negative or not finite or a point has no
/// length, and [`Error::InvalidColumn`] when the column of a cell is not below `columns`.
///
/// # Examples
///
/// The first column keeps the width of its text, and the second one takes the rest and wraps.
///
/// ```
/// use rork_markdown_layout::table::{CellWidths, TableMetrics, column_widths};
///
/// let metrics = TableMetrics {
///     width: 370.0,
///     point_size: 17.0,
///     cell_padding: 24.0,
///     point_length: 1.0,
/// };
/// let cells = [
///     CellWidths { column: 0, text: 38.0, word: 38.0, piece: 0.0 },
///     CellWidths { column: 1, text: 90.0, word: 90.0, piece: 0.0 },
///     CellWidths { column: 0, text: 52.0, word: 52.0, piece: 0.0 },
///     CellWidths { column: 1, text: 640.0, word: 31.0, piece: 0.0 },
/// ];
/// assert_eq!(column_widths(&cells, 2, &metrics)?, [56.0, 266.0]);
/// # Ok::<(), rork_markdown_layout::table::Error>(())
/// ```
pub fn column_widths(
    cells: &[CellWidths],
    columns: usize,
    metrics: &TableMetrics,
) -> Result<Vec<f32>, Error> {
    let measures = [
        metrics.width,
        metrics.point_size,
        metrics.cell_padding,
        metrics.point_length,
    ];
    let mut measures = measures.into_iter().chain(
        cells
            .iter()
            .flat_map(|cell| [cell.text, cell.word, cell.piece]),
    );
    let is_valid = |measure: f32| measure.is_finite() && measure >= 0.0;
    if !measures.all(is_valid) || metrics.point_length == 0.0 {
        return Err(Error::InvalidMeasure);
    }
    if cells.iter().any(|cell| cell.column >= columns) {
        return Err(Error::InvalidColumn);
    }
    let mut table = Table::new(columns, metrics);
    table.add_all(cells);
    if table.scrolls() {
        let mut scrolling = Table {
            always_scrolls: true,
            ..Table::new(columns, metrics)
        };
        scrolling.add_all(cells);
        for (column, earlier) in scrolling.columns.iter_mut().zip(&table.columns) {
            column.word = column.word.max(earlier.word);
        }
        table = scrolling;
    }
    Ok(table.widths().into_iter().map(narrow).collect())
}

/// Where the lines of a cell lie in the column of the cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CellAlignment {
    /// At the side where the table starts, which is the left one unless the table runs from right to
    /// left.
    #[default]
    Start,
    /// At the left side.
    Left,
    /// In the middle.
    Center,
    /// At the right side.
    Right,
}

/// The words of a cell that its column should be wide enough for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MeasuredWords {
    /// The first word, as in a cell below the header row. The text before it on its line counts
    /// with it.
    First,
    /// Every word, as in a cell of the header row.
    Every,
}

impl MeasuredWords {
    /// Finds these words in a text, in UTF-16 code units and in reading order.
    ///
    /// `analysis` is that of `text`, as [`word_ranges`] takes it.
    #[must_use]
    pub fn ranges(self, text: &str, analysis: &Analysis) -> Vec<Range<u32>> {
        let mut position = 0;
        let mut utf16_position = 0;
        let mut utf16_offset = |offset: usize| {
            let passed = text.get(position..offset).unwrap_or_default();
            let units = passed.encode_utf16().count();
            position = offset;
            utf16_position += u32::try_from(units).unwrap_or(u32::MAX);
            utf16_position
        };
        let count = match self {
            Self::First => 1,
            Self::Every => usize::MAX,
        };
        word_ranges(text, analysis)
            .take(count)
            .map(|word| utf16_offset(word.start)..utf16_offset(word.end))
            .collect()
    }
}

/// Finds the words that a column should be wide enough for, as byte ranges in reading order.
///
/// `analysis` is that of `text`, as an [`Analyzer`](crate::analysis::Analyzer) gives it or the
/// [`Typesetter`](crate::typesetter::Typesetter::analysis) that laid the text out last. The words
/// of a text that it does not belong to can lie anywhere.
///
/// A line can end between two of these words. White space and invisible characters at the end of a
/// word do not belong to it, while a no-break space before a word does, because a line keeps it. No
/// word splits a grapheme cluster. An address such as `https://example.com/docs` is several words,
/// since a line can end after a slash. A formula that the typesetter typesets is one cluster, so a
/// letter or a bracket beside it belongs to the same word.
///
/// Two kinds of text differ from the opportunities. A soft hyphen does not end a word, although a
/// line can end there, because such a line shows a hyphen that the width of the text before it
/// leaves out. The scripts whose words only a dictionary finds, such as Thai, count as if a line
/// could end between any two of their grapheme clusters, because the analysis finds no opportunity
/// inside a whole phrase without a dictionary, although a platform's own layout does.
///
/// # Examples
///
/// ```
/// use rork_markdown_layout::analysis::{Analysis, Analyzer};
/// use rork_markdown_layout::table::word_ranges;
///
/// let text = "Hello, world";
/// let mut analysis = Analysis::new();
/// Analyzer::new().analyze(text, None, &mut analysis)?;
/// assert!(word_ranges(text, &analysis).eq([0..6, 7..12]));
/// # Ok::<(), rork_markdown_layout::analysis::Error>(())
/// ```
pub fn word_ranges<'a>(
    text: &'a str,
    analysis: &'a Analysis,
) -> impl Iterator<Item = Range<usize>> + 'a {
    let opportunities = analysis.break_opportunities().iter();
    let mut opportunities = opportunities
        .map(|opportunity| index(opportunity.offset))
        .peekable();
    let classes = CodePointMapData::<LineBreak>::new();
    let is_boundary = |offset: usize| {
        u32::try_from(offset).is_ok_and(|offset| analysis.is_grapheme_boundary(offset))
    };
    let mut word = 0..0;
    let mut start = 0;
    let mut previous = None;
    iter::from_fn(move || {
        while start < text.len() {
            let rest = &text[start..];
            let class = rest.chars().next().map(|first| classes.get(first));
            while opportunities.next_if(|&offset| offset < start).is_some() {}
            let can_end_line = opportunities.next_if_eq(&start).is_some()
                && !text[..start].ends_with('\u{AD}')
                || previous == Some(LineBreak::ComplexContext) && class == previous;
            if can_end_line {
                let ended = mem::replace(&mut word, start..start);
                if !ended.is_empty() {
                    return Some(ended);
                }
            }
            let length = rest
                .char_indices()
                .map(|(offset, _)| offset)
                .skip(1)
                .find(|&offset| is_boundary(start + offset))
                .unwrap_or(rest.len());
            if !rest[..length].chars().all(is_tab_whitespace) {
                word.end = start + length;
            }
            previous = class;
            start += length;
        }
        let last = mem::replace(&mut word, start..start);
        (!last.is_empty()).then_some(last)
    })
}

/// Returns an offset as an index.
fn index(offset: u32) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

/// Rounds a width in single precision up to a whole number of steps.
///
/// Dividing by a step such as 22.4 can give slightly more than a whole number for a width that is
/// one. The result is never less than the width, so that text of this width does not wrap.
fn stepped(width: f64, step: f64) -> f64 {
    let steps = width / step;
    let below = steps.floor() * step;
    if f64::from(narrow(below)) >= width {
        below.max(width)
    } else {
        steps.ceil() * step
    }
}

/// What the cells of one column need so far.
#[derive(Clone, Copy, Debug, Default)]
struct Column {
    /// The width of the widest cell on lines that do not wrap.
    widest: f64,
    /// The width of the widest cell in whole steps, which is the most that the column takes.
    text: f64,
    /// The width of the widest word that counts.
    word: f64,
    /// The width of the widest piece of a formula, which the column always has room for.
    piece: f64,
    /// Whether a cell is known to need more lines than its text has on its own.
    wraps: bool,
}

/// The columns of a table while its cells arrive in reading order.
///
/// The sums need double precision. In single precision, the widths of a table that fits exactly can
/// add up to more than the room.
struct Table {
    columns: Vec<Column>,
    /// The width that the text of all columns can take together before the table scrolls, which is
    /// negative when the padding alone takes more than the width.
    room: f64,
    /// The least width of a column that wraps, unless a word needs more.
    least: f64,
    /// The most that a column's least width can be unless a piece of a formula needs more, so that
    /// one column of text always fits the document.
    most: f64,
    /// The most that a column of a table that scrolls takes for its text, unless a word needs more.
    scrolling: f64,
    /// The least widths of all columns together, which never shrink. Once they fill the room, the
    /// width of a column that wraps depends on no other column, so nothing has to add up all the
    /// columns for each cell that follows.
    least_total: f64,
    /// The widths of the widest cells of all columns together. No cell wraps while they fit the
    /// room.
    widest_total: f64,
    /// The widths of the text of all columns together, in whole steps.
    text_total: f64,
    /// The step that the widths of the columns grow in.
    step: f64,
    /// Whether the columns take the widths of a table that scrolls from the first cell on, even
    /// while the cells still fit.
    always_scrolls: bool,
}

impl Table {
    fn new(columns: usize, metrics: &TableMetrics) -> Self {
        let width = f64::from(metrics.width);
        let cell_padding = f64::from(metrics.cell_padding);
        let point_size = f64::from(metrics.point_size);
        let padding: f64 = std::iter::repeat_n(cell_padding, columns).sum();
        let most = (width - cell_padding).max(0.0);
        let half = width / 2.0 - cell_padding;
        let least = if half >= LEAST_EMS_OF_HALF * point_size {
            half.min(LEAST_EMS * point_size)
        } else {
            LEAST_EMS * point_size
        };
        Self {
            columns: vec![Column::default(); columns],
            room: width - padding,
            least,
            most,
            scrolling: (SCROLLING_EMS * point_size)
                .min(most - NEXT_COLUMN_EMS * point_size)
                .max(least)
                .min(most),
            least_total: 0.0,
            widest_total: 0.0,
            text_total: 0.0,
            step: STEP * decimal(metrics.point_length),
            always_scrolls: false,
        }
    }

    /// Takes in all cells of the table in reading order, with the header row first.
    fn add_all(&mut self, cells: &[CellWidths]) {
        for (index, cell) in cells.iter().enumerate() {
            self.add(*cell, index < self.columns.len());
        }
    }

    /// Takes in the next cell. Its word counts in the header row, and in any other row while no
    /// cell of its column wraps.
    ///
    /// Whether one wraps matters only for a word that is wider than the column has to be already.
    /// Later cells undo it only with a piece of a formula that is at least as wide as the widest
    /// cell.
    fn add(&mut self, cell: CellWidths, is_header: bool) {
        let (text, word) = (f64::from(cell.text), f64::from(cell.word));
        let piece = f64::from(cell.piece);
        let old = self.columns[cell.column];
        let mut new = old;
        if word > old.word.max(old.piece).max(self.least) {
            new.wraps = old.wraps || !is_header && self.wraps(old);
            if !new.wraps {
                new.word = word;
            }
        }
        new.wraps &= piece < old.widest;
        new.piece = old.piece.max(piece);
        new.widest = old.widest.max(text).max(word).max(piece);
        new.text = stepped(new.widest, self.step);
        self.least_total += self.least_width(new) - self.least_width(old);
        self.widest_total += new.widest - old.widest;
        self.text_total += new.text - old.text;
        self.columns[cell.column] = new;
    }

    /// Returns whether the table is wider than the document even with the least widths.
    fn scrolls(&self) -> bool {
        self.always_scrolls || self.least_total > self.room
    }

    /// Returns whether a cell of a column needs more lines than its text has on its own.
    fn wraps(&self, column: Column) -> bool {
        if self.scrolls() {
            return self.width(column, self.scrolling) < column.widest;
        }
        self.widest_total > self.room
            && self.least_width(column) < column.widest
            && (self.least_total >= self.room || !self.fits(column.widest))
    }

    /// Returns the least width of a column, which leaves out the rest of its text's last step, so
    /// that a table never scrolls only because its columns take whole steps.
    fn least_width(&self, column: Column) -> f64 {
        let least = column.word.max(self.least);
        column.widest.min(least).min(self.most).max(column.piece)
    }

    /// Returns the width of a column when the columns that wrap get `share` points each.
    fn width(&self, column: Column, share: f64) -> f64 {
        column.text.min(self.least_width(column).max(share))
    }

    /// Returns whether the table fits the document when the columns that wrap get `share` points
    /// each.
    fn fits(&self, share: f64) -> bool {
        self.total(share) <= self.room
    }

    fn total(&self, share: f64) -> f64 {
        let widths = self.columns.iter().map(|column| self.width(*column, share));
        widths.sum()
    }

    /// Returns the widths of the columns.
    ///
    /// When no cell wraps but the whole steps do not fit, every column gets the same part of its
    /// last step.
    fn widths(&self) -> Vec<f64> {
        if self.widest_total <= self.room {
            let part = if self.text_total <= self.room {
                1.0
            } else {
                (self.room - self.widest_total) / (self.text_total - self.widest_total)
            };
            let columns = self.columns.iter();
            return columns
                .map(|column| column.widest + (column.text - column.widest) * part)
                .collect();
        }
        let share = self.share();
        let widths = self.columns.iter().map(|column| self.width(*column, share));
        widths.collect()
    }

    /// Finds the most that each column that wraps can take while the table fits the document, or
    /// the limit of a table that scrolls.
    ///
    /// The table's width grows with the share along straight lines that meet where a column
    /// leaves its least width or reaches the width of its text, so the share lies on the line
    /// that starts at the last such point where the table still fits.
    fn share(&self) -> f64 {
        if self.scrolls() {
            return self.scrolling;
        }
        let columns = self.columns.iter();
        let mut turns: Vec<f64> = columns
            .flat_map(|column| [self.least_width(*column), column.text])
            .collect();
        turns.sort_by(f64::total_cmp);
        let fitting = turns.partition_point(|&turn| self.fits(turn));
        let start = turns[..fitting].last().copied().unwrap_or(0.0);
        let growing = self
            .columns
            .iter()
            .filter(|column| self.least_width(**column) <= start && start < column.text);
        let count: f64 = growing.map(|_| 1.0).sum();
        if count == 0.0 {
            return start;
        }
        start + (self.room - self.total(start)) / count
    }
}
