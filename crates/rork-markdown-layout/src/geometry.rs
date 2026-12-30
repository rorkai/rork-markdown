//! Finds where carets, selections and ranges of text lie in the display list of a paragraph, for
//! selection, hit testing and accessibility.
//!
//! An offset counts UTF-16 code units of the paragraph's rendered text, as the text ranges of the
//! display list do and as `UITextInput` and Android's text APIs do. A [`Position`] is an offset
//! with an [`Affinity`]. The boundaries between grapheme clusters are the caret stops, with the
//! extended grapheme clusters of UAX #29 as ICU4X finds them. A line can also start inside a
//! grapheme cluster, between a space and a combining mark or joiner after it. The start of such a
//! line is a caret stop, and it is the one offset inside a grapheme cluster that a query returns. A
//! query that takes another offset inside a cluster treats it as the cluster's start, or as the
//! line's start when a line starts inside the cluster before the offset.
//!
//! A caret lies on an edge of the glyphs of a grapheme cluster. When one shaped cluster holds
//! several grapheme clusters, as the ligature of the Arabic lam and alef does, its advance is
//! divided evenly among them in their logical order. iOS divides it the same way in a font without
//! a ligature caret table, and none of its system fonts checked has one. In a font that has one,
//! iOS places the carets by the table, as it does with the `lcar` table of Hoefler Text (macOS
//! 27.0.1, 2026-12-18). These queries read no font tables, so their carets inside such a ligature
//! differ.
//!
//! Between two glyphs that kern, the caret lies on the edge where the kerning put the second glyph.
//! iOS does the same in a line of one font, but in a line that holds right-to-left text, a
//! combining mark or text in a fallback font, it puts the caret where the edge would lie without
//! the kerning. That lay up to 0.33 points away in the system font at 17 points (iOS 27.2
//! simulator, 2026-12-18).
//!
//! When the width is finite, a selection that started on an earlier line covers a line's indent
//! from the line's text to the edge of the width. iOS covers it from the edge of the line's
//! `NSTextLayoutFragment`, which in the lines compared lay at the text except in some right-to-left
//! lines under a tail indent. There the fragment ended past the text and left part of the indent
//! unselected, around a tab in the last paragraph of the text and around whitespace that ends a
//! paragraph whose text makes it run right to left. In 17-point system text at width 200, with a
//! first-line head indent of 16 and a tail indent of -16, iOS stops at 184 on a last paragraph of a
//! bullet, a tab and a Hebrew word, where the text ends, and covers the same paragraph to 200 when
//! another one follows it (macOS 27.0.1, 2026-12-19). The core covers the whole indent in each
//! case.
//!
//! Whitespace that hangs at the end of a left-to-right line has its carets no further right than
//! the end of the line's box, where the tail indent puts it, while its selection runs on as far as
//! the width. So the edge of a selection that ends in that whitespace can lie past the caret of its
//! end. When the width is finite, a selection that goes on to the next line covers that whitespace
//! from its caret at the end of the box on to the width (iOS 27.2 simulator, 2026-12-19). So does a
//! selection that holds a line feed, a carriage return or U+2029 at the line's end, which end a
//! paragraph there, but not one that ends at U+2028, which ends only the line. When a head indent
//! puts the box past the width, the carets reach no further than the width. On a right-to-left
//! line, the carets and the selection of such whitespace reach no further left than the left edge
//! when the width is finite. In either direction they never move back past the edge of the line's
//! content or a formula on the line, so where the content reaches past these limits, they stay at
//! its edge. Whitespace that the line counts toward its content, as it counts a figure space before
//! a break between grapheme clusters, keeps its edges.
//!
//! When the width is finite, a tab at the end of a left-to-right line's content reaches its stop
//! also past the line's box, as far as the width, so its selection runs on to the stop and
//! whitespace that hangs after it starts there. Its carets and those of the tabs and whitespace
//! around it stop at the end of the box, and their selection at the width, as for whitespace that
//! hangs. In 10-point Courier New at width 60 under a tail indent of -15, the selection of `ab` and
//! a tab to a stop at 55 reaches 55 and the caret after the tab lies at 45, and with the stop at 70
//! the selection reaches the width (iOS 27.2 simulator, 2026-12-19). The typesetter keeps such a
//! tab inside the box instead where other content follows it in visual order, before a hyphen that
//! the line draws, and on a line that holds a formula.
//!
//! iOS instead puts every caret past the box of a left-to-right line at the box's end, inside the
//! text, as it puts the caret after a 6-point letter at 4 points under a box that ends there (macOS
//! 27.0.1, 2026-12-19). On a right-to-left line it lets the carets of hanging whitespace run past
//! the left edge, and under a tail indent it also moves the carets of other text on the line away
//! from that text. In 10-point Courier New at width 50 under a tail indent of -20, it puts the
//! carets of three Hebrew letters before six spaces all at 30, while the letters lie from 32 to 50
//! (iOS 27.2 simulator, 2026-12-19).
//!
//! Text that no glyph holds, such as a line feed, takes no width. It lies at the end of the
//! grapheme cluster before it on its line, or at the start of the one after it when nothing on the
//! line comes before it. Text that shaping hides takes no width either, even when it shares a
//! glyph's cluster, as a zero-width space does in a font without a glyph for it. A character that
//! ends a line lies at the line's end in the paragraph's direction.
//!
//! A formula has caret stops only at its outer edges, which its inline boxes place, also when it
//! wraps onto several lines. A query that takes an offset inside a formula treats it as the
//! formula's start, and a selection that holds part of a formula holds all of it. An attachment has
//! a caret stop at each edge of its box. Its U+FFFC is a grapheme cluster of its own, as
//! [`analysis`] describes, also where a combining mark follows it.
//!
//! At a boundary between two directions, and at the end of a line that wraps, one offset has two
//! caret positions. [`Affinity::Downstream`] puts the caret at the start edge of the text after
//! the offset, and [`Affinity::Upstream`] at the end edge of the text before it. The offset after
//! a character that ends a line, such as a line feed, has only the caret at the start of the next
//! line.
//!
//! A line's band reaches from the top of its box to the top of the next line, or to the bottom of
//! its box for the last line, so the bands of a paragraph's lines touch. A selection rectangle
//! fills its line's band. A caret and a line rectangle also cover the line's ink, which can reach
//! past the band in scripts such as Burmese.
//!
//! A query reads only the line groups that hold the lines it needs, and its work grows with those
//! lines, not with the paragraph. [`LineGroups`] tells a query where each line group lies, and a
//! query finds the line groups it needs by binary search, so a caller that keeps line groups as
//! bytes checks only the ones that a query reads.
//!
//! # Examples
//!
//! A line of two glyphs, each 10 points wide, has caret stops at 0, 10 and 20 points.
//!
//! ```
//! use rork_markdown_layout::display_list::{Glyph, Line, LineGroup, LineGroupContents, Run};
//! use rork_markdown_layout::geometry::{Affinity, Geometry, Point, Position};
//! use rork_markdown_layout::typesetter::ParagraphStyle;
//!
//! let mut contents = LineGroupContents::new();
//! contents.lines.push(Line { height: 20.0, baseline: 16.0, right: 20.0, text_length: 2,
//!     run_count: 1, ..Line::default() });
//! contents.runs.push(Run { text_length: 2, advance: 20.0, glyph_count: 2, ..Run::default() });
//! contents.glyphs.push(Glyph { id: 1, cluster: 0, x: 0.0 });
//! contents.glyphs.push(Glyph { id: 2, cluster: 1, x: 10.0 });
//! let bytes = contents.to_bytes()?;
//! let groups = [LineGroup::new(&bytes)?];
//! let text: Vec<u16> = "ab".encode_utf16().collect();
//! let style = ParagraphStyle::default();
//! let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
//! let position = geometry.closest_position(Point { x: 12.0, y: 5.0 });
//! assert_eq!(position, Some(Position { offset: 1, affinity: Affinity::Downstream }));
//! assert_eq!(geometry.caret_rect(Position { offset: 2, ..Position::default() }).map(|r| r.x),
//!     Some(20.0));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use std::cmp::Ordering;
use std::iter::once;
use std::ops::Range;

use icu_segmenter::GraphemeClusterSegmenter;

use crate::analysis;
use crate::display_list::{InlineBox, Line, LineGroup, LineGroupContents, WritingDirection};
use crate::shape::{narrow, shaping_hides};
use crate::typesetter::{self, Indents, ParagraphStyle, ends_paragraph, is_tab_whitespace};

/// Which of the two caret positions of an offset a [`Position`] means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Affinity {
    /// The caret lies at the start edge of the text after the offset.
    #[default]
    Downstream,
    /// The caret lies at the end edge of the text before the offset.
    Upstream,
}

/// A caret position in a paragraph's rendered text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Position {
    /// The offset in UTF-16 code units from the start of the paragraph's text.
    pub offset: u32,
    /// Which of the offset's caret positions the position means.
    pub affinity: Affinity,
}

/// From where to where something reaches in a width, such as the text of a document or a part of a
/// row.
///
/// Both edges are distances from the left edge of that width. A part without any room has both at
/// the same place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extent {
    /// The left edge.
    pub left: f64,
    /// The right edge.
    pub right: f64,
}

impl Extent {
    /// The extent of nothing, which leaves another one as it is when both are joined.
    pub(crate) const EMPTY: Self = Self {
        left: f64::INFINITY,
        right: f64::NEG_INFINITY,
    };

    /// Returns the extent that holds this one and another one.
    pub(crate) const fn joined(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            right: self.right.max(other.right),
        }
    }

    /// Returns the part of the extent that lies in a width, or `None` when it has no edges.
    pub(crate) fn within(self, width: f64) -> Option<Self> {
        let left = self.left.max(0.0);
        let right = self.right.min(width);
        (self.left.is_finite() && self.right.is_finite() && left <= right)
            .then_some(Self { left, right })
    }

    pub(crate) fn width(&self) -> f64 {
        self.right - self.left
    }
}

/// A point in the paragraph's coordinates, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    /// The distance from the paragraph's left edge.
    pub x: f32,
    /// The distance from the paragraph's top.
    pub y: f32,
}

