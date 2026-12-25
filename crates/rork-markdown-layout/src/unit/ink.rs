//! The ink of the glyphs of a unit.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::ops::Range;
use std::sync::Arc;

use read_fonts::model::glyph::outline::{DrawMemory, DrawOptions, PathSink};
use read_fonts::types::GlyphId;

use super::text::parts;
use super::{Line, Rectangle, Unit, run_at};
use crate::display_list::{self, LineGroup, Piece, RectangleKind, Run};
use crate::font;
use crate::geometry::LineGroups;
use crate::shape::{FontInstance, FontMatrix, Ink};

/// How far the ink of a unit's glyphs reaches, and the sizes of the largest of it.
///
/// The widest ink, the tallest ink and the largest areas can each come from another glyph. A
/// renderer that keeps the glyphs' images in a texture tells from them whether every image fits.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlyphInk {
    /// The left and right edges of what the unit draws apart from its shapes, or `None` when it
    /// draws nothing.
    ///
    /// It leaves out the lines that scroll on cards of their own, and so do the other values.
    pub drawn: Option<(f64, f64)>,
    /// How far the ink reaches to the left of the origin of a glyph, at most 0.
    pub left: f64,
    /// How far the ink reaches to the right of the origin of a glyph, at least 0.
    pub right: f64,
    /// The width of the widest ink.
    pub width: f64,
    /// The height of the tallest ink.
    pub height: f64,
    /// The largest area of the ink of a glyph from a font without color glyphs.
    pub outline_area: f64,
    /// The largest area of the ink of a glyph from a font with color glyphs.
    pub color_area: f64,
    /// Whether a line of the unit draws the outline of a glyph from a font with color glyphs, such
    /// as the lone regional indicator of a flag that is still streaming in.
    pub has_outlines_of_color_fonts: bool,
}

/// The ink of the glyphs of some fonts, found once for each glyph.
///
/// The indices of the fonts have to name the same fonts each time that the cache is used.
#[derive(Debug, Default)]
pub struct GlyphInkCache {
    fonts: Vec<FontInk>,
    count: usize,
}

#[derive(Debug, Default)]
struct FontInk {
    boxes: GlyphMap<Option<Ink>>,
    outlines: GlyphMap<Option<Arc<Outline>>>,
}

impl GlyphInkCache {
    /// The most glyphs that a cache keeps before it starts over.
    const CAPACITY: usize = 4_096;

    /// Returns how many glyphs the cache holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.count
    }

    /// Returns whether the cache holds no glyph.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn font(&mut self, index: u16) -> &mut FontInk {
        let index = usize::from(index);
        if self.count >= Self::CAPACITY {
            *self = Self::default();
        }
        if self.fonts.len() <= index {
            self.fonts.resize_with(index + 1, FontInk::default);
        }
        &mut self.fonts[index]
    }

    /// Returns the ink of a glyph from its origin, or `None` when it draws none.
    fn ink(&mut self, index: u16, font: &FontInstance, glyph: u16) -> Option<Ink> {
        let known = &mut self.font(index).boxes;
        if let Some(&ink) = known.get(&glyph) {
            return ink;
        }
        let ink = if font.font.platform_outlines().is_some() && !font.font.is_color_glyph(glyph) {
            Outline::of(font, glyph).and_then(|outline| outline.ink())
        } else {
            font.drawn_ink(glyph)
        };
        known.insert(glyph, ink);
        self.count += 1;
        ink
    }

    /// Returns the outline of a glyph when its ink reaches below the baseline.
    pub(super) fn outline_below_baseline(
        &mut self,
        index: u16,
        font: &FontInstance,
        glyph: u16,
    ) -> Option<Arc<Outline>> {
        if let Some(outline) = self.font(index).outlines.get(&glyph) {
            return outline.clone();
        }
        let outline = self
            .ink(index, font, glyph)
            .filter(|ink| ink.bottom < 0.0)
            .and_then(|_| Outline::of(font, glyph))
            .map(Arc::new);
        self.font(index).outlines.insert(glyph, outline.clone());
        outline
    }
}

