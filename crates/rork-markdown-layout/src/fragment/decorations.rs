//! The strikethroughs and the underlines of a fragment's text.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use icu_properties::CodePointSetData;
use icu_properties::props::Ideographic;

use super::ink::{GlyphInkCache, Outline, indices};
use super::text::{Text, parts};
use super::{Line, Rectangle, TextRun, run_at};
use crate::display_list::{LineGroup, RectangleKind, Run};
use crate::geometry::LineGroups;
use crate::shape::DecorationMetrics;

/// The pixels per point that [`Line::painted`] counts the strikethroughs and the underlines at.
///
/// The displays of phones and tablets have 2 or 3 pixels per point, and those of desktop computers
/// have 1 or 2.
pub const PREPARED_SCALES: [f64; 3] = [1.0, 2.0, 3.0];

/// The kinds of rectangles in the order in which a line draws them.
const KINDS: [RectangleKind; 2] = [RectangleKind::Strikethrough, RectangleKind::Underline];

/// How close two segments can be and still count as touching, in points.
const TOUCHING_DISTANCE: f64 = 0.01;

/// The strikethroughs and the underlines of a fragment before they take whole pixels.
#[derive(Clone, Debug, Default)]
pub(super) struct Decorations {
    /// The lines that have some, from the top.
    lines: Vec<DecoratedLine>,
    /// The segments, line after line, and from left to right on each.
    segments: Vec<Segment>,
    /// The glyphs of the segments that an underline can break around.
    glyphs: Vec<CrossingGlyph>,
}

#[derive(Clone, Debug)]
struct DecoratedLine {
    index: usize,
    /// The line's baseline once [`Decorations::set_baselines`] has read it.
    baseline: f64,
    /// How far to the right of its segments and glyphs the line lies.
    x_offset: f64,
    segments: Range<usize>,
}

/// The part of a strikethrough or an underline over the glyphs of one run that share a color.
#[derive(Clone, Debug)]
struct Segment {
    is_underline: bool,
    /// Whether the segment is whitespace at the end of the line, whose font counts toward where a
    /// strikethrough or an underline sits but which neither covers.
    is_trailing: bool,
    color: u32,
    /// The metrics of the font that the text asks for in a strikethrough and in an underline below a
    /// formula, and of the font that draws the glyphs in any other underline.
    font: DecorationMetrics,
    /// How far below the baseline the ink of the segment's formula reaches, or `None` when the
    /// underline lies at the height of the text.
    formula_depth: Option<f64>,
    left: f64,
    right: f64,
    /// The segment's part of [`Decorations::glyphs`].
    glyphs: Range<usize>,
}

/// A glyph that reaches below the baseline.
#[derive(Clone, Debug)]
struct CrossingGlyph {
    outline: Arc<Outline>,
    /// The x of the glyph's origin.
    x: f64,
    /// How far below the baseline the glyph's origin lies.
    down: f64,
}

/// The offsets of the first characters of the glyphs of a segment.
struct Covered {
    first: u32,
    last: u32,
}

