//! Finds where the carets, the characters and the selection of a laid-out element lie.
//!
//! [`Geometry`](crate::geometry::Geometry) answers these questions for one paragraph and for the
//! box of each line. Here the paragraphs of an element answer together. A point finds the line whose
//! ink it touches, also where the ink of two lines lies closely. The cells of a table row answer one
//! by one, so that a selection never reaches into the next column.

use std::ops::Range;

use crate::attributed_text::ends_line;
use crate::block_text::BlockText;
use crate::display_list::WritingDirection;
use crate::document::{FadingLine, FadingLines, Frame};
use crate::element_layout::LaidOutElement;
use crate::font_state::{CheckedLineGroups, ParagraphLayout};
use crate::fragment::Line;
use crate::geometry::{Affinity, GraphemeEdges, LineGroups, Point, Position, Rect};
use crate::shape::narrow;
use crate::text_units::TextUnits;

/// How far apart in points two edges can lie and still count as one, which allows for the `f32`
/// values of a display list.
const TOLERANCE: f64 = 0.01;

/// The part of a selection on one line, in one direction.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelectionArea {
    /// The index of the line that the area lies on.
    pub line: usize,
    /// The area, as high as what the line holds.
    pub frame: Frame,
    /// Whether the text of the area runs from right to left, which can differ from its paragraph.
    ///
    /// A selection that starts in such text starts at the right edge of the area, and one that ends
    /// there ends at the left edge.
    pub is_right_to_left: bool,
    /// Whether the area holds the start of the selected range.
    pub contains_start: bool,
    /// Whether the area holds the end of the selected range.
    pub contains_end: bool,
}

/// The lines of an element, or of one cell of a table row, which lie below one another.
#[derive(Clone, Debug)]
struct Stack {
    lines: Range<usize>,
    text: Range<u32>,
    /// The left and right edges of the area that the lines fill.
    columns: Range<f64>,
}

/// A grapheme cluster or a formula on a line, with its left and right edges.
#[derive(Clone, Debug)]
struct Cluster {
    text: Range<u32>,
    left: f64,
    right: f64,
}

/// A part of a selection before it takes the heights of its line.
struct Part {
    line: usize,
    left: f64,
    right: f64,
    direction: WritingDirection,
    contains_start: bool,
    contains_end: bool,
}

/// The carets, the characters and the selection of a laid-out element.
///
/// Offsets count UTF-16 code units in the text of the element, and distances count from its top
/// left corner. The upstream position of an offset where a line wraps lies at the end of that line,
/// and the downstream one at the start of the next.
#[derive(Debug)]
pub struct ElementGeometry<'a> {
    element: &'a LaidOutElement,
    units: TextUnits<'a>,
    stacks: Vec<Stack>,
}

impl<'a> ElementGeometry<'a> {
    /// Takes an element that fills an area of this width.
    ///
    /// A selection that goes on after a line reaches the edge of that area, or of the column in a
    /// table row.
    #[must_use]
    pub fn new(element: &'a LaidOutElement, width: f64) -> Self {
        Self {
            units: TextUnits::new(&element.text, None),
            stacks: stacks(element, width),
            element,
        }
    }

    /// Returns the caret position that lies closest to a point.
    ///
    /// The height of the point finds a line, or the closest one. A point in a table row finds the
    /// closest column first. In a formula, only its start and its end have a caret.
    #[must_use]
    pub fn position_at(&self, x: f64, y: f64) -> Position {
        let Some(stack) = self.stack_at(x) else {
            return Position::default();
        };
        match self.line_at(stack, y) {
            Some(line) => self.position_on(stack, line, x),
            None => downstream(stack.text.start),
        }
    }

    /// Returns the line at the height of a point, or the closest one, in the column of a table row
    /// that is closest to the point. The result is `None` without lines.
    #[must_use]
    pub fn line_closest_to(&self, x: f64, y: f64) -> Option<usize> {
        self.line_at(self.stack_at(x)?, y)
    }

    /// Returns the caret position on a line that lies closest to a distance from the left, or the
    /// start of the text when there is no such line.
    #[must_use]
    pub fn position_on_line(&self, line: usize, x: f64) -> Position {
        self.stack_with_line(line)
            .map_or_else(Position::default, |stack| self.position_on(stack, line, x))
    }