/// A rectangle in the paragraph's coordinates, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// The distance of the left edge from the paragraph's left edge.
    pub x: f32,
    /// The distance of the top from the paragraph's top.
    pub y: f32,
    /// The width, at least 0.
    pub width: f32,
    /// The height, at least 0.
    pub height: f32,
}

impl Rect {
    /// Returns whether the rectangle and the band of heights from `top` to `bottom` overlap or
    /// touch.
    ///
    /// The comparison subtracts instead of adding the rectangle's height to its top, because a
    /// rectangle that starts at negative infinity and is infinitely high has a bottom that is not
    /// a number, and yet it meets every band.
    fn meets_heights(&self, top: f32, bottom: f32) -> bool {
        top - self.y <= self.height && bottom >= self.y
    }
}

/// The part of a selection on one line, in one direction.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelectionRect {
    /// The area that the part covers.
    pub rect: Rect,
    /// The direction of the text in the part.
    pub direction: WritingDirection,
    /// Whether the part holds the start of the selected range.
    pub contains_start: bool,
    /// Whether the part holds the end of the selected range.
    pub contains_end: bool,
}

/// A grapheme cluster of a line, with the edges where its text starts and ends.
///
/// The text of a right-to-left cluster starts at its right edge. A negative advance can put the
/// end edge before the start edge in the cluster's direction.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphemeEdges {
    /// The part of the cluster's text on the line, in UTF-16 code units from the start of the
    /// paragraph's text.
    pub text: Range<u32>,
    /// The distance in points from the paragraph's left edge to the edge where the text starts.
    pub start: f32,
    /// The distance in points from the paragraph's left edge to the edge where the text ends.
    pub end: f32,
    /// The direction of the text.
    pub direction: WritingDirection,
}

/// Where a line group of a paragraph lies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineGroupExtent {
    /// The top of the box of the line group's first line.
    pub top: f32,
    /// The bottom of the box of the line group's last line.
    pub bottom: f32,
    /// The text from the start of the first line to the end of the last line.
    ///
    /// A line that continues across line groups counts with the text of all its entries. The
    /// entries of a right-to-left line follow one another in visual order, so the start of such a
    /// line's text can lie in a later line group than its end.
    pub text: Range<u32>,
}

/// Returns where each line group of one paragraph lies, from the contents that write the line
/// groups, with `None` for a line group without lines.
#[must_use]
pub fn extents(groups: &[LineGroupContents]) -> Vec<Option<LineGroupExtent>> {
    let ends = |index: usize| {
        let group = groups.get(index)?;
        Some(Ends {
            first: *group.lines.first()?,
            last: *group.lines.last()?,
            line_count: group.lines.len(),
            continues_from_previous: group.continues_from_previous,
            continues_into_next: group.continues_into_next,
        })
    };
    (0..groups.len())
        .map(|index| extent(groups.len(), index, ends))
        .collect()
}

/// The line groups of one paragraph's display list, from the top, which a [`Geometry`] reads.
///
/// A line group's extent agrees with what [`extents`] gives for the contents that wrote the line
/// groups, and a query reads a line group only when its extent shows that the query needs it.
pub trait LineGroups {
    /// Returns the number of line groups.
    fn count(&self) -> usize;

    /// Returns where the line group at an index lies, or `None` past the last line group or for a
    /// line group without lines.
    fn extent(&self, index: usize) -> Option<LineGroupExtent>;

    /// Returns the line group at an index, or `None` past the last line group.
    fn group(&self, index: usize) -> Option<LineGroup<'_>>;

    /// Returns the pen positions of the glyphs of the line group at an index, as
    /// [`LineGroupContents::pen_positions`] holds them.
    ///
    /// The default gives none, for a caller that keeps only the bytes of its line groups. A query
    /// then takes each glyph's origin for its pen position, and a mark whose offset moves it
    /// outside its cluster moves the cluster's edge too.
    fn pen_positions(&self, index: usize) -> &[f32] {
        let _ = index;
        &[]
    }
}

impl LineGroups for [LineGroup<'_>] {
    fn count(&self) -> usize {
        self.len()
    }

    fn extent(&self, index: usize) -> Option<LineGroupExtent> {
        extent(self.len(), index, |index| {
            let group = self.get(index)?;
            let line_count = group.line_count();
            Some(Ends {
                first: group.line(0)?,
                last: group.line(line_count.checked_sub(1)?)?,
                line_count,
                continues_from_previous: group.continues_from_previous(),
                continues_into_next: group.continues_into_next(),
            })
        })
    }

    fn group(&self, index: usize) -> Option<LineGroup<'_>> {
        self.get(index).copied()
    }
}

/// The geometry queries of one paragraph, over its display list and its rendered text.
///
/// A query that finds no line, as in a paragraph without lines, returns `None` or no rectangles.
#[derive(Debug)]
pub struct Geometry<'a, G: LineGroups + ?Sized> {
    groups: &'a G,
    text: &'a [u16],
    width: f32,
    indents: Indents,
}

impl<'a, G: LineGroups + ?Sized> Geometry<'a, G> {
    /// Creates the queries of a paragraph whose display list `groups` holds and whose rendered
    /// text, in UTF-16 code units, `text` holds, laid out with `style`.
    ///
    /// The queries read the width, the direction and the indents of `style`, and a width past
    /// `f32::MAX` counts as infinite. A selection that goes on past the end of a line runs to that
    /// width, or to the paragraph's left edge on a right-to-left line. Whitespace that hangs at the
    /// end of a left-to-right line, and a tab that ends the line's content with the whitespace
    /// around it, apart from those that other content follows in visual order, have their carets no
    /// further right than the end of the line's box, where the tail indent puts it, or than the
    /// width when a head indent puts the box past it. Their selection reaches no further than the
    /// width, and when the width is finite, a selection that goes on to the next line, or holds a
    /// line feed, a carriage return or U+2029 at such a line's end, covers them from their caret
    /// on, or from the right edge of other text on the line where a negative advance puts that edge
    /// past the caret. On a right-to-left line, the carets and the selection of whitespace that
    /// hangs reach no further left than the left edge, unless the width is infinite. None of these
    /// limits moves them back past the edge of the line's content or a formula on the line, and
    /// other whitespace that the line counts toward its content keeps its edges.
    #[must_use]
    pub fn from_display_list(groups: &'a G, text: &'a [u16], style: &ParagraphStyle<'_>) -> Self {
        let width = if style.width > f64::from(f32::MAX) {
            f32::INFINITY
        } else {
            narrow(style.width)
        };
        Self {
            groups,
            text,
            width,
            indents: Indents::new(style),
        }
    }

    /// Returns the position whose caret lies nearest a point.
    ///
    /// The point finds the line whose band holds its height, or the first or last line when it
    /// lies above or below them all. Of the caret positions on that line, the one nearest the
    /// point's x wins. When several lie as near, the smallest offset wins, and of one offset's two
    /// positions the downstream one wins. So of the offsets around a zero-width space, which
    /// share one caret, the offset before it wins. At the end of a line that wraps, the position
    /// is upstream, because only that position puts its caret on the line. A point over a formula
    /// gives the nearer of the formula's outer edges that its line holds, or the formula's start
    /// when the line holds neither, as a line that holds only the middle of a formula does.
    #[must_use]
    pub fn closest_position(&self, point: Point) -> Option<Position> {
        let line = self.line_at_height(point.y)?;
        let is_last = self.next_line(&line).is_none();
        let graphemes = self.caret_graphemes(&line);
        let paragraph_end = self.paragraph_end();
        let (left, right) = graphemes.iter().fold(
            (f32::INFINITY, f32::NEG_INFINITY),
            |(left, right), grapheme| (left.min(grapheme.left()), right.max(grapheme.right())),
        );
        let point_x = if left <= right {
            point.x.max(left).min(right)
        } else {
            point.x
        };
        let object = graphemes
            .iter()
            .find(|grapheme| {
                grapheme.object.is_some()
                    && grapheme.left() <= point_x
                    && point_x <= grapheme.right()
            })
            .and_then(|grapheme| grapheme.object.clone());
        let mut best: Option<(f32, Position)> = None;
        let mut consider = |x: f32, position: Position| {
            let distance = (x - point_x).abs();
            let wins = best.is_none_or(|(best_distance, best_position)| {
                match distance.total_cmp(&best_distance) {
                    Ordering::Less => true,
                    Ordering::Equal => ranks_before(position, best_position),
                    Ordering::Greater => false,
                }
            });
            if wins {
                best = Some((distance, position));
            }
        };
        if graphemes.is_empty() {
            consider(
                line.empty_x(),
                Position {
                    offset: line.text.start,
                    affinity: Affinity::Downstream,
                },
            );
        }
        let edges_object = |offset: u32| {
            object
                .as_ref()
                .is_none_or(|object| offset == object.start || offset == object.end)
        };
        for grapheme in &graphemes {
            if grapheme.stops_at_start() && edges_object(grapheme.text.start) {
                consider(
                    grapheme.start_edge(),
                    Position {
                        offset: grapheme.text.start,
                        affinity: Affinity::Downstream,
                    },
                );
            }
            if (!grapheme.ends_line || is_last)
                && grapheme.stops_at_end()
                && edges_object(grapheme.text.end)
            {
                let affinity = if grapheme.text.end >= paragraph_end {
                    Affinity::Downstream
                } else {
                    Affinity::Upstream
                };
                consider(
                    grapheme.end_edge(),
                    Position {
                        offset: grapheme.text.end,
                        affinity,
                    },
                );
            }
        }
        Some(best.map_or_else(
            || Position {
                offset:
                    object.map_or_else(|| self.normalize(line.text.start), |object| object.start),
                affinity: Affinity::Downstream,
            },
            |(_, position)| position,
        ))
    }

    /// Returns the caret of a position, 0 points wide, across its line's band and ink.
    ///
    /// An offset past the end of the text means the end of the text.
    #[must_use]
    pub fn caret_rect(&self, position: Position) -> Option<Rect> {
        let (line, x) = self.caret(position)?;
        let (top, bottom) = self.ink_band(&line);
        Some(Rect {
            x,
            y: top,
            width: 0.0,
            height: bottom - top,
        })
    }

