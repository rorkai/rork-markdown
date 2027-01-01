//! Where stretches of an input's text lie on its lines.

use std::ops::Range;

use icu_properties::CodePointSetData;
use icu_properties::props::DefaultIgnorableCodePoint;

use super::lines::is_line_end;
use super::{LayoutInput, Line, Paragraph, TextRun, hull, run_at};
use crate::display_list::{self, LineGroup, WritingDirection};
use crate::geometry::{EDGE_TOLERANCE, Geometry, GraphemeEdges, LineGroups};
use crate::shape::FontInstance;

/// The text of an input, which reads the grapheme clusters of each line once.
///
/// The lines that its methods take can move between two calls, but their text stays.
pub(super) struct Text<'a, G: ?Sized> {
    paragraphs: &'a [Paragraph<'a, G>],
    pub(super) runs: &'a [TextRun],
    fonts: &'a [FontInstance],
    /// The offset where each paragraph starts, and the length of the text.
    starts: Vec<u32>,
    clusters: Vec<Option<Box<[GraphemeEdges]>>>,
}

impl<'a, G: LineGroups + ?Sized> Text<'a, G> {
    pub(super) fn new(input: &LayoutInput<'a, G>, line_count: usize) -> Self {
        let mut starts = Vec::with_capacity(input.paragraphs.len() + 1);
        let mut length = 0;
        starts.push(length);
        for paragraph in input.paragraphs {
            length += u32::try_from(paragraph.text.len()).unwrap_or(u32::MAX);
            starts.push(length);
        }
        Self {
            paragraphs: input.paragraphs,
            runs: input.runs,
            fonts: input.fonts,
            starts,
            clusters: (0..line_count).map(|_| None).collect(),
        }
    }

    fn len(&self) -> u32 {
        self.starts.last().copied().unwrap_or(0)
    }

    /// Returns the code unit at an offset.
    pub(super) fn unit(&self, offset: u32) -> Option<u16> {
        let paragraph = self.starts.partition_point(|&start| start <= offset);
        let paragraph = paragraph.checked_sub(1)?;
        let index = usize::try_from(offset - self.starts[paragraph]).ok()?;
        self.paragraphs.get(paragraph)?.text.get(index).copied()
    }

    /// Returns the character that starts at an offset.
    pub(super) fn character(&self, offset: u32) -> Option<char> {
        let first = self.unit(offset)?;
        let units = [first, self.unit(offset + 1).unwrap_or(0)];
        char::decode_utf16(units).next()?.ok()
    }

    /// Returns the offsets of the characters on a line.
    pub(super) fn characters(&self, lines: &[Line], index: usize) -> Range<u32> {
        let end = lines
            .get(index + 1)
            .map_or_else(|| self.len(), |line| line.text_start);
        lines[index].text_start..end
    }

