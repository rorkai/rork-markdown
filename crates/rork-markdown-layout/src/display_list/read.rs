use std::fmt;

use super::{
    GLYPH_LENGTH, Glyph, HEADER_LENGTH, INLINE_BOX_LENGTH, InlineBox, LINE_LENGTH, Line,
    LineGroupContents, MAGIC, MAJOR_VERSION, MAX_BIDI_LEVEL, MAX_GLYPHS, MAX_LINES,
    RECTANGLE_LENGTH, RUN_LENGTH, Rectangle, RectangleKind, Run, STROKE_LENGTH, Stroke,
    VERTICAL_OFFSET_LENGTH, WritingDirection,
};

const FLAG_CONTINUES_FROM_PREVIOUS: u32 = 1;
const FLAG_CONTINUES_INTO_NEXT: u32 = 1 << 1;
const RUN_FLAG_VERTICAL_OFFSETS: u8 = 1;
const RUN_FLAG_COLOR_GLYPHS: u8 = 1 << 1;
const RUN_FLAG_HANGS: u8 = 1 << 2;
const INLINE_BOX_FLAG_SCROLLS: u8 = 1;
const INLINE_BOX_FLAG_ATTACHMENT: u8 = 1 << 1;

/// The check of `docs/DisplayList.md` that a line group fails.
///
/// A newer version of this crate can add a check, so a `match` on the variants needs a wildcard
/// arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The bytes are fewer than a header.
    Short,
    /// The bytes do not start with [`MAGIC`].
    Magic,
    /// The major version is not [`MAJOR_VERSION`].
    Version,
    /// The header's length is too short, not a multiple of 4 or longer than the bytes.
    HeaderLength,
    /// The line group's length differs from the bytes or from what the header's counts give.
    Length,
    /// The line group holds more than [`MAX_LINES`] lines or [`MAX_GLYPHS`] glyphs.
    Limit,
    /// A float is not finite.
    Float,
    /// The lines do not cover the runs in order.
    LineRuns,
    /// The lines do not cover the inline boxes in order.
    LineInlineBoxes,
    /// A line's text range starts before the previous line's ends, or its direction is unknown.
    LineText,
    /// A run has no glyph, or the runs do not cover the glyphs in order.
    RunGlyphs,
    /// The runs that have vertical offsets do not cover the vertical offsets in order.
    RunOffsets,
    /// A run's text range is empty or lies outside its line's, or its bidi level is too high.
    RunText,
    /// A glyph's cluster starts at or after the end of its run's text range.
    Cluster,
    /// An inline box's runs lie outside its line's runs or start before the end of the previous
    /// inline box's runs.
    InlineBoxRuns,
    /// An inline box's rectangles or strokes lie outside their arrays or start before the end of
    /// the previous inline box's.
    InlineBoxDecorations,
    /// An inline box's text range is empty or lies outside its object's or its line's, one of its
    /// runs has a text range outside the inline box's, or the inline box's bidi level is more than
    /// [`MAX_BIDI_LEVEL`].
    InlineBoxText,
    /// The header's top and bottom do not contain every line, rectangle and stroke, a size is
    /// negative, or a range of heights is inverted or reaches outside the one that holds it.
    ///
    /// A size is a line's height, a rectangle's width or height, or a stroke's thickness. The ink
    /// that the lines around stay clear of lies inside a line's ink, and the line's inline boxes
    /// lie inside the ink that the lines around stay clear of. An inline box also lies inside the
    /// line's content edges when the inline box does not scroll.
    Bounds,
}

impl Error {
    /// Returns the name of the check, as the transcript of a fixture writes it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Short => "short",
            Self::Magic => "magic",
            Self::Version => "version",
            Self::HeaderLength => "header-length",
            Self::Length => "length",
            Self::Limit => "limit",
            Self::Float => "float",
            Self::LineRuns => "line-runs",
            Self::LineInlineBoxes => "line-pieces",
            Self::LineText => "line-text",
            Self::RunGlyphs => "run-glyphs",
            Self::RunOffsets => "run-offsets",
            Self::RunText => "run-text",
            Self::Cluster => "cluster",
            Self::InlineBoxRuns => "piece-runs",
            Self::InlineBoxDecorations => "piece-decorations",
            Self::InlineBoxText => "piece-text",
            Self::Bounds => "bounds",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the line group fails the {} check", self.name())
    }
}