    /// Returns where a caret that moves up or down arrives on a line, which is never inside a character.
    ///
    /// A line can start or end inside a character, such as before an accent that has no room beside its
    /// letter. The caret then goes to the end of that character that lies on the line. When neither
    /// does, it goes past the character.
    pub(crate) fn position_moved_to(&self, line: usize, x: f64, is_below: bool) -> Position {
        let place = self.position_on_line(line, x);
        let character = self.units.character_with(place.offset);
        let Some(held) = character.filter(|held| held.start < place.offset) else {
            return place;
        };
        let [start, end] = [held.start, held.end].map(downstream);
        let on_line = [start, end]
            .into_iter()
            .find(|edge| self.line_of(*edge) == Some(line));
        on_line.unwrap_or(if is_below { end } else { start })
    }

    /// Returns the grapheme cluster or the formula under a point, or the closest one on the line that
    /// the height of the point finds.
    ///
    /// Where text of both directions shares a line, the closest caret can belong to a letter that
    /// lies elsewhere, so this looks for the letter itself. The result is `None` without text.
    #[must_use]
    pub fn character_at(&self, x: f64, y: f64) -> Option<Range<u32>> {
        let stack = self.stack_at(x)?;
        let line = self.line_at(stack, y)?;
        let clusters: Vec<Cluster> = self
            .clusters(line)
            .into_iter()
            .filter(|cluster| self.is_visible(cluster))
            .collect();
        let spanning = clusters
            .iter()
            .find(|cluster| cluster.left <= x && x <= cluster.right);
        if let Some(cluster) = spanning {
            return self.units.character_with(cluster.text.start);
        }
        let distance = |character: &Range<u32>| {
            overlapping(&clusters, character)
                .map(|cluster| (cluster.left - x).max(x - cluster.right).max(0.0))
                .fold(f64::INFINITY, f64::min)
        };
        let caret = self.position_on(stack, line, x).offset;
        [Some(caret), caret.checked_sub(1)]
            .into_iter()
            .flatten()
            .filter(|offset| stack.text.contains(offset))
            .filter_map(|offset| self.units.character_with(offset))
            .min_by(|first, second| distance(first).total_cmp(&distance(second)))
    }

    /// Returns the left and right edges of the grapheme clusters between two distances from the left, with
    /// their text. They lie on the line that a height finds, or on such a line of each column in a
    /// table row.
    ///
    /// A formula can have several parts here, as the display list places them. The call reads each of
    /// these lines once.
    #[must_use]
    pub fn clusters_between(&self, columns: &Range<f64>, y: f64) -> Vec<(Range<u32>, Range<f64>)> {
        let overlaps = |edges: &Range<f64>| edges.start < columns.end && edges.end > columns.start;
        self.stacks
            .iter()
            .filter(|stack| overlaps(&stack.columns))
            .filter_map(|stack| self.line_at(stack, y))
            .flat_map(|line| self.clusters(line))
            .filter(|cluster| self.is_visible(cluster))
            .map(|cluster| (cluster.text, cluster.left..cluster.right))
            .filter(|(_, edges)| overlaps(edges))
            .collect()
    }

    /// Returns the caret of a position as a frame without width, or `None` without a line.
    ///
    /// White space at the end of a line in a table can reach past its column, and the caret after it
    /// stays at the edge of the column.
    #[must_use]
    pub fn caret_frame(&self, position: Position) -> Option<Frame> {
        let stack = self.stack_with(position.offset)?;
        let position = self.kept_position(stack, position);
        let line = self.line_with(position)?;
        let (paragraph, start) = self.paragraph_with(position)?;
        let groups = CheckedLineGroups::new(&paragraph.display_list);
        let local = Position {
            offset: position.offset - start,
            ..position
        };
        let caret = groups.geometry().caret_rect(local)?;
        let x = self.kept_in_column(stack, f64::from(caret.x) + self.lines()[line].x_offset);
        let (top, bottom) = self.heights(line);
        Some(Frame {
            left: x,
            top,
            right: x,
            bottom,
        })
    }

    /// Returns the index of the line that the caret of a position lies on, or `None` without lines.
    #[must_use]
    pub fn line_of(&self, position: Position) -> Option<usize> {
        let stack = self.stack_with(position.offset)?;
        self.line_with(self.kept_position(stack, position))
    }