impl Decorations {
    /// Finds the struck and underlined text of the lines.
    ///
    /// Each segment spans the grapheme clusters that hold the characters of its glyphs, because a
    /// display list keeps where each glyph sits but not its advance. The characters of a glyph run
    /// from its cluster to the next cluster of its run, so a segment ends after every character of
    /// a ligature. A grapheme cluster whose characters lie in several segments of one kind belongs
    /// to the first of them, so that its strikethrough or underline draws once.
    ///
    /// `formulas` are the [formulas with a lower row](super::LayoutInput::formulas_with_lower_row).
    pub(super) fn find<G: LineGroups + ?Sized>(
        text: &mut Text<'_, G>,
        lines: &[Line],
        formulas: &[u32],
        cache: &mut GlyphInkCache,
    ) -> Self {
        let mut found = Self::default();
        if !text.runs.iter().any(is_decorated) {
            return found;
        }
        for (index, line) in lines.iter().enumerate() {
            let characters = text.characters(lines, index);
            if !holds_decorated(text.runs, &characters) {
                continue;
            }
            let start = text.paragraph_start(line.paragraph);
            let mut collector = Collector {
                found: &mut found,
                line_start: characters.start,
                is_crossed: crossed_characters(text, index, line, &characters),
                text_end: trimmed_end(text, &characters),
                formula_depths: formula_depths(text, line, formulas, cache),
                cluster_ends: Vec::new(),
                covered: Vec::new(),
                first_segment: 0,
            };
            collector.first_segment = collector.found.segments.len();
            for (group, part) in parts(text.line_groups(line.paragraph), line) {
                for run in group.runs_of(&part) {
                    collector.add_run(text, &group, &run, start, cache);
                }
            }
            collector.place(text, &characters, index, lines);
        }
        found
    }

    /// Returns whether the fragment has neither strikethroughs nor underlines.
    pub(super) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Returns the bytes of the lists, without the outlines of glyphs, which the fragments share.
    pub(super) fn byte_count(&self) -> usize {
        size_of_val(self.lines.as_slice())
            + size_of_val(self.segments.as_slice())
            + size_of_val(self.glyphs.as_slice())
    }

    /// Puts the strikethroughs and the underlines on the baselines of the lines.
    pub(super) fn set_baselines(&mut self, lines: &[Line]) {
        for line in &mut self.lines {
            line.baseline = lines[line.index].baseline;
        }
    }

    /// Adds those of a cell, whose lines count from `first_line` on, lie to the right by `x_offsets`
    /// and down by `y_offset`.
    pub(super) fn add_moved(
        &mut self,
        cell: &Self,
        first_line: usize,
        x_offsets: &[f64],
        y_offset: f64,
    ) {
        let moved = |range: &Range<usize>, by: usize| range.start + by..range.end + by;
        let (first_segment, first_glyph) = (self.segments.len(), self.glyphs.len());
        self.lines
            .extend(cell.lines.iter().map(|line| DecoratedLine {
                index: first_line + line.index,
                baseline: line.baseline + y_offset,
                x_offset: line.x_offset + x_offsets[line.index],
                segments: moved(&line.segments, first_segment),
            }));
        self.segments
            .extend(cell.segments.iter().map(|segment| Segment {
                glyphs: moved(&segment.glyphs, first_glyph),
                ..segment.clone()
            }));
        self.glyphs.extend_from_slice(&cell.glyphs);
    }

    fn on_line(&self, index: usize) -> &[Segment] {
        self.lines
            .binary_search_by_key(&index, |line| line.index)
            .map_or(&[], |found| {
                &self.segments[self.lines[found].segments.clone()]
            })
    }

    /// Returns the left and right edges that the strikethroughs and the underlines of a line stay
    /// within at any scale.
    ///
    /// Rounding the width up to whole points can move the right end by less than a point.
    pub(super) fn extent(&self, index: usize) -> Option<(f64, f64)> {
        let mut extent: Option<(f64, f64)> = None;
        for segment in self.on_line(index).iter().filter(|it| !it.is_trailing) {
            let left = segment.left.min(segment.right);
            let right = segment.left.max(segment.right);
            let (first, last) = extent.unwrap_or((left, right));
            extent = Some((first.min(left), last.max(right)));
        }
        extent.map(|(left, right)| (left, right + 1.0))
    }

