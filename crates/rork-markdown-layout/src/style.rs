//! The style of a document, as far as the text of its elements depends on it.
//!
//! The host names each font and each color of a [`LayoutStyle`] by a number of its own, so one
//! style serves every font state, and a color can change with the color scheme without another
//! layout.

use crate::shape::FontInstance;
use crate::typesetter::{ParagraphStyle, font_line_metrics};

/// The fonts, colors and distances that the text of an element takes.
///
/// Lengths are in points, or in another unit when [`point_length`](Self::point_length) is not 1. A
/// host that places text in pixels passes every length and font size in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayoutStyle {
    /// The text outside of blocks with a style of their own.
    pub body: TextStyle,
    /// The headings of levels 1 to 6.
    pub headings: [TextStyle; 6],
    /// The text of code blocks, and of display formulas that show their source.
    pub code: TextStyle,
    /// The line that holds a thematic break of its own.
    pub thematic_break: TextStyle,
    /// The text in the rows of tables below the header row.
    pub table: TextStyle,
    /// The text in the header rows of tables.
    pub table_header: TextStyle,
    /// Whether header rows take the bold face of their font.
    pub is_table_header_bold: bool,
    /// The style of code spans.
    pub code_span: CodeSpanStyle,
    /// The style of links.
    pub link: LinkStyle,
    /// The style of quotes.
    pub quote: QuoteStyle,
    /// The styles of lists without numbers at levels 1 to 10, the last of which deeper ones have.
    pub bulleted_lists: [ListStyle; LIST_LEVELS],
    /// The styles of ordered lists at levels 1 to 10, the last of which deeper ones have.
    pub ordered_lists: [ListStyle; LIST_LEVELS],
    /// The host's number of the color of the characters that stand for bullets, which draw nothing
    /// because the host draws each bullet as a shape.
    pub hidden_color: u32,
    /// The color of inline formulas, or `None` for that of the text around them.
    pub inline_formula_color: Option<u32>,
    /// The host's number of the font of the text that display formulas are as large as, or `None`
    /// for that of the text around them.
    pub formula_font: Option<u32>,
    /// The color of display formulas, or `None` for that of the text around them.
    pub formula_color: Option<u32>,
    /// The space around headings of levels 1 to 6.
    pub heading_padding: [Padding; 6],
    /// The space around code blocks.
    pub code_padding: Padding,
    /// The width that the lines of code blocks break to fit, or `None` for that of the block.
    pub code_line_width: Option<f64>,
    /// The space around display formulas.
    pub formula_padding: Padding,
    /// The space around thematic breaks.
    pub thematic_break_padding: Padding,
    /// The distance between the tab stops of code blocks.
    pub code_tab_interval: f64,
    /// The distance between the tab stops of other text.
    pub tab_interval: f64,
    /// The height of the rule that a thematic break draws.
    pub thematic_break_height: f64,
    /// The length of a point in the units of the other lengths, which is 1 when they count points.
    ///
    /// It scales the lengths that no value of the style sets, such as a `\hspace` of 10 points in
    /// a formula.
    pub point_length: f64,
}

/// The font, the color and the line height of some text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextStyle {
    /// The host's number of the font.
    pub font: u32,
    /// The point size of the font.
    pub point_size: f64,
    /// The height of a lowercase x in the font.
    pub x_height: f64,
    /// The host's number of the color.
    pub color: u32,
    /// The distance between lines.
    pub line_height: LineHeight,
}

/// The number of levels of lists that have a style of their own.
pub const LIST_LEVELS: usize = 10;

/// The style of the lists of one kind at one level.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ListStyle {
    /// The least distance that a list moves its text from the text around it, or `None` for the
    /// room of any number with two digits.
    ///
    /// An item moves its text further when its marker and `marker_spacing` need the room. The
    /// numbers of an ordered list always need the room of the widest one with two digits, or with
    /// as many digits as the last one has.
    pub indent: Option<f64>,
    /// The space between a marker and the text of its item, which is at least 1 so that the tab after
    /// the marker ends at the text.
    pub marker_spacing: f64,
    /// The space between the items of a loose list and between the blocks of its items.
    pub paragraph_spacing: f64,
    /// The host's number of the color of numbers.
    pub number_color: u32,
    /// The width of a disc, or `None` for the size and the place of the font's own bullet.
    pub bullet_size: Option<f64>,
    /// The width and the height of the box of a task.
    pub task_box_size: f64,
}

/// The style of quotes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct QuoteStyle {
    /// The text in quotes, in which a heading keeps its own font.
    pub text: TextStyle,
    /// How far a quote moves its text.
    pub indent: f64,
    /// The space between two blocks in a quote.
    pub paragraph_spacing: f64,
    /// The width of the rule beside a quote, or 0 without one.
    pub rule_width: f64,
}