impl std::error::Error for Error {}

/// A line group that passed every check of the format, read in place.
///
/// Each accessor decodes its entry from the bytes when it is called, so a reader allocates
/// nothing. The checks in [`LineGroup::new`] take time linear in the number of entries.
///
/// # Examples
///
/// A renderer walks the lines, their runs and the runs' glyphs in the order they lie.
///
/// ```
/// use rork_markdown_layout::display_list::LineGroup;
///
/// fn glyph_origins(group: &LineGroup<'_>) -> Vec<(u16, f32, f32)> {
///     let mut origins = Vec::new();
///     for line in group.lines() {
///         for run in group.runs_of(&line) {
///             let mut offsets = group.vertical_offsets_of(&run);
///             for glyph in group.glyphs_of(&run) {
///                 let y = line.baseline + offsets.next().unwrap_or(0.0);
///                 origins.push((glyph.id, run.x + glyph.x, y));
///             }
///         }
///     }
///     origins
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineGroup<'a> {
    bytes: &'a [u8],
    minor_version: u16,
    flags: u32,
    top: f32,
    bottom: f32,
    line_count: usize,
    run_count: usize,
    glyph_count: usize,
    vertical_offset_count: usize,
    rectangle_count: usize,
    stroke_count: usize,
    inline_box_count: usize,
    lines_at: usize,
    runs_at: usize,
    glyphs_at: usize,
    vertical_offsets_at: usize,
    rectangles_at: usize,
    strokes_at: usize,
    inline_boxes_at: usize,
}

impl<'a> LineGroup<'a> {
    /// Checks a line group and returns a reader for it.
    ///
    /// # Errors
    ///
    /// Returns the first check that the bytes fail, in the order that `docs/DisplayList.md`
    /// lists the checks.
    pub fn new(bytes: &'a [u8]) -> Result<Self, Error> {
        if bytes.len() < HEADER_LENGTH {
            return Err(Error::Short);
        }
        if bytes.get(0..4) != Some(MAGIC.as_slice()) {
            return Err(Error::Magic);
        }
        if u16_at(bytes, 4) != MAJOR_VERSION {
            return Err(Error::Version);
        }
        let header_length = u32_at(bytes, 8) as usize;
        if header_length < HEADER_LENGTH
            || !header_length.is_multiple_of(4)
            || header_length > bytes.len()
        {
            return Err(Error::HeaderLength);
        }
        let line_count = u32_at(bytes, 16) as usize;
        let run_count = u32_at(bytes, 20) as usize;
        let glyph_count = u32_at(bytes, 24) as usize;
        let vertical_offset_count = u32_at(bytes, 28) as usize;
        let rectangle_count = u32_at(bytes, 32) as usize;
        let stroke_count = u32_at(bytes, 36) as usize;
        let inline_box_count = u32_at(bytes, 40) as usize;
        let lines_at = header_length;
        let runs_at = array_end(lines_at, line_count, LINE_LENGTH);
        let glyphs_at = runs_at.and_then(|at| array_end(at, run_count, RUN_LENGTH));
        let vertical_offsets_at = glyphs_at.and_then(|at| array_end(at, glyph_count, GLYPH_LENGTH));
        let rectangles_at = vertical_offsets_at
            .and_then(|at| array_end(at, vertical_offset_count, VERTICAL_OFFSET_LENGTH));
        let strokes_at =
            rectangles_at.and_then(|at| array_end(at, rectangle_count, RECTANGLE_LENGTH));
        let inline_boxes_at = strokes_at.and_then(|at| array_end(at, stroke_count, STROKE_LENGTH));
        let end = inline_boxes_at.and_then(|at| array_end(at, inline_box_count, INLINE_BOX_LENGTH));
        let (
            Some(runs_at),
            Some(glyphs_at),
            Some(vertical_offsets_at),
            Some(rectangles_at),
            Some(strokes_at),
            Some(inline_boxes_at),
        ) = (
            runs_at,
            glyphs_at,
            vertical_offsets_at,
            rectangles_at,
            strokes_at,
            inline_boxes_at,
        )
        else {
            return Err(Error::Length);
        };
        if u32_at(bytes, 12) as usize != bytes.len() || end != Some(bytes.len()) {
            return Err(Error::Length);
        }
        if line_count > MAX_LINES || glyph_count > MAX_GLYPHS {
            return Err(Error::Limit);
        }
        let group = Self {
            bytes,
            minor_version: u16_at(bytes, 6),
            flags: u32_at(bytes, 44),
            top: f32_at(bytes, 48),
            bottom: f32_at(bytes, 52),
            line_count,
            run_count,
            glyph_count,
            vertical_offset_count,
            rectangle_count,
            stroke_count,
            inline_box_count,
            lines_at,
            runs_at,
            glyphs_at,
            vertical_offsets_at,
            rectangles_at,
            strokes_at,
            inline_boxes_at,
        };
        group.check_floats()?;
        group.check_line_runs()?;
        group.check_line_inline_boxes()?;
        group.check_line_text()?;
        group.check_run_glyphs()?;
        group.check_run_offsets()?;
        group.check_run_text()?;
        group.check_clusters()?;
        group.check_inline_box_runs()?;
        group.check_inline_box_decorations()?;
        group.check_inline_box_text()?;
        group.check_bounds()?;
        Ok(group)
    }