    /// Returns the heights that the strikethroughs and the underlines of a line span at the scales
    /// of [`PREPARED_SCALES`], where an underline counts with the breaks in it, and then the height
    /// where the ink of the next line may start.
    pub(super) fn heights(&self, index: usize, baseline: f64) -> Option<(f64, f64, f64)> {
        let segments = self.on_line(index);
        let mut heights: Option<(f64, f64, f64)> = None;
        for scale in PREPARED_SCALES {
            for kind in KINDS {
                for band in bands(segments, kind, scale) {
                    let depths = (band.top, band.bottom(), band.room_end);
                    let (top, bottom, room_end) = heights.unwrap_or(depths);
                    heights = Some((
                        top.min(depths.0),
                        bottom.max(depths.1),
                        room_end.max(depths.2),
                    ));
                }
            }
        }
        let below = |depth: f64| baseline + depth;
        heights.map(|(top, bottom, room_end)| (below(top), below(bottom), below(room_end)))
    }

    /// Returns the rectangles of some lines at a scale, as
    /// [`LayoutFragment::decorations`](super::LayoutFragment::decorations) describes them.
    pub(super) fn rectangles(&self, lines: &Range<usize>, scale: f64) -> Vec<Rectangle> {
        let mut rectangles = Vec::new();
        let mut extents = InkExtents::default();
        let first = self.lines.partition_point(|line| line.index < lines.start);
        for line in self.lines[first..]
            .iter()
            .take_while(|line| line.index < lines.end)
        {
            let segments = &self.segments[line.segments.clone()];
            for kind in KINDS {
                for band in bands(segments, kind, scale) {
                    let parts = if kind == RectangleKind::Underline {
                        let ink = self.ink_crossing(&band, segments, &mut extents);
                        parts_beside(&ink, (band.left, band.right), band.thickness)
                    } else {
                        vec![(band.left, band.right)]
                    };
                    rectangles.extend(parts.into_iter().map(|(left, right)| Rectangle {
                        kind,
                        color: band.color,
                        line: line.index,
                        x: line.x_offset + left,
                        y: line.baseline + band.top,
                        width: right - left,
                        height: band.thickness,
                        sign_baseline: None,
                    }));
                }
            }
        }
        rectangles
    }

    /// Returns the stretches that an underline leaves to the ink of the glyphs that cross it, from
    /// left to right, each wider than the ink by the underline's thickness on both sides.
    fn ink_crossing(
        &self,
        band: &Band,
        segments: &[Segment],
        extents: &mut InkExtents,
    ) -> Vec<(f64, f64)> {
        let mut ink: Vec<(f64, f64)> = segments[band.segments.clone()]
            .iter()
            .flat_map(|segment| &self.glyphs[segment.glyphs.clone()])
            .filter_map(|glyph| {
                let heights = (glyph.down - band.bottom(), glyph.down - band.top);
                let (left, right) = extents.of(&glyph.outline, heights)?;
                Some((
                    glyph.x + left - band.thickness,
                    glyph.x + right + band.thickness,
                ))
            })
            .collect();
        ink.sort_unstable_by(|first, second| first.0.total_cmp(&second.0));
        ink
    }
}

/// Gathers the segments of one line.
struct Collector<'a> {
    found: &'a mut Decorations,
    /// The offset of the first character of the line.
    line_start: u32,
    /// Whether an underline runs through the ink of each character of the line.
    is_crossed: Vec<bool>,
    /// The offset where the whitespace at the end of the line starts.
    text_end: u32,
    /// Where the parts of the formulas that have their underline below them lie in the text, in
    /// its order, with how far below the baseline the ink of the formula reaches on the line.
    formula_depths: Vec<(Range<u32>, f64)>,
    /// The offset of the first character of each glyph, and of the character after the last one
    /// that the glyph draws.
    cluster_ends: Vec<(u32, u32)>,
    /// What each segment of the line covers.
    covered: Vec<Covered>,
    first_segment: usize,
}

