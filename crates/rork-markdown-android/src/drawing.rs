//! What a part of a document draws, as numbers that the Kotlin class `DrawingPlayer` reads.

use std::iter;
use std::mem;
use std::ops::Range;

use rork_markdown_layout::block_text::{BlockText, Bullet, DrawnShape, TextMarker, TextMarkerKind};
use rork_markdown_layout::font_state::{CheckedLineGroups, ElementLayout};
use rork_markdown_layout::fragment::{Line, Rectangle, TextExtent};
use rork_markdown_layout::geometry::LineGroups;

use crate::formula::{self, WideFormula};
use crate::style::{ALL_SIDES, BoxStyle, Color, Sizes, list_index};

/// The number that starts the glyphs of one font and one color.
const GLYPHS: u32 = 0;

/// The number that starts a rectangle.
const RECTANGLE: u32 = 1;

/// The number that starts a line through several points.
const LINE: u32 = 2;

/// The number that starts lines from the top to the bottom.
const UPRIGHT_LINES: u32 = 3;

/// The number that starts a distance by which all that follows moves.
const MOVE: u32 = 4;

/// The number that starts lines along some sides of a rectangle.
const SIDES: u32 = 5;

/// The id of a glyph that draws nothing.
const NO_GLYPH: u16 = 0xFFFF;

/// A rectangle by its edges in pixels.
#[derive(Clone, Copy)]
pub struct Frame {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Frame {
    /// Returns the frame with every edge on a whole pixel.
    pub fn on_pixels(self) -> Self {
        Self {
            left: self.left.round(),
            top: self.top.round(),
            right: self.right.round(),
            bottom: self.bottom.round(),
        }
    }

    /// Returns the frame moved in on every side.
    pub fn inset(self, distance: f64) -> Self {
        Self {
            left: self.left + distance,
            top: self.top + distance,
            right: self.right - distance,
            bottom: self.bottom - distance,
        }
    }

    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    fn height(&self) -> f64 {
        self.bottom - self.top
    }
}

/// Returns a distance in whole pixels.
#[expect(
    clippy::cast_possible_truncation,
    reason = "The number stops at the largest one that fits."
)]
pub fn whole(distance: f64) -> i32 {
    distance.round() as i32
}

/// What a part of a document draws, from the bottom to the top.
///
/// [`to_bytes`](Self::to_bytes) writes the length of the background in bytes, then the background
/// and then the rest. Every number has 32 bits and starts with its highest byte. Each thing starts
/// with a number for its kind, which these numbers follow. Those marked with a star are
/// floating-point numbers, and distances are in pixels from the top left corner of the part.
///
/// - For the glyphs of one font and one color, the kind is 0. The color, the index of the font in
///   the font state and the number of glyphs come first, then the ids of the glyphs, and then the
///   x* and the y* of each.
/// - For a rectangle, the kind is 1. The color comes first, then the radius* of the corners, the
///   width* of the outline inside it, which is 0 for a filled rectangle, and the left*, top*,
///   right* and bottom* edge.
/// - For a line through several points, the kind is 2. The color comes first, then the width* of
///   the line and the number of points, and then the x* and the y* of each.
/// - For lines from the top to the bottom, the kind is 3. The color and the number of lines come
///   first, then the width*, the top* and the bottom* that they share, and then the x* of the
///   middle of each.
/// - For a distance by which all that follows moves, the kind is 4. The distance* to the right and
///   the one* down come next.
/// - For lines along some sides of a rectangle, inside it, the kind is 5. The color and the
///   [sides](crate::style::BoxSizes::sides) come first, then the radius* of the corners, which
///   cut off the ends of the lines, the width* of the lines, and the left*, top*, right* and
///   bottom* edge.
///
/// A color is the number of a [`Color`].
#[derive(Clone, Default)]
pub struct Drawing {
    /// What lies behind the highlight of selected text.
    ///
    /// An app can give code and tables a color that hides everything behind it.
    background: Vec<u8>,
    content: Vec<u8>,
}

impl Drawing {
    /// Returns what the Kotlin class `Drawing` reads.
    pub fn to_bytes(&self) -> Vec<u8> {
        let length = u32::try_from(self.background.len()).unwrap_or(0);
        [&length.to_be_bytes(), &*self.background, &*self.content].concat()
    }

    /// Adds everything that another drawing draws.
    pub fn add(&mut self, other: &Self) {
        self.background.extend(&other.background);
        self.content.extend(&other.content);
    }

