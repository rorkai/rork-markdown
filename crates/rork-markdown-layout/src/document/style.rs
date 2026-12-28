//! The distances of a style that place blocks and estimate their heights.

use rork_markdown_core::{RecordKind, TextMetrics};

use super::elements::Elements;
use crate::style::Padding;

/// The distances of a style that place the blocks of a document and estimate their heights, in
/// points or in another unit of the host.
///
/// The host makes one from each style that it shows. A block keeps the style of its fragments until
/// they are laid out in the next one.
#[derive(Clone, Debug, PartialEq)]
pub struct DocumentStyle {
    /// The body text, with the space between two blocks.
    pub body: TextMetrics,
    /// The rows of a table, with the space above and below the text of a cell as the space of a
    /// paragraph.
    pub table: TextMetrics,
    /// The rows of a table inside a quote, whose text can take the font of the quote.
    pub quoted_table: TextMetrics,
    /// The space between the left edge of a cell of a table and its text.
    pub cell_left_padding: f64,
    /// The space between the text of a cell of a table and its right edge.
    pub cell_right_padding: f64,
    /// The lines of a code block, which have no space between them.
    pub code: TextMetrics,
    /// The height that an image can have without making a line of letters higher.
    pub letter_height: f64,
    /// The height of a thematic break.
    pub thematic_break_height: f64,
    /// The host's number of the text size that the reader chose, which the sizes of images can
    /// depend on.
    pub text_size: u32,
    /// The space below each kind of block.
    pub spacing: BlockValues<f64>,
    /// The padding of each kind of block.
    pub padding: BlockValues<Padding>,
    /// Whether each kind of block has a background behind its text and its padding.
    ///
    /// The background of a code block is its card, which every code block has.
    pub has_background: BlockValues<bool>,
    /// The distance from the top of the card of a code block to the baseline of the name of its
    /// language, or `None` for a card without a header.
    pub code_header_baseline: Option<f64>,
    /// The most that drawing can move the ink of a line down to put the line on a whole pixel.
    ///
    /// The height of a pixel is always enough, which is half a point at 2 pixels per point.
    pub drawing_shift: f64,
    /// The length of a point in the units of the other lengths, which is 1 when they count points.
    pub point_length: f64,
}

/// A value for each kind of block.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BlockValues<T> {
    /// The values of the headings of levels 1 to 6.
    pub headings: [T; 6],
    /// The value of code blocks.
    pub code: T,
    /// The value of display formulas.
    pub math: T,
    /// The value of tables.
    pub table: T,
    /// The value of thematic breaks.
    pub thematic_break: T,
    /// The value of every other block.
    pub other: T,
}

impl<T: Copy> BlockValues<T> {
    /// Returns the value for the block that some elements belong to.
    pub(super) fn of(&self, elements: &Elements) -> T {
        match elements.kind() {
            Some(RecordKind::Heading) => {
                self.headings[(elements.heading_level().clamp(1, 6) - 1) as usize]
            }
            Some(RecordKind::Code) => self.code,
            Some(RecordKind::Math) => self.math,
            Some(RecordKind::Table) => self.table,
            Some(RecordKind::ThematicBreak) => self.thematic_break,
            _ => self.other,
        }
    }
}
