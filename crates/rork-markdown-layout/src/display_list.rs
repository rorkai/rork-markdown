//! The display list format that `docs/DisplayList.md` specifies.
//!
//! A paragraph's display list is a sequence of line groups, and each line group is one byte
//! buffer. [`LineGroup`] reads a buffer in place after it checks every rule of the format, and
//! [`LineGroupContents`] holds the same data as values and writes it as a buffer.
//!
//! Positions are distances from the paragraph's top left corner, with y growing down, in the unit
//! that the host lays out in. Text ranges count UTF-16 code units of the paragraph's rendered text
//! from the start of the paragraph.

mod read;
mod write;

pub use read::{Error, LineGroup};

/// The bytes that start every line group.
pub const MAGIC: [u8; 4] = *b"RMDL";

/// The major version that this crate reads and writes.
pub const MAJOR_VERSION: u16 = 1;

/// The minor version that this crate writes.
pub const MINOR_VERSION: u16 = 0;

/// The length of the header that this crate writes, in bytes.
pub const HEADER_LENGTH: usize = 56;

/// The length of a line's entry, in bytes.
pub const LINE_LENGTH: usize = 64;

/// The length of a run's entry, in bytes.
pub const RUN_LENGTH: usize = 32;

/// The length of a glyph's entry, in bytes.
pub const GLYPH_LENGTH: usize = 8;

/// The length of a vertical offset, in bytes.
pub const VERTICAL_OFFSET_LENGTH: usize = 4;

/// The length of a rectangle's entry, in bytes.
pub const RECTANGLE_LENGTH: usize = 20;

/// The length of a stroke's entry, in bytes.
pub const STROKE_LENGTH: usize = 24;

/// The length of an inline box's entry, in bytes.
pub const INLINE_BOX_LENGTH: usize = 64;

/// The most lines that a line group holds.
pub const MAX_LINES: usize = 32;

/// The most glyphs that a line group holds.
pub const MAX_GLYPHS: usize = 4096;

/// The highest bidi level that a run can resolve to.
///
/// Explicit embeddings in UAX #9 reach at most level 125, and rule I2 can raise a resolved level
/// one above that.
pub const MAX_BIDI_LEVEL: u8 = 126;

/// The direction of a paragraph, which its first strong character sets, except in code, which
/// stays left to right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WritingDirection {
    /// Left to right, as in Latin text.
    #[default]
    LeftToRight,
    /// Right to left, as in Arabic and Hebrew text.
    RightToLeft,
}

/// One line of a paragraph.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Line {
    /// The top of the line box.
    pub top: f32,
    /// The height of the line box, at least 0.
    pub height: f32,
    /// The baseline, on which the glyphs of the line's runs sit.
    pub baseline: f32,
    /// The top of what the line's glyphs and its inline boxes cover, which can lie above the line
    /// box.
    pub ink_top: f32,
    /// The bottom of what the line's glyphs and its inline boxes cover, which can lie below the
    /// line box, and at or below the ink's top.
    pub ink_bottom: f32,
    /// The top of the ink that the lines around stay clear of, which lies at or below the ink's
    /// top.
    ///
    /// Fonts draw some characters past the line box to join the lines around them, such as U+2502,
    /// the vertical line that boxes in a terminal are made of. What those draw past the box does
    /// not count here.
    pub clear_ink_top: f32,
    /// The bottom of the ink that the lines around stay clear of, which lies at or above the ink's
    /// bottom. In a line without such ink, both edges lie at the ink's top.
    pub clear_ink_bottom: f32,
    /// The left edge of the line's content, leaving out whitespace at the line's logical end and
    /// holding every inline box that does not scroll.
    pub left: f32,
    /// The right edge of the line's content, leaving out whitespace at the line's logical end and
    /// holding every inline box that does not scroll.
    pub right: f32,
    /// The start of the line's text range.
    pub text_start: u32,
    /// The length of the line's text range, in UTF-16 code units.
    pub text_length: u32,
    /// The index of the line's first run in the line group.
    pub first_run: u32,
    /// The number of the line's runs, which follow one another in visual order, apart from the
    /// runs inside a formula inline box.
    pub run_count: u32,
    /// The index of the line's first inline box in the line group.
    pub first_inline_box: u32,
    /// The number of the line's inline boxes, which follow one another in visual order.
    pub inline_box_count: u32,
    /// The paragraph's direction.
    pub direction: WritingDirection,
}