/// Hashes the index of a glyph, which needs no protection against chosen keys because
/// [`GlyphInkCache::CAPACITY`] bounds the keys.
#[derive(Default)]
struct GlyphHasher(u64);

impl Hasher for GlyphHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u16(u16::from(byte));
        }
    }

    fn write_u16(&mut self, value: u16) {
        self.0 = (self.0 ^ u64::from(value)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

type GlyphMap<T> = HashMap<u16, T, BuildHasherDefault<GlyphHasher>>;

/// The outline of a glyph in points from its origin, with y growing up.
#[derive(Debug, Default)]
pub(super) struct Outline(Vec<PathElement>);

type PathPoint = (f64, f64);

#[derive(Clone, Copy, Debug)]
enum PathElement {
    Move(PathPoint),
    Line(PathPoint),
    Cubic(PathPoint, PathPoint, PathPoint),
}

impl Outline {
    /// The lines that stand for a curve where [`Self::extent_between`] looks for its ink.
    ///
    /// The Core Graphics of iOS intersects paths with fewer, which put the ink of a 53-point glyph
    /// 0.01 points inside where `TextKit` breaks an underline (iOS 27.2 simulator, 2026-12-20).
    const LINES_PER_CURVE: u32 = 32;

    fn of(font: &FontInstance, glyph: u16) -> Option<Self> {
        let mut sink = OutlineSink {
            elements: Vec::new(),
            start: (0.0, 0.0),
            current: (0.0, 0.0),
            matrix: font.matrix,
            scale: font.points_per_unit(),
            shift: font.font.outline_shift(glyph),
        };
        if let Some(outline) = font.font.platform_outlines() {
            for element in outline(glyph)? {
                sink.add(element);
            }
        } else {
            font.font
                .model()
                .outline_glyphs()
                .get(GlyphId::from(glyph))?
                .draw(&DrawOptions::new(), DrawMemory::Scratch, &mut sink)
                .ok()?;
        }
        (!sink.elements.is_empty()).then_some(Self(sink.elements))
    }

    /// Returns the box around the outline, or `None` when it has no height.
    fn ink(&self) -> Option<Ink> {
        let mut ink = Ink {
            left: f64::INFINITY,
            right: f64::NEG_INFINITY,
            bottom: f64::INFINITY,
            top: f64::NEG_INFINITY,
        };
        self.for_each_line(f64::NEG_INFINITY, f64::INFINITY, |from, to| {
            for (x, y) in [from, to] {
                ink.left = ink.left.min(x);
                ink.right = ink.right.max(x);
                ink.bottom = ink.bottom.min(y);
                ink.top = ink.top.max(y);
            }
        });
        Some(ink).filter(Ink::has_height)
    }

    /// Returns the left and right edges of the ink between two heights, or `None` when the outline
    /// has none there.
    pub(super) fn extent_between(&self, low: f64, high: f64) -> Option<(f64, f64)> {
        let mut extent: Option<(f64, f64)> = None;
        self.for_each_line(low, high, |from, to| {
            if let Some((first, second)) = crossing(from, to, low, high) {
                let (left, right) = extent.unwrap_or((first, first));
                extent = Some((left.min(first).min(second), right.max(first).max(second)));
            }
        });
        extent
    }

    /// Calls `add_line` with the ends of each line of the outline, and of the lines that stand for
    /// each curve that can reach between two heights.
    fn for_each_line(&self, low: f64, high: f64, mut add_line: impl FnMut(PathPoint, PathPoint)) {
        let mut from = (0.0, 0.0);
        for element in &self.0 {
            match *element {
                PathElement::Move(to) => from = to,
                PathElement::Line(to) => {
                    add_line(from, to);
                    from = to;
                }
                PathElement::Cubic(first, second, to) => {
                    let heights = [from.1, first.1, second.1, to.1];
                    let reaches =
                        heights.iter().any(|&y| y >= low) && heights.iter().any(|&y| y <= high);
                    for step in 1..=if reaches { Self::LINES_PER_CURVE } else { 0 } {
                        let t = f64::from(step) / f64::from(Self::LINES_PER_CURVE);
                        let previous = t - 1.0 / f64::from(Self::LINES_PER_CURVE);
                        let point = |t| point_on_curve([from, first, second, to], t);
                        add_line(point(previous), point(t));
                    }
                    from = to;
                }
            }
        }
    }
}

/// Returns the point of a cubic curve at a parameter from 0 to 1.
fn point_on_curve(points: [PathPoint; 4], t: f64) -> PathPoint {
    let u = 1.0 - t;
    let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    points
        .iter()
        .zip(weights)
        .fold((0.0, 0.0), |sum, (point, weight)| {
            (sum.0 + weight * point.0, sum.1 + weight * point.1)
        })
}

/// Returns the x of the two ends of the part of a line that lies between two heights, or `None`
/// when no part does.
fn crossing(from: PathPoint, to: PathPoint, low: f64, high: f64) -> Option<(f64, f64)> {
    let rise = to.1 - from.1;
    if rise == 0.0 {
        return (low..=high).contains(&from.1).then_some((from.0, to.0));
    }
    let (first, second) = ((low - from.1) / rise, (high - from.1) / rise);
    let entry = first.min(second).max(0.0);
    let exit = first.max(second).min(1.0);
    let x = |t: f64| from.0 + (to.0 - from.0) * t;
    (entry <= exit).then(|| (x(entry), x(exit)))
}

/// Gathers the outline that read-fonts draws in font units, as Core Text draws it under the font's
/// matrix.
struct OutlineSink {
    elements: Vec<PathElement>,
    start: PathPoint,
    current: PathPoint,
    matrix: FontMatrix,
    scale: f64,
    /// How far right in font units Core Text draws the outline from where read-fonts does.
    shift: f32,
}

impl OutlineSink {
    fn point(&self, x: f32, y: f32) -> PathPoint {
        let (x, y) = (f64::from(x + self.shift), f64::from(y));
        let FontMatrix { a, b, c, d } = self.matrix;
        (
            (f64::from(a) * x + f64::from(c) * y) * self.scale,
            (f64::from(b) * x + f64::from(d) * y) * self.scale,
        )
    }

    fn end_at(&mut self, point: PathPoint, element: PathElement) {
        self.elements.push(element);
        self.current = point;
    }

    fn add(&mut self, element: font::PathElement) {
        match element {
            font::PathElement::MoveTo(x, y) => self.move_to(x, y),
            font::PathElement::LineTo(x, y) => self.line_to(x, y),
            font::PathElement::QuadTo(control, to) => {
                self.quad_to(control.0, control.1, to.0, to.1);
            }
            font::PathElement::CurveTo(first, second, to) => {
                self.curve_to(first.0, first.1, second.0, second.1, to.0, to.1);
            }
            font::PathElement::Close => self.close(),
        }
    }
}

impl PathSink for OutlineSink {
    fn move_to(&mut self, x: f32, y: f32) {
        let to = self.point(x, y);
        self.start = to;
        self.end_at(to, PathElement::Move(to));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.point(x, y);
        self.end_at(to, PathElement::Line(to));
    }

    fn quad_to(&mut self, control_x: f32, control_y: f32, x: f32, y: f32) {
        let control = self.point(control_x, control_y);
        let to = self.point(x, y);
        let toward_control = |end: PathPoint| {
            (
                end.0 + (control.0 - end.0) * 2.0 / 3.0,
                end.1 + (control.1 - end.1) * 2.0 / 3.0,
            )
        };
        let first = toward_control(self.current);
        self.end_at(to, PathElement::Cubic(first, toward_control(to), to));
    }

    fn curve_to(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, x: f32, y: f32) {
        let (first, second) = (self.point(x0, y0), self.point(x1, y1));
        let to = self.point(x, y);
        self.end_at(to, PathElement::Cubic(first, second, to));
    }

    fn close(&mut self) {
        self.end_at(self.start, PathElement::Line(self.start));
    }
}

/// Measures the ink of a unit line by line.
pub(super) struct InkMeasure<'a, G: ?Sized> {
    unit: &'a Unit<'a, G>,
    cache: &'a mut GlyphInkCache,
    ink: GlyphInk,
}

impl<'a, G: LineGroups + ?Sized> InkMeasure<'a, G> {
    pub(super) fn new(unit: &'a Unit<'a, G>, cache: &'a mut GlyphInkCache) -> Self {
        Self {
            unit,
            cache,
            ink: GlyphInk::default(),
        }
    }

    /// Sets how far a line reaches and draws, adds it to the ink of the unit, and returns the rules
    /// of its formulas.
    ///
    /// `backgrounds` and `decorations` are the edges of what else the line draws.
    pub(super) fn add_line(
        &mut self,
        index: usize,
        line: &mut Line,
        paragraph_start: u32,
        backgrounds: &[Rectangle],
        decorations: Option<(f64, f64)>,
    ) -> Vec<Rectangle> {
        let line_groups = self.unit.paragraphs[line.paragraph].line_groups;
        let has_own_card = self.unit.scrolls_formulas
            && parts(line_groups, line)
                .any(|(group, part)| group.pieces_of(&part).any(|piece| piece.scrolls));
        let mut ink = GlyphInk {
            drawn: decorations,
            ..GlyphInk::default()
        };
        let mut rules = Vec::new();
        for (group, part) in parts(line_groups, line) {
            for run in group.runs_of(&part) {
                line.reach = line.reach.max(f64::from(run.x + run.advance));
                self.add_run(&group, &run, &mut ink);
            }
            for piece in group.pieces_of(&part) {
                ink.draw(f64::from(piece.left), f64::from(piece.right));
                if piece.rectangle_count == 0 {
                    continue;
                }
                let text_start = paragraph_start + piece.object_text_start;
                let color = run_at(self.unit.runs, text_start).map_or(0, |run| run.color);
                for rule in self.rules(&group, &piece, (index, line), color) {
                    ink.draw(rule.x, rule.x + rule.width);
                    rules.push(rule);
                }
            }
        }
        line.drawn = ink.drawn;
        if has_own_card {
            self.ink.has_outlines_of_color_fonts |= ink.has_outlines_of_color_fonts;
        } else {
            for background in backgrounds {
                ink.draw(background.x, background.x + background.width);
            }
            self.ink.join(&ink);
        }
        rules
    }

    pub(super) fn finish(self) -> GlyphInk {
        self.ink
    }

    fn add_run(&mut self, group: &LineGroup<'_>, run: &Run, total: &mut GlyphInk) {
        let Some(font) = self.unit.fonts.get(usize::from(run.font)) else {
            return;
        };
        let is_color_font = font.font.has_color_tables();
        for glyph in group.glyphs_of(run) {
            let Some(ink) = self.cache.ink(run.font, font, glyph.id) else {
                continue;
            };
            let x = f64::from(run.x + glyph.x);
            total.draw(x + ink.left, x + ink.right);
            total.left = total.left.min(ink.left);
            total.right = total.right.max(ink.right);
            let (width, height) = (ink.right - ink.left, ink.top - ink.bottom);
            total.width = total.width.max(width);
            total.height = total.height.max(height);
            if is_color_font {
                total.color_area = total.color_area.max(width * height);
                total.has_outlines_of_color_fonts |= !run.has_color_glyphs;
            } else {
                total.outline_area = total.outline_area.max(width * height);
            }
        }
    }

    /// Returns the rules of a part of a formula.
    fn rules(
        &mut self,
        group: &LineGroup<'_>,
        piece: &Piece,
        (index, line): (usize, &Line),
        color: u32,
    ) -> Vec<Rectangle> {
        let baseline = line.baseline - line.offset;
        let mut tops: Vec<GlyphTop> = Vec::new();
        for slot in indices(piece.first_run, piece.run_count) {
            let Some((run, font)) = group
                .run(slot)
                .and_then(|run| Some((run, self.unit.fonts.get(usize::from(run.font))?)))
            else {
                continue;
            };
            let mut offsets = group.vertical_offsets_of(&run);
            for glyph in group.glyphs_of(&run) {
                let baseline = baseline + f64::from(offsets.next().unwrap_or(0.0));
                if let Some(ink) = self.cache.ink(run.font, font, glyph.id) {
                    let x = f64::from(run.x + glyph.x);
                    tops.push(GlyphTop {
                        step: step(baseline - ink.top),
                        x,
                        right: x + ink.right,
                        top: baseline - ink.top,
                        baseline,
                    });
                }
            }
        }
        tops.sort_by(|first, second| {
            (first.step, first.x)
                .partial_cmp(&(second.step, second.x))
                .unwrap_or(Ordering::Equal)
        });
        indices(piece.first_rectangle, piece.rectangle_count)
            .filter_map(|index| group.rectangle(index))
            .map(|rectangle| Rectangle {
                kind: RectangleKind::Rule,
                color,
                line: index,
                x: f64::from(rectangle.x),
                y: f64::from(rectangle.y) + line.offset,
                width: f64::from(rectangle.width),
                height: f64::from(rectangle.height),
                sign_baseline: joined_glyph(&tops, &rectangle)
                    .map(|glyph| glyph.baseline + line.offset),
            })
            .collect()
    }
}

impl GlyphInk {
    /// Adds something that is drawn from `left` to `right`.
    fn draw(&mut self, left: f64, right: f64) {
        let drawn = self.drawn.get_or_insert((left, right));
        *drawn = (drawn.0.min(left), drawn.1.max(right));
    }

    fn join(&mut self, other: &Self) {
        if let Some((left, right)) = other.drawn {
            self.draw(left, right);
        }
        self.left = self.left.min(other.left);
        self.right = self.right.max(other.right);
        self.width = self.width.max(other.width);
        self.height = self.height.max(other.height);
        self.outline_area = self.outline_area.max(other.outline_area);
        self.color_area = self.color_area.max(other.color_area);
        self.has_outlines_of_color_fonts |= other.has_outlines_of_color_fonts;
    }
}

/// The largest distance in points between the tops of a radical sign and of its bar, which the
/// typesetter puts at one height and rounds to `f32` values.
const JOIN_TOLERANCE: f64 = 0.02;

/// The top of the ink of a glyph of a formula.
///
/// A formula can have as many rules as glyphs, as one with `\hdashline` does, so the glyphs are
/// sorted by their height in steps of [`JOIN_TOLERANCE`], and each rule looks only at the glyphs at
/// its own height.
struct GlyphTop {
    step: f64,
    x: f64,
    right: f64,
    top: f64,
    baseline: f64,
}

fn step(y: f64) -> f64 {
    (y / JOIN_TOLERANCE).round()
}

/// Returns the glyph whose ink reaches the left end of a rule and is as high as the rule there, as
/// that of a radical sign does at its bar.
fn joined_glyph<'a>(tops: &'a [GlyphTop], rule: &display_list::Rectangle) -> Option<&'a GlyphTop> {
    let (x, y) = (f64::from(rule.x), f64::from(rule.y));
    [-1.0, 0.0, 1.0].into_iter().find_map(|distance| {
        let step = step(y) + distance;
        let end = tops.partition_point(|glyph| (glyph.step, glyph.x) < (step, x));
        let glyph = &tops[end.checked_sub(1)?];
        let is_joined = (glyph.step - step).abs() < 0.5
            && glyph.right >= x - JOIN_TOLERANCE
            && (glyph.top - y).abs() <= JOIN_TOLERANCE;
        is_joined.then_some(glyph)
    })
}

fn indices(first: u32, count: u32) -> Range<usize> {
    let index = |value: u32| usize::try_from(value).unwrap_or(usize::MAX);
    index(first)..index(first.saturating_add(count))
}