    /// Writes to `out` the rectangles that a selection of a range covers, replacing what `out`
    /// held.
    ///
    /// Each rectangle covers the selected grapheme clusters of one line that lie side by side in
    /// one direction and follow one another in the text, across the line's band, so the edges of a
    /// rectangle that holds the range's start or end are carets of the range, apart from whitespace
    /// at the end of a line that reaches past the line's box, as the module docs describe. A
    /// grapheme cluster that a negative advance puts inside the rectangle before it, or whose end
    /// edge it puts before its start edge, takes a rectangle of its own. The rectangles come line
    /// by line in the order of the text, and from left to right on each line. Only the lines whose
    /// bands meet `visible` and the lines that hold the range's start and end give rectangles, so a
    /// selection of a long paragraph costs no more than the lines near `visible`. When the range
    /// goes on past the end of a line, or holds the character that ends it, such as a line feed,
    /// the selection runs on from the line's end to the width of the style that
    /// [`Self::from_display_list`] took, or to the left edge on a right-to-left line. It does so in
    /// the rectangle at the line's end, or in a rectangle of its own when text that is not selected
    /// lies between them. On a left-to-right line, a selection that goes on past the line's end, or
    /// holds a line feed, a carriage return or U+2029 there, runs on from the caret of the
    /// whitespace at the line's end, also across that whitespace where it reaches past the line's
    /// box, as the module docs describe, but not across other text that it leaves out. When the
    /// range started on an earlier line and the width is finite, the selection also runs back from
    /// the line's start to the left edge, or to that width on a right-to-left line, so it covers an
    /// indent before the line's text. It does so in the rectangle at the line's start, or in a
    /// rectangle of its own when text that is not selected, text in the other direction or text
    /// that a negative advance reverses lies at the line's start. An empty range gives no
    /// rectangles.
    pub fn selection_rects(&self, range: Range<u32>, visible: Rect, out: &mut Vec<SelectionRect>) {
        out.clear();
        let range = self.clamp(range);
        if range.is_empty() {
            return;
        }
        for line in self.lines_in(&range, visible, true) {
            if let Some(rect) = self.whole_line_rect(&line, &range) {
                out.push(rect);
            } else {
                self.line_selection_rects(&line, &range, out);
            }
        }
    }

    /// Returns the one rectangle of a line that a selection starts above and ends below, or `None`
    /// for a line whose grapheme clusters it takes to tell.
    ///
    /// Such a selection covers all of the line from the left edge to the width. When the text runs
    /// from left to right, the glyphs follow one another in the order of the text and nothing
    /// reaches past the width, no other text can split the rectangle. Most lines of a long selection
    /// are such ones, and finding the clusters of each costs far more.
    fn whole_line_rect(&self, line: &LineView, range: &Range<u32>) -> Option<SelectionRect> {
        let goes_past = range.start < line.text.start && line.text.end < range.end;
        if !goes_past
            || !self.width.is_finite()
            || line.direction != WritingDirection::LeftToRight
            || line.left < 0.0
        {
            return None;
        }
        let mut end = line.left;
        for (group_index, _, entry) in &line.entries {
            if entry.inline_box_count > 0 {
                return None;
            }
            let group = self.group(*group_index)?;
            let pen_positions = self.groups.pen_positions(*group_index);
            for run in group.runs_of(entry) {
                let run_end = run.x + run.advance;
                let follows = (run.x - end).abs() <= EDGE_TOLERANCE;
                let fits = run.hangs || run_end <= self.width;
                if run.bidi_level != 0 || !follows || !fits {
                    return None;
                }
                let first_glyph = usize::try_from(run.first_glyph).ok()?;
                let mut last = (0, 0.0);
                for (index, glyph) in (first_glyph..).zip(group.glyphs_of(&run)) {
                    let pen = pen_positions.get(index).copied().unwrap_or(glyph.x);
                    if glyph.cluster < last.0 || !(last.1..=run.advance).contains(&pen) {
                        return None;
                    }
                    last = (glyph.cluster, pen);
                }
                end = run_end;
            }
        }
        let (top, bottom) = self.band(line);
        Some(SelectionRect {
            rect: Rect {
                x: 0.0,
                y: top,
                width: self.width,
                height: bottom - top,
            },
            direction: line.direction,
            contains_start: false,
            contains_end: false,
        })
    }

    /// Adds to `out` the rectangles that a selection of a range covers on one line, as
    /// [`Self::selection_rects`] describes them.
    fn line_selection_rects(
        &self,
        line: &LineView,
        range: &Range<u32>,
        out: &mut Vec<SelectionRect>,
    ) {
        let (graphemes, runs_on) = self.selection_graphemes(line, range);
        let others = right_edge_before(&graphemes, line.text.end) - EDGE_TOLERANCE;
        let mut selected: Vec<&Grapheme> = Vec::with_capacity(graphemes.len());
        selected.extend(
            graphemes.iter().filter(|grapheme| {
                grapheme.text.start < range.end && grapheme.text.end > range.start
            }),
        );
        let start = selected
            .iter()
            .map(|grapheme| grapheme.text.start)
            .min()
            .filter(|_| line.text.start <= range.start && range.start < line.text.end);
        let end = selected
            .iter()
            .map(|grapheme| grapheme.text.end)
            .max()
            .filter(|_| line.text.start < range.end && range.end <= line.text.end);
        let goes_past = runs_on || selected.iter().any(|grapheme| grapheme.ends_line);
        selected.sort_by(|a, b| {
            a.left()
                .total_cmp(&b.left())
                .then_with(|| a.is_right_to_left().cmp(&b.is_right_to_left()))
                .then_with(|| match a.direction {
                    WritingDirection::LeftToRight => a.text.start.cmp(&b.text.start),
                    WritingDirection::RightToLeft => b.text.start.cmp(&a.text.start),
                })
        });
        let (top, bottom) = self.band(line);
        let first = out.len();
        let mut part_text = 0..0;
        let mut part_is_reversed = false;
        let mut leftmost_is_reversed = false;
        let mut line_end = None;
        for grapheme in selected {
            let holds_start = start == Some(grapheme.text.start);
            let holds_end = end == Some(grapheme.text.end);
            let follows = match grapheme.direction {
                WritingDirection::LeftToRight => grapheme.text.start == part_text.end,
                WritingDirection::RightToLeft => grapheme.text.end == part_text.start,
            };
            let is_reversed = grapheme.is_reversed();
            if let Some(part) = out[first..].last_mut().filter(|part| {
                !is_reversed
                    && !part_is_reversed
                    && part.direction == grapheme.direction
                    && follows
                    && grapheme.left() <= part.rect.x + part.rect.width + EDGE_TOLERANCE
                    && grapheme.right() >= part.rect.x + part.rect.width - EDGE_TOLERANCE
            }) {
                let right = (part.rect.x + part.rect.width).max(grapheme.right());
                part.rect.width = right - part.rect.x;
                part.contains_start |= holds_start;
                part.contains_end |= holds_end;
                part_text = join(&part_text, &grapheme.text);
            } else {
                part_text = grapheme.text.clone();
                part_is_reversed = is_reversed;
                if out.len() == first {
                    leftmost_is_reversed = is_reversed;
                }
                out.push(SelectionRect {
                    rect: Rect {
                        x: grapheme.left(),
                        y: top,
                        width: grapheme.right() - grapheme.left(),
                        height: bottom - top,
                    },
                    direction: grapheme.direction,
                    contains_start: holds_start,
                    contains_end: holds_end,
                });
            }
            if runs_on && grapheme.text.end == line.text.end && grapheme.left() >= others {
                line_end = Some(out.len() - 1);
            }
        }
        let band = (top, bottom);
        if goes_past && self.width.is_finite() {
            self.pad(line, &graphemes, band, out, (first, line_end));
        }
        if range.start < line.text.start && self.width.is_finite() {
            let start_is_reversed = match line.direction {
                WritingDirection::LeftToRight => leftmost_is_reversed,
                WritingDirection::RightToLeft => part_is_reversed,
            };
            self.pad_start(line, &graphemes, band, start_is_reversed, out, first);
        }
    }

    /// Returns the grapheme clusters of a line for a selection of `range`, and whether the
    /// selection goes on past the line's end or holds a line feed, a carriage return or U+2029
    /// there. When it does, the whitespace at the line's end moves back to its caret, as
    /// [`Self::hold_end_whitespace`] describes.
    fn selection_graphemes(&self, line: &LineView, range: &Range<u32>) -> (Vec<Grapheme>, bool) {
        let mut graphemes = self.graphemes(line);
        let runs_on = range.end > line.text.end
            || (range.end == line.text.end
                && graphemes.last().is_some_and(|last| last.ends_paragraph));
        if runs_on {
            self.hold_end_whitespace(&mut graphemes, line, true);
        }
        (graphemes, runs_on)
    }

    /// Writes to `out` one rectangle for each line that a range of text reaches, replacing what
    /// `out` held.
    ///
    /// A rectangle spans the range's grapheme clusters on its line from the leftmost to the
    /// rightmost, across the line's band and ink, so it can serve as the frame of a link or of an
    /// accessibility element. Only the lines whose bands meet `visible` give rectangles, in the
    /// order of the text. An empty range gives no rectangles.
    pub fn line_rects(&self, range: Range<u32>, visible: Rect, out: &mut Vec<Rect>) {
        out.clear();
        let range = self.clamp(range);
        if range.is_empty() {
            return;
        }
        for line in self.lines_in(&range, visible, false) {
            let selected: Vec<Grapheme> = self
                .graphemes(&line)
                .into_iter()
                .filter(|grapheme| {
                    grapheme.text.start < range.end && grapheme.text.end > range.start
                })
                .collect();
            let left = selected
                .iter()
                .map(Grapheme::left)
                .fold(f32::INFINITY, f32::min);
            let right = selected
                .iter()
                .map(Grapheme::right)
                .fold(f32::NEG_INFINITY, f32::max);
            if left > right {
                continue;
            }
            let (top, bottom) = self.ink_band(&line);
            out.push(Rect {
                x: left,
                y: top,
                width: right - left,
                height: bottom - top,
            });
        }
    }