/// A run of glyphs that share a font instance, a text style and a bidi level.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Run {
    /// The index of the font instance in the shared font state.
    pub font: u16,
    /// The index of the text style in the theme.
    pub style: u16,
    /// The bidi level, at most [`MAX_BIDI_LEVEL`], which is even for left to right and odd for
    /// right to left.
    pub bidi_level: u8,
    /// Whether the run has a vertical offset for each of its glyphs.
    pub has_vertical_offsets: bool,
    /// Whether the glyphs are color glyphs, which a renderer draws in their own colors.
    ///
    /// A glyph is a color glyph when the font has an image for it in its `sbix` or `CBDT` table,
    /// color layers for it in its `COLR` table, or a document for it in its `SVG ` table. A `COLR`
    /// layer that asks for the foreground color takes the color of the run's text style, and so
    /// does `currentColor` in an `SVG ` document that sets no `color` of its own. Color belongs to
    /// each glyph rather than to the font, because a color font such as Apple Color Emoji also
    /// holds outline glyphs, so a run holds only color glyphs or only outline glyphs.
    pub has_color_glyphs: bool,
    /// Whether the run's text hangs past the end of its line, as the spaces at the end of a line
    /// that wraps do, so that the line's content edges leave the run out.
    pub hangs: bool,
    /// The start of the run's text range.
    pub text_start: u32,
    /// The length of the run's text range, in UTF-16 code units, at least 1.
    pub text_length: u16,
    /// The x of the run's left edge.
    pub x: f32,
    /// The run's advance, its width from its left edge to its right edge.
    pub advance: f32,
    /// The index of the run's first glyph in the line group.
    pub first_glyph: u32,
    /// The number of the run's glyphs, at least 1, which follow one another in visual order unless
    /// the run lies inside a formula inline box.
    pub glyph_count: u32,
    /// The index of the run's first vertical offset, or 0 when the run has none.
    pub first_vertical_offset: u32,
}

/// One glyph of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glyph {
    /// The glyph id in the run's font.
    pub id: u16,
    /// The start of the glyph's cluster, counted from the start of the run's text range.
    pub cluster: u16,
    /// The x of the glyph's origin from the run's left edge.
    pub x: f32,
}

/// What a rectangle draws.
///
/// It converts from and to the byte that names it in the format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RectangleKind {
    /// A background, which draws before the glyphs, such as the background of inline code.
    Background,
    /// An underline, which draws after the glyphs and breaks around their ink.
    Underline,
    /// A strikethrough, which draws after the glyphs.
    Strikethrough,
    /// A rule, which draws after the glyphs, such as the rule beside a quote or a fraction bar.
    Rule,
    /// The box of an unchecked task list item, which a renderer draws in the platform's style for
    /// one and not in the rectangle's color role.
    UncheckedTaskBox,
    /// The box of a checked task list item, which a renderer draws in the platform's style for one
    /// and not in the rectangle's color role.
    CheckedTaskBox,
    /// A kind that a newer minor version defines, which a renderer skips.
    ///
    /// Reading never gives a byte from 1 to 6 here, because those name the kinds above.
    Other(u8),
}

impl From<u8> for RectangleKind {
    fn from(byte: u8) -> Self {
        match byte {
            1 => Self::Background,
            2 => Self::Underline,
            3 => Self::Strikethrough,
            4 => Self::Rule,
            5 => Self::UncheckedTaskBox,
            6 => Self::CheckedTaskBox,
            other => Self::Other(other),
        }
    }
}

impl From<RectangleKind> for u8 {
    fn from(kind: RectangleKind) -> Self {
        match kind {
            RectangleKind::Background => 1,
            RectangleKind::Underline => 2,
            RectangleKind::Strikethrough => 3,
            RectangleKind::Rule => 4,
            RectangleKind::UncheckedTaskBox => 5,
            RectangleKind::CheckedTaskBox => 6,
            RectangleKind::Other(byte) => byte,
        }
    }
}

/// A decoration that a renderer draws as a filled rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rectangle {
    /// What the rectangle draws.
    pub kind: RectangleKind,
    /// The index of the color role in the theme.
    pub color: u16,
    /// The x of the left edge.
    pub x: f32,
    /// The y of the top edge.
    pub y: f32,
    /// The width, at least 0.
    pub width: f32,
    /// The height, at least 0.
    pub height: f32,
}

/// A straight line that a rectangle cannot draw, such as the diagonal line that cancels a term in
/// a formula.
///
/// The line is centered on the segment between its end points and ends square at each of them.
/// A renderer draws strokes after every rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stroke {
    /// The index of the color role in the theme.
    pub color: u16,
    /// The x of the start.
    pub start_x: f32,
    /// The y of the start.
    pub start_y: f32,
    /// The x of the end.
    pub end_x: f32,
    /// The y of the end.
    pub end_y: f32,
    /// The thickness, at least 0.
    pub thickness: f32,
}

