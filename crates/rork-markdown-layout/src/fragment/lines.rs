//! How the paragraphs of a fragment stack, and the heights that each line holds.

use super::{INK_TOLERANCE, LayoutFragment, Line, POSITION_ERROR, Paragraph, TextRun, run_at};
use crate::display_list::{self, WritingDirection};
use crate::geometry::LineGroups;
use crate::typesetter;

/// The lines of the paragraphs one below the other, before their ink moves them apart.
pub(super) struct Stack {
    entries: Vec<Entry>,
    lines: Vec<StackedLine>,
    last_paragraph_spacing: f64,
}

/// A paragraph, or the empty line after the separator that ends the last one.
struct Entry {
    /// The index of the paragraph whose display list holds the lines.
    paragraph: usize,
    /// The offset of the paragraph's first character.
    start: u32,
    /// The distance from the top of the fragment to the top of the display list.
    top: f64,
    /// The line spacing that the box of the first line holds below the height in its display list.
    spacing_in_first_line: f64,
}

struct StackedLine {
    entry: usize,
    line_group: usize,
    line: usize,
    part_count: usize,
    /// The line as its display list holds it, with the text, the edges and the ink of all its
    /// parts.
    joined: display_list::Line,
    /// The space below the line's box, apart from that inside it.
    spacing: f64,
}