/// What a code span changes about the text around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CodeSpanStyle {
    /// The host's number of the font, or `None` for that of the text around the span.
    pub font: Option<u32>,
    /// The host's number of the color, or `None` for that of the text around the span.
    pub color: Option<u32>,
    /// The host's number of the color behind the span, or `None` without one.
    pub background: Option<u32>,
}

/// What a link changes about the text around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkStyle {
    /// The host's number of the color, or `None` for that of the text around the link.
    pub color: Option<u32>,
    /// Whether links are underlined.
    pub is_underlined: bool,
}

/// The face of a font that strong or emphasized text or the marker of a list item takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FontTraits {
    /// Whether the face is bold.
    pub is_bold: bool,
    /// Whether the face is italic.
    pub is_italic: bool,
    /// Whether the digits of the face all have one width, as those of the numbers of lists do.
    pub has_monospaced_digits: bool,
}

/// The distance in points between the baselines of consecutive lines that a style asks for.
///
/// A line is never shorter than the height that its font asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LineHeight {
    /// The height that the font asks for.
    #[default]
    Natural,
    /// A distance that stays the same at each point size.
    Exact(f64),
    /// The font's point size times a factor.
    Multiple(f64),
    /// The font's point size and a distance on top of it.
    Leading(f64),
}

/// The space in points between the edges of a block and its text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Padding {
    /// The space above the text.
    pub top: f64,
    /// The space to the left of the text.
    pub left: f64,
    /// The space below the text.
    pub bottom: f64,
    /// The space to the right of the text.
    pub right: f64,
}

/// A font of a style in a font state, with the height that its lines ask for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StyleFont {
    index: u16,
    ascent: f64,
    descent: f64,
    leading: f64,
}

impl StyleFont {
    /// Reads the metrics of the font that a state holds at an index.
    #[must_use]
    pub fn new(index: u16, instance: &FontInstance) -> Self {
        let (ascent, descent, leading) = font_line_metrics(instance, false);
        Self::with_metrics(index, ascent, descent, leading)
    }

    /// Makes the font that a state holds at an index from metrics that the host knows.
    ///
    /// The ascent and the descent are the distances from the baseline to the top and the bottom of
    /// a line, and the leading is the space that the font asks for below it. A line reaches at least
    /// to its baseline from both sides, so an ascent or a descent below 0 counts as 0.
    #[must_use]
    pub const fn with_metrics(index: u16, ascent: f64, descent: f64, leading: f64) -> Self {
        Self {
            index,
            ascent: ascent.max(0.0),
            descent: descent.max(0.0),
            leading: (leading + descent.min(0.0)).max(0.0),
        }
    }

    /// Returns the index of the font in the state.
    #[must_use]
    pub const fn index(&self) -> u16 {
        self.index
    }

    /// Returns the distance from the baseline up to the top of a line, at least 0.
    #[must_use]
    pub const fn ascent(&self) -> f64 {
        self.ascent
    }

    /// Returns the distance from the baseline down to the bottom of a line, at least 0.
    #[must_use]
    pub const fn descent(&self) -> f64 {
        self.descent
    }

    /// Returns the space that the font asks for below a line, at least 0.
    #[must_use]
    pub const fn leading(&self) -> f64 {
        self.leading
    }
}

impl LayoutStyle {
    /// Returns the style of a list at a level, which is 1 for a list in no other list.
    pub(crate) fn list(&self, level: u32, is_ordered: bool) -> &ListStyle {
        let lists = if is_ordered {
            &self.ordered_lists
        } else {
            &self.bulleted_lists
        };
        &lists[(level.max(1) as usize).min(LIST_LEVELS) - 1]
    }
}

impl TextStyle {
    /// Sets the line height of a paragraph style, so that consecutive baselines are as far apart as
    /// the text asks, with half of the added space above the glyphs and half below.
    ///
    /// The font asks for its ascent, its descent and its leading. The minimum line height keeps a
    /// line that tall that a fallback font draws alone.
    pub(crate) fn set_line_height(&self, font: &StyleFont, style: &mut ParagraphStyle<'_>) {
        let height = font.ascent + font.descent;
        let natural = height + font.leading;
        let extra = self.line_distance(natural) - natural;
        style.minimum_line_height = height + extra / 2.0;
        style.line_spacing = extra / 2.0;
    }

    /// Returns the distance between consecutive baselines of a font that asks for `natural`.
    fn line_distance(&self, natural: f64) -> f64 {
        let requested = match self.line_height {
            LineHeight::Natural => return natural,
            LineHeight::Exact(points) => points,
            LineHeight::Multiple(factor) => self.point_size * factor,
            LineHeight::Leading(increase) => self.point_size + increase,
        };
        natural.max(requested)
    }
}