    /// Writes to `out` the edges of every grapheme cluster of a line, in the order of the text,
    /// replacing what `out` held.
    ///
    /// `line` is the index of the line in the line group at the index `group`. A line that
    /// continues across line groups gives the clusters of all its entries, whichever of them the
    /// indices name. The rectangles that [`Self::selection_rects`] gives for a range on the line
    /// lie at these edges when the range leaves out the character that ends the line. So one call
    /// tells what every such range covers, where a selection for each would walk the line each
    /// time. An inline box of a formula counts as one cluster, although a selection covers every
    /// inline box of a formula that it starts or ends inside. The part of a cluster after a line
    /// start inside it counts as one too. When the paragraph has no such line, `out` ends up empty.
    pub fn grapheme_edges(&self, group: usize, line: usize, out: &mut Vec<GraphemeEdges>) {
        out.clear();
        let Some(line) = self
            .group(group)
            .filter(|group| line < group.line_count())
            .and_then(|_| self.line(group, line))
        else {
            return;
        };
        out.extend(
            self.graphemes(&line)
                .into_iter()
                .map(|grapheme| GraphemeEdges {
                    start: grapheme.start_edge(),
                    end: grapheme.end_edge(),
                    text: grapheme.text,
                    direction: grapheme.direction,
                }),
        );
    }

    /// Runs the selection rectangles of one line, which start at `first` in `out`, on from the
    /// line's end to the width, or to the left edge on a right-to-left line.
    ///
    /// The rectangle at the line's end grows when nothing lies between it and the line's end and
    /// its direction is the line's. Otherwise a rectangle of its own fills the space after the
    /// line's text, so that the selection covers no text that it does not hold and the edge of a
    /// rectangle in the other direction stays where its text ends. On a left-to-right line, the
    /// rectangle at the index that `line_end` holds in `out` grows to the width instead, also
    /// across whitespace that reaches past the box, because the selection runs on from the caret
    /// across that whitespace. [`Self::selection_rects`] sets `line_end` to the rectangle that
    /// holds the line's last character when the selection goes on past it, or a line feed, a
    /// carriage return or U+2029 at the line's end, and only when no other text of the line reaches
    /// past that character's left edge, as a negative advance or bidirectional reordering can make
    /// it. The rectangle grows only when it runs in the line's direction.
    fn pad(
        &self,
        line: &LineView,
        graphemes: &[Grapheme],
        (top, bottom): (f32, f32),
        out: &mut Vec<SelectionRect>,
        (first, line_end): (usize, Option<usize>),
    ) {
        let part = |x: f32, width: f32| SelectionRect {
            rect: Rect {
                x,
                y: top,
                width,
                height: bottom - top,
            },
            direction: line.direction,
            contains_start: false,
            contains_end: false,
        };
        match line.direction {
            WritingDirection::LeftToRight => {
                if let Some(rect) = line_end
                    .and_then(|index| out.get_mut(index))
                    .filter(|rect| rect.direction == line.direction)
                {
                    let right = (rect.rect.x + rect.rect.width).max(self.width);
                    rect.rect.width = right - rect.rect.x;
                    return;
                }
                let end = graphemes
                    .iter()
                    .map(Grapheme::right)
                    .fold(line.right, f32::max);
                if end >= self.width {
                    return;
                }
                match out[first..].last_mut() {
                    Some(last)
                        if last.direction == line.direction
                            && last.rect.x + last.rect.width >= end - EDGE_TOLERANCE =>
                    {
                        last.rect.width = self.width - last.rect.x;
                    }
                    _ => out.push(part(end, self.width - end)),
                }
            }
            WritingDirection::RightToLeft => {
                let end = graphemes
                    .iter()
                    .map(Grapheme::left)
                    .fold(line.left, f32::min);
                if end <= 0.0 {
                    return;
                }
                match out[first..].first_mut() {
                    Some(leftmost)
                        if leftmost.direction == line.direction
                            && leftmost.rect.x <= end + EDGE_TOLERANCE =>
                    {
                        leftmost.rect.width += leftmost.rect.x;
                        leftmost.rect.x = 0.0;
                    }
                    _ => out.insert(first, part(0.0, end)),
                }
            }
        }
    }

    /// Runs the selection rectangles of one line, which start at `first` in `out`, back from the
    /// line's start to the left edge, or to the width on a right-to-left line, for a selection
    /// that started on an earlier line. The width must be finite.
    ///
    /// The rectangle at the line's start grows when nothing lies between it and the line's start
    /// and its direction is the line's. Otherwise a rectangle of its own fills the space before
    /// the line's text, as [`Self::pad`] does at the line's end. It does so too when
    /// `is_reversed` tells that a negative advance put the end edge of that rectangle's text
    /// before its start edge, because growing it would move the edge where a caret of the
    /// selection lies.
    fn pad_start(
        &self,
        line: &LineView,
        graphemes: &[Grapheme],
        (top, bottom): (f32, f32),
        is_reversed: bool,
        out: &mut Vec<SelectionRect>,
        first: usize,
    ) {
        let part = |x: f32, width: f32| SelectionRect {
            rect: Rect {
                x,
                y: top,
                width,
                height: bottom - top,
            },
            direction: line.direction,
            contains_start: false,
            contains_end: false,
        };
        match line.direction {
            WritingDirection::LeftToRight => {
                let start = graphemes
                    .iter()
                    .map(Grapheme::left)
                    .fold(line.left, f32::min);
                if start <= 0.0 {
                    return;
                }
                match out[first..].first_mut() {
                    Some(leftmost)
                        if !is_reversed
                            && leftmost.direction == line.direction
                            && leftmost.rect.x <= start + EDGE_TOLERANCE =>
                    {
                        leftmost.rect.width += leftmost.rect.x;
                        leftmost.rect.x = 0.0;
                    }
                    _ => out.insert(first, part(0.0, start)),
                }
            }
            WritingDirection::RightToLeft => {
                let start = graphemes
                    .iter()
                    .map(Grapheme::right)
                    .fold(line.right, f32::max);
                if start >= self.width {
                    return;
                }
                match out[first..].last_mut() {
                    Some(last)
                        if !is_reversed
                            && last.direction == line.direction
                            && last.rect.x + last.rect.width >= start - EDGE_TOLERANCE =>
                    {
                        last.rect.width = self.width - last.rect.x;
                    }
                    _ => out.push(part(start, self.width - start)),
                }
            }
        }
    }

    /// Returns the line that a position's caret lies on and the caret's x.
    fn caret(&self, position: Position) -> Option<(LineView, f32)> {
        let offset = position.offset.min(self.paragraph_end());
        let mut line = self.line_at_offset(offset)?;
        let mut graphemes = self.caret_graphemes(&line);
        let offset = stop_before(&graphemes, offset);
        if offset < line.text.start {
            line = self.line_at_offset(offset)?;
            graphemes = self.caret_graphemes(&line);
        }
        let index = graphemes.partition_point(|grapheme| grapheme.text.end <= offset);
        if position.affinity == Affinity::Upstream
            && offset == line.text.start
            && let Some(previous) = self.previous_line(&line)
            && let Some(x) = self
                .caret_graphemes(&previous)
                .last()
                .filter(|last| !last.ends_line)
                .map(Grapheme::end_edge)
        {
            return Some((previous, x));
        }
        let x = match graphemes.get(index) {
            Some(grapheme) if position.affinity == Affinity::Downstream || index == 0 => {
                grapheme.start_edge()
            }
            Some(_) => graphemes[index - 1].end_edge(),
            None => graphemes
                .last()
                .map_or_else(|| line.empty_x(), Grapheme::end_edge),
        };
        Some((line, x))
    }

    /// Returns the end of the paragraph's text.
    fn paragraph_end(&self) -> u32 {
        u32::try_from(self.text.len()).unwrap_or(u32::MAX)
    }

    /// Returns an offset within the paragraph's text, moved to the start of the grapheme cluster
    /// or formula that it lies inside.
    fn normalize(&self, offset: u32) -> u32 {
        let (offset, cluster_start, object) = self.enclosing(offset);
        object.map_or(cluster_start, |object| object.start.min(offset))
    }

    /// Returns an offset within the paragraph's text, the start of the grapheme cluster that it
    /// lies inside, and the text of the formula or attachment that it lies inside or starts.
    fn enclosing(&self, offset: u32) -> (u32, u32, Option<Range<u32>>) {
        let offset = offset.min(self.paragraph_end());
        self.line_at_offset(offset)
            .and_then(|line| self.cluster_at(&line, offset))
            .map_or((offset, offset, None), |(start, object)| {
                (offset, start.min(offset), object)
            })
    }

    /// Returns the start of the grapheme cluster of a line that holds an offset, and the text of
    /// the formula or attachment that the cluster lies in, or `None` past the end of the line.
    ///
    /// On a line without formulas and attachments, the query reads only the text around the
    /// offset, out to the nearest place on each side that [`is_between_ascii`] tells or to the end
    /// of the line.
    fn cluster_at(&self, line: &LineView, offset: u32) -> Option<(u32, Option<Range<u32>>)> {
        if line
            .entries
            .iter()
            .any(|(_, _, entry)| entry.inline_box_count > 0)
        {
            let graphemes = self.graphemes(line);
            let index = graphemes.partition_point(|grapheme| grapheme.text.end <= offset);
            return graphemes
                .get(index)
                .map(|grapheme| (grapheme.text.start, grapheme.object.clone()));
        }
        let text = self.line_units(line);
        let at = offset.saturating_sub(line.text.start) as usize;
        let after = text.get(at..).filter(|after| !after.is_empty())?;
        let end = after
            .windows(2)
            .position(is_between_ascii)
            .map_or(text.len(), |index| at + index + 1);
        let start = text[..=at]
            .windows(2)
            .rposition(is_between_ascii)
            .map_or(0, |index| index + 1);
        let cluster = grapheme_cluster_ends(&text[start..end])
            .into_iter()
            .map(|boundary| start + boundary)
            .take_while(|&boundary| boundary <= at)
            .last()
            .unwrap_or(start);
        Some((line.text.start + u32::try_from(cluster).ok()?, None))
    }