    /// Returns the index of the line that holds a character.
    #[expect(
        clippy::unused_self,
        reason = "The methods that find text on the lines belong together."
    )]
    pub(super) fn line_holding(&self, lines: &[Line], offset: u32) -> Option<usize> {
        lines
            .partition_point(|line| line.text_start <= offset)
            .checked_sub(1)
    }

    /// Returns the indices of the lines that a stretch of text reaches.
    pub(super) fn lines(&self, lines: &[Line], range: &Range<u32>) -> Range<usize> {
        let first = self.line_holding(lines, range.start);
        let last = self.line_holding(lines, range.end.saturating_sub(1));
        match (first, last) {
            (Some(first), Some(last)) if !range.is_empty() => first..first.max(last) + 1,
            _ => 0..0,
        }
    }

    /// Returns the part of a stretch of text that lies on a line.
    pub(super) fn part(&self, lines: &[Line], range: &Range<u32>, index: usize) -> Range<u32> {
        let line = self.characters(lines, index);
        let within = |offset: u32| offset.max(line.start).min(line.end);
        within(range.start)..within(range.end)
    }

    /// Returns the grapheme clusters of a line, with offsets from the start of its paragraph.
    pub(super) fn clusters(&mut self, index: usize, line: &Line) -> &[GraphemeEdges] {
        let paragraph = &self.paragraphs[line.paragraph];
        self.clusters[index].get_or_insert_with(|| {
            let mut edges = Vec::new();
            Geometry::from_display_list(paragraph.line_groups, paragraph.text, paragraph.style)
                .grapheme_edges(line.line_group, line.line, &mut edges);
            edges.into_boxed_slice()
        })
    }

    /// Returns the left and right edges of the text of a line without the white space at its end.
    ///
    /// The edges of a [`Line`] leave out most white space there, but they count a tab.
    pub(super) fn trimmed_edges(&mut self, lines: &[Line], index: usize) -> (f64, f64) {
        let line = &lines[index];
        let (left, right) = (line.left, line.left + line.width);
        let characters = self.characters(lines, index);
        let is_shown = |&offset: &u32| !self.unit(offset).is_some_and(is_white_space);
        let Some(last) = characters.clone().rev().find(is_shown) else {
            return (left, left);
        };
        let last = last - self.paragraph_start(line.paragraph);
        let end = characters.end - self.paragraph_start(line.paragraph);
        let clusters = self.clusters(index, line);
        let shown = &clusters[..clusters.partition_point(|cluster| cluster.text.start <= last)];
        if shown.last().is_none_or(|cluster| cluster.text.end >= end) {
            return (left, right);
        }
        let edges = shown
            .iter()
            .flat_map(|cluster| [cluster.start, cluster.end]);
        let (first, last) = edges.fold((f32::INFINITY, f32::NEG_INFINITY), |hull, edge| {
            (hull.0.min(edge), hull.1.max(edge))
        });
        let left = left.max(f64::from(first));
        (left, right.min(f64::from(last)).max(left))
    }

    /// Returns the line groups of a paragraph.
    pub(super) fn line_groups(&self, paragraph: usize) -> &'a G {
        self.paragraphs[paragraph].line_groups
    }

    /// Returns the font at an index of the input's fonts.
    pub(super) fn font(&self, index: u16) -> Option<&'a FontInstance> {
        self.fonts.get(usize::from(index))
    }

    /// Returns the offset where a paragraph starts.
    pub(super) fn paragraph_start(&self, paragraph: usize) -> u32 {
        self.starts[paragraph]
    }

    /// Returns the left and right edges of each part of a stretch of text on a line that lies side
    /// by side and runs in one direction, from left to right.
    ///
    /// The line breaks at the end of the stretch are left out, so that no part runs on to the end
    /// of the line, except in a formula, which the typesetter typesets with them.
    pub(super) fn extents(
        &mut self,
        range: Range<u32>,
        index: usize,
        lines: &[Line],
    ) -> Vec<(f64, f64)> {
        let mut end = range.end;
        while end > range.start
            && self.unit(end - 1).is_some_and(is_line_end)
            && !run_at(self.runs, end - 1).is_some_and(|run| run.is_formula)
        {
            end -= 1;
        }
        let line = &lines[index];
        let start = self.paragraph_start(line.paragraph);
        let (from, to) = (range.start.saturating_sub(start), end.saturating_sub(start));
        let clusters = self.clusters(index, line);
        let first = clusters.partition_point(|cluster| cluster.text.end <= from);
        let last = clusters.partition_point(|cluster| cluster.text.end <= to);
        contiguous_extents(&clusters[first..last.max(first)])
    }

    /// Returns the edge where some text on a line starts and the one where it ends.
    pub(super) fn extent(
        &mut self,
        range: Range<u32>,
        index: usize,
        lines: &[Line],
    ) -> Option<(f64, f64)> {
        hull(&self.extents(range, index, lines))
    }

    /// Returns the largest ascent and the largest descent of the fonts on a line, which give a
    /// background its height.
    ///
    /// The fonts are those of the glyphs, apart from the glyphs of line breaks and formulas,
    /// because the font that a character falls back to counts. The font that the text asks for
    /// counts where a grapheme cluster draws nothing, such as a right-to-left mark or one of the
    /// isolates around a formula.
    pub(super) fn background_heights(&mut self, index: usize, lines: &[Line]) -> (f64, f64) {
        let line = &lines[index];
        let fonts = self.fonts;
        let runs = self.runs;
        let paragraph = &self.paragraphs[line.paragraph];
        let mut heights = (0.0_f64, 0.0_f64);
        let mut add = |font: u16| {
            if let Some(font) = fonts.get(usize::from(font)) {
                let (ascent, descent) = font.background_heights();
                heights = (heights.0.max(ascent), heights.1.max(descent));
            }
        };
        for (group, part) in parts(paragraph.line_groups, line) {
            let mut inline_boxes = group
                .inline_boxes_of(&part)
                .map(|inline_box| {
                    inline_box.first_run..inline_box.first_run.saturating_add(inline_box.run_count)
                })
                .peekable();
            for (run, slot) in group.runs_of(&part).zip(part.first_run..) {
                while inline_boxes
                    .next_if(|inline_box| inline_box.end <= slot)
                    .is_some()
                {}
                if !inline_boxes
                    .peek()
                    .is_some_and(|inline_box| inline_box.contains(&slot))
                    && !holds_only_line_ends(paragraph.text, &run)
                {
                    add(run.font);
                }
            }
        }
        let start = self.paragraph_start(line.paragraph);
        let ignorable = CodePointSetData::new::<DefaultIgnorableCodePoint>();
        for cluster in self.clusters(index, line) {
            let range = bounds(&cluster.text);
            let Some(units) = paragraph.text.get(range) else {
                continue;
            };
            if units.iter().all(|&unit| unit < FIRST_IGNORABLE) {
                continue;
            }
            let Some(run) = run_at(runs, start + cluster.text.start) else {
                continue;
            };
            let mut characters = char::decode_utf16(units.iter().copied());
            let is_ignorable = |character: Result<char, _>| {
                character.is_ok_and(|character| ignorable.contains(character))
            };
            let draws_nothing = if run.is_formula {
                characters.any(is_ignorable)
            } else {
                characters.all(is_ignorable)
            };
            if draws_nothing {
                add(run.font);
            }
        }
        heights
    }
}