    /// Returns the text on a line without the character that ends the line, or `None` when there is
    /// no such line.
    ///
    /// A formula that wraps lies on several lines, and the range holds all of it, as it does for a
    /// grapheme cluster that is longer than a line.
    #[must_use]
    pub fn line_range(&self, line: usize) -> Option<Range<u32>> {
        let stack = self.stack_with_line(line)?;
        let start = self.lines()[line].text_start;
        let next = Some(line + 1).filter(|next| stack.lines.contains(next));
        let end = next.map_or(stack.text.end, |next| self.lines()[next].text_start);
        let ends_line = end > start && self.ends_line(end - 1);
        let end = if ends_line { end - 1 } else { end };
        let character = |offset| self.units.character_with(offset);
        let start = character(start).map_or(start, |held| held.start);
        let held = character(end).filter(|held| held.start < end);
        Some(start..held.map_or(end, |held| held.end))
    }

    /// Returns the line below another one, or above it, or `None` where the element or the cell of
    /// the table ends.
    #[must_use]
    pub fn line_beside(&self, line: usize, is_below: bool) -> Option<usize> {
        let stack = self.stack_with_line(line)?;
        let next = if is_below {
            line.checked_add(1)
        } else {
            line.checked_sub(1)
        };
        next.filter(|next| stack.lines.contains(next))
    }

    /// Returns the first line for a caret that comes from above, or the last one for a caret that
    /// comes from below. In a table row, it is a line of the column that is closest to `x`.
    #[must_use]
    pub fn line_entered(&self, is_from_above: bool, x: f64) -> Option<usize> {
        let lines = &self.stack_at(x)?.lines;
        let line = if is_from_above {
            Some(lines.start)
        } else {
            lines.end.checked_sub(1)
        };
        line.filter(|line| lines.contains(line))
    }

    /// Returns what a selection of a range covers on the lines that lie in some heights.
    ///
    /// The areas come line by line, and those of a line from left to right. In a table row, they
    /// come cell by cell. The start of the range lies on the line of the text after it, and its end
    /// on that of the text before it. A range that holds the end of a line covers the rest of the
    /// line, and one that started above it also the indent before its text.
    #[must_use]
    pub fn selection_areas(&self, range: &Range<u32>, heights: &Range<f64>) -> Vec<SelectionArea> {
        self.stacks
            .iter()
            .flat_map(|stack| self.areas_in(stack, range, heights))
            .collect()
    }