    /// Returns the UTF-16 code units of a line's text.
    fn line_units(&self, line: &LineView) -> &'a [u16] {
        let start = line.text.start as usize;
        let end = (line.text.end as usize).min(self.text.len());
        self.text.get(start..end).unwrap_or_default()
    }

    /// Returns a range within the paragraph's text whose ends are caret stops outside formulas.
    ///
    /// An end inside a grapheme cluster moves to the cluster's start, or to the line's start when a
    /// line starts inside the cluster at or before the end, so a range inside one cluster on one
    /// line is empty. A range that holds part of a formula grows to hold all of it, as Math.md asks
    /// of a selection.
    fn clamp(&self, range: Range<u32>) -> Range<u32> {
        let start = self.normalize(range.start);
        if range.end <= range.start {
            return start..start;
        }
        let (end, cluster_start, object) = self.enclosing(range.end);
        let end = match object {
            Some(object) if object.start < end => object.end,
            _ => cluster_start,
        };
        start..end.max(start)
    }

    /// Returns the lines that a range reaches and whose bands meet `visible`, in the order of the
    /// text, together with the lines that hold the range's ends when `with_ends` is true.
    fn lines_in(&self, range: &Range<u32>, visible: Rect, with_ends: bool) -> Vec<LineView> {
        let count = self.groups.count();
        if count == 0 {
            return Vec::new();
        }
        let first = partition(count, |index| {
            self.groups
                .extent(index)
                .is_none_or(|extent| extent.text.end <= range.start)
        })
        .min(count - 1);
        let end = partition(count, |index| {
            self.groups
                .extent(index)
                .is_none_or(|extent| extent.text.start < range.end)
        })
        .clamp(first + 1, count);
        let above = partition(count, |index| {
            self.groups
                .extent(index + 1)
                .is_some_and(|next| next.top < visible.y)
        });
        let reaching = partition(count, |index| {
            self.groups
                .extent(index)
                .is_some_and(|extent| extent.top - visible.y <= visible.height)
        });
        let mut group_indices: Vec<usize> = (first.max(above)..end.min(reaching)).collect();
        if with_ends {
            group_indices.extend([first, end - 1]);
            group_indices.sort_unstable();
            group_indices.dedup();
        }
        let mut lines: Vec<LineView> = Vec::new();
        let mut assembled: Option<(usize, usize)> = None;
        for group_index in group_indices {
            let Some(group) = self.groups.group(group_index) else {
                continue;
            };
            for index in 0..group.line_count() {
                if assembled.is_some_and(|last| (group_index, index) <= last) {
                    continue;
                }
                let Some(line) = self.line(group_index, index) else {
                    continue;
                };
                assembled = Some(line.last);
                let reached = line.text.start < range.end && line.text.end > range.start
                    || line.text.is_empty() && range.contains(&line.text.start);
                let holds_start = line.text.start <= range.start && range.start < line.text.end;
                let holds_end = line.text.start < range.end && range.end <= line.text.end;
                let (top, bottom) = self.band(&line);
                let near = visible.meets_heights(top, bottom);
                if reached && (near || with_ends && (holds_start || holds_end)) {
                    lines.push(line);
                }
            }
        }
        lines
    }

    /// Returns the line group at an index.
    fn group(&self, index: usize) -> Option<LineGroup<'a>> {
        self.groups.group(index)
    }

    /// Returns the line whose entry is the line at `index` of the line group at `group`.
    fn line(&self, mut group: usize, mut index: usize) -> Option<LineView> {
        while index == 0 && group > 0 && self.group(group)?.continues_from_previous() {
            group -= 1;
            index = self.group(group)?.line_count().checked_sub(1)?;
        }
        let first = (group, index);
        let mut entries = Vec::new();
        loop {
            let current = self.group(group)?;
            entries.push((group, index, current.line(index)?));
            let continues = index + 1 == current.line_count()
                && current.continues_into_next()
                && group + 1 < self.groups.count();
            if !continues {
                break;
            }
            group += 1;
            index = 0;
        }
        LineView::new(first, entries)
    }

    /// Returns the text of the line at `index` of the line group at `group_index`, with the text
    /// of all its entries when it continues across line groups.
    fn line_text(
        &self,
        group: &LineGroup<'_>,
        group_index: usize,
        index: usize,
    ) -> Option<Range<u32>> {
        let continues = index == 0 && group.continues_from_previous()
            || index + 1 == group.line_count() && group.continues_into_next();
        if continues {
            self.line(group_index, index).map(|line| line.text)
        } else {
            group.line(index).map(|line| text_of(&line))
        }
    }

    /// Returns the line after `line`, or `None` after the last line.
    fn next_line(&self, line: &LineView) -> Option<LineView> {
        let (group, index) = line.last;
        if index + 1 < self.group(group)?.line_count() {
            self.line(group, index + 1)
        } else if group + 1 < self.groups.count() {
            self.line(group + 1, 0)
        } else {
            None
        }
    }

    /// Returns the line before `line`, or `None` before the first line.
    fn previous_line(&self, line: &LineView) -> Option<LineView> {
        let (group, index) = line.first;
        if index > 0 {
            self.line(group, index - 1)
        } else if group > 0 {
            let previous = group - 1;
            self.line(previous, self.group(previous)?.line_count().checked_sub(1)?)
        } else {
            None
        }
    }

    /// Returns the line that holds an offset. An offset at the end of a line belongs to the line
    /// after it, and an offset at or past the end of the text to the last line.
    fn line_at_offset(&self, offset: u32) -> Option<LineView> {
        let count = self.groups.count();
        let group_index = partition(count, |index| {
            self.groups
                .extent(index)
                .is_none_or(|extent| extent.text.end <= offset)
        })
        .min(count.checked_sub(1)?);
        let group = self.group(group_index)?;
        let index = partition(group.line_count(), |index| {
            self.line_text(&group, group_index, index)
                .is_none_or(|text| text.end <= offset)
        })
        .min(group.line_count().checked_sub(1)?);
        self.line(group_index, index)
    }

    /// Returns the line whose band holds a height, or the first or last line when the height lies
    /// above or below every line.
    fn line_at_height(&self, y: f32) -> Option<LineView> {
        let count = self.groups.count();
        if count == 0 {
            return None;
        }
        let group_index = partition(count, |index| {
            self.groups
                .extent(index)
                .is_some_and(|extent| extent.top <= y)
        })
        .saturating_sub(1);
        let group = self.group(group_index)?;
        let index = partition(group.line_count(), |index| {
            group.line(index).is_some_and(|line| line.top <= y)
        })
        .saturating_sub(1);
        self.line(group_index, index)
    }

    /// Returns the top and bottom of a line's band.
    fn band(&self, line: &LineView) -> (f32, f32) {
        let (group, index) = line.last;
        let next = if index + 1 < self.group(group).map_or(0, |group| group.line_count()) {
            self.group(group).and_then(|group| group.line(index + 1))
        } else {
            self.group(group + 1).and_then(|group| group.line(0))
        };
        let bottom = next.map_or(line.top + line.height, |next| next.top.max(line.top));
        (line.top, bottom)
    }

    /// Returns the top and bottom of a line's band, widened to hold the line's ink.
    fn ink_band(&self, line: &LineView) -> (f32, f32) {
        let (top, bottom) = self.band(line);
        (top.min(line.ink_top), bottom.max(line.ink_bottom))
    }

    /// Returns the grapheme clusters of a line in the order of the text, each with the edges of
    /// its glyphs.
    ///
    /// The work is linear in the length of the line. Boundaries, shaped clusters and inline boxes
    /// all come in the order of the text, so each is visited once.
    #[inline(never)]
    fn graphemes(&self, line: &LineView) -> Vec<Grapheme> {
        let clusters = self.clusters(line);
        let text = self.line_units(line);
        let mut inline_boxes = clusters
            .iter()
            .filter(|span| span.object.is_some())
            .peekable();
        let mut boundaries = Vec::with_capacity(text.len() + 1);
        boundaries.push(line.text.start);
        for boundary in grapheme_cluster_ends(text)
            .into_iter()
            .filter_map(|boundary| u32::try_from(boundary).ok())
            .map(|boundary| line.text.start + boundary)
        {
            while let Some(inline_box) = inline_boxes.next_if(|span| span.text.end <= boundary) {
                boundaries.extend([inline_box.text.start, inline_box.text.end]);
            }
            if inline_boxes
                .peek()
                .is_none_or(|span| span.text.start >= boundary)
            {
                boundaries.push(boundary);
            }
        }
        boundaries.dedup();
        let mut graphemes: Vec<Grapheme> = Vec::with_capacity(boundaries.len());
        let (mut first_grapheme, mut first_cluster, mut cluster) = (0, 0, 0);
        for pair in boundaries.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let units = text
                .get((from - line.text.start) as usize..(to - line.text.start) as usize)
                .unwrap_or_default();
            graphemes.push(Grapheme::new(from..to, units));
            while clusters
                .get(cluster)
                .is_some_and(|span| span.text.end <= to)
            {
                cluster += 1;
            }
            let inside = clusters
                .get(cluster)
                .is_some_and(|span| span.text.start < to && to < span.text.end);
            if !inside {
                spread(
                    &mut graphemes[first_grapheme..],
                    &clusters[first_cluster..cluster],
                );
                first_grapheme = graphemes.len();
                first_cluster = cluster;
            }
        }
        spread(
            &mut graphemes[first_grapheme..],
            clusters.get(first_cluster..).unwrap_or_default(),
        );
        place_text_without_glyphs(&mut graphemes, line);
        self.hold_end_whitespace(&mut graphemes, line, false);
        graphemes
    }

    /// Moves the edges of the whitespace at the end of a line that reaches past the width to the
    /// width, or to the left edge on a right-to-left line, so that its carets and selection stay
    /// inside the paragraph. That whitespace is the text that hangs and, on a left-to-right line,
    /// the tabs and whitespace before it that hold a tab, as [`Self::split_end_whitespace`] tells,
    /// whose stops can lie past the width. Those of them that other content follows in visual order
    /// keep their edges, and their right edges count as other text. On a left-to-right line, when
    /// `runs_on` tells that a selection goes on past the line's end or holds a line feed, a
    /// carriage return or U+2029 there, the rest of that whitespace moves back further, to its
    /// caret at the end of the line's box, because the selection then starts there. Where other
    /// text on the line reaches past that caret, the whitespace stops at that text's right edge
    /// instead, or at the width when that edge lies past the width and the line's content does not.
    /// Other whitespace that the line counts toward the width, as it counts a figure space before a
    /// break between grapheme clusters, lies inside the line's content and keeps its edges. A space
    /// that other text follows keeps its edges, also where a negative advance after it brings the
    /// line back inside the width. The edges never move back past the edge of the line's content,
    /// which can lie past the width, or past a formula that scrolls sideways beyond that edge.
    fn hold_end_whitespace(&self, graphemes: &mut [Grapheme], line: &LineView, runs_on: bool) {
        if !self.width.is_finite() {
            return;
        }
        let box_end = self.box_end(line, graphemes);
        let (text, whitespace, inside) = self.split_end_whitespace(graphemes, line);
        match line.direction {
            WritingDirection::LeftToRight => {
                let content = inline_boxes(text)
                    .map(Grapheme::right)
                    .fold(line.right, f32::max);
                let width = self.width.max(content);
                let selection_start = text
                    .iter()
                    .chain(inside.iter().map(|grapheme| &**grapheme))
                    .map(Grapheme::right)
                    .fold(box_end.min(self.width).max(content), f32::max)
                    .min(width);
                for grapheme in whitespace {
                    let limit = if runs_on { selection_start } else { width };
                    grapheme.start = grapheme.start.min(limit);
                    grapheme.end = grapheme.end.min(limit);
                }
            }
            WritingDirection::RightToLeft => {
                let limit = inline_boxes(text)
                    .map(Grapheme::left)
                    .fold(line.left.min(0.0), f32::min);
                for grapheme in whitespace {
                    grapheme.start = grapheme.start.max(limit);
                    grapheme.end = grapheme.end.max(limit);
                }
            }
        }
    }

    /// Returns the right edge of the box of a line whose grapheme clusters are `graphemes`.
    fn box_end(&self, line: &LineView, graphemes: &[Grapheme]) -> f32 {
        let frame = self.indents.frame(self.starts_paragraph(line, graphemes));
        narrow(frame.left + frame.width)
    }

    /// Returns the grapheme clusters of a line as [`Self::graphemes`] does, with the edges of the
    /// whitespace at the end of a left-to-right line, which hangs or reaches a tab's stop, moved
    /// back to the end of the line's box, where its carets lie. The selection of that whitespace
    /// still reaches the width. The edges never move back past the edge of the line's content or
    /// past a formula that scrolls sideways beyond it.
    fn caret_graphemes(&self, line: &LineView) -> Vec<Grapheme> {
        let mut graphemes = self.graphemes(line);
        if line.direction == WritingDirection::LeftToRight {
            let box_end = self.box_end(line, &graphemes);
            let (text, whitespace, _) = self.split_end_whitespace(&mut graphemes, line);
            let limit = inline_boxes(text)
                .map(Grapheme::right)
                .fold(box_end.max(line.right), f32::max);
            for grapheme in whitespace {
                grapheme.start = grapheme.start.min(limit);
                grapheme.end = grapheme.end.min(limit);
            }
        }
        graphemes
    }

    /// Splits the grapheme clusters of a line, in the order of the text, before the whitespace at
    /// its end, which is the text that hangs and, on a left-to-right line, the tabs and whitespace
    /// before it at the end of the content when they hold a tab.
    ///
    /// The text that hangs starts where the first run of the line that the display list marks as
    /// hanging starts, or earlier where text that no glyph holds, such as a line feed, follows the
    /// text that the line's other runs and its inline boxes hold. Whitespace that the line counts
    /// toward its content never hangs, as a figure space before a break between grapheme clusters
    /// does not. The tabs and whitespace before it are those that [`is_tab_whitespace`] tells,
    /// whose advances reach the tabs' stops past the content's edge, as the typesetter places them.
    /// A right-to-left line keeps them inside its content, as the typesetter does. So does a
    /// left-to-right line for those before a hyphen that the line draws at a soft hyphen, which is
    /// content too. Returns the clusters before that whitespace, the clusters of it whose edges
    /// move back, and the clusters of it that other content follows in visual order, as
    /// [`Self::text_before_content`] finds them. The typesetter keeps the last ones inside the
    /// content, so they keep their edges, and a tab among them does not count as one that the
    /// whitespace holds.
    #[inline(never)]
    fn split_end_whitespace<'g>(
        &self,
        graphemes: &'g mut [Grapheme],
        line: &LineView,
    ) -> (
        &'g mut [Grapheme],
        Vec<&'g mut Grapheme>,
        Vec<&'g mut Grapheme>,
    ) {
        let (first, keeps) = self.end_whitespace(graphemes, line);
        let (text, whitespace) = graphemes.split_at_mut(first);
        let (mut moving, mut inside) = (Vec::new(), Vec::new());
        for (grapheme, keeps) in whitespace.iter_mut().zip(keeps) {
            if keeps {
                inside.push(grapheme);
            } else {
                moving.push(grapheme);
            }
        }
        (text, moving, inside)
    }

    /// Returns the index in `graphemes`, the grapheme clusters of a line in the order of the text,
    /// of the first cluster of the whitespace at the line's end, and whether each cluster from
    /// there on keeps its edges, as [`Self::split_end_whitespace`] splits them. A soft hyphen that
    /// ends the line's text before any text that hangs is one that the line draws as a hyphen,
    /// because the typesetter lets a soft hyphen that it does not draw there hang.
    fn end_whitespace(&self, graphemes: &[Grapheme], line: &LineView) -> (usize, Vec<bool>) {
        let (mut hanging, mut content) = (line.text.end, line.text.start);
        for (group_index, _, entry) in &line.entries {
            let Some(group) = self.group(*group_index) else {
                continue;
            };
            for run in group.runs_of(entry) {
                if run.hangs {
                    hanging = hanging.min(run.text_start);
                } else {
                    content = content.max(run.text_start.saturating_add(run.text_length.into()));
                }
            }
            for inline_box in group.inline_boxes_of(entry) {
                content = content.max(inline_box.text_start.saturating_add(inline_box.text_length));
            }
        }
        let start = hanging.min(content);
        let hangs_from = graphemes.partition_point(|grapheme| grapheme.text.start < start);
        let hanging = (hangs_from, vec![false; graphemes.len() - hangs_from]);
        if line.direction == WritingDirection::RightToLeft {
            return hanging;
        }
        let units = |grapheme: &Grapheme| {
            self.text
                .get(grapheme.text.start as usize..grapheme.text.end as usize)
                .unwrap_or_default()
        };
        let suffix = graphemes[..hangs_from]
            .iter()
            .rev()
            .take_while(|grapheme| {
                let drawn_hyphen = units(grapheme) == [0xAD] && grapheme.text.end == line.text.end;
                grapheme.object.is_none()
                    && !drawn_hyphen
                    && char::decode_utf16(units(grapheme).iter().copied())
                        .all(|character| character.is_ok_and(is_tab_whitespace))
            })
            .count();
        let first = hangs_from - suffix;
        let mut keeps = vec![false; graphemes.len() - first];
        if let Some(whitespace) = graphemes.get(first).filter(|_| suffix > 0) {
            let before = self.text_before_content(line, whitespace.text.start);
            for (grapheme, keeps) in graphemes[first..hangs_from].iter().zip(&mut keeps) {
                let found = before.partition_point(|range| range.end <= grapheme.text.start);
                *keeps = before
                    .get(found)
                    .is_some_and(|range| range.start <= grapheme.text.start);
            }
        }
        let holds_tab = graphemes[first..hangs_from]
            .iter()
            .zip(&keeps)
            .any(|(grapheme, keeps)| !keeps && units(grapheme).contains(&u16::from(b'\t')));
        if holds_tab { (first, keeps) } else { hanging }
    }

    /// Returns the ranges of the text from `suffix` on that other content of a left-to-right line
    /// follows in visual order, in the order of the text.
    ///
    /// The content is the text of the line before `suffix`. Its runs follow one another in visual
    /// order, so a run from `suffix` on comes before content when a run of content follows it, or
    /// when it runs from right to left and holds content too, because rule L2 of UAX #9 then puts
    /// that content after it, as the typesetter finds it. An inline box takes the place of its runs
    /// in that order, and one without runs sits where its first run would be.
    fn text_before_content(&self, line: &LineView, suffix: u32) -> Vec<Range<u32>> {
        let mut items = Vec::new();
        for (group_index, _, entry) in &line.entries {
            let Some(group) = self.group(*group_index) else {
                continue;
            };
            let mut inline_boxes = group
                .inline_boxes_of(entry)
                .map(|inline_box| {
                    let runs = inline_box.first_run
                        ..inline_box.first_run.saturating_add(inline_box.run_count);
                    let text = inline_box.text_start
                        ..inline_box.text_start.saturating_add(inline_box.text_length);
                    (runs, text)
                })
                .peekable();
            let mut held_until = entry.first_run;
            for (index, run) in (entry.first_run..).zip(group.runs_of(entry)) {
                while let Some((runs, text)) = inline_boxes.next_if(|(runs, _)| runs.start <= index)
                {
                    held_until = held_until.max(runs.end);
                    items.push((text, false));
                }
                if index >= held_until && !run.hangs {
                    let end = run.text_start.saturating_add(run.text_length.into());
                    items.push((run.text_start..end, run.bidi_level % 2 == 1));
                }
            }
            items.extend(inline_boxes.map(|(_, text)| (text, false)));
        }
        let mut before = Vec::new();
        let mut content_after = false;
        for (text, right_to_left) in items.iter().rev() {
            let holds_content = text.start < suffix;
            if (content_after || (*right_to_left && holds_content)) && text.end > suffix {
                before.push(text.start.max(suffix)..text.end);
            }
            content_after |= holds_content;
        }
        before.sort_unstable_by_key(|range| range.start);
        before
    }

    /// Returns whether a line whose grapheme clusters are `graphemes` starts a paragraph, as the
    /// typesetter tells it. A line that goes on with a formula from the line before it does not,
    /// because the typesetter reads a line feed inside a formula as a symbol.
    fn starts_paragraph(&self, line: &LineView, graphemes: &[Grapheme]) -> bool {
        let continues_object = graphemes.iter().any(|grapheme| {
            grapheme
                .object
                .as_ref()
                .is_some_and(|object| object.start < line.text.start)
        });
        let before = usize::try_from(line.text.start)
            .ok()
            .and_then(|start| start.checked_sub(1))
            .and_then(|index| self.text.get(index));
        !continues_object
            && before
                .is_none_or(|&unit| char::from_u32(u32::from(unit)).is_some_and(ends_paragraph))
    }

    /// Returns the shaped clusters and inline boxes of a line in the order of the text, each with
    /// the edges where its text starts and ends.
    ///
    /// A shaped cluster starts at the smallest pen position among its glyphs, which the line
    /// groups give. The first glyph's pen would not do, because a mark can have a negative advance
    /// that puts its base letter left of it, as Hebrew and Arabic marks in a right-to-left run do.
    /// A glyph's origin would not do either, because an offset can move the glyph outside its
    /// cluster, as it moves a holam over a Hebrew lamed or narrows a punctuation mark with the
    /// `palt` feature.
    fn clusters(&self, line: &LineView) -> Vec<Span> {
        let mut spans = Vec::new();
        for (group_index, _, entry) in &line.entries {
            let Some(group) = self.group(*group_index) else {
                continue;
            };
            let pen_positions = self.groups.pen_positions(*group_index);
            let mut inline_box_runs = Vec::new();
            for inline_box in group.inline_boxes_of(entry) {
                spans.push(Span::from(&inline_box));
                inline_box_runs
                    .push(inline_box.first_run..inline_box.first_run + inline_box.run_count);
            }
            let mut inline_box_runs = inline_box_runs.into_iter().peekable();
            for (run_index, run) in (entry.first_run..).zip(group.runs_of(entry)) {
                while inline_box_runs
                    .next_if(|runs| runs.end <= run_index)
                    .is_some()
                {}
                if inline_box_runs
                    .peek()
                    .is_some_and(|runs| runs.start <= run_index)
                {
                    continue;
                }
                let first = spans.len();
                let direction = if run.bidi_level % 2 == 1 {
                    WritingDirection::RightToLeft
                } else {
                    WritingDirection::LeftToRight
                };
                let mut previous = None;
                let first_glyph = usize::try_from(run.first_glyph).unwrap_or(usize::MAX);
                let glyphs = group.glyphs_of(&run);
                spans.reserve(glyphs.size_hint().0);
                for (index, glyph) in (first_glyph..).zip(glyphs) {
                    let pen = pen_positions.get(index).copied().unwrap_or(glyph.x);
                    let x = run.x + pen;
                    match spans.last_mut() {
                        Some(span) if previous == Some(glyph.cluster) => {
                            span.start = span.start.min(x);
                        }
                        _ => spans.push(Span {
                            text: u32::from(glyph.cluster)..0,
                            start: x,
                            end: x,
                            direction,
                            object: None,
                        }),
                    }
                    previous = Some(glyph.cluster);
                }
                let run_spans = &mut spans[first..];
                if let Some(span) = run_spans.first_mut() {
                    span.start = span.start.min(run.x);
                }
                let run_end = run.x + run.advance;
                for index in 0..run_spans.len() {
                    let right = run_spans.get(index + 1).map_or(run_end, |next| next.start);
                    run_spans[index].end = right;
                }
                if direction == WritingDirection::RightToLeft {
                    for span in run_spans.iter_mut() {
                        std::mem::swap(&mut span.start, &mut span.end);
                    }
                }
                let mut starts: Vec<u32> = run_spans.iter().map(|span| span.text.start).collect();
                starts.sort_unstable();
                starts.dedup();
                for (index, span) in run_spans.iter_mut().enumerate() {
                    let start = span.text.start;
                    let next = if starts.get(index) == Some(&start) {
                        index + 1
                    } else {
                        starts.partition_point(|&other| other <= start)
                    };
                    let end = starts
                        .get(next)
                        .copied()
                        .unwrap_or(u32::from(run.text_length));
                    span.text = run.text_start + start..run.text_start + end;
                }
            }
        }
        spans.sort_by_key(|span| span.text.start);
        spans.dedup_by(|span, last| {
            let overlap = span.text.start < last.text.end;
            if overlap {
                let left = last.left().min(span.left());
                let right = last.right().max(span.right());
                (last.start, last.end) = if last.direction == WritingDirection::RightToLeft {
                    (right, left)
                } else {
                    (left, right)
                };
                last.text.end = last.text.end.max(span.text.end);
                last.object = last.object.take().or(span.object.take());
            }
            overlap
        });
        spans
    }
}

