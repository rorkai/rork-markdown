//! The lines of a fragment, with what the text on them draws besides its glyphs.
//!
//! A fragment is a part of a block that a host lays out and draws on its own, such as an item of a
//! list. The [typesetter](crate::typesetter) lays out each of its paragraphs alone. [`layout`]
//! stacks them and keeps what one line draws clear of the ink of the lines above it. It also finds
//! where the backgrounds, the links, the strikethroughs and the underlines lie on the lines, and
//! how far the ink of the glyphs reaches. [`layout_row`] puts the cells of a table row, which are
//! fragments of their own, side by side.
//!
//! The paragraphs share one text, in which each of them holds the separator that ends it.
//! [`TextRun`]s tell the attributes of that text, which the typesetter does not know, because a
//! change of color alone keeps the kerning and the ligatures across it.
//!
//! Distances are in points from the top left corner of the fragment, with y growing down. Offsets
//! count UTF-16 code units from the start of the fragment's text. Places are `f64` values, because
//! an `f32` moves in steps of 1/64 point at 131,072 points.

mod decorations;
mod ink;
mod lines;
mod row;
mod text;
mod widths;

use std::ops::Range;

pub use self::decorations::PREPARED_SCALES;
pub use self::ink::{GlyphInk, GlyphInkCache};
pub use self::row::{RowCell, RowMetrics, layout_row};
pub use self::widths::TextWidths;

use self::decorations::Decorations;
use self::ink::InkMeasure;
use self::lines::{Stack, held_heights};
use self::text::Text;
use crate::display_list::RectangleKind;
use crate::geometry::LineGroups;
use crate::shape::FontInstance;
use crate::typesetter::ParagraphStyle;

/// The most in points that ink may reach into the ink above it before its line grows, which is the
/// tolerance of the typesetter inside a paragraph.
pub const INK_TOLERANCE: f64 = 1.0 / 64.0;

/// The largest error of a position in a display list, as a fraction of the position.
///
/// A display list rounds its positions to `f32` values, so lines that add up to 182 points can end
/// at 182.0000038. A line whose box would end within that error of the top of the next line ends at
/// that top, and a bottom that passes a whole point by no more than that error does not make the
/// fragment a point taller.
pub const POSITION_ERROR: f64 = f32::EPSILON as f64;

/// A paragraph of a fragment, which the typesetter laid out on its own.
#[derive(Debug)]
pub struct Paragraph<'a, G: ?Sized> {
    /// The paragraph's line groups.
    pub line_groups: &'a G,
    /// The paragraph's text in UTF-16 code units, with the separator that ends it.
    pub text: &'a [u16],
    /// The style that laid the paragraph out, whose spacing stacks it.
    pub style: &'a ParagraphStyle<'a>,
}

impl<G: ?Sized> Clone for Paragraph<'_, G> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<G: ?Sized> Copy for Paragraph<'_, G> {}

/// A stretch of a fragment's text with the same attributes.
///
/// The host names the colors and the links by numbers of its own. Two stretches of text have one
/// color exactly when their numbers are equal.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextRun {
    /// The offset where the stretch ends. It starts where the one before it ends.
    pub end: u32,
    /// The index of the font that the text asks for, which fallback can replace.
    pub font: u16,
    /// The color of the text.
    pub color: u32,
    /// The color behind the text, or `None` without one.
    pub background: Option<u32>,
    /// The link that the text belongs to, or `None` outside links.
    pub link: Option<u32>,
    /// Whether a line strikes the text through.
    pub is_struck: bool,
    /// Whether the text is underlined.
    pub is_underlined: bool,
    /// Whether the text belongs to a formula, where a line break is a symbol.
    pub is_formula: bool,
    /// What the host draws over the stretch.
    pub shape: Option<Shape>,
}

/// The heights of a shape that the host draws over a stretch of text, such as the bullet of a list
/// item.
///
/// The lines around stay clear of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    /// The distance from the baseline up to the shape's top.
    pub ascent: f64,
    /// The shape's height.
    pub height: f64,
    /// Whether the shape's top moves to the nearest whole point of the fragment.
    pub is_aligned: bool,
}

impl Shape {
    /// Returns the top and the bottom of the shape on a line with this baseline.
    fn heights(&self, baseline: f64) -> (f64, f64) {
        let top = baseline - self.ascent;
        let top = if self.is_aligned { top.round() } else { top };
        (top, top + self.height)
    }