    /// Adds everything that another drawing draws, moved to the right and down.
    pub fn add_moved(&mut self, other: &Self, right: f64, down: f64) {
        for (part, added) in [
            (&mut self.background, &other.background),
            (&mut self.content, &other.content),
        ] {
            if !added.is_empty() {
                move_what_follows(part, right, down);
                part.extend(added);
                move_what_follows(part, -right, -down);
            }
        }
    }

    /// Adds everything that `draw` draws to the background.
    pub fn in_background(&mut self, draw: impl FnOnce(&mut Self)) {
        mem::swap(&mut self.background, &mut self.content);
        draw(self);
        mem::swap(&mut self.background, &mut self.content);
    }

    fn numbers(&mut self, numbers: &[u32]) {
        for number in numbers {
            self.content.extend(number.to_be_bytes());
        }
    }

    fn distances(&mut self, distances: &[f64]) {
        add_distances(&mut self.content, distances);
    }

    /// Adds a filled rectangle.
    pub fn fill(&mut self, color: u32, radius: f64, frame: Frame) {
        self.rectangle(color, radius, 0.0, frame);
    }

    /// Adds the outline of a rectangle, which lies inside it, or nothing without a width.
    ///
    /// An outline that has no room inside fills the rectangle.
    pub fn outline(&mut self, color: u32, radius: f64, width: f64, frame: Frame) {
        let width = width.min(frame.width().min(frame.height()) / 2.0);
        if width > 0.0 {
            self.rectangle(color, radius, width, frame);
        }
    }

    /// Adds the box behind a heading or a formula.
    pub fn block_box(&mut self, style: &BoxStyle, frame: Frame) {
        let sizes = &style.sizes;
        self.in_background(|drawing| drawing.fill(style.background, sizes.radius, frame));
        if sizes.sides == ALL_SIDES {
            self.outline(style.border, sizes.radius, sizes.border, frame);
        } else if sizes.sides != 0 {
            self.numbers(&[SIDES, style.border, sizes.sides]);
            self.distances(&[sizes.radius, sizes.border]);
            self.frame(frame);
        }
    }

    fn rectangle(&mut self, color: u32, radius: f64, width: f64, frame: Frame) {
        self.numbers(&[RECTANGLE, color]);
        self.distances(&[radius.max(0.0), width]);
        self.frame(frame);
    }

    fn frame(&mut self, frame: Frame) {
        self.distances(&[frame.left, frame.top, frame.right, frame.bottom]);
    }

    /// Adds a line through several points, with round ends and corners.
    pub fn line(&mut self, color: u32, width: f64, points: &[(f64, f64)]) {
        let count = u32::try_from(points.len()).unwrap_or(0);
        self.numbers(&[LINE, color]);
        self.distances(&[width]);
        self.numbers(&[count]);
        for (x, y) in points {
            self.distances(&[*x, *y]);
        }
    }

    /// Adds lines from the top to the bottom, by their left edges, or nothing without a width.
    ///
    /// Android draws a line of no width one pixel wide.
    pub fn upright_lines(&mut self, color: u32, width: f64, heights: Range<f64>, lefts: &[f64]) {
        if width <= 0.0 {
            return;
        }
        let count = u32::try_from(lefts.len()).unwrap_or(0);
        self.numbers(&[UPRIGHT_LINES, color, count]);
        self.distances(&[width, heights.start, heights.end]);
        for left in lefts {
            self.distances(&[left + width / 2.0]);
        }
    }

    fn glyphs(&mut self, font: u16, color: u32, glyphs: &[Glyph]) {
        if glyphs.is_empty() || color == Color::Hidden.number() {
            return;
        }
        let count = u32::try_from(glyphs.len()).unwrap_or(0);
        self.numbers(&[GLYPHS, color, font.into(), count]);
        for glyph in glyphs {
            self.numbers(&[glyph.id.into()]);
        }
        for glyph in glyphs {
            self.distances(&[glyph.x, glyph.y]);
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Android draws with numbers of 32 bits."
)]
fn add_distances(bytes: &mut Vec<u8>, distances: &[f64]) {
    for distance in distances {
        bytes.extend((*distance as f32).to_be_bytes());
    }
}

fn move_what_follows(bytes: &mut Vec<u8>, right: f64, down: f64) {
    bytes.extend(MOVE.to_be_bytes());
    add_distances(bytes, &[right, down]);
}

/// A glyph with its place.
struct Glyph {
    id: u16,
    x: f64,
    y: f64,
}

/// Returns the line groups of the paragraphs of an element, which check a group only once.
pub fn line_groups(layout: &ElementLayout) -> Vec<CheckedLineGroups<'_>> {
    let paragraphs = layout.paragraphs.iter();
    paragraphs
        .map(|paragraph| CheckedLineGroups::new(&paragraph.display_list))
        .collect()
}