    fn lines(&self) -> &'a [Line] {
        &self.element.layout.fragment.lines
    }

    fn text(&self) -> &'a BlockText {
        &self.element.text
    }

    fn is_row(&self) -> bool {
        !self.text().cells.is_empty()
    }

    /// Returns the cell whose column is closest to a distance from the left, or all lines of any
    /// other element.
    fn stack_at(&self, x: f64) -> Option<&Stack> {
        let distance = |stack: &Stack| {
            (stack.columns.start - x)
                .max(x - stack.columns.end)
                .max(0.0)
        };
        self.stacks
            .iter()
            .min_by(|first, second| distance(first).total_cmp(&distance(second)))
    }

    /// Returns the cell that holds an offset, where that of a tab belongs to the cell before it.
    fn stack_with(&self, offset: u32) -> Option<&Stack> {
        let next = self
            .stacks
            .partition_point(|stack| stack.text.start <= offset);
        self.stacks.get(next.saturating_sub(1))
    }

    fn stack_with_line(&self, line: usize) -> Option<&Stack> {
        self.stacks.iter().find(|stack| stack.lines.contains(&line))
    }

    fn heights(&self, line: usize) -> (f64, f64) {
        heights_of(&self.lines()[line])
    }

    /// Returns the line that holds a height, or the closest one.
    fn line_at(&self, stack: &Stack, y: f64) -> Option<usize> {
        let lines = &self.lines()[stack.lines.clone()];
        let (first, last) = (lines.first()?, lines.last()?);
        let holding = lines
            .iter()
            .position(|line| line.held.0 <= y && y < line.held.1);
        let nearest = y.min(last.bottom() - 0.5).max(first.top);
        let index = holding.unwrap_or_else(|| {
            let below = lines.iter().position(|line| line.bottom() > nearest);
            below.unwrap_or(lines.len() - 1)
        });
        Some(stack.lines.start + index)
    }

    /// Returns a position in the text of a cell or an element, which is downstream where a paragraph
    /// starts, because no caret of the paragraph lies on the line above it.
    fn kept_position(&self, stack: &Stack, position: Position) -> Position {
        let offset = position.offset.clamp(stack.text.start, stack.text.end);
        let follows_line = offset > stack.text.start && !self.ends_line(offset - 1);
        Position {
            offset,
            affinity: if follows_line {
                position.affinity
            } else {
                Affinity::Downstream
            },
        }
    }

    /// Returns the line of a position that [`Self::kept_position`] returned.
    fn line_with(&self, position: Position) -> Option<usize> {
        let stack = self.stack_with(position.offset)?;
        let held = held_offset(position);
        let lines = &self.lines()[stack.lines.clone()];
        let next = lines.partition_point(|line| line.text_start <= held);
        (!lines.is_empty()).then(|| stack.lines.start + next.saturating_sub(1))
    }

    /// Returns the paragraph of a position that [`Self::kept_position`] returned, with the offset of
    /// its start.
    fn paragraph_with(&self, position: Position) -> Option<(&'a ParagraphLayout, u32)> {
        let paragraphs = &self.element.layout.paragraphs;
        let held = held_offset(position);
        let next = paragraphs.partition_point(|paragraph| paragraph.range.start <= held);
        let paragraph = paragraphs.get(next.saturating_sub(1))?;
        Some((paragraph, paragraph.range.start.min(position.offset)))
    }

    /// Returns whether the code unit at an offset ends a line, unless it stands in a formula, where
    /// U+2028 is a symbol.
    fn ends_line(&self, offset: u32) -> bool {
        let unit = usize::try_from(offset)
            .ok()
            .and_then(|offset| self.text().text.get(offset));
        unit.is_some_and(|&unit| ends_line(unit)) && self.formula_with(offset).is_none()
    }

    /// Returns the formula that holds the code unit at an offset.
    fn formula_with(&self, offset: u32) -> Option<&'a Range<u32>> {
        let formulas = &self.text().formulas;
        let next = formulas.partition_point(|formula| formula.range.end <= offset);
        let formula = &formulas.get(next)?.range;
        (formula.start <= offset).then_some(formula)
    }

    /// Returns a distance from the left, moved to the closer edge of the column in a table row.
    fn kept_in_column(&self, stack: &Stack, x: f64) -> f64 {
        if self.is_row() {
            x.max(stack.columns.start).min(stack.columns.end)
        } else {
            x
        }
    }

    fn is_visible(&self, cluster: &Cluster) -> bool {
        cluster.text.end > cluster.text.start && !self.ends_line(cluster.text.end - 1)
    }

    /// Returns the clusters of a line in the order of the text.
    fn clusters(&self, line: usize) -> Vec<Cluster> {
        clusters_of(self.element, line)
    }

    /// Returns the caret position on a line of a cell or an element that lies closest to a distance
    /// from the left.
    fn position_on(&self, stack: &Stack, index: usize, x: f64) -> Position {
        let line = &self.lines()[index];
        let found = self.closest_position(index, x).map(|position| Position {
            offset: position.offset.clamp(stack.text.start, stack.text.end),
            ..position
        });
        let position = found.unwrap_or_else(|| downstream(line.text_start));
        let position = self.position_beside_formula(index, position, x);
        self.position_at_column_edge(stack, index, position, x)
    }

    /// Returns the position that the display list of a line finds, in the text of the element.
    ///
    /// The height lies above the next line of the paragraph where the boxes of the two overlap.
    fn closest_position(&self, index: usize, x: f64) -> Option<Position> {
        let lines = self.lines();
        let line = &lines[index];
        let paragraph = self.element.layout.paragraphs.get(line.paragraph)?;
        let groups = CheckedLineGroups::new(&paragraph.display_list);
        let read = |line: &Line| groups.group(line.line_group)?.line(line.line);
        let row = read(line)?;
        let below = lines
            .get(index + 1)
            .filter(|below| below.paragraph == line.paragraph)
            .and_then(read);
        let bottom = row.top + row.height;
        let bottom = below.map_or(bottom, |below| bottom.min(below.top));
        let point = Point {
            x: narrow(x - line.x_offset),
            y: f32::midpoint(row.top, bottom.max(row.top)),
        };
        let position = groups.geometry().closest_position(point)?;
        Some(Position {
            offset: paragraph.range.start + position.offset,
            ..position
        })
    }

    /// Returns a position, moved to the closer end of the formula that it lies in.
    ///
    /// The display list does so itself for a formula that it typesets, but not for one that shows
    /// its source.
    fn position_beside_formula(&self, line: usize, position: Position, x: f64) -> Position {
        let Some(formula) = self
            .formula_with(position.offset)
            .filter(|formula| formula.start < position.offset)
        else {
            return position;
        };
        let start = downstream(formula.start);
        let end = Position {
            offset: formula.end,
            affinity: Affinity::Upstream,
        };
        let clusters = self.clusters(line);
        let edges = overlapping(&clusters, formula)
            .map(|cluster| (cluster.left, cluster.right))
            .reduce(|hull, edges| (hull.0.min(edges.0), hull.1.max(edges.1)));
        let is_on_line = self.line_of(start) == Some(line) && self.line_of(end) == Some(line);
        let is_near_start = match (edges, self.caret_frame(start)) {
            (Some((left, right)), Some(caret)) if is_on_line => {
                (x - left < right - x) == (caret.left - left < right - caret.left)
            }
            _ => position.offset - formula.start < formula.end - position.offset,
        };
        if is_near_start { start } else { end }
    }

    /// Returns a position on a line of a table cell, or the last one on the line when its caret, which
    /// stays at the edge of the column, lies closer to a distance from the left.
    fn position_at_column_edge(
        &self,
        stack: &Stack,
        line: usize,
        position: Position,
        x: f64,
    ) -> Position {
        if !self.is_row() {
            return position;
        }
        let end = if line + 1 < stack.lines.end {
            let next = self.lines()[line + 1].text_start;
            next - u32::from(self.ends_line(next - 1))
        } else {
            stack.text.end
        };
        if self
            .formula_with(end)
            .is_some_and(|formula| formula.start < end)
        {
            return position;
        }
        let last = Position {
            offset: end,
            affinity: Affinity::Upstream,
        };
        let x_of = |position| self.caret_frame(position).map(|caret| caret.left);
        match (x_of(position), x_of(last)) {
            (Some(found), Some(edge))
                if (edge <= stack.columns.start || edge >= stack.columns.end)
                    && (edge - x).abs() < (found - x).abs() =>
            {
                last
            }
            _ => position,
        }
    }

    /// Returns the areas of a selection on the lines of a cell or an element.
    fn areas_in(
        &self,
        stack: &Stack,
        range: &Range<u32>,
        heights: &Range<f64>,
    ) -> Vec<SelectionArea> {
        let part = range.start.max(stack.text.start)..range.end.min(stack.text.end);
        let is_shown = |&line: &usize| {
            let (top, bottom) = self.heights(line);
            top < heights.end && bottom > heights.start
        };
        let mut shown = stack.lines.clone().filter(is_shown);
        let (Some(first), false) = (shown.next(), part.is_empty()) else {
            return Vec::new();
        };
        let shown = first..shown.next_back().unwrap_or(first) + 1;
        let lines = self.lines();
        (lines[shown.start].paragraph..=lines[shown.end - 1].paragraph)
            .flat_map(|paragraph| self.parts_of(paragraph, stack, &part, &shown))
            .map(|found| {
                let (top, bottom) = self.heights(found.line);
                let (left, right) = self.reach(stack, &part, &found);
                SelectionArea {
                    line: found.line,
                    frame: Frame {
                        left,
                        top,
                        right: right.max(left),
                        bottom,
                    },
                    is_right_to_left: found.direction == WritingDirection::RightToLeft,
                    contains_start: found.contains_start && part.start == range.start,
                    contains_end: found.contains_end && part.end == range.end,
                }
            })
            .collect()
    }

    /// Returns the parts of a selection on the shown lines of one paragraph.
    ///
    /// The geometry of a paragraph also returns the lines of the two ends when they do not show, and
    /// those are left out here.
    fn parts_of(
        &self,
        index: usize,
        stack: &Stack,
        range: &Range<u32>,
        shown: &Range<usize>,
    ) -> Vec<Part> {
        let Some(paragraph) = self.element.layout.paragraphs.get(index) else {
            return Vec::new();
        };
        let start = paragraph.range.start;
        let selected = range.start.max(start)..range.end.min(paragraph.range.end);
        let lines = self.lines();
        let above = |paragraph| {
            let lines = &lines[shown.clone()];
            shown.start + lines.partition_point(|line| line.paragraph < paragraph)
        };
        let shown = above(index)..above(index + 1);
        let groups = CheckedLineGroups::new(&paragraph.display_list);
        let rows: Vec<(usize, f32, f32)> = shown
            .filter_map(|index| {
                let line = &lines[index];
                let row = groups.group(line.line_group)?.line(line.line)?;
                Some((index, row.top, row.top + row.height))
            })
            .collect();
        let (Some(first), Some(last), false) = (rows.first(), rows.last(), selected.is_empty())
        else {
            return Vec::new();
        };
        let visible = Rect {
            y: first.1,
            height: last.2 - first.1,
            ..Rect::default()
        };
        let mut rects = Vec::new();
        let local = selected.start - start..selected.end - start;
        groups
            .geometry()
            .selection_rects(local, visible, &mut rects);
        let mut parts: Vec<Part> = rects
            .into_iter()
            .filter_map(|selected| {
                let middle = selected.rect.y + selected.rect.height / 2.0;
                if middle >= last.2 {
                    return None;
                }
                let next = rows.partition_point(|row| row.1 <= middle);
                let &(line, ..) = rows.get(next.checked_sub(1)?)?;
                let left = f64::from(selected.rect.x) + lines[line].x_offset;
                Some(Part {
                    line,
                    left,
                    right: left + f64::from(selected.rect.width),
                    direction: selected.direction,
                    contains_start: selected.contains_start && range.start >= start,
                    contains_end: selected.contains_end && range.end <= paragraph.range.end,
                })
            })
            .collect();
        let starts_above = range.start < start;
        let is_first = first.0 == stack.lines.start || lines[first.0 - 1].paragraph != index;
        if starts_above && is_first {
            self.cover_indent(first.0, stack, &mut parts);
        }
        parts
    }

    /// Runs the selection on the first line of a paragraph over the indent before its text.
    ///
    /// The paragraph lies in a display list of its own, which cannot tell that the selection started
    /// above it.
    fn cover_indent(&self, index: usize, stack: &Stack, parts: &mut Vec<Part>) {
        let line = &self.lines()[index];
        let count = parts.iter().take_while(|part| part.line == index).count();
        let on_line = &mut parts[..count];
        let is_right_to_left = line.is_right_to_left;
        let edge = if is_right_to_left {
            let reach = on_line.iter().map(|part| part.right);
            reach.fold(line.reach, f64::max)
        } else {
            let start = on_line.iter().map(|part| part.left);
            start.fold(line.left, f64::min)
        };
        let is_indented = if is_right_to_left {
            edge < stack.columns.end
        } else {
            edge > stack.columns.start
        };
        if !is_indented {
            return;
        }
        let outer = if is_right_to_left {
            on_line.last_mut()
        } else {
            on_line.first_mut()
        };
        match outer {
            Some(last)
                if is_right_to_left
                    && last.direction == WritingDirection::RightToLeft
                    && last.right >= edge - TOLERANCE =>
            {
                last.right = stack.columns.end;
            }
            Some(first)
                if !is_right_to_left
                    && first.direction == WritingDirection::LeftToRight
                    && first.left <= edge + TOLERANCE =>
            {
                first.left = stack.columns.start;
            }
            Some(_) => {
                let (at, left, right) = if is_right_to_left {
                    (count, edge, stack.columns.end)
                } else {
                    (0, stack.columns.start, edge)
                };
                parts.insert(
                    at,
                    Part {
                        line: index,
                        left,
                        right,
                        direction: if is_right_to_left {
                            WritingDirection::RightToLeft
                        } else {
                            WritingDirection::LeftToRight
                        },
                        contains_start: false,
                        contains_end: false,
                    },
                );
            }
            None => {}
        }
    }

    /// Returns the left and right edges of a part of a selection.
    ///
    /// In a table row, it stays in its column, and it reaches the side where the line ends when the
    /// selection goes on in the cell. The lines of a cell can end before that side, because they are
    /// as wide as their text until they wrap.
    fn reach(&self, stack: &Stack, range: &Range<u32>, part: &Part) -> (f64, f64) {
        if !self.is_row() {
            return (part.left, part.right.min(stack.columns.end));
        }
        let left = self.kept_in_column(stack, part.left);
        let right = self.kept_in_column(stack, part.right);
        let next = part.line + 1;
        let lines = self.lines();
        let goes_on = stack.lines.contains(&next) && {
            let start = lines[next].text_start;
            range.end > start || range.end == start && start > 0 && self.ends_line(start - 1)
        };
        let line = &lines[part.line];
        if goes_on && line.is_right_to_left && part.left <= line.left + TOLERANCE {
            (stack.columns.start, right)
        } else if goes_on
            && !line.is_right_to_left
            && part.right >= line.left + line.width - TOLERANCE
        {
            (left, stack.columns.end)
        } else {
            (left, right)
        }
    }
}