    /// Returns the heights that hold both this shape and another one over the same text.
    pub(crate) fn joined(self, other: Self) -> Self {
        let bottom = (self.ascent - self.height).min(other.ascent - other.height);
        let highest = if other.ascent > self.ascent {
            other
        } else {
            self
        };
        Self {
            height: highest.ascent - bottom,
            ..highest
        }
    }
}

/// What [`layout`] lays out.
#[derive(Debug)]
pub struct LayoutInput<'a, G: ?Sized> {
    /// The paragraphs in the order of the text, none of them empty. Together they hold at most
    /// `u32::MAX` code units.
    ///
    /// Each ends with a line feed or U+2029, apart from the last one, which may end with neither.
    pub paragraphs: &'a [Paragraph<'a, G>],
    /// The attributes of the text, which cover it in order.
    pub runs: &'a [TextRun],
    /// The fonts that the display lists and `runs` name.
    pub fonts: &'a [FontInstance],
    /// Whether a part of a formula that is wider than its line scrolls on a card of its own, so
    /// that the ink of the fragment leaves that line out.
    pub scrolls_formulas: bool,
    /// The [identities](crate::display_list::InlineBox::object_id) of the formulas with a
    /// [lower row](crate::math::FormulaLayout::has_lower_row), in ascending order.
    ///
    /// Their underlines lie below them.
    pub formulas_with_lower_row: &'a [u32],
}

/// A fragment that knows where its lines start.
///
/// A [document](crate::document::DocumentLayout) finds the text that the reader sees by these lines
/// when its width changes.
pub trait FragmentLines {
    /// Returns where each line starts, in the order of the text.
    ///
    /// Without lines, the anchor keeps its part of the height of the element.
    ///
    /// The document leaves out lines that start outside the box of the fragment. With lines in
    /// another order or with other wrong places, the reader can see another part of the text after
    /// a new width, and nothing else goes wrong. The iterator has to end.
    fn line_starts(&self) -> impl Iterator<Item = LineStart>;
}

impl FragmentLines for LayoutFragment {
    fn line_starts(&self) -> impl Iterator<Item = LineStart> {
        self.lines.iter().map(|line| LineStart {
            top: line.top,
            text_start: line.text_start,
        })
    }
}

/// Where a line of a fragment starts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineStart {
    /// The top of the line's box, from the top of the fragment.
    pub top: f64,
    /// The offset of the line's first character in the text that the fragment shows.
    pub text_start: u32,
}

/// A line of a fragment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Line {
    /// The top of the line's box.
    pub top: f64,
    /// The height of the line's box with the space below the line, apart from the spacing before the
    /// next paragraph.
    pub height: f64,
    /// The left edge of the line's text.
    pub left: f64,
    /// The width of the line's text, without the whitespace at its end.
    pub width: f64,
    /// The right edge of the line's text with the whitespace at its end.
    pub reach: f64,
    /// The baseline.
    pub baseline: f64,
    /// The heights of the ink of the line's glyphs, or `None` without ink.
    pub ink: Option<(f64, f64)>,
    /// The heights that the backgrounds, the strikethroughs, the underlines and the shapes of the
    /// line span at the scales of [`PREPARED_SCALES`], or `None` when it has none of them.
    pub painted: Option<(f64, f64)>,
    /// How far below what the line paints the ink of the next line may start.
    ///
    /// This is 0 unless an underline lies below a formula. Right above another formula, it would
    /// look like the bar of a fraction.
    pub room: f64,
    /// The heights where a point finds the line.
    ///
    /// They hold the line's ink and the rest of its box. Where the ink of a line reaches into the
    /// box of another, those heights belong to the line whose ink it is. A line that the ink of
    /// other lines covers has none, and both ends are then equal.
    pub held: (f64, f64),
    /// The left and right edges of the line's glyphs, formulas, strikethroughs and underlines, or
    /// `None` when it draws none of them.
    pub drawn: Option<(f64, f64)>,
    /// How far to the right of its place in its display list the line lies, which only a table row
    /// moves.
    pub x_offset: f64,
    /// How far below its place in its display list the line lies.
    pub y_offset: f64,
    /// The index of the line's paragraph.
    pub paragraph: usize,
    /// The index in the paragraph's display list of the line group that holds the line.
    pub line_group: usize,
    /// The index of the line in its line group.
    pub line: usize,
    /// How many line groups hold a part of the line. Each part after the first is the first line
    /// of the next line group.
    pub part_count: usize,
    /// The offset of the line's first character.
    pub text_start: u32,
    /// Whether the line's paragraph runs from right to left.
    pub is_right_to_left: bool,
    /// Whether the line holds a part of a formula that is wider than the line and scrolls sideways.
    pub has_wide_formula: bool,
}

