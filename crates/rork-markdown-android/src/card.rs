//! The cards on which tables and wide formulas scroll sideways.

use std::ops::Range;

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

/// A part of the document in which something wider can scroll sideways.
pub struct Card {
    pub id: CardId,
    /// Where the card lies in the document, without its border.
    pub frame: Frame,
    /// The radius of its corners.
    pub radius: f64,
    /// How far the content can move to the left, where a negative distance moves it to the right.
    ///
    /// At 0 its start shows, which is the right end of a right-to-left table.
    pub offsets: Range<f64>,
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
        for distance in [left, top, right, bottom, self.radius, start, end] {
            bytes.extend(whole(distance).to_be_bytes());
        }
    }
}
