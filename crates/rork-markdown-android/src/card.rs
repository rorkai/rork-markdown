//! The cards on which tables and wide formulas scroll sideways.

use std::ops::Range;

use crate::document::count;
use crate::drawing::{Frame, whole};
use crate::formula::FormulaPart;

/// What a card shows, which names it for as long as the document has it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CardId {
    /// The id of the block.
    pub block: u64,
    /// The part of a formula in the block, or `None` for the table that the block is.
    pub formula: Option<FormulaPart>,
}

impl CardId {
    /// Returns the card that Kotlin names with the numbers that [`Card::write`] gave it.
    ///
    /// No card has the block -1.
    pub fn new(block: i64, formula: i32, part: i32) -> Self {
        let formula = u32::try_from(formula).ok();
        Self {
            block: block.cast_unsigned(),
            formula: formula.map(|formula| FormulaPart {
                formula,
                offset: part.cast_unsigned(),
            }),
        }
    }
}

/// A part of the document in which something wider can scroll sideways.
pub struct Card {
    pub id: CardId,
    /// Where the card lies in the document, with its border and with the row above some code.
    pub outside: Frame,
    /// The part of the card in which the content scrolls.
    pub frame: Frame,
    /// The radius of the lower corners of that part.
    pub radius: f64,
    /// The radius of its upper corners, which is 0 below a row above some code.
    pub top_radius: f64,
    /// How far the content can move to the left, where a negative distance moves it to the right.
    ///
    /// At 0 its start shows, which is the right end of a right-to-left table.
    pub offsets: Range<f64>,
    /// Whether some lines of the content have no layout yet, which can be longer than the others.
    pub lacks_lines: bool,
    /// The columns of a table that scrolls, as [`adjusted_offset`](crate::table::adjusted_offset)
    /// reads them, or nothing.
    pub columns: Vec<u8>,
}

impl Card {
    /// Adds the card as [`Document::places`](crate::document::Document::places) describes it.
    pub fn write(&self, bytes: &mut Vec<u8>) {
        let Frame {
            left,
            top,
            right,
            bottom,
        } = self.frame;
        let Range { start, end } = self.offsets;
        let (formula, offset) = self.id.formula.map_or((-1, 0), |part| {
            (part.formula.cast_signed(), part.offset.cast_signed())
        });
        bytes.extend(self.id.block.to_be_bytes());
        for number in [formula, offset] {
            bytes.extend(number.to_be_bytes());
        }
        let radii = [self.radius, self.top_radius];
        for distance in [left, top, right, bottom].into_iter().chain(radii) {
            bytes.extend(whole(distance).to_be_bytes());
        }
        let size = count(self.columns.len());
        for number in [whole(start), whole(end), self.lacks_lines.into(), size] {
            bytes.extend(number.to_be_bytes());
        }
        bytes.extend(&self.columns);
    }
}