impl Line {
    pub(crate) fn bottom(&self) -> f64 {
        self.top + self.height
    }
}

/// Where a stretch of text lies on a line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextExtent {
    /// The number of the link, or the index of the run with the shape.
    pub source: u32,
    /// The index of the line.
    pub line: usize,
    /// The left edge.
    pub left: f64,
    /// The right edge.
    pub right: f64,
}

/// A rectangle that a fragment draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rectangle {
    /// What the rectangle draws, which is a background, a strikethrough, an underline or a rule of
    /// a formula, such as a fraction bar.
    pub kind: RectangleKind,
    /// The color of the rectangle, as [`TextRun`] names it.
    pub color: u32,
    /// The index of the line.
    pub line: usize,
    /// The left edge.
    pub x: f64,
    /// The top.
    pub y: f64,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
    /// For the bar of a radical, the baseline of the radical sign that it continues.
    ///
    /// A renderer that moves glyphs to whole pixels moves the bar as far as the sign, so that the
    /// two meet.
    pub sign_baseline: Option<f64>,
}

/// The lines of a fragment and what they draw.
#[derive(Clone, Debug, Default)]
pub struct LayoutFragment {
    /// The lines in the order of the text, which is from top to bottom except in a table row.
    pub lines: Vec<Line>,
    /// The height of the fragment in whole points, which holds the box of every line.
    pub height: f64,
    /// The distance from the top of the fragment to where the text after it starts.
    pub advance: f64,
    /// The heights of the ink that the fragments around stay clear of, or `None` without such ink.
    ///
    /// It leaves out what glyphs such as U+2502 draw past their line to join the lines around it.
    pub clear_ink: Option<(f64, f64)>,
    /// The backgrounds in the order of the lines.
    pub backgrounds: Vec<Rectangle>,
    /// The rules of the formulas in the order of the lines.
    pub formula_rules: Vec<Rectangle>,
    /// Where the links lie, link after link in the order of the text, and each of them line after
    /// line.
    pub links: Vec<TextExtent>,
    /// Where the runs with a [`Shape`] lie, in the order of the text.
    pub shapes: Vec<TextExtent>,
    /// How far the ink of the fragment's glyphs reaches.
    pub glyph_ink: GlyphInk,
    decorations: Decorations,
}

impl LayoutFragment {
    /// Returns the strikethroughs and the underlines of some lines at `scale` pixels per point, in
    /// the order of the lines, with the strikethroughs of a line before its underlines.
    ///
    /// They lie on whole pixels from the baseline, except an underline that joins fonts whose
    /// underlines differ in thickness. Its top and bottom can lie on half pixels, as on iOS (iOS
    /// 27.2 simulator, 2026-12-25). An underline breaks around the ink of the glyphs that cross it.
    #[must_use]
    pub fn decorations(&self, lines: Range<usize>, scale: f64) -> Vec<Rectangle> {
        self.decorations.rectangles(&lines, scale)
    }

    /// Returns about how many bytes of memory the fragment's lists take.
    #[must_use]
    pub fn byte_count(&self) -> usize {
        size_of_val(self.lines.as_slice())
            + size_of_val(self.backgrounds.as_slice())
            + size_of_val(self.formula_rules.as_slice())
            + size_of_val(self.links.as_slice())
            + size_of_val(self.shapes.as_slice())
            + self.decorations.byte_count()
    }

    /// Returns whether a line of the fragment has a strikethrough or an underline.
    #[must_use]
    pub fn is_decorated(&self) -> bool {
        !self.decorations.is_empty()
    }
}

/// Returns how far the lines of some code that does not wrap reach to the right, or 0 without lines.
///
/// The code scrolls this far, with the space after it. `lines` gives two right edges for each line,
/// that of its text and that with the whitespace at its end. The whitespace counts up to `limit`,
/// the right edge of the width that the lines were laid out in, because a line wraps there.
///
/// # Examples
///
/// ```
/// use rork_markdown_layout::fragment::right_of_lines;
///
/// let lines = [(28.0, 28.0), (20.0, 90.0)];
/// assert_eq!(right_of_lines(lines, 1000.0), 90.0);
/// assert_eq!(right_of_lines(lines, 60.0), 60.0);
/// assert_eq!(right_of_lines(lines, 10.0), 28.0);
/// ```
#[must_use]
pub fn right_of_lines(lines: impl IntoIterator<Item = (f64, f64)>, limit: f64) -> f64 {
    let right = |(text, whitespace): (f64, f64)| text.max(whitespace.min(limit));
    lines.into_iter().map(right).fold(0.0, f64::max)
}