impl Stack {
    /// Stacks the paragraphs, as iOS does.
    ///
    /// A line keeps its paragraph's line spacing below it, and the spacing before a paragraph lies
    /// above its first line. An empty paragraph after another starts at the bottom of the line
    /// above, and the line spacing that would lie above it goes to the bottom of its line instead.
    /// A paragraph is empty when it holds nothing but one character that ends a line. The
    /// typesetter places such a paragraph so only when it sees the paragraph before.
    ///
    /// The typesetter adds an empty line after a separator that ends its text, which only the last
    /// paragraph keeps. That line stacks like a paragraph of its own, so it lies below the
    /// paragraph spacing, except after a paragraph that holds only its separator.
    pub(super) fn new<G: LineGroups + ?Sized>(
        paragraphs: &[Paragraph<'_, G>],
        runs: &[TextRun],
    ) -> Self {
        let mut stack = Self {
            entries: Vec::with_capacity(paragraphs.len() + 1),
            lines: Vec::new(),
            last_paragraph_spacing: 0.0,
        };
        let mut start = 0;
        let mut previous_bottom = 0.0;
        let mut previous_spacing = 0.0;
        for (index, paragraph) in paragraphs.iter().enumerate() {
            let style = paragraph.style;
            let length = u32::try_from(paragraph.text.len()).unwrap_or(u32::MAX);
            let end = start + length;
            let is_first = stack.entries.is_empty();
            let is_empty =
                !is_first && matches!(paragraph.text, &[unit] if is_line_end(unit) && unit != 0x0B);
            let spacing_in_first_line = if is_empty { style.line_spacing } else { 0.0 };
            let top = if is_first {
                0.0
            } else {
                previous_bottom
                    + previous_spacing
                    + style.paragraph_spacing_before
                    + style.line_spacing
                    - spacing_in_first_line
            };
            stack.entries.push(Entry {
                paragraph: index,
                start,
                top,
                spacing_in_first_line,
            });
            let ends_with_separator = paragraph
                .text
                .last()
                .is_some_and(|&unit| matches!(unit, 0x0A | 0x2029))
                && !run_at(runs, end - 1).is_some_and(|run| run.is_formula);
            let last_bottom = stack.push_lines(
                paragraph,
                index,
                ends_with_separator.then_some(index + 1 == paragraphs.len()),
            );
            if let Some(line) = stack.lines.last_mut() {
                line.spacing = style.line_spacing + style.paragraph_spacing;
            }
            previous_bottom = last_bottom.unwrap_or(top);
            previous_spacing = style.paragraph_spacing;
            stack.last_paragraph_spacing = style.paragraph_spacing;
            start = end;
        }
        stack
    }

    /// Adds the lines of the paragraph of the last entry, and returns the bottom of the last one.
    ///
    /// `is_last` tells whether a paragraph that ends with a separator is the last one, and is
    /// `None` for a paragraph that ends with no separator.
    fn push_lines<G: LineGroups + ?Sized>(
        &mut self,
        paragraph: &Paragraph<'_, G>,
        index: usize,
        is_last: Option<bool>,
    ) -> Option<f64> {
        let style = paragraph.style;
        let entry = self.entries.len().checked_sub(1)?;
        let (start, top) = (self.entries[entry].start, self.entries[entry].top);
        let group_count = paragraph.line_groups.count();
        let mut bottom = None;
        for line_group in 0..group_count {
            let Some(group) = paragraph.line_groups.group(line_group) else {
                continue;
            };
            let line_count = group.line_count();
            for (line_index, line) in group.lines().enumerate() {
                let mut line_entry = entry;
                if line.text_length == 0
                    && line_group + 1 == group_count
                    && line_index + 1 == line_count
                    && let Some(is_last) = is_last
                {
                    if !is_last {
                        continue;
                    }
                    if paragraph.text.len() > 1 {
                        line_entry = self.entries.len();
                        self.entries.push(Entry {
                            paragraph: index,
                            start,
                            top: top + style.paragraph_spacing + style.paragraph_spacing_before,
                            spacing_in_first_line: 0.0,
                        });
                        if let Some(line) = self.lines.last_mut() {
                            line.spacing = style.line_spacing + style.paragraph_spacing;
                        }
                    }
                }
                let continued = (line_index == 0 && group.continues_from_previous())
                    .then(|| self.lines.last_mut())
                    .flatten();
                if let Some(first) = continued {
                    first.part_count += 1;
                    join(&mut first.joined, &line);
                } else {
                    self.lines.push(StackedLine {
                        entry: line_entry,
                        line_group,
                        line: line_index,
                        part_count: 1,
                        joined: line,
                        spacing: style.line_spacing,
                    });
                }
                let is_first = line_group == 0 && line_index == 0;
                bottom = Some(
                    top + f64::from(line.top)
                        + f64::from(line.height)
                        + if is_first {
                            self.entries[entry].spacing_in_first_line
                        } else {
                            0.0
                        },
                );
            }
        }
        bottom
    }

    /// Places the lines, with `painted` telling the heights from its baseline that each line paints
    /// and keeps clear below them, or empty when no line paints anything.
    ///
    /// A line of a paragraph grows above its glyphs when its ink would reach into the ink of an
    /// earlier paragraph, as the typesetter grows lines inside a paragraph, and the lines below it
    /// move down by as much. A line whose ink has no height grows only for what it paints.
    pub(super) fn measure(&self, painted: &[Option<(f64, f64)>]) -> LayoutFragment {
        let mut lines: Vec<Line> = Vec::with_capacity(self.lines.len());
        let mut shift = 0.0;
        let mut lowest_ink = f64::NEG_INFINITY;
        let mut clear_ink = NO_HEIGHTS;
        let mut lowest_clear_ink_above = f64::NEG_INFINITY;
        let mut lowest_paint = f64::NEG_INFINITY;
        let mut entry = usize::MAX;
        for (index, stacked) in self.lines.iter().enumerate() {
            if stacked.entry != entry {
                entry = stacked.entry;
                lowest_clear_ink_above = clear_ink.1;
            }
            let Entry {
                paragraph,
                start,
                top,
                spacing_in_first_line,
            } = self.entries[entry];
            let line = &stacked.joined;
            let offset = top + shift;
            let placed = |y: f32| offset + f64::from(y);
            let ink = heights(line.ink_top, line.ink_bottom, placed);
            let own_clear_ink = heights(line.clear_ink_top, line.clear_ink_bottom, placed);
            let baseline = placed(line.baseline);
            let paint = painted
                .get(index)
                .copied()
                .flatten()
                .map(|(top, bottom)| (baseline + top, baseline + bottom));
            let mut overlap = (lowest_clear_ink_above - own_clear_ink.0).max(lowest_paint - ink.0);
            if let Some((top, _)) = paint {
                overlap = overlap.max(lowest_ink - top);
            }
            let raise = if overlap > INK_TOLERANCE {
                (overlap - INK_TOLERANCE).ceil()
            } else {
                0.0
            };
            let spacing = if stacked.line_group == 0 && stacked.line == 0 {
                spacing_in_first_line
            } else {
                0.0
            };
            let (left, right) = if line.left > line.right {
                (0.0, 0.0)
            } else {
                (f64::from(line.left), f64::from(line.right))
            };
            lines.push(Line {
                top: placed(line.top),
                height: f64::from(line.height) + raise + spacing,
                left,
                width: right - left,
                reach: right,
                baseline: baseline + raise,
                ink: (ink.0 < ink.1).then_some((ink.0 + raise, ink.1 + raise)),
                painted: None,
                room: 0.0,
                held: (0.0, 0.0),
                drawn: None,
                x_offset: 0.0,
                y_offset: offset + raise,
                paragraph,
                line_group: stacked.line_group,
                line: stacked.line,
                part_count: stacked.part_count,
                text_start: start + line.text_start,
                is_right_to_left: line.direction == WritingDirection::RightToLeft,
                has_wide_formula: false,
            });
            lowest_ink = lowest_ink.max(ink.1 + raise);
            clear_ink.0 = clear_ink.0.min(own_clear_ink.0 + raise);
            clear_ink.1 = clear_ink.1.max(own_clear_ink.1 + raise);
            if let Some((_, bottom)) = paint {
                lowest_paint = lowest_paint.max(bottom + raise);
            }
            shift += raise;
        }
        let advance = lowest_bottom(&lines) + self.last_paragraph_spacing;
        self.join_boxes(&mut lines);
        let bottom = lowest_bottom(&lines);
        let whole = bottom.floor();
        let height = if bottom - whole <= bottom * POSITION_ERROR {
            whole
        } else {
            whole + 1.0
        };
        for line in &mut lines {
            if line.bottom() > height {
                line.height = (height - line.top).max(0.0);
            }
        }
        LayoutFragment {
            lines,
            height,
            advance,
            clear_ink: (clear_ink.0 < clear_ink.1).then_some(clear_ink),
            ..LayoutFragment::default()
        }
    }

    /// Adds the space below each line to its box, which then reaches the top of the next line.
    fn join_boxes(&self, lines: &mut [Line]) {
        for index in 0..lines.len() {
            let next_top = lines.get(index + 1).map(|line| line.top);
            let line = &mut lines[index];
            let own_bottom = line.bottom();
            let mut bottom = own_bottom + self.lines[index].spacing;
            if let Some(next_top) = next_top {
                let error = next_top * POSITION_ERROR;
                if own_bottom > next_top + error {
                    bottom = own_bottom;
                } else if bottom >= next_top - error {
                    bottom = next_top;
                }
            }
            line.height = bottom - line.top;
        }
    }
}

/// Heights that hold nothing, which any other heights replace.
const NO_HEIGHTS: (f64, f64) = (f64::INFINITY, f64::NEG_INFINITY);

/// Returns where `placed` puts the top and the bottom of some ink, or [`NO_HEIGHTS`] when the ink
/// has no height.
fn heights(top: f32, bottom: f32, placed: impl Fn(f32) -> f64) -> (f64, f64) {
    if bottom > top {
        (placed(top), placed(bottom))
    } else {
        NO_HEIGHTS
    }
}

fn lowest_bottom(lines: &[Line]) -> f64 {
    lines
        .iter()
        .map(Line::bottom)
        .reduce(f64::max)
        .unwrap_or(0.0)
}

/// Adds the text, the edges and the ink of a later part of a line to its first part.
fn join(line: &mut display_list::Line, part: &display_list::Line) {
    line.text_start = line.text_start.min(part.text_start);
    line.left = line.left.min(part.left);
    line.right = line.right.max(part.right);
    join_heights(
        (&mut line.ink_top, &mut line.ink_bottom),
        (part.ink_top, part.ink_bottom),
    );
    join_heights(
        (&mut line.clear_ink_top, &mut line.clear_ink_bottom),
        (part.clear_ink_top, part.clear_ink_bottom),
    );
}

fn join_heights((top, bottom): (&mut f32, &mut f32), part: (f32, f32)) {
    if part.1 <= part.0 {
        return;
    }
    if *bottom > *top {
        *top = top.min(part.0);
        *bottom = bottom.max(part.1);
    } else {
        (*top, *bottom) = part;
    }
}

/// Returns whether a code unit ends the line that it stands on.
pub(super) fn is_line_end(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(typesetter::ends_line)
}

/// Sets the heights that each line holds, as [`Line::held`] describes.
///
/// Where the ink of two lines lies apart, they meet between the two. Where it overlaps, they meet
/// at the edge between their boxes, as far as that lies in both.
pub(super) fn held_heights(lines: &mut [Line]) {
    for line in &mut *lines {
        let bottom = line.bottom();
        let (ink_top, ink_bottom) = line.ink.unwrap_or((line.top, bottom));
        line.held = (line.top.min(ink_top), bottom.max(ink_bottom));
    }
    let mut upper: Option<(usize, f64)> = None;
    for lower in 0..lines.len() {
        let Some((ink_top, ink_bottom)) = lines[lower].ink else {
            continue;
        };
        if let Some((upper, upper_ink)) = upper {
            let is_apart = upper_ink <= ink_top + INK_TOLERANCE;
            for line in &mut lines[upper..lower] {
                line.held.1 = if is_apart {
                    line.held.1.min(ink_top)
                } else {
                    line.bottom().max(ink_top).min(upper_ink)
                };
            }
            for line in &mut lines[upper + 1..=lower] {
                line.held.0 = if is_apart {
                    line.held.0.max(upper_ink)
                } else {
                    line.top.max(ink_top).min(upper_ink)
                };
            }
        } else {
            for line in &mut lines[..lower] {
                line.held.1 = line.held.1.min(ink_top);
            }
        }
        upper = Some((lower, ink_bottom));
    }
    if let Some((last, ink_bottom)) = upper {
        for line in &mut lines[last + 1..] {
            line.held.0 = line.held.0.max(ink_bottom);
        }
    }
    for line in lines {
        line.held.1 = line.held.1.max(line.held.0);
    }
}