/// The grapheme cluster segmenter of ICU4X with its compiled data.
const SEGMENTER: icu_segmenter::GraphemeClusterSegmenterBorrowed<'static> =
    GraphemeClusterSegmenter::new();

/// Returns the offsets in `text` where its grapheme clusters end, in increasing order, which are
/// the ends that [`analysis::grapheme_cluster_ends`] finds in the same text as UTF-8.
///
/// The segmenter reads only the stretches between the places that [`is_between_ascii`] tells, which
/// leaves it nothing to do in most code.
pub(crate) fn grapheme_cluster_ends(text: &[u16]) -> Vec<usize> {
    let mut ends = Vec::with_capacity(text.len());
    let mut stretch = 0;
    while stretch < text.len() {
        let end = text[stretch..]
            .windows(2)
            .position(is_between_ascii)
            .map_or(text.len(), |index| stretch + index + 1);
        if end == stretch + 1 {
            ends.push(end);
        } else {
            let mut start = stretch;
            for boundary in SEGMENTER.segment_utf16(&text[stretch..end]).skip(1) {
                let cluster = start..stretch + boundary;
                start = cluster.end;
                ends.extend(
                    cluster
                        .clone()
                        .filter(|&at| text[at] == analysis::OBJECT_REPLACEMENT as u16)
                        .flat_map(|at| [at, at + 1])
                        .filter(|offset| (cluster.start + 1..cluster.end).contains(offset))
                        .chain(once(cluster.end)),
                );
            }
        }
        stretch = end;
    }
    ends
}