/// Lays out the lines of a fragment.
///
/// `cache` keeps the ink of the glyphs of `input.fonts` for the next fragment with the same fonts.
///
/// A line grows above its glyphs by whole points when its ink would reach into the ink of an earlier
/// paragraph by more than [`INK_TOLERANCE`], and the lines below it move down by as much. It also
/// grows where a rectangle or a shape on it would reach into the ink of an earlier line, or its ink
/// into those of one.
#[must_use]
pub fn layout<G: LineGroups + ?Sized>(
    input: &LayoutInput<'_, G>,
    cache: &mut GlyphInkCache,
) -> LayoutFragment {
    let stack = Stack::new(input.paragraphs, input.runs);
    let mut fragment = stack.measure(&[]);
    let mut text = Text::new(input, fragment.lines.len());
    let mut decorations = Decorations::find(
        &mut text,
        &fragment.lines,
        input.formulas_with_lower_row,
        cache,
    );
    place(&mut text, &mut fragment, &decorations);
    if paint_reaches_ink(&fragment.lines) {
        let painted: Vec<_> = fragment
            .lines
            .iter()
            .map(|line| {
                let (top, bottom) = line.painted?;
                Some((top - line.baseline, bottom + line.room - line.baseline))
            })
            .collect();
        fragment = stack.measure(&painted);
        place(&mut text, &mut fragment, &decorations);
    }
    held_heights(&mut fragment.lines);
    fragment.links = links(&mut text, &fragment.lines);
    let mut measure = InkMeasure::new(input, cache);
    let mut backgrounds = fragment.backgrounds.as_slice();
    for (index, line) in fragment.lines.iter_mut().enumerate() {
        let own_count = backgrounds.partition_point(|rectangle| rectangle.line <= index);
        let (own, later) = backgrounds.split_at(own_count);
        backgrounds = later;
        let start = text.paragraph_start(line.paragraph);
        let rules = measure.add_line(index, line, start, own, decorations.extent(index));
        fragment.formula_rules.extend(rules);
    }
    fragment.glyph_ink = measure.finish();
    decorations.set_baselines(&fragment.lines);
    fragment.decorations = decorations;
    fragment
}

/// Places the backgrounds and the shapes on the lines and finds the heights that each line paints and
/// the room below them.
fn place<G: LineGroups + ?Sized>(
    text: &mut Text<'_, G>,
    fragment: &mut LayoutFragment,
    decorations: &Decorations,
) {
    let lines = &mut fragment.lines;
    fragment.backgrounds = backgrounds(text, lines);
    fragment.shapes = shapes(text, lines);
    let decorated: Vec<_> = (0..lines.len())
        .map(|index| decorations.heights(index, lines[index].baseline))
        .collect();
    let mut painted: Vec<_> = decorated
        .iter()
        .map(|heights| heights.map(|(top, bottom, _)| (top, bottom)))
        .collect();
    let mut add = |line: usize, (top, bottom): (f64, f64)| {
        let span = painted[line].get_or_insert((top, bottom));
        *span = (span.0.min(top), span.1.max(bottom));
    };
    for rectangle in &fragment.backgrounds {
        add(
            rectangle.line,
            (rectangle.y, rectangle.y + rectangle.height),
        );
    }
    for extent in &fragment.shapes {
        let run = usize::try_from(extent.source).ok();
        if let Some(shape) = run.and_then(|run| text.runs.get(run)?.shape) {
            add(extent.line, shape.heights(lines[extent.line].baseline));
        }
    }
    for ((line, painted), decorated) in lines.iter_mut().zip(painted).zip(decorated) {
        line.painted = painted;
        let room = painted
            .zip(decorated)
            .map_or(0.0, |((_, bottom), (.., room_end))| room_end - bottom);
        line.room = room.max(0.0);
    }
}