    /// Returns the bytes of the line group.
    #[must_use]
    pub fn as_bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// Returns the minor version that wrote the line group, which can be newer than this crate's.
    #[must_use]
    pub fn minor_version(&self) -> u16 {
        self.minor_version
    }

    /// Returns whether the first line continues the last line of the previous line group.
    #[must_use]
    pub fn continues_from_previous(&self) -> bool {
        self.flags & FLAG_CONTINUES_FROM_PREVIOUS != 0
    }

    /// Returns whether the last line continues into the next line group.
    #[must_use]
    pub fn continues_into_next(&self) -> bool {
        self.flags & FLAG_CONTINUES_INTO_NEXT != 0
    }

    /// Returns the top of the line group, which lies at or above the top of every line's box and
    /// ink, every rectangle and every stroke.
    #[must_use]
    pub fn top(&self) -> f32 {
        self.top
    }

    /// Returns the bottom of the line group, which lies at or below the bottom of every line's box
    /// and ink, every rectangle and every stroke.
    #[must_use]
    pub fn bottom(&self) -> f32 {
        self.bottom
    }

    /// Returns the number of lines.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.line_count
    }

    /// Returns the number of runs.
    #[must_use]
    pub fn run_count(&self) -> usize {
        self.run_count
    }

    /// Returns the number of glyphs.
    #[must_use]
    pub fn glyph_count(&self) -> usize {
        self.glyph_count
    }

    /// Returns the number of vertical offsets.
    #[must_use]
    pub fn vertical_offset_count(&self) -> usize {
        self.vertical_offset_count
    }

    /// Returns the number of rectangles.
    #[must_use]
    pub fn rectangle_count(&self) -> usize {
        self.rectangle_count
    }

    /// Returns the number of strokes.
    #[must_use]
    pub fn stroke_count(&self) -> usize {
        self.stroke_count
    }

    /// Returns the number of inline boxes.
    #[must_use]
    pub fn inline_box_count(&self) -> usize {
        self.inline_box_count
    }

    /// Returns the line at an index, or `None` past the last line.
    #[must_use]
    pub fn line(&self, index: usize) -> Option<Line> {
        (index < self.line_count).then(|| self.decode_line(index))
    }

    /// Returns the run at an index, or `None` past the last run.
    #[must_use]
    pub fn run(&self, index: usize) -> Option<Run> {
        (index < self.run_count).then(|| self.decode_run(index))
    }

    /// Returns the glyph at an index, or `None` past the last glyph.
    #[must_use]
    pub fn glyph(&self, index: usize) -> Option<Glyph> {
        (index < self.glyph_count).then(|| self.decode_glyph(index))
    }

    /// Returns the vertical offset at an index, or `None` past the last one.
    #[must_use]
    pub fn vertical_offset(&self, index: usize) -> Option<f32> {
        (index < self.vertical_offset_count).then(|| self.decode_vertical_offset(index))
    }

    /// Returns the rectangle at an index, or `None` past the last rectangle.
    #[must_use]
    pub fn rectangle(&self, index: usize) -> Option<Rectangle> {
        (index < self.rectangle_count).then(|| self.decode_rectangle(index))
    }

    /// Returns the stroke at an index, or `None` past the last stroke.
    #[must_use]
    pub fn stroke(&self, index: usize) -> Option<Stroke> {
        (index < self.stroke_count).then(|| self.decode_stroke(index))
    }

    /// Returns the inline box at an index, or `None` past the last inline box.
    #[must_use]
    pub fn inline_box(&self, index: usize) -> Option<InlineBox> {
        (index < self.inline_box_count).then(|| self.decode_inline_box(index))
    }

    /// Returns the lines in the order they are stored, which a writer keeps from top to bottom.
    pub fn lines(&self) -> impl Iterator<Item = Line> + '_ {
        (0..self.line_count).map(|index| self.decode_line(index))
    }

    /// Returns a line's runs in visual order, apart from the runs inside a formula inline box,
    /// which come in the order the writer chose.
    ///
    /// The line comes from this line group. For any other line, the iterator stops at the last
    /// run of this line group.
    pub fn runs_of(&self, line: &Line) -> impl Iterator<Item = Run> + '_ {
        let indices = bounded(line.first_run, line.run_count, self.run_count);
        indices.map(|index| self.decode_run(index))
    }

    /// Returns a run's glyphs in visual order, unless the run lies inside a formula inline box.
    ///
    /// The run comes from this line group. For any other run, the iterator stops at the last
    /// glyph of this line group.
    pub fn glyphs_of(&self, run: &Run) -> impl Iterator<Item = Glyph> + '_ {
        let indices = bounded(run.first_glyph, run.glyph_count, self.glyph_count);
        indices.map(|index| self.decode_glyph(index))
    }

    /// Returns a run's vertical offsets, one for each glyph, or none when the run has none.
    ///
    /// The run comes from this line group. For any other run, the iterator stops at the last
    /// vertical offset of this line group.
    pub fn vertical_offsets_of(&self, run: &Run) -> impl Iterator<Item = f32> + '_ {
        let count = if run.has_vertical_offsets {
            run.glyph_count
        } else {
            0
        };
        let indices = bounded(run.first_vertical_offset, count, self.vertical_offset_count);
        indices.map(|index| self.decode_vertical_offset(index))
    }

    /// Returns the rectangles in the order of their array.
    pub fn rectangles(&self) -> impl Iterator<Item = Rectangle> + '_ {
        (0..self.rectangle_count).map(|index| self.decode_rectangle(index))
    }

    /// Returns the strokes in the order of their array.
    pub fn strokes(&self) -> impl Iterator<Item = Stroke> + '_ {
        (0..self.stroke_count).map(|index| self.decode_stroke(index))
    }

    /// Returns a line's inline boxes in visual order.
    ///
    /// The line comes from this line group. For any other line, the iterator stops at the last
    /// inline box of this line group. An inline box's runs, rectangles and strokes are ranges of
    /// indices that [`LineGroup::run`], [`LineGroup::rectangle`] and [`LineGroup::stroke`] read.
    pub fn inline_boxes_of(&self, line: &Line) -> impl Iterator<Item = InlineBox> + '_ {
        let indices = bounded(
            line.first_inline_box,
            line.inline_box_count,
            self.inline_box_count,
        );
        indices.map(|index| self.decode_inline_box(index))
    }

    /// Returns what the line group holds that this version of the format defines, as values.
    ///
    /// Header bytes, flag bits and reserved bytes that a newer minor version adds are left out, so
    /// a caller that passes a line group on unchanged uses [`LineGroup::as_bytes`]. The bytes hold
    /// no pen positions, so the contents have none.
    #[must_use]
    pub fn to_contents(&self) -> LineGroupContents {
        LineGroupContents {
            continues_from_previous: self.continues_from_previous(),
            continues_into_next: self.continues_into_next(),
            lines: self.lines().collect(),
            runs: (0..self.run_count)
                .map(|index| self.decode_run(index))
                .collect(),
            glyphs: (0..self.glyph_count)
                .map(|index| self.decode_glyph(index))
                .collect(),
            vertical_offsets: (0..self.vertical_offset_count)
                .map(|index| self.decode_vertical_offset(index))
                .collect(),
            rectangles: self.rectangles().collect(),
            strokes: self.strokes().collect(),
            inline_boxes: (0..self.inline_box_count)
                .map(|index| self.decode_inline_box(index))
                .collect(),
            pen_positions: Vec::new(),
        }
    }

    fn decode_line(&self, index: usize) -> Line {
        let at = self.lines_at + index * LINE_LENGTH;
        let bytes = self.bytes;
        Line {
            top: f32_at(bytes, at),
            height: f32_at(bytes, at + 4),
            baseline: f32_at(bytes, at + 8),
            ink_top: f32_at(bytes, at + 12),
            ink_bottom: f32_at(bytes, at + 16),
            clear_ink_top: f32_at(bytes, at + 56),
            clear_ink_bottom: f32_at(bytes, at + 60),
            left: f32_at(bytes, at + 20),
            right: f32_at(bytes, at + 24),
            text_start: u32_at(bytes, at + 28),
            text_length: u32_at(bytes, at + 32),
            first_run: u32_at(bytes, at + 36),
            run_count: u32_at(bytes, at + 40),
            first_inline_box: u32_at(bytes, at + 44),
            inline_box_count: u32_at(bytes, at + 48),
            direction: if u8_at(bytes, at + 52) == 1 {
                WritingDirection::RightToLeft
            } else {
                WritingDirection::LeftToRight
            },
        }
    }

    fn decode_run(&self, index: usize) -> Run {
        let at = self.runs_at + index * RUN_LENGTH;
        let bytes = self.bytes;
        let flags = u8_at(bytes, at + 5);
        let has_vertical_offsets = flags & RUN_FLAG_VERTICAL_OFFSETS != 0;
        Run {
            font: u16_at(bytes, at),
            style: u16_at(bytes, at + 2),
            bidi_level: u8_at(bytes, at + 4),
            has_vertical_offsets,
            has_color_glyphs: flags & RUN_FLAG_COLOR_GLYPHS != 0,
            hangs: flags & RUN_FLAG_HANGS != 0,
            text_length: u16_at(bytes, at + 6),
            x: f32_at(bytes, at + 8),
            advance: f32_at(bytes, at + 12),
            text_start: u32_at(bytes, at + 16),
            first_glyph: u32_at(bytes, at + 20),
            glyph_count: u32_at(bytes, at + 24),
            first_vertical_offset: if has_vertical_offsets {
                u32_at(bytes, at + 28)
            } else {
                0
            },
        }
    }

    fn decode_glyph(&self, index: usize) -> Glyph {
        let at = self.glyphs_at + index * GLYPH_LENGTH;
        Glyph {
            id: u16_at(self.bytes, at),
            cluster: u16_at(self.bytes, at + 2),
            x: f32_at(self.bytes, at + 4),
        }
    }

    fn decode_vertical_offset(&self, index: usize) -> f32 {
        f32_at(
            self.bytes,
            self.vertical_offsets_at + index * VERTICAL_OFFSET_LENGTH,
        )
    }

    fn decode_rectangle(&self, index: usize) -> Rectangle {
        let at = self.rectangles_at + index * RECTANGLE_LENGTH;
        let bytes = self.bytes;
        Rectangle {
            kind: RectangleKind::from(u8_at(bytes, at)),
            color: u16_at(bytes, at + 2),
            x: f32_at(bytes, at + 4),
            y: f32_at(bytes, at + 8),
            width: f32_at(bytes, at + 12),
            height: f32_at(bytes, at + 16),
        }
    }

    fn decode_stroke(&self, index: usize) -> Stroke {
        let at = self.strokes_at + index * STROKE_LENGTH;
        let bytes = self.bytes;
        Stroke {
            color: u16_at(bytes, at),
            start_x: f32_at(bytes, at + 4),
            start_y: f32_at(bytes, at + 8),
            end_x: f32_at(bytes, at + 12),
            end_y: f32_at(bytes, at + 16),
            thickness: f32_at(bytes, at + 20),
        }
    }

    fn decode_inline_box(&self, index: usize) -> InlineBox {
        let at = self.inline_boxes_at + index * INLINE_BOX_LENGTH;
        let bytes = self.bytes;
        let flags = u8_at(bytes, at + 60);
        InlineBox {
            object_id: u32_at(bytes, at),
            object_text_start: u32_at(bytes, at + 4),
            object_text_length: u32_at(bytes, at + 8),
            text_start: u32_at(bytes, at + 12),
            text_length: u32_at(bytes, at + 16),
            left: f32_at(bytes, at + 20),
            right: f32_at(bytes, at + 24),
            height: f32_at(bytes, at + 28),
            depth: f32_at(bytes, at + 32),
            first_run: u32_at(bytes, at + 36),
            run_count: u32_at(bytes, at + 40),
            first_rectangle: u32_at(bytes, at + 44),
            rectangle_count: u32_at(bytes, at + 48),
            first_stroke: u32_at(bytes, at + 52),
            stroke_count: u32_at(bytes, at + 56),
            bidi_level: u8_at(bytes, at + 61),
            is_attachment: flags & INLINE_BOX_FLAG_ATTACHMENT != 0,
            scrolls: flags & INLINE_BOX_FLAG_SCROLLS != 0,
        }
    }

    fn check_floats(&self) -> Result<(), Error> {
        let header = [self.top, self.bottom];
        let lines = self.lines().flat_map(|line| {
            [
                line.top,
                line.height,
                line.baseline,
                line.ink_top,
                line.ink_bottom,
                line.clear_ink_top,
                line.clear_ink_bottom,
                line.left,
                line.right,
            ]
        });
        let runs = (0..self.run_count).flat_map(|index| {
            let run = self.decode_run(index);
            [run.x, run.advance]
        });
        let glyphs = (0..self.glyph_count).map(|index| self.decode_glyph(index).x);
        let offsets =
            (0..self.vertical_offset_count).map(|index| self.decode_vertical_offset(index));
        let rectangles = self
            .rectangles()
            .flat_map(|rectangle| [rectangle.x, rectangle.y, rectangle.width, rectangle.height]);
        let strokes = self.strokes().flat_map(|stroke| {
            [
                stroke.start_x,
                stroke.start_y,
                stroke.end_x,
                stroke.end_y,
                stroke.thickness,
            ]
        });
        let inline_boxes = (0..self.inline_box_count).flat_map(|index| {
            let inline_box = self.decode_inline_box(index);
            [
                inline_box.left,
                inline_box.right,
                inline_box.height,
                inline_box.depth,
            ]
        });
        let mut floats = header
            .into_iter()
            .chain(lines)
            .chain(runs)
            .chain(glyphs)
            .chain(offsets)
            .chain(rectangles)
            .chain(strokes)
            .chain(inline_boxes);
        if floats.all(f32::is_finite) {
            Ok(())
        } else {
            Err(Error::Float)
        }
    }

    fn check_line_runs(&self) -> Result<(), Error> {
        let mut next = 0;
        for line in self.lines() {
            let first = line.first_run as usize;
            let end = first.checked_add(line.run_count as usize);
            if first != next || end.is_none_or(|end| end > self.run_count) {
                return Err(Error::LineRuns);
            }
            next = end.unwrap_or(next);
        }
        if next == self.run_count {
            Ok(())
        } else {
            Err(Error::LineRuns)
        }
    }

    fn check_line_inline_boxes(&self) -> Result<(), Error> {
        let mut next = 0;
        for line in self.lines() {
            let first = line.first_inline_box as usize;
            let end = first.checked_add(line.inline_box_count as usize);
            if first != next || end.is_none_or(|end| end > self.inline_box_count) {
                return Err(Error::LineInlineBoxes);
            }
            next = end.unwrap_or(next);
        }
        if next == self.inline_box_count {
            Ok(())
        } else {
            Err(Error::LineInlineBoxes)
        }
    }

    fn check_line_text(&self) -> Result<(), Error> {
        let mut previous_end = 0;
        for index in 0..self.line_count {
            let line = self.decode_line(index);
            let direction = u8_at(self.bytes, self.lines_at + index * LINE_LENGTH + 52);
            let start = u64::from(line.text_start);
            if direction > 1 || start < previous_end {
                return Err(Error::LineText);
            }
            previous_end = start + u64::from(line.text_length);
        }
        Ok(())
    }

    fn check_run_glyphs(&self) -> Result<(), Error> {
        let mut next = 0;
        for index in 0..self.run_count {
            let run = self.decode_run(index);
            let first = run.first_glyph as usize;
            let end = first.checked_add(run.glyph_count as usize);
            if run.glyph_count == 0 || first != next || end.is_none_or(|end| end > self.glyph_count)
            {
                return Err(Error::RunGlyphs);
            }
            next = end.unwrap_or(next);
        }
        if next == self.glyph_count {
            Ok(())
        } else {
            Err(Error::RunGlyphs)
        }
    }

    fn check_run_offsets(&self) -> Result<(), Error> {
        let mut next = 0;
        for index in 0..self.run_count {
            let run = self.decode_run(index);
            if !run.has_vertical_offsets {
                continue;
            }
            let first = run.first_vertical_offset as usize;
            let end = first.checked_add(run.glyph_count as usize);
            if first != next || end.is_none_or(|end| end > self.vertical_offset_count) {
                return Err(Error::RunOffsets);
            }
            next = end.unwrap_or(next);
        }
        if next == self.vertical_offset_count {
            Ok(())
        } else {
            Err(Error::RunOffsets)
        }
    }

    fn check_run_text(&self) -> Result<(), Error> {
        for line in self.lines() {
            let line_start = u64::from(line.text_start);
            let line_end = line_start + u64::from(line.text_length);
            for run in self.runs_of(&line) {
                let start = u64::from(run.text_start);
                let end = start + u64::from(run.text_length);
                if run.text_length == 0
                    || start < line_start
                    || end > line_end
                    || run.bidi_level > MAX_BIDI_LEVEL
                {
                    return Err(Error::RunText);
                }
            }
        }
        Ok(())
    }

    fn check_clusters(&self) -> Result<(), Error> {
        for index in 0..self.run_count {
            let run = self.decode_run(index);
            if self
                .glyphs_of(&run)
                .any(|glyph| glyph.cluster >= run.text_length)
            {
                return Err(Error::Cluster);
            }
        }
        Ok(())
    }

    fn check_inline_box_runs(&self) -> Result<(), Error> {
        let mut previous_end = 0;
        for line in self.lines() {
            let line_start = line.first_run as usize;
            let line_end = line_start + line.run_count as usize;
            for inline_box in self.inline_boxes_of(&line) {
                let after = previous_end.max(line_start);
                let Some(end) =
                    span_after(inline_box.first_run, inline_box.run_count, after, line_end)
                else {
                    return Err(Error::InlineBoxRuns);
                };
                previous_end = end;
            }
        }
        Ok(())
    }

    fn check_inline_box_decorations(&self) -> Result<(), Error> {
        let mut rectangles_end = 0;
        let mut strokes_end = 0;
        for index in 0..self.inline_box_count {
            let inline_box = self.decode_inline_box(index);
            let rectangles = span_after(
                inline_box.first_rectangle,
                inline_box.rectangle_count,
                rectangles_end,
                self.rectangle_count,
            );
            let strokes = span_after(
                inline_box.first_stroke,
                inline_box.stroke_count,
                strokes_end,
                self.stroke_count,
            );
            let (Some(rectangles), Some(strokes)) = (rectangles, strokes) else {
                return Err(Error::InlineBoxDecorations);
            };
            rectangles_end = rectangles;
            strokes_end = strokes;
        }
        Ok(())
    }

    fn check_inline_box_text(&self) -> Result<(), Error> {
        for line in self.lines() {
            let line_start = u64::from(line.text_start);
            let line_end = line_start + u64::from(line.text_length);
            for inline_box in self.inline_boxes_of(&line) {
                let start = u64::from(inline_box.text_start);
                let end = start + u64::from(inline_box.text_length);
                let object_start = u64::from(inline_box.object_text_start);
                let object_end = object_start + u64::from(inline_box.object_text_length);
                let runs = bounded(inline_box.first_run, inline_box.run_count, self.run_count);
                let runs_inside = runs.map(|index| self.decode_run(index)).all(|run| {
                    let run_start = u64::from(run.text_start);
                    run_start >= start && run_start + u64::from(run.text_length) <= end
                });
                if inline_box.text_length == 0
                    || start < object_start
                    || end > object_end
                    || start < line_start
                    || end > line_end
                    || inline_box.bidi_level > MAX_BIDI_LEVEL
                    || !runs_inside
                {
                    return Err(Error::InlineBoxText);
                }
            }
        }
        Ok(())
    }

    fn check_bounds(&self) -> Result<(), Error> {
        let lines = self.lines().map(|line| {
            (
                line.top.min(line.ink_top),
                (line.top + line.height).max(line.ink_bottom),
                line.height >= 0.0
                    && line.ink_top <= line.clear_ink_top
                    && line.clear_ink_top <= line.clear_ink_bottom
                    && line.clear_ink_bottom <= line.ink_bottom,
            )
        });
        let rectangles = self.rectangles().map(|rectangle| {
            (
                rectangle.y,
                rectangle.y + rectangle.height,
                rectangle.width >= 0.0 && rectangle.height >= 0.0,
            )
        });
        let strokes = self.strokes().map(|stroke| {
            let half = stroke.thickness / 2.0;
            (
                stroke.start_y.min(stroke.end_y) - half,
                stroke.start_y.max(stroke.end_y) + half,
                stroke.thickness >= 0.0,
            )
        });
        let contained = lines
            .chain(rectangles)
            .chain(strokes)
            .all(|(top, bottom, sized)| sized && top >= self.top && bottom <= self.bottom);
        let inline_boxes_fit = self.lines().all(|line| {
            self.inline_boxes_of(&line).all(|inline_box| {
                let top = line.baseline - inline_box.height;
                let bottom = line.baseline + inline_box.depth;
                let inside_edges = inline_box.left >= line.left && inline_box.right <= line.right;
                inline_box.left <= inline_box.right
                    && -inline_box.height <= inline_box.depth
                    && top >= line.clear_ink_top
                    && bottom <= line.clear_ink_bottom
                    && (inline_box.scrolls || inside_edges)
            })
        });
        if contained && inline_boxes_fit {
            Ok(())
        } else {
            Err(Error::Bounds)
        }
    }
}