impl FadingLines for LaidOutElement {
    fn count(&self) -> usize {
        self.layout.fragment.lines.len()
    }

    fn line(&self, index: usize) -> FadingLine {
        let line = &self.layout.fragment.lines[index];
        let (top, bottom) = heights_of(line);
        FadingLine {
            text_start: line.text_start,
            top,
            bottom,
        }
    }

    fn clusters(&self, index: usize) -> Vec<(Range<u32>, Range<f64>)> {
        clusters_of(self, index)
            .into_iter()
            .map(|cluster| (cluster.text, cluster.left..cluster.right))
            .collect()
    }
}

/// Returns the heights that the carets and the selection cover on a line, which are those that the
/// line holds, or its box when other lines hold all of it.
fn heights_of(line: &Line) -> (f64, f64) {
    if line.held.0 < line.held.1 {
        line.held
    } else {
        (line.top, line.bottom())
    }
}

/// Returns the clusters of a line of an element in the order of the text.
fn clusters_of(element: &LaidOutElement, line: usize) -> Vec<Cluster> {
    let line = &element.layout.fragment.lines[line];
    let Some(paragraph) = element.layout.paragraphs.get(line.paragraph) else {
        return Vec::new();
    };
    let start = paragraph.range.start;
    let mut edges: Vec<GraphemeEdges> = Vec::new();
    CheckedLineGroups::new(&paragraph.display_list)
        .geometry()
        .grapheme_edges(line.line_group, line.line, &mut edges);
    edges
        .into_iter()
        .map(|cluster| Cluster {
            text: start + cluster.text.start..start + cluster.text.end,
            left: f64::from(cluster.start.min(cluster.end)) + line.x_offset,
            right: f64::from(cluster.start.max(cluster.end)) + line.x_offset,
        })
        .collect()
}