/// Returns whether two UTF-16 code units are ASCII characters that a grapheme cluster ends between
/// whatever text surrounds them, which are any two apart from a carriage return and the line feed
/// after it.
///
/// A cluster can also end between two other characters, which only the segmenter can tell.
fn is_between_ascii(pair: &[u16]) -> bool {
    pair.iter().all(|&unit| unit < 0x80) && pair != [0x0D, 0x0A]
}

/// How far apart in points two spans can lie and still count as side by side.
pub(crate) const EDGE_TOLERANCE: f32 = 0.001;

/// The first and last lines of a line group, and whether they continue in the line groups around
/// it.
struct Ends {
    first: Line,
    last: Line,
    line_count: usize,
    continues_from_previous: bool,
    continues_into_next: bool,
}

/// Returns where the line group at `index` of `count` line groups lies, with `ends` giving the
/// first and last lines of each line group.
fn extent(
    count: usize,
    index: usize,
    ends: impl Fn(usize) -> Option<Ends>,
) -> Option<LineGroupExtent> {
    let this = ends(index)?;
    let mut first = text_of(&this.first);
    let (mut group, mut continues) = (index, this.continues_from_previous);
    while continues && group > 0 {
        group -= 1;
        let previous = ends(group)?;
        first = join(&first, &text_of(&previous.last));
        continues = previous.line_count == 1 && previous.continues_from_previous;
    }
    let mut last = if this.line_count == 1 {
        first.clone()
    } else {
        text_of(&this.last)
    };
    let (mut group, mut continues) = (index, this.continues_into_next);
    while continues && group + 1 < count {
        group += 1;
        let next = ends(group)?;
        last = join(&last, &text_of(&next.first));
        continues = next.line_count == 1 && next.continues_into_next;
    }
    if this.line_count == 1 {
        first = last.clone();
    }
    Some(LineGroupExtent {
        top: this.first.top,
        bottom: this.last.top + this.last.height,
        text: first.start..last.end,
    })
}

/// Returns the text range of one entry of a line.
fn text_of(line: &Line) -> Range<u32> {
    line.text_start..line.text_start.saturating_add(line.text_length)
}

/// Returns the smallest range that holds two ranges.
fn join(a: &Range<u32>, b: &Range<u32>) -> Range<u32> {
    a.start.min(b.start)..a.end.max(b.end)
}

/// Returns the start of the grapheme cluster or object that an offset lies inside, given the
/// grapheme clusters of the line that holds the offset, or the offset when it lies inside neither.
fn stop_before(graphemes: &[Grapheme], offset: u32) -> u32 {
    let index = graphemes.partition_point(|grapheme| grapheme.text.end <= offset);
    graphemes.get(index).map_or(offset, |grapheme| {
        grapheme
            .object
            .as_ref()
            .map_or(grapheme.text.start, |object| object.start)
            .min(offset)
    })
}

/// Returns whether `position` ranks before `other` when their carets lie equally near a point.
fn ranks_before(position: Position, other: Position) -> bool {
    (position.offset, position.affinity == Affinity::Upstream)
        < (other.offset, other.affinity == Affinity::Upstream)
}