impl<'a> TryFrom<&'a [u8]> for LineGroup<'a> {
    type Error = Error;

    /// Checks a line group and returns a reader for it, as [`LineGroup::new`] does.
    fn try_from(bytes: &'a [u8]) -> Result<Self, Error> {
        Self::new(bytes)
    }
}

fn bounded(first: u32, count: u32, total: usize) -> std::ops::Range<usize> {
    let first = (first as usize).min(total);
    let end = (first.saturating_add(count as usize)).min(total);
    first..end
}

/// Returns the end of the range that starts at `first` and holds `count` entries, when it starts
/// at or after `after` and ends at or before `end`.
fn span_after(first: u32, count: u32, after: usize, end: usize) -> Option<usize> {
    let first = first as usize;
    let span_end = first.checked_add(count as usize)?;
    (first >= after && span_end <= end).then_some(span_end)
}

fn array_end(start: usize, count: usize, length: usize) -> Option<usize> {
    count
        .checked_mul(length)
        .and_then(|size| start.checked_add(size))
}

fn u8_at(bytes: &[u8], at: usize) -> u8 {
    bytes.get(at).copied().unwrap_or(0)
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    bytes
        .get(at..at + 2)
        .and_then(|field| field.try_into().ok())
        .map_or(0, u16::from_le_bytes)
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    bytes
        .get(at..at + 4)
        .and_then(|field| field.try_into().ok())
        .map_or(0, u32::from_le_bytes)
}

fn f32_at(bytes: &[u8], at: usize) -> f32 {
    bytes
        .get(at..at + 4)
        .and_then(|field| field.try_into().ok())
        .map_or(0.0, f32::from_le_bytes)
}