/// Returns the lines of each cell of a table row, or all lines of any other element.
fn stacks(element: &LaidOutElement, width: f64) -> Vec<Stack> {
    let lines = &element.layout.fragment.lines;
    let cells = &element.text.cells;
    if cells.is_empty() {
        return vec![Stack {
            lines: 0..lines.len(),
            text: 0..u32::try_from(element.text.text.len()).unwrap_or(u32::MAX),
            columns: 0.0..width.max(0.0),
        }];
    }
    let first_line = |cell: usize| {
        cells.get(cell).map_or(lines.len(), |cell| {
            lines.partition_point(|line| line.text_start < cell.range.start)
        })
    };
    (0..)
        .zip(cells)
        .zip(&*element.cells)
        .map(|((index, cell), place)| Stack {
            lines: first_line(index)..first_line(index + 1),
            text: cell.range.clone(),
            columns: place.left..place.left + place.width,
        })
        .collect()
}

/// Returns the clusters that share text with a range, given the clusters of a line.
fn overlapping<'a>(
    clusters: &'a [Cluster],
    range: &'a Range<u32>,
) -> impl Iterator<Item = &'a Cluster> {
    clusters
        .iter()
        .filter(move |cluster| cluster.text.start < range.end && cluster.text.end > range.start)
}

/// Returns the offset of a code unit on the line of a position, which stands before the position when
/// that is upstream.
fn held_offset(position: Position) -> u32 {
    match position.affinity {
        Affinity::Downstream => position.offset,
        Affinity::Upstream => position.offset.saturating_sub(1),
    }
}

fn downstream(offset: u32) -> Position {
    Position {
        offset,
        affinity: Affinity::Downstream,
    }
}
