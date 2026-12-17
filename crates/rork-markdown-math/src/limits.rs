//! The bounds on the work of one formula, and the error that a formula past one of them returns.

use std::error::Error;
use std::fmt;

/// The most UTF-16 code units that a formula's source may hold.
pub(crate) const SOURCE: usize = 8_192;
/// The deepest that groups, scripts, fractions and environments may nest.
pub(crate) const NESTING: usize = 32;
/// The most rows that one alignment may hold.
pub(crate) const ROWS: usize = 1_024;
/// The most columns that one row of an alignment may hold.
pub(crate) const COLUMNS: usize = 256;
/// The most cells that all the alignments of one formula may hold together.
pub(crate) const CELLS: usize = 65_536;
/// The most bytes of MathML that one formula may write.
pub(crate) const MATHML_BYTES: usize = 1 << 20;

/// A bound on the work of one formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Limit {
    /// The source holds more than 8,192 UTF-16 code units.
    Source,
    /// Groups, scripts, fractions and environments nest more than 32 deep.
    Nesting,
    /// An alignment holds more than 1,024 rows.
    Rows,
    /// A row of an alignment holds more than 256 cells.
    Columns,
    /// The alignments of the formula hold more than 65,536 cells together.
    Cells,
    /// The MathML of the formula would take more than 1 MiB.
    MathMlBytes,
}

/// The error of a formula that goes past one of the bounds on its work.
///
/// Such a formula lays out its rendered text as ordinary text, so its TeX shows without its
/// delimiters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LimitError {
    limit: Limit,
}

impl LimitError {
    pub(crate) fn new(limit: Limit) -> Self {
        Self { limit }
    }

    /// Returns the bound that the formula went past.
    #[must_use]
    pub fn limit(&self) -> Limit {
        self.limit
    }
}

impl fmt::Display for LimitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self.limit {
            Limit::Source => "the formula's source holds more than 8,192 UTF-16 code units",
            Limit::Nesting => {
                "the formula's groups, scripts, fractions and environments nest more than 32 deep"
            }
            Limit::Rows => "an alignment in the formula holds more than 1,024 rows",
            Limit::Columns => "a row of an alignment in the formula holds more than 256 cells",
            Limit::Cells => "the formula's alignments hold more than 65,536 cells together",
            Limit::MathMlBytes => "the formula's MathML would take more than 1 MiB",
        })
    }
}

impl Error for LimitError {}