/// Returns whether what a line paints reaches into the ink of an earlier line, or the ink of a line
/// into what an earlier one paints, by more than [`INK_TOLERANCE`].
fn paint_reaches_ink(lines: &[Line]) -> bool {
    let mut lowest_ink = f64::NEG_INFINITY;
    let mut lowest_paint = f64::NEG_INFINITY;
    for line in lines {
        if line
            .painted
            .is_some_and(|(top, _)| lowest_ink - top > INK_TOLERANCE)
            || line
                .ink
                .is_some_and(|(top, _)| lowest_paint - top > INK_TOLERANCE)
        {
            return true;
        }
        if let Some((_, bottom)) = line.ink {
            lowest_ink = lowest_ink.max(bottom);
        }
        if let Some((_, bottom)) = line.painted {
            lowest_paint = lowest_paint.max(bottom + line.room);
        }
    }
    false
}

/// Returns the stretches of text whose runs share a value, in the order of the text.
fn stretches<T: Copy + PartialEq>(
    runs: &[TextRun],
    value: impl Fn(&TextRun) -> Option<T>,
) -> Vec<(Range<u32>, T)> {
    let mut found: Vec<(Range<u32>, T)> = Vec::new();
    let mut start = 0;
    for run in runs {
        let range = start..run.end;
        start = run.end;
        let Some(value) = value(run).filter(|_| !range.is_empty()) else {
            continue;
        };
        match found.last_mut() {
            Some((last, held)) if last.end == range.start && *held == value => last.end = range.end,
            _ => found.push((range, value)),
        }
    }
    found
}

/// Places the backgrounds of the text on the lines.
///
/// A background reaches from the ascent of the tallest font on its line above the baseline to the
/// descent of the deepest one below it.
fn backgrounds<G: LineGroups + ?Sized>(text: &mut Text<'_, G>, lines: &[Line]) -> Vec<Rectangle> {
    let mut placed = Vec::new();
    let mut heights: Option<(usize, (f64, f64))> = None;
    for (range, color) in stretches(text.runs, |run| run.background) {
        for index in text.lines(lines, &range) {
            let extents = text.extents(text.part(lines, &range, index), index, lines);
            if extents.is_empty() {
                continue;
            }
            let (ascent, descent) = match heights {
                Some((line, heights)) if line == index => heights,
                _ => text.background_heights(index, lines),
            };
            heights = Some((index, (ascent, descent)));
            placed.extend(extents.into_iter().map(|(left, right)| Rectangle {
                kind: RectangleKind::Background,
                color,
                line: index,
                x: left,
                y: lines[index].baseline - ascent,
                width: right - left,
                height: ascent + descent,
                sign_baseline: None,
            }));
        }
    }
    placed
}

/// Returns where the runs with a shape lie on the line that holds their first character.
fn shapes<G: LineGroups + ?Sized>(text: &mut Text<'_, G>, lines: &[Line]) -> Vec<TextExtent> {
    let mut start = 0;
    let mut placed = Vec::new();
    for (run, source) in text.runs.iter().zip(0..) {
        let range = start..run.end;
        start = run.end;
        if run.shape.is_none() {
            continue;
        }
        let Some(line) = text.line_holding(lines, range.start) else {
            continue;
        };
        if let Some((left, right)) = hull(&text.extents(range, line, lines)) {
            placed.push(TextExtent {
                source,
                line,
                left,
                right,
            });
        }
    }
    placed
}

/// Returns where the links lie on the lines that hold heights of their own.
fn links<G: LineGroups + ?Sized>(text: &mut Text<'_, G>, lines: &[Line]) -> Vec<TextExtent> {
    let mut placed = Vec::new();
    for (range, source) in stretches(text.runs, |run| run.link) {
        for line in text.lines(lines, &range) {
            if lines[line].held.0 >= lines[line].held.1 {
                continue;
            }
            let extents = text.extents(text.part(lines, &range, line), line, lines);
            placed.extend(extents.into_iter().map(|(left, right)| TextExtent {
                source,
                line,
                left,
                right,
            }));
        }
    }
    placed
}

/// Returns the left edge of the first of some extents and the right edge that reaches furthest.
fn hull(extents: &[(f64, f64)]) -> Option<(f64, f64)> {
    let right = extents
        .iter()
        .map(|extent| extent.1)
        .fold(f64::NEG_INFINITY, f64::max);
    extents.first().map(|extent| (extent.0, right))
}

/// Returns the run that holds a character.
fn run_at(runs: &[TextRun], offset: u32) -> Option<&TextRun> {
    runs.get(runs.partition_point(|run| run.end <= offset))
}