/// Draws the text of an element.
///
/// `formulas` are the wide formulas of the element in the order of their lines. What lies on such a
/// line goes into the drawing of its formula, and all the rest into `drawing`. `groups` are the line
/// groups of the element's paragraphs, and `width` is the width of the block that holds the element.
pub fn draw_text(
    drawing: &mut Drawing,
    formulas: &mut [WideFormula],
    text: &BlockText,
    layout: &ElementLayout,
    groups: &[CheckedLineGroups<'_>],
    sizes: &Sizes,
    width: f64,
) {
    let lines = &layout.fragment.lines;
    for rectangle in &layout.fragment.backgrounds {
        let frame = frame_of(rectangle, lines);
        drawing.in_background(|drawing| drawing.fill(rectangle.color, 0.0, frame));
    }
    add_quote_rules(drawing, text, layout, sizes, width);
    for (index, line) in lines.iter().enumerate() {
        let start = layout.paragraphs[line.paragraph].range.start;
        let groups = &groups[line.paragraph];
        let drawing = formula::drawing_of(index, drawing, formulas);
        add_glyphs(drawing, line, text, start, groups);
    }
    for rectangle in layout.fragment.decorations(0..lines.len(), 1.0) {
        let drawing = formula::drawing_of(rectangle.line, drawing, formulas);
        drawing.fill(rectangle.color, 0.0, frame_of(&rectangle, lines));
    }
    for rule in &layout.fragment.formula_rules {
        let drawing = formula::drawing_of(rule.line, drawing, formulas);
        formula::draw_rule(drawing, rule, lines);
    }
    let shapes = text.drawn_shapes();
    for extent in layout.shapes() {
        let shape = shapes.get(extent.source as usize);
        match (shape, lines.get(extent.line)) {
            (Some(DrawnShape::Marker(marker)), Some(line)) => {
                add_marker(drawing, marker, &extent, line, sizes);
            }
            (Some(DrawnShape::ThematicBreak(rule)), Some(line)) => {
                let marker_end = if line.is_right_to_left {
                    width - extent.left
                } else {
                    extent.right
                };
                let start = rule.inset.max(marker_end);
                let (left, right) = if line.is_right_to_left {
                    (rule.trailing_inset, start)
                } else {
                    (start, rule.trailing_inset)
                };
                let top = (line.baseline - rule.ascent).round();
                let frame = Frame {
                    left,
                    top,
                    right: (width - right).max(left),
                    bottom: top + sizes.rule,
                };
                drawing.fill(Color::Rule.number(), 0.0, frame);
            }
            _ => {}
        }
    }
}

/// Returns where a line of text draws a rectangle besides its glyphs.
///
/// Glyphs lie on whole pixels, so the rectangle moves with the baseline of its line.
fn frame_of(rectangle: &Rectangle, lines: &[Line]) -> Frame {
    let baseline = lines.get(rectangle.line).map_or(0.0, |line| line.baseline);
    let top = rectangle.y + baseline.round() - baseline;
    let frame = Frame {
        left: rectangle.x,
        top,
        right: rectangle.x + rectangle.width,
        bottom: top + rectangle.height,
    };
    frame.on_pixels()
}

/// Returns the parts of a line in its display list, each by the index of its line group and by its
/// index in that group.
pub fn parts(line: &Line) -> impl Iterator<Item = (usize, usize)> {
    let others = (1..line.part_count).map(|part| (line.line_group + part, 0));
    iter::once((line.line_group, line.line)).chain(others)
}

/// Adds the glyphs of a line, those of one font and one color after another.
///
/// `groups` are those of the line's paragraph, which starts at the offset `start` of the text.
pub fn add_glyphs(
    drawing: &mut Drawing,
    line: &Line,
    text: &BlockText,
    start: u32,
    groups: &CheckedLineGroups<'_>,
) {
    let baseline = line.baseline.round();
    for (group, index) in parts(line) {
        let Some(group) = groups.group(group) else {
            continue;
        };
        let Some(part) = group.line(index) else {
            continue;
        };
        for run in group.runs_of(&part) {
            let start = start + run.text_start;
            let mut color = None;
            let mut glyphs = Vec::new();
            for (order, glyph) in (0..).zip(group.glyphs_of(&run)) {
                if glyph.id == NO_GLYPH {
                    continue;
                }
                let own_color = color_at(text, start + u32::from(glyph.cluster));
                if color.is_some_and(|color| color != own_color) {
                    drawing.glyphs(run.font, color.unwrap_or(own_color), &glyphs);
                    glyphs.clear();
                }
                color = Some(own_color);
                let down = run
                    .has_vertical_offsets
                    .then(|| group.vertical_offset(run.first_vertical_offset as usize + order))
                    .flatten();
                glyphs.push(Glyph {
                    id: glyph.id,
                    x: f64::from(run.x + glyph.x) + line.x_offset,
                    y: baseline + f64::from(down.unwrap_or(0.0)),
                });
            }
            if let Some(color) = color {
                drawing.glyphs(run.font, color, &glyphs);
            }
        }
    }
}

/// Returns the color of the character at an offset of a text.
fn color_at(text: &BlockText, offset: u32) -> u32 {
    let index = text.runs.partition_point(|run| run.end <= offset);
    let run = text.runs.get(index).or(text.runs.last());
    run.map_or(Color::Text.number(), |run| run.color)
}

/// Adds the rules of the quotes beside their lines.
///
/// A rule goes on to the bottom of the element when its quote does. It changes sides where the
/// lines change their direction.
fn add_quote_rules(
    drawing: &mut Drawing,
    text: &BlockText,
    layout: &ElementLayout,
    sizes: &Sizes,
    width: f64,
) {
    let lines = &layout.fragment.lines;
    for quote in &text.quotes {
        let line_at = |offset: u32| lines.partition_point(|line| line.text_start <= offset);
        let first = line_at(quote.range.start).saturating_sub(1);
        let end = line_at(quote.range.end.saturating_sub(1)).max(first);
        let quoted = lines.get(first..end).unwrap_or_default();
        let mut parts = quoted
            .chunk_by(|line, next| line.is_right_to_left == next.is_right_to_left)
            .peekable();
        while let Some(part) = parts.next() {
            let (Some(top), Some(last)) = (part.first(), part.last()) else {
                continue;
            };
            let left = if top.is_right_to_left {
                width - quote.inset - sizes.quote_rule
            } else {
                quote.inset
            };
            let bottom = if quote.is_open && parts.peek().is_none() {
                layout.fragment.height
            } else {
                last.top + last.height
            };
            let frame = Frame {
                left,
                top: top.top,
                right: left + sizes.quote_rule,
                bottom,
            };
            drawing.fill(Color::QuoteRule.number(), 0.0, frame.on_pixels());
        }
    }
}

/// Adds the bullet or the box of a list item in the place of its character.
fn add_marker(
    drawing: &mut Drawing,
    marker: &TextMarker,
    extent: &TextExtent,
    line: &Line,
    sizes: &Sizes,
) {
    let list = list_index(marker.level, marker.is_ordered);
    let color = Color::Marker.number() + list;
    match marker.kind {
        TextMarkerKind::TaskBox { is_checked, .. } => {
            let side = marker.height;
            let left = if line.is_right_to_left {
                extent.right - side
            } else {
                extent.left
            };
            let top = line.baseline - marker.ascent;
            let frame = Frame {
                left,
                top,
                right: left + side,
                bottom: top + side,
            };
            let frame = frame.on_pixels();
            if is_checked {
                drawing.fill(Color::TaskBox.number() + list, sizes.task_box_radius, frame);
                add_check_mark(drawing, frame);
            } else {
                drawing.outline(color, sizes.task_box_radius, sizes.task_line, frame);
            }
        }
        TextMarkerKind::Bullet { bullet, bounds } => {
            let left = if line.is_right_to_left {
                extent.right - bounds.x - bounds.width
            } else {
                extent.left + bounds.x
            };
            let bottom = line.baseline.round() - bounds.y;
            let frame = Frame {
                left,
                top: bottom - bounds.height,
                right: left + bounds.width,
                bottom,
            };
            let radius = bounds.width / 2.0;
            match bullet {
                Bullet::Disc => drawing.fill(color, radius, frame),
                Bullet::Circle => {
                    drawing.outline(color, radius, circle_line(bounds.width), frame);
                }
                Bullet::Square => drawing.fill(color, 0.0, frame.on_pixels()),
            }
        }
    }
}

/// Returns the width of the line of a circle that has as much color as the disc beside it, which
/// is a tenth narrower.
fn circle_line(width: f64) -> f64 {
    const HOLE: f64 = 1.0 - 1.0 / (1.1 * 1.1);
    width * (1.0 - HOLE.sqrt()) / 2.0
}

fn add_check_mark(drawing: &mut Drawing, frame: Frame) {
    let point = |x: f64, y: f64| {
        (
            frame.left + frame.width() * x,
            frame.top + frame.height() * y,
        )
    };
    let points = [point(0.27, 0.5), point(0.44, 0.71), point(0.75, 0.3)];
    drawing.line(Color::CheckMark.number(), frame.width() / 8.0, &points);
}