/// U+00AD, the first character that shaping hides.
const FIRST_IGNORABLE: u16 = 0xAD;

/// Returns the parts of a line, each with the line group that holds it.
pub(super) fn parts<'a, G: LineGroups + ?Sized>(
    line_groups: &'a G,
    line: &Line,
) -> impl Iterator<Item = (LineGroup<'a>, display_list::Line)> + use<'a, G> {
    let (first, line_index) = (line.line_group, line.line);
    (first..first + line.part_count).filter_map(move |index| {
        let group = line_groups.group(index)?;
        let part = group.line(if index == first { line_index } else { 0 })?;
        Some((group, part))
    })
}

fn holds_only_line_ends(text: &[u16], run: &display_list::Run) -> bool {
    let end = run.text_start.saturating_add(u32::from(run.text_length));
    text.get(bounds(&(run.text_start..end)))
        .is_some_and(|units| units.iter().all(|&unit| is_line_end(unit)))
}

/// Returns whether a code unit is white space or a zero-width space.
pub(super) fn is_white_space(unit: u16) -> bool {
    char::from_u32(u32::from(unit))
        .is_some_and(|character| character.is_whitespace() || character == '\u{200B}')
}

/// Returns a range of offsets as indices.
pub(super) fn bounds(range: &Range<u32>) -> Range<usize> {
    let index = |offset: u32| usize::try_from(offset).unwrap_or(usize::MAX);
    index(range.start)..index(range.end)
}

/// Returns the left and right edges of each stretch of some grapheme clusters that lie side by side
/// and run in one direction, from left to right.
///
/// The clusters follow one another in the text of one line. A cluster whose end edge a negative
/// advance puts before its start edge is a stretch of its own.
fn contiguous_extents(clusters: &[GraphemeEdges]) -> Vec<(f64, f64)> {
    let reaches = |edge: f32, other: f32, direction| match direction {
        WritingDirection::LeftToRight => other <= edge + EDGE_TOLERANCE,
        WritingDirection::RightToLeft => edge <= other + EDGE_TOLERANCE,
    };
    let mut extents: Vec<(f32, f32)> = Vec::new();
    let mut previous: Option<(f32, WritingDirection, bool)> = None;
    for cluster in clusters {
        let direction = cluster.direction;
        let is_reversed = !reaches(cluster.end, cluster.start, direction);
        let (left, right) = (
            cluster.start.min(cluster.end),
            cluster.start.max(cluster.end),
        );
        let continues = previous.is_some_and(|(end, last, was_reversed)| {
            !is_reversed
                && !was_reversed
                && direction == last
                && reaches(end, cluster.start, direction)
                && reaches(cluster.end, end, direction)
        });
        match extents.last_mut() {
            Some(last) if continues => *last = (last.0.min(left), last.1.max(right)),
            _ => extents.push((left, right)),
        }
        previous = Some((cluster.end, direction, is_reversed));
    }
    extents.sort_unstable_by(|first, second| first.0.total_cmp(&second.0));
    extents
        .into_iter()
        .map(|(left, right)| (f64::from(left), f64::from(right)))
        .collect()
}