/// An attachment, or the part of a formula that lies on one line, between two places where the line
/// may break.
///
/// An attachment is a box in which the host shows a picture or another view of its own. A display
/// formula is one inline box, which has a line of its own unless it follows other text, such as the
/// marker of a list item. The inline box, not its glyphs, gives its caret positions and hit area,
/// and the runs of a formula and their glyphs may overlap and come in any order.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InlineBox {
    /// The identity of the formula, which is the offset of its opening delimiter in the source
    /// text, in UTF-16 code units, or the identity that the host gave the attachment.
    pub object_id: u32,
    /// The start of the text range of the whole formula or of the attachment.
    pub object_text_start: u32,
    /// The length of the text range of the whole formula or of the attachment, in UTF-16 code
    /// units.
    pub object_text_length: u32,
    /// The start of the inline box's text range, which lies inside the object's and the line's.
    pub text_start: u32,
    /// The length of the inline box's text range, in UTF-16 code units, at least 1.
    pub text_length: u32,
    /// The left edge of the inline box, at or left of its right edge.
    pub left: f32,
    /// The right edge of the inline box.
    pub right: f32,
    /// The height of the inline box above the line's baseline.
    pub height: f32,
    /// The depth of the inline box below the line's baseline, which can be negative but not below
    /// the negative of the height.
    pub depth: f32,
    /// The index of the inline box's first run in the line group.
    pub first_run: u32,
    /// The number of the inline box's runs, which lie inside its line's runs.
    pub run_count: u32,
    /// The index of the inline box's first rectangle in the line group.
    pub first_rectangle: u32,
    /// The number of the inline box's rectangles.
    pub rectangle_count: u32,
    /// The index of the inline box's first stroke in the line group.
    pub first_stroke: u32,
    /// The number of the inline box's strokes.
    pub stroke_count: u32,
    /// The bidi level, at most [`MAX_BIDI_LEVEL`], which is even for left to right and odd for
    /// right to left. The content of a formula always runs from left to right.
    pub bidi_level: u8,
    /// Whether the inline box is an attachment, which has no runs, rectangles or strokes and does
    /// not scroll.
    pub is_attachment: bool,
    /// Whether the inline box is wider than its line and scrolls sideways in a view of its own,
    /// where a renderer draws its runs, rectangles and strokes.
    pub scrolls: bool,
}

/// Everything a line group holds, as values.
///
/// [`LineGroup::to_contents`] reads one, and [`LineGroupContents::to_bytes`] writes one. The
/// indices in lines, runs and inline boxes refer to the arrays of the same value, as the format's
/// arrays do.
///
/// # Examples
///
/// A layout fills in the lines, the runs and the glyphs, and the writer computes the header.
///
/// ```
/// use rork_markdown_layout::display_list::{Glyph, Line, LineGroup, LineGroupContents, Run};
///
/// let contents = LineGroupContents {
///     lines: vec![Line {
///         height: 20.0,
///         baseline: 16.0,
///         ink_top: 2.0,
///         ink_bottom: 19.0,
///         clear_ink_top: 2.0,
///         clear_ink_bottom: 19.0,
///         right: 15.0,
///         text_length: 2,
///         run_count: 1,
///         ..Line::default()
///     }],
///     runs: vec![Run {
///         text_length: 2,
///         advance: 15.0,
///         glyph_count: 2,
///         ..Run::default()
///     }],
///     glyphs: vec![
///         Glyph { id: 43, cluster: 0, x: 0.0 },
///         Glyph { id: 44, cluster: 1, x: 7.5 },
///     ],
///     ..LineGroupContents::new()
/// };
/// let bytes = contents.to_bytes()?;
/// let group = LineGroup::new(&bytes)?;
/// assert_eq!((group.top(), group.bottom()), (0.0, 20.0));
/// assert_eq!(group.to_contents(), contents);
/// # Ok::<(), rork_markdown_layout::display_list::Error>(())
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineGroupContents {
    /// Whether the first line continues the last line of the previous line group.
    pub continues_from_previous: bool,
    /// Whether the last line continues into the next line group.
    pub continues_into_next: bool,
    /// The lines, in order from top to bottom.
    pub lines: Vec<Line>,
    /// The runs of every line, line after line.
    pub runs: Vec<Run>,
    /// The glyphs of every run, run after run.
    pub glyphs: Vec<Glyph>,
    /// The vertical offsets of the runs that have them, run after run.
    pub vertical_offsets: Vec<f32>,
    /// The rectangles, in the order a renderer draws each kind.
    pub rectangles: Vec<Rectangle>,
    /// The strokes, in the order a renderer draws them.
    pub strokes: Vec<Stroke>,
    /// The inline boxes of every line, line after line.
    pub inline_boxes: Vec<InlineBox>,
    /// The pen position of each glyph, in the order of `glyphs`, or nothing when every glyph sits
    /// at its pen position.
    ///
    /// A pen position is the x from the run's left edge where the glyph would sit if its offset
    /// did not move it. The geometry queries read them to find where a grapheme cluster starts,
    /// because an offset can move a glyph away from its cluster, as it moves a mark onto the
    /// letter before it. The bytes leave them out, so a line group read from bytes has none.
    pub pen_positions: Vec<f32>,
}

impl LineGroupContents {
    /// Returns contents with no lines, rectangles or strokes, which write a line group that draws
    /// nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}