impl Collector<'_> {
    /// Adds the segments of a run, those of strikethroughs before those of underlines.
    fn add_run<G: LineGroups + ?Sized>(
        &mut self,
        text: &Text<'_, G>,
        group: &LineGroup<'_>,
        run: &Run,
        paragraph_start: u32,
        cache: &mut GlyphInkCache,
    ) {
        let start = paragraph_start + run.text_start;
        let end = start + u32::from(run.text_length);
        let Some(font) = text.font(run.font) else {
            return;
        };
        if !holds_decorated(text.runs, &(start..end)) {
            return;
        }
        let formula_depth = self.formula_depth(start);
        for is_underline in [false, true] {
            let mut metrics = font.decoration_metrics();
            let mut offsets = group.vertical_offsets_of(run);
            let mut is_open = false;
            let mut text_run: Option<TextRun> = None;
            let mut text_run_start = 0;
            for glyph in group.glyphs_of(run) {
                let down = f64::from(offsets.next().unwrap_or(0.0));
                let offset = start + u32::from(glyph.cluster);
                if text_run.is_none_or(|text_run| offset >= text_run.end || offset < text_run_start)
                {
                    let index = text.runs.partition_point(|run| run.end <= offset);
                    text_run = text.runs.get(index).copied();
                    text_run_start = index
                        .checked_sub(1)
                        .map_or(0, |previous| text.runs[previous].end);
                    if (!is_underline || formula_depth.is_some())
                        && let Some(font) = text_run.and_then(|run| text.font(run.font))
                    {
                        let style_metrics = font.decoration_metrics();
                        is_open = is_open && style_metrics == metrics;
                        metrics = style_metrics;
                    }
                }
                let Some(text_run) = text_run.filter(|text_run| {
                    if is_underline {
                        text_run.is_underlined
                    } else {
                        text_run.is_struck
                    }
                }) else {
                    is_open = false;
                    continue;
                };
                let is_trailing = offset >= self.text_end;
                let x = f64::from(run.x + glyph.x);
                is_open = is_open
                    && self.found.segments.last().is_some_and(|segment| {
                        segment.color == text_run.color && segment.is_trailing == is_trailing
                    });
                if !is_open {
                    let next = self.found.glyphs.len();
                    self.found.segments.push(Segment {
                        is_underline,
                        is_trailing,
                        color: text_run.color,
                        font: metrics,
                        formula_depth: formula_depth.filter(|_| is_underline),
                        left: x,
                        right: x,
                        glyphs: next..next,
                    });
                    self.covered.push(Covered {
                        first: offset,
                        last: offset,
                    });
                    is_open = true;
                }
                if let Some(covered) = self.covered.last_mut() {
                    covered.first = covered.first.min(offset);
                    covered.last = covered.last.max(offset);
                }
                let is_crossed = offset
                    .checked_sub(self.line_start)
                    .and_then(|index| self.is_crossed.get(usize::try_from(index).ok()?))
                    .is_some_and(|&is_crossed| is_crossed);
                if is_underline
                    && !run.has_color_glyphs
                    && !is_crossed
                    && let Some(outline) =
                        cache.outline_below_baseline(run.font, font, glyph.id, down)
                {
                    self.found.glyphs.push(CrossingGlyph { outline, x, down });
                    if let Some(segment) = self.found.segments.last_mut() {
                        segment.glyphs.end = self.found.glyphs.len();
                    }
                }
            }
        }
        let mut starts: Vec<u32> = group
            .glyphs_of(run)
            .map(|glyph| start + u32::from(glyph.cluster))
            .collect();
        starts.sort_unstable();
        starts.dedup();
        let ends = starts.iter().skip(1).copied().chain([end]);
        self.cluster_ends.extend(starts.iter().copied().zip(ends));
    }

    /// Returns how far below the baseline the formula at an offset reaches, or `None` when its
    /// underline lies at the height of the text.
    fn formula_depth(&self, offset: u32) -> Option<f64> {
        let next = self
            .formula_depths
            .partition_point(|(range, _)| range.start <= offset);
        let (range, depth) = self.formula_depths.get(next.checked_sub(1)?)?;
        range.contains(&offset).then_some(*depth)
    }

    /// Places the segments on the grapheme clusters of the line and sorts them from left to right.
    ///
    /// The first segment of its kind that reaches the start of a cluster covers the cluster. The
    /// glyphs of a part of a formula all start there and can lie in several runs. The underlines of
    /// the later runs lie right after the first one and have no width, so they join it and it breaks
    /// around their ink too.
    fn place<G: LineGroups + ?Sized>(
        self,
        text: &mut Text<'_, G>,
        characters: &Range<u32>,
        index: usize,
        lines: &[Line],
    ) {
        let Self {
            found,
            mut cluster_ends,
            covered,
            first_segment,
            ..
        } = self;
        if covered.is_empty() {
            return;
        }
        cluster_ends.sort_by_key(|&(start, _)| start);
        let start = text.paragraph_start(lines[index].paragraph);
        let clusters = text.clusters(index, &lines[index]);
        let mut owners = [vec![None; clusters.len()], vec![None; clusters.len()]];
        let owned: Vec<(Option<Range<u32>>, Option<usize>)> = covered
            .iter()
            .zip(&found.segments[first_segment..])
            .enumerate()
            .map(|(position, (covered, segment))| {
                let owners = &mut owners[usize::from(segment.is_underline)];
                let known = cluster_ends.partition_point(|&(start, _)| start <= covered.last);
                let end = known
                    .checked_sub(1)
                    .map(|index| cluster_ends[index])
                    .filter(|&(start, _)| start == covered.last)
                    .map_or(0, |(_, end)| end)
                    .max(covered.last + 1)
                    .min(characters.end);
                let from = covered.first.max(characters.start);
                let next = clusters.partition_point(|cluster| start + cluster.text.start < from);
                let mut owned: Option<Range<u32>> = None;
                let mut earlier = None;
                for (cluster, owner) in clusters[next..].iter().zip(&mut owners[next..]) {
                    let first = start + cluster.text.start;
                    if first >= end {
                        break;
                    }
                    if owner.is_some() {
                        earlier = *owner;
                    } else {
                        *owner = Some(position);
                        let first = owned.map_or(first, |owned| owned.start);
                        owned = Some(first..start + cluster.text.end);
                    }
                }
                (owned, earlier)
            })
            .collect();
        let mut placed: Vec<(f64, Segment)> = Vec::with_capacity(owned.len());
        for (mut segment, (owned, earlier)) in found.segments.drain(first_segment..).zip(owned) {
            let mut key = segment.left;
            if let Some(owned) = owned {
                if let Some(extent) = text.extent(owned, index, lines) {
                    (segment.left, segment.right) = extent;
                    key = segment.left;
                }
            } else if segment.is_underline
                && let Some((owner_key, owner)) = earlier.and_then(|earlier| placed.get(earlier))
            {
                (segment.left, segment.right) = (owner.right, owner.right);
                key = *owner_key;
            }
            placed.push((key, segment));
        }
        placed.sort_by(|(first, _), (second, _)| {
            first
                .partial_cmp(second)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        found
            .segments
            .extend(placed.into_iter().map(|(_, segment)| segment));
        found.lines.push(DecoratedLine {
            index,
            baseline: 0.0,
            x_offset: 0.0,
            segments: first_segment..found.segments.len(),
        });
    }
}

/// A strikethrough or an underline over some segments that touch, before an underline breaks around
/// the ink of glyphs.
///
/// The heights are distances below the baseline.
struct Band {
    color: u32,
    /// The segments from the first of the band to the last, which can hold segments of the other
    /// kind too.
    segments: Range<usize>,
    left: f64,
    right: f64,
    top: f64,
    thickness: f64,
    /// How far below the baseline the ink of the next line may start.
    ///
    /// This is the bottom, except below a formula. There the ink stays away by the descent of the
    /// font, which is more than the space between the bar and the denominator of a fraction, and by
    /// at least one thickness. An underline between two formulas would otherwise look like the bar
    /// of one fraction.
    room_end: f64,
}

impl Band {
    fn bottom(&self) -> f64 {
        self.top + self.thickness
    }
}

/// Segments of one kind that touch and share a color, with heights in pixels below the baseline.
struct TouchingSegments {
    segments: Range<usize>,
    /// The left and right edges without the whitespace at the end of the line.
    covered: Option<(f64, f64)>,
    center: f64,
    thickness: f64,
}

/// Returns the strikethroughs or the underlines of a line at a scale, from left to right.
///
/// A segment strikes through the x-height of the font that its text asks for, at half height. So a
/// strikethrough keeps its height and its thickness where another font draws letters that this one
/// lacks. Segments that touch, share a color and center on the same row of pixels draw as one
/// strikethrough.
///
/// An underline centers where the font of its glyphs asks for it. If it would end below the font's
/// descent there, as in the Arabic system font, it moves up until it ends within the descent, but
/// never closer to the baseline than its own thickness. Underlined segments that touch and share a
/// color draw as one underline, which centers where the lowest underline of their fonts would.
///
/// The underline of a formula with a lower row does not join those of the text around it. It lies as
/// far below the ink of the formula as one in the font that the text asks for lies below the
/// baseline, because the glyphs of a fraction come from a smaller font.
///
/// Both kinds are as thick as the thickest of their segments. They start where the first segment
/// that is no whitespace at the end of the line starts, and are as wide as those segments rounded
/// up to whole points.
fn bands(segments: &[Segment], kind: RectangleKind, scale: f64) -> Vec<Band> {
    let is_underline = kind == RectangleKind::Underline;
    let mut pieces: Vec<TouchingSegments> = Vec::new();
    for (index, segment) in segments.iter().enumerate() {
        if segment.is_underline != is_underline {
            continue;
        }
        let thickness = (segment.font.underline_thickness * scale).ceil().max(1.0);
        let top = if is_underline {
            let position = -segment.font.underline_position * scale;
            let lowest = (segment.font.descent * scale).floor() - thickness;
            let below_baseline = (position - thickness / 2.0)
                .round()
                .min(lowest)
                .max(thickness);
            let formula = segment.formula_depth.unwrap_or(0.0);
            below_baseline + (formula * scale).ceil()
        } else {
            (-segment.font.x_height / 2.0 * scale - thickness / 2.0).round()
        };
        let center = top + thickness / 2.0;
        let own = (!segment.is_trailing).then_some((segment.left, segment.right));
        match pieces.last_mut() {
            Some(piece)
                if continues(&segments[piece.segments.end - 1], segment)
                    && (is_underline || is_same_row(piece.center, center)) =>
            {
                piece.segments.end = index + 1;
                piece.center = piece.center.max(center);
                piece.thickness = piece.thickness.max(thickness);
                piece.covered = match (piece.covered, own) {
                    (Some((left, _)), Some((_, right))) => Some((left, right)),
                    (covered, own) => covered.or(own),
                };
            }
            _ => pieces.push(TouchingSegments {
                segments: index..index + 1,
                covered: own,
                center,
                thickness,
            }),
        }
    }
    pieces
        .into_iter()
        .filter_map(|piece| {
            let (left, right) = piece.covered?;
            let width = (right - left - WIDTH_ERROR).ceil();
            let top = (piece.center - piece.thickness / 2.0) / scale;
            let thickness = piece.thickness / scale;
            let bottom = top + thickness;
            let room_end = segments[piece.segments.clone()]
                .iter()
                .filter(|segment| segment.formula_depth.is_some())
                .map(|segment| bottom + segment.font.descent.max(thickness))
                .fold(bottom, f64::max);
            (width.abs() > 0.5).then(|| Band {
                color: segments[piece.segments.start].color,
                left,
                right: left + width,
                top,
                thickness,
                room_end,
                segments: piece.segments,
            })
        })
        .collect()
}

/// The error in points of adding advances, which does not round a whole width up.
const WIDTH_ERROR: f64 = 0.0001;

/// Returns whether two centers of strikethroughs, which lie on whole or half pixels, are the same.
fn is_same_row(center: f64, other: f64) -> bool {
    (center - other).abs() < 0.25
}

/// Returns whether a segment touches the one before it, shares its color and lies below the same
/// depth of a formula, if any.
fn continues(previous: &Segment, segment: &Segment) -> bool {
    let depth = |segment: &Segment| segment.formula_depth.map(f64::to_bits);
    previous.color == segment.color
        && depth(previous) == depth(segment)
        && (previous.right - segment.left).abs() < TOUCHING_DISTANCE
}

/// Returns the parts of an underline from `left` to `right` that some stretches of ink leave, apart
/// from parts narrower than three quarters of its thickness.
fn parts_beside(ink: &[(f64, f64)], (left, right): (f64, f64), thickness: f64) -> Vec<(f64, f64)> {
    let mut parts = Vec::new();
    let mut add = |left: f64, right: f64| {
        if right - left >= thickness * 0.75 {
            parts.push((left, right));
        }
    };
    let mut start = left;
    for &(ink_left, ink_right) in ink {
        if ink_right <= start || ink_left >= right {
            continue;
        }
        if ink_left > start {
            add(start, ink_left);
        }
        start = start.max(ink_right);
    }
    if start < right {
        add(start, right);
    }
    parts
}

/// The ink of glyphs between two heights, found once for each outline and pair of heights.
///
/// An underline often breaks around the same few glyphs many times, such as the g, p and y of a
/// long link.
#[derive(Default)]
struct InkExtents(HashMap<(usize, u64, u64), Option<(f64, f64)>>);

impl InkExtents {
    fn of(&mut self, outline: &Arc<Outline>, (low, high): (f64, f64)) -> Option<(f64, f64)> {
        let key = (Arc::as_ptr(outline).addr(), low.to_bits(), high.to_bits());
        *self
            .0
            .entry(key)
            .or_insert_with(|| outline.extent_between(low, high))
    }
}

/// Returns the parts of the underlined formulas on a line whose identities are among `formulas`, in
/// the order of the text, with how far below the baseline the ink of the whole formula reaches on
/// that line.
fn formula_depths<G: LineGroups + ?Sized>(
    text: &Text<'_, G>,
    line: &Line,
    formulas: &[u32],
    cache: &mut GlyphInkCache,
) -> Vec<(Range<u32>, f64)> {
    if formulas.is_empty() {
        return Vec::new();
    }
    let start = text.paragraph_start(line.paragraph);
    let baseline = line.baseline - line.y_offset;
    let mut found: Vec<(u32, Range<u32>, f64)> = Vec::new();
    for (group, part) in parts(text.line_groups(line.paragraph), line) {
        for inline_box in group.inline_boxes_of(&part) {
            let first = start + inline_box.text_start;
            if inline_box.is_attachment
                || formulas.binary_search(&inline_box.object_id).is_err()
                || !run_at(text.runs, first).is_some_and(|run| run.is_underlined)
            {
                continue;
            }
            let mut depth = 0.0_f64;
            for slot in indices(inline_box.first_run, inline_box.run_count) {
                let Some((run, font)) = group
                    .run(slot)
                    .and_then(|run| Some((run, text.font(run.font)?)))
                else {
                    continue;
                };
                let mut offsets = group.vertical_offsets_of(&run);
                for glyph in group.glyphs_of(&run) {
                    let down = f64::from(offsets.next().unwrap_or(0.0));
                    if let Some(ink) = cache.ink(run.font, font, glyph.id) {
                        depth = depth.max(down - ink.bottom);
                    }
                }
            }
            for index in indices(inline_box.first_rectangle, inline_box.rectangle_count) {
                if let Some(rule) = group.rectangle(index) {
                    depth = depth.max(f64::from(rule.y) + f64::from(rule.height) - baseline);
                }
            }
            let range = first..first + inline_box.text_length;
            found.push((inline_box.object_id, range, depth));
        }
    }
    let mut deepest: HashMap<u32, f64> = HashMap::new();
    for (formula, _, depth) in &found {
        let deepest = deepest.entry(*formula).or_default();
        *deepest = deepest.max(*depth);
    }
    found.sort_by_key(|(_, range, _)| range.start);
    found
        .into_iter()
        .map(|(formula, range, depth)| (range, deepest.get(&formula).copied().unwrap_or(depth)))
        .collect()
}

fn is_decorated(run: &TextRun) -> bool {
    run.is_struck || run.is_underlined
}

/// Returns whether a stretch of text holds struck or underlined characters.
fn holds_decorated(runs: &[TextRun], range: &Range<u32>) -> bool {
    let first = runs.partition_point(|run| run.end <= range.start);
    let mut start = range.start;
    runs[first..]
        .iter()
        .take_while(|run| {
            let is_inside = start < range.end;
            start = run.end;
            is_inside
        })
        .any(is_decorated)
}

/// Returns the offset where the whitespace at the end of some text starts.
fn trimmed_end<G: LineGroups + ?Sized>(text: &Text<'_, G>, range: &Range<u32>) -> u32 {
    let mut end = range.end;
    while end > range.start
        && text
            .unit(end - 1)
            .and_then(|unit| char::from_u32(u32::from(unit)))
            .is_some_and(char::is_whitespace)
    {
        end -= 1;
    }
    end
}

/// Returns whether an underline runs through the ink of each character of a line.
///
/// The first character of a grapheme cluster decides for all of them. A mark that another font
/// draws has a glyph run of its own, which starts inside the cluster.
fn crossed_characters<G: LineGroups + ?Sized>(
    text: &mut Text<'_, G>,
    index: usize,
    line: &Line,
    characters: &Range<u32>,
) -> Vec<bool> {
    let start = text.paragraph_start(line.paragraph);
    let clusters = text.clusters(index, line).iter();
    let starts: Vec<u32> = clusters.map(|cluster| start + cluster.text.start).collect();
    let mut starts = starts.into_iter().peekable();
    let mut is_inside_crossed = false;
    characters
        .clone()
        .map(|offset| {
            while let Some(first) = starts.next_if(|&first| first <= offset) {
                is_inside_crossed = text.character(first).is_some_and(is_crossed);
            }
            is_inside_crossed
        })
        .collect()
}

/// Returns whether an underline runs through the ink of a grapheme cluster that starts with a
/// character rather than breaking around it.
///
/// Underlines run through Han, kana and Hangul, and break around Chinese and Japanese punctuation,
/// fullwidth Latin letters and symbols such as ㈱ (iOS 27.2 simulator, 2026-12-20).
fn is_crossed(character: char) -> bool {
    matches!(
        character,
        '\u{1100}'..='\u{11FF}'
            | '\u{3041}'..='\u{3096}'
            | '\u{309D}'..='\u{309F}'
            | '\u{30A1}'..='\u{30FA}'
            | '\u{30FD}'..='\u{30FF}'
            | '\u{3131}'..='\u{318E}'
            | '\u{31F0}'..='\u{31FF}'
            | '\u{3200}'..='\u{321E}'
            | '\u{3260}'..='\u{327E}'
            | '\u{32D0}'..='\u{32FE}'
            | '\u{3300}'..='\u{3357}'
            | '\u{A960}'..='\u{A97F}'
            | '\u{AC00}'..='\u{D7A3}'
            | '\u{D7B0}'..='\u{D7FB}'
            | '\u{FF66}'..='\u{FF6F}'
            | '\u{FF71}'..='\u{FF9D}'
            | '\u{FFA0}'..='\u{FFDC}'
            | '\u{1B000}'..='\u{1B16F}'
    ) || CodePointSetData::new::<Ideographic>().contains(character)
}