/// Returns the number of indices from 0 for which `before` holds, given that it holds for every
/// index before the first one for which it does not.
fn partition(count: usize, before: impl Fn(usize) -> bool) -> usize {
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        if before(middle) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

/// Gives a group of grapheme clusters the span from the start of its shaped clusters to their end,
/// divided evenly in logical order among those that shaping does not hide. No shaped cluster
/// crosses the edges of the group.
///
/// A hidden grapheme cluster, such as a zero-width space that shared a glyph's cluster because the
/// font has no glyph for it, takes no width where it stands, and so does a line feed that shares
/// the cluster of the space before it. A group that holds no shaped cluster keeps its edges unset,
/// for [`place_text_without_glyphs`] to set.
#[expect(
    clippy::cast_precision_loss,
    reason = "a group holds far fewer grapheme clusters than a float counts exactly"
)]
fn spread(graphemes: &mut [Grapheme], clusters: &[Span]) {
    let (Some(first), Some(last)) = (graphemes.first(), graphemes.last()) else {
        return;
    };
    let text = first.text.start..last.text.end;
    let covering = || {
        clusters
            .iter()
            .filter(|span| span.text.start < text.end && span.text.end > text.start)
    };
    let (Some(head), Some(tail)) = (covering().next(), covering().next_back()) else {
        return;
    };
    let direction = head.direction;
    let (start, end) = if covering().all(|span| span.direction == direction) {
        (head.start, tail.end)
    } else {
        let left = covering().map(Span::left).fold(f32::INFINITY, f32::min);
        let right = covering()
            .map(Span::right)
            .fold(f32::NEG_INFINITY, f32::max);
        if direction == WritingDirection::RightToLeft {
            (right, left)
        } else {
            (left, right)
        }
    };
    let object = covering().find_map(|span| span.object.clone());
    if object.is_some() {
        for grapheme in graphemes.iter_mut() {
            grapheme.ends_line = false;
            grapheme.ends_paragraph = false;
            grapheme.is_hidden = false;
        }
    }
    let shown = graphemes
        .iter()
        .filter(|grapheme| grapheme.takes_width())
        .count();
    let shares = if shown == 0 { graphemes.len() } else { shown };
    let share = (end - start) / shares as f32;
    let mut index = 0.0;
    for grapheme in graphemes.iter_mut() {
        let from = start + share * index;
        if !grapheme.takes_width() && shown > 0 {
            grapheme.start = from;
            grapheme.end = from;
        } else {
            grapheme.start = from;
            grapheme.end = start + share * (index + 1.0);
            index += 1.0;
        }
        grapheme.direction = direction;
        grapheme.object.clone_from(&object);
    }
}

/// Gives each grapheme cluster that no glyph holds no width, at the end edge of the nearest
/// cluster before it on the line that has glyphs, or at the start edge of the nearest one after
/// it, or where the line's text would start.
///
/// A character that ends the line, such as a line feed, lies at the line's end in the line's
/// direction instead, because rule L1 of UAX #9 gives it the paragraph's level whatever text
/// comes before it.
fn place_text_without_glyphs(graphemes: &mut [Grapheme], line: &LineView) {
    let (left, right) = graphemes
        .iter()
        .filter(|grapheme| !grapheme.start.is_nan())
        .fold((line.left, line.right), |(left, right), grapheme| {
            (left.min(grapheme.left()), right.max(grapheme.right()))
        });
    let line_end = match line.direction {
        WritingDirection::LeftToRight => right,
        WritingDirection::RightToLeft => left,
    };
    let mut before: Option<(f32, WritingDirection)> = None;
    let mut unplaced = Vec::new();
    for (index, grapheme) in graphemes.iter_mut().enumerate() {
        if !grapheme.start.is_nan() {
            before = Some((grapheme.end_edge(), grapheme.direction));
        } else if grapheme.ends_line {
            grapheme.place(line_end, line.direction);
        } else if let Some((x, direction)) = before {
            grapheme.place(x, direction);
        } else {
            unplaced.push(index);
        }
    }
    let after = graphemes
        .iter()
        .find(|grapheme| !grapheme.start.is_nan())
        .map(|grapheme| (grapheme.start_edge(), grapheme.direction));
    let (x, direction) = after.unwrap_or((line.empty_x(), line.direction));
    for index in unplaced {
        graphemes[index].place(x, direction);
    }
}

/// A shaped cluster or an inline box, with the text it holds and the edges where that text starts
/// and ends.
#[derive(Debug)]
struct Span {
    text: Range<u32>,
    start: f32,
    end: f32,
    direction: WritingDirection,
    /// The text of the formula or the attachment that an inline box belongs to.
    object: Option<Range<u32>>,
}

impl From<&InlineBox> for Span {
    fn from(inline_box: &InlineBox) -> Self {
        let (left, right) = (inline_box.left, inline_box.right.max(inline_box.left));
        let (start, end, direction) = if inline_box.bidi_level % 2 == 1 {
            (right, left, WritingDirection::RightToLeft)
        } else {
            (left, right, WritingDirection::LeftToRight)
        };
        let object_end = inline_box
            .object_text_start
            .saturating_add(inline_box.object_text_length);
        Self {
            text: inline_box.text_start..inline_box.text_start + inline_box.text_length,
            start,
            end,
            direction,
            object: Some(inline_box.object_text_start..object_end),
        }
    }
}

impl Span {
    /// Returns the x of the span's left edge.
    fn left(&self) -> f32 {
        self.start.min(self.end)
    }

    /// Returns the x of the span's right edge.
    fn right(&self) -> f32 {
        self.start.max(self.end)
    }
}

/// Returns the rightmost edge of the grapheme clusters among `graphemes` other than the one that
/// ends at `end`, or negative infinity when there are no others.
fn right_edge_before(graphemes: &[Grapheme], end: u32) -> f32 {
    graphemes
        .iter()
        .filter(|grapheme| grapheme.text.end != end)
        .map(Grapheme::right)
        .fold(f32::NEG_INFINITY, f32::max)
}

/// Returns the grapheme clusters of inline boxes among `graphemes`, whose boxes can reach past the
/// content edges of their line where they scroll sideways.
fn inline_boxes(graphemes: &[Grapheme]) -> impl Iterator<Item = &Grapheme> {
    graphemes
        .iter()
        .filter(|grapheme| grapheme.object.is_some())
}

/// A grapheme cluster of a line, with the edges where its text starts and ends.
///
/// The edges keep their direction. A glyph with a negative advance ends left of where it
/// starts in left-to-right text, and only a rectangle orders the edges.
#[derive(Debug)]
struct Grapheme {
    text: Range<u32>,
    start: f32,
    end: f32,
    direction: WritingDirection,
    ends_line: bool,
    ends_paragraph: bool,
    is_hidden: bool,
    /// The text of the formula or the attachment that the cluster lies in.
    object: Option<Range<u32>>,
}

impl Grapheme {
    /// Returns a grapheme cluster without edges, whose text in UTF-16 code units is `units`.
    fn new(text: Range<u32>, units: &[u16]) -> Self {
        let mut grapheme = Self {
            text,
            start: f32::NAN,
            end: f32::NAN,
            direction: WritingDirection::LeftToRight,
            ends_line: false,
            ends_paragraph: false,
            is_hidden: false,
            object: None,
        };
        if let [0x20..=0x7E] | [] = units {
            return grapheme;
        }
        let characters = || char::decode_utf16(units.iter().copied());
        if let Some(Ok(first)) = characters().next() {
            grapheme.ends_line = typesetter::ends_line(first);
            grapheme.ends_paragraph = typesetter::ends_paragraph(first);
        }
        grapheme.is_hidden = characters().all(|character| character.is_ok_and(shaping_hides));
        grapheme
    }

    /// Returns whether the cluster takes a share of the advance of the shaped cluster that holds
    /// it, which neither text that shaping hides nor a character that ends the line does.
    fn takes_width(&self) -> bool {
        !self.is_hidden && !self.ends_line
    }

    /// Returns whether the cluster's text runs from right to left.
    fn is_right_to_left(&self) -> bool {
        self.direction == WritingDirection::RightToLeft
    }

    /// Returns whether the caret stops at the cluster's start, which it does unless the start
    /// lies inside a formula.
    fn stops_at_start(&self) -> bool {
        self.object
            .as_ref()
            .is_none_or(|object| object.start == self.text.start)
    }

    /// Returns whether the caret stops at the cluster's end, which it does unless the end lies
    /// inside a formula.
    fn stops_at_end(&self) -> bool {
        self.object
            .as_ref()
            .is_none_or(|object| object.end == self.text.end)
    }

    /// Returns whether a negative advance puts the cluster's end edge before its start edge in
    /// its direction.
    fn is_reversed(&self) -> bool {
        match self.direction {
            WritingDirection::LeftToRight => self.end < self.start - EDGE_TOLERANCE,
            WritingDirection::RightToLeft => self.end > self.start + EDGE_TOLERANCE,
        }
    }

    /// Returns the x of the edge where the cluster's text starts.
    fn start_edge(&self) -> f32 {
        self.start
    }

    /// Returns the x of the edge where the cluster's text ends.
    fn end_edge(&self) -> f32 {
        self.end
    }

    /// Returns the x of the cluster's left edge.
    fn left(&self) -> f32 {
        self.start.min(self.end)
    }

    /// Returns the x of the cluster's right edge.
    fn right(&self) -> f32 {
        self.start.max(self.end)
    }

    /// Places the cluster with no width at `x`.
    fn place(&mut self, x: f32, direction: WritingDirection) {
        self.start = x;
        self.end = x;
        self.direction = direction;
    }
}

/// One line of the paragraph, whose entries in consecutive line groups together hold it.
#[derive(Debug)]
struct LineView {
    first: (usize, usize),
    last: (usize, usize),
    entries: Vec<(usize, usize, Line)>,
    top: f32,
    height: f32,
    ink_top: f32,
    ink_bottom: f32,
    left: f32,
    right: f32,
    text: Range<u32>,
    direction: WritingDirection,
}

impl LineView {
    /// Joins the entries of one line, from its first entry, which is at `first`.
    fn new(first: (usize, usize), entries: Vec<(usize, usize, Line)>) -> Option<Self> {
        let head = entries.first()?.2;
        let &(last_group, last_index, _) = entries.last()?;
        let mut view = Self {
            first,
            last: (last_group, last_index),
            top: head.top,
            height: head.height,
            ink_top: head.ink_top,
            ink_bottom: head.ink_bottom,
            left: head.left,
            right: head.right,
            text: text_of(&head),
            direction: head.direction,
            entries: Vec::new(),
        };
        for (_, _, entry) in &entries {
            view.ink_top = view.ink_top.min(entry.ink_top);
            view.ink_bottom = view.ink_bottom.max(entry.ink_bottom);
            view.left = view.left.min(entry.left);
            view.right = view.right.max(entry.right);
            view.text = join(&view.text, &text_of(entry));
        }
        view.entries = entries;
        Some(view)
    }

    /// Returns the x where the line's text would start if it held text with glyphs.
    fn empty_x(&self) -> f32 {
        match self.direction {
            WritingDirection::LeftToRight => self.left,
            WritingDirection::RightToLeft => self.right,
        }
    }
}
