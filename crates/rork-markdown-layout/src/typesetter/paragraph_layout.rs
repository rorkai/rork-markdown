use std::ops::Range;
use std::sync::Arc;
use std::{fmt, mem};

use icu_properties::props::{
    BidiMirroringGlyph, DefaultIgnorableCodePoint, GeneralCategory, GeneralCategoryGroup,
    HangulSyllableType,
};
use icu_properties::{CodePointMapData, CodePointSetData};
use read_fonts::tables::gdef::ClassDef;
use read_fonts::types::GlyphId;
use rork_markdown_math::Mode;

use super::{
    Advance, Boundary, Error, InlineFormula, Item, ParagraphStyle, ShapedGlyph, StyleRun, TabStop,
    Typesetter, Writer, add_cluster_boundaries, bytes, check_input, check_metrics, context_end,
    end_item, index, is_right_to_left, offset_of, push_run, runs_ending_with_clusters, shape_text,
};
use crate::analysis::{Analysis, BreakIterator};
use crate::display_list::{LineGroupContents, WritingDirection};
use crate::fallback::{Fallback, FallbackCache, FallbackProvider, FixedFonts};
use crate::font::Font;
use crate::shape::{self, FontInstance};
use crate::shrink_to_length;

/// The layout of a paragraph that changes, such as one that streams in, which lays out each new
/// version of the paragraph again from the first line that the change can move and keeps the
/// lines before it.
///
/// Each call gives the same display list that [`Typesetter::lay_out`] or
/// [`Typesetter::lay_out_with_fallback`] gives for the same input. A call can also succeed where
/// those fail, with a font that replaces one character with hundreds of glyphs, because HarfRust
/// limits how many glyphs it makes by how much text it shapes at once (harfrust 0.16.2,
/// 2026-12-21). The layout keeps the previous version's text, style runs, analysis, items and
/// shaped glyphs, and for each line the state that the line search and the line groups had where
/// the line started, the furthest offset that laying out the line read and the shaped cluster
/// boundary at or before its start. A call analyzes the whole new text and finds the first offset
/// where its text, style runs, analysis, fallback fonts or items differ from the previous version.
/// It shapes the item that reads that offset again, from a window before the offset when the
/// lookups and the matrix of the item's font and the item's direction allow that, and otherwise
/// whole with the items after it. It then keeps every line that read only text whose glyphs it
/// kept, and lays out the rest.
///
/// A call lays out the whole paragraph again when the paragraph's style changes, when its old or
/// new text holds a tab or an inline formula, and when fallback had to give a grapheme cluster its
/// own font after shaping. The fonts, or the provider and the fallback cache, are the same on every
/// call, because the kept glyphs and fonts were taken from them.
///
/// The layout keeps about 2.1 MB for a paragraph of 65 KB of Latin text in 1,462 lines, 1.6 MB of
/// it in glyphs, besides 0.7 MB for its line groups, so a platform drops it once the paragraph
/// stops changing and keeps only the display list.
///
/// # Examples
///
/// Each call takes the whole new version of the paragraph, not the text that it added, and the
/// same fonts as the call before it. A font with only a character map gives each glyph half an
/// em, so at 10 points the second version breaks after its space at a width of 12 points.
///
/// ```
/// use rork_markdown_layout::font::{Font, TableData};
/// use rork_markdown_layout::shape::FontInstance;
/// use rork_markdown_layout::typesetter::{ParagraphLayout, ParagraphStyle, StyleRun};
///
/// let cmap = TableData::from_owner(vec![0_u8, 0, 0, 0]);
/// let font = Font::from_tables(move |tag| (&tag == b"cmap").then(|| cmap.clone()))?;
/// let fonts = [FontInstance::with_point_size(font, 10.0)];
/// let style = ParagraphStyle { width: 12.0, ..ParagraphStyle::default() };
/// let mut paragraph = ParagraphLayout::new();
/// let runs = [StyleRun { range: 0..2, font: 0, style: 0 }];
/// paragraph.lay_out("ab", &runs, &[], &fonts, &style)?;
/// assert_eq!(paragraph.line_groups()[0].lines.len(), 1);
/// let runs = [StyleRun { range: 0..5, font: 0, style: 0 }];
/// paragraph.lay_out("ab cd", &runs, &[], &fonts, &style)?;
/// let lines = &paragraph.line_groups()[0].lines;
/// assert_eq!(lines.len(), 2);
/// assert_eq!((lines[1].text_start, lines[1].text_length), (3, 2));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct ParagraphLayout {
    typesetter: Typesetter,
    line_groups: Vec<LineGroupContents>,
    previous: Option<Previous>,
}

impl fmt::Debug for ParagraphLayout {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ParagraphLayout")
            .finish_non_exhaustive()
    }
}

impl Default for ParagraphLayout {
    fn default() -> Self {
        Self::new()
    }
}

impl ParagraphLayout {
    /// Creates a layout that has laid out no version of the paragraph yet.
    #[must_use]
    pub fn new() -> Self {
        let mut typesetter = Typesetter::new();
        typesetter.records_lines = true;
        Self {
            typesetter,
            line_groups: Vec::new(),
            previous: None,
        }
    }

    /// Gives the layout the platform's break iterator, as [`Typesetter::set_break_iterator`]
    /// gives it to a typesetter. The next version of the paragraph lays out again from the first
    /// line that the breaks of the new one can move.
    pub fn set_break_iterator(&mut self, break_iterator: Option<Arc<dyn BreakIterator>>) {
        self.typesetter.set_break_iterator(break_iterator);
    }

    /// The line groups of the paragraph's last layout, which are empty after an error.
    #[must_use]
    pub fn line_groups(&self) -> &[LineGroupContents] {
        &self.line_groups
    }

    /// Lays out a version of the paragraph as [`Typesetter::lay_out`] does, and replaces the line
    /// groups with its display list.
    ///
    /// # Errors
    ///
    /// The errors of [`Typesetter::lay_out`].
    pub fn lay_out(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        formulas: &[InlineFormula<'_>],
        fonts: &[FontInstance],
        style: &ParagraphStyle<'_>,
    ) -> Result<(), Error> {
        let mut fonts = FixedFonts(fonts);
        let mut fallback = Fallback {
            provider: &mut fonts,
            cache: None,
            language: style.language,
        };
        self.lay_out_runs(text, runs, formulas, &mut fallback, style)
    }

    /// Lays out a version of the paragraph as [`Typesetter::lay_out_with_fallback`] does, and
    /// replaces the line groups with its display list.
    ///
    /// # Errors
    ///
    /// The errors of [`Typesetter::lay_out_with_fallback`].
    pub fn lay_out_with_fallback(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        formulas: &[InlineFormula<'_>],
        provider: &mut dyn FallbackProvider,
        cache: &FallbackCache,
        style: &ParagraphStyle<'_>,
    ) -> Result<(), Error> {
        let mut fallback = Fallback {
            provider,
            cache: Some(cache),
            language: style.language,
        };
        self.lay_out_runs(text, runs, formulas, &mut fallback, style)
    }

    fn lay_out_runs(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        formulas: &[InlineFormula<'_>],
        fallback: &mut Fallback<'_>,
        style: &ParagraphStyle<'_>,
    ) -> Result<(), Error> {
        let laid_out = self.lay_out_again(text, runs, formulas, fallback, style);
        self.typesetter.release(self.previous.is_some());
        if let Some(previous) = &mut self.previous {
            previous.shrink_to_length();
        }
        shrink_to_length(&mut self.line_groups);
        for group in &mut self.line_groups {
            group.shrink_to_length();
        }
        laid_out
    }

    fn lay_out_again(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        formulas: &[InlineFormula<'_>],
        fallback: &mut Fallback<'_>,
        style: &ParagraphStyle<'_>,
    ) -> Result<(), Error> {
        let falls_back = fallback.cache.is_some();
        let previous = self.previous.take();
        let mut spare = None;
        if let Some(mut previous) = previous {
            if formulas.is_empty()
                && previous.falls_back == falls_back
                && previous.style.matches(style)
                && !text.contains('\t')
            {
                let relaid = self.typesetter.relay_out(
                    text,
                    runs,
                    fallback,
                    style,
                    &mut previous,
                    &mut self.line_groups,
                );
                match relaid {
                    Ok(true) => {
                        self.previous = Some(previous);
                        return Ok(());
                    }
                    Ok(false) => {}
                    Err(error) => {
                        self.line_groups.clear();
                        return Err(error);
                    }
                }
            }
            spare = Some(previous);
        }
        self.typesetter.lay_out_runs(
            text,
            runs,
            (formulas, Mode::Inline),
            fallback,
            style,
            &mut self.line_groups,
        )?;
        if !text.is_empty()
            && formulas.is_empty()
            && !text.contains('\t')
            && self.typesetter.refits.is_empty()
        {
            let mut previous = spare.unwrap_or_default();
            let length = u32::try_from(text.len()).map_err(|_| Error::TextTooLong)?;
            previous.analysis = Analysis::default();
            previous.text.clear();
            previous.text.push_str(text);
            previous.runs.clear();
            previous.runs.extend_from_slice(&runs_ending_with_clusters(
                runs,
                &self.typesetter.analysis,
                length,
            ));
            previous.style = KeptStyle::of(style);
            previous.falls_back = falls_back;
            self.previous = Some(previous);
        }
        Ok(())
    }
}

/// What a [`ParagraphLayout`] keeps of the previous version of its paragraph, besides what its
/// typesetter keeps, and the buffers that a new layout fills.
#[derive(Default)]
pub(super) struct Previous {
    /// The previous version's text.
    text: String,
    /// The previous version's style runs, ending with grapheme clusters.
    runs: Vec<StyleRun>,
    /// The previous version's style.
    style: KeptStyle,
    /// Whether the previous version was laid out with fallback.
    falls_back: bool,
    /// The analysis of the version before the typesetter's, while a new layout compares them.
    analysis: Analysis,
    /// The items of the version before the typesetter's, while a new layout compares them.
    items: Vec<Item>,
}

impl Previous {
    /// Gives back the room that the lists that the layout keeps have past their lengths.
    fn shrink_to_length(&mut self) {
        self.text.shrink_to(self.text.len() + self.text.len() / 16);
        shrink_to_length(&mut self.runs);
        shrink_to_length(&mut self.items);
    }
}

/// A copy of a [`ParagraphStyle`] that owns its tab stops and language.
#[derive(Default)]
struct KeptStyle {
    width: f64,
    direction: Option<WritingDirection>,
    first_line_head_indent: f64,
    head_indent: f64,
    tail_indent: f64,
    tab_stops: Vec<TabStop>,
    default_tab_interval: f64,
    minimum_line_height: f64,
    line_spacing: f64,
    language: Option<String>,
}

impl KeptStyle {
    fn of(style: &ParagraphStyle<'_>) -> Self {
        Self {
            width: style.width,
            direction: style.direction,
            first_line_head_indent: style.first_line_head_indent,
            head_indent: style.head_indent,
            tail_indent: style.tail_indent,
            tab_stops: style.tab_stops.to_vec(),
            default_tab_interval: style.default_tab_interval,
            minimum_line_height: style.minimum_line_height,
            line_spacing: style.line_spacing,
            language: style.language.map(str::to_owned),
        }
    }

    fn matches(&self, style: &ParagraphStyle<'_>) -> bool {
        let ParagraphStyle {
            width,
            direction,
            first_line_head_indent,
            head_indent,
            tail_indent,
            tab_stops,
            default_tab_interval,
            minimum_line_height,
            line_spacing,
            language,
        } = *style;
        [
            (self.width, width),
            (self.first_line_head_indent, first_line_head_indent),
            (self.head_indent, head_indent),
            (self.tail_indent, tail_indent),
            (self.default_tab_interval, default_tab_interval),
            (self.minimum_line_height, minimum_line_height),
            (self.line_spacing, line_spacing),
        ]
        .iter()
        .all(|(kept, given)| kept.to_bits() == given.to_bits())
            && self.direction == direction
            && self.tab_stops == tab_stops
            && self.language.as_deref() == language
    }
}

impl Typesetter {
    /// Lays out `text` with its style runs `given` again after the layout of the version of the
    /// paragraph that `previous` holds, as [`ParagraphLayout`] describes, writing to `line_groups`
    /// only from the first line that the change can move on. Returns `false` without a layout when
    /// it cannot keep a line that way, and the paragraph then lays out whole.
    pub(super) fn relay_out(
        &mut self,
        text: &str,
        given: &[StyleRun],
        fallback: &mut Fallback<'_>,
        style: &ParagraphStyle<'_>,
        previous: &mut Previous,
        line_groups: &mut Vec<LineGroupContents>,
    ) -> Result<bool, Error> {
        let length = check_input(text, given, fallback.provider.fonts(), style)?;
        if !self.formulas.held.is_empty() || length == 0 {
            return Ok(false);
        }
        mem::swap(&mut self.analysis, &mut previous.analysis);
        self.analyzer
            .analyze(text, style.direction, &mut self.analysis)
            .map_err(|_| Error::TextTooLong)?;
        let given = &*runs_ending_with_clusters(given, &self.analysis, length);
        let changed = [
            first_text_difference(&previous.text, text),
            previous.analysis.first_difference(&self.analysis),
            first_style_difference(&previous.runs, given),
        ]
        .into_iter()
        .flatten()
        .min();
        previous.analysis = Analysis::default();
        let Some(mut changed) = changed else {
            previous.runs.clear();
            previous.runs.extend_from_slice(given);
            if fallback.cache.is_none() {
                self.runs.clear();
                self.runs.extend_from_slice(given);
            }
            return Ok(true);
        };
        self.set_tabs_and_indents(text, style);
        self.find_no_break_space_ends(text);
        self.find_content_ends(text, length);
        changed = self.find_font_runs(text, given, fallback, changed);
        let fonts = fallback.provider.fonts();
        let runs = mem::take(&mut self.runs);
        let mut old_items = mem::replace(&mut self.items, mem::take(&mut previous.items));
        self.itemize(text, &runs, fonts, style.direction.is_none(), length);
        self.runs = runs;
        changed = changed.min(first_item_difference(&old_items, &self.items).unwrap_or(changed));
        let shaped = self.reshape(text, fonts, (length, changed), &old_items);
        old_items.clear();
        previous.items = old_items;
        let Some(from) = shaped? else {
            return Ok(false);
        };
        if fallback.cache.is_some() {
            self.refits.clear();
            if self.refit(text, given, from, fallback) {
                return Ok(false);
            }
        }
        let fonts = fallback.provider.fonts();
        check_metrics(&self.runs, fonts)?;
        self.advances_back = self.glyphs.iter().any(|glyph| glyph.x_advance < 0.0);
        let Some(restart) = self
            .line_states
            .iter()
            .position(|state| state.read_to > from)
        else {
            return Ok(false);
        };
        let anchor = self.line_states[restart].boundary;
        if self
            .boundaries
            .first()
            .is_none_or(|first| first.offset > anchor.0)
        {
            self.find_boundaries_from(text, length, anchor, self.items.len());
        }
        self.find_endable(text);
        self.line_states.truncate(restart + 1);
        self.end_widths.clear();
        self.window = None;
        self.following = None;
        self.next_mandatory = 0;
        self.hyphens.clear();
        self.hyphens.resize(fonts.len(), None);
        let runs = mem::take(&mut self.runs);
        let mut writer = Writer {
            groups: line_groups,
            text_start: 0,
            held_before: Vec::new(),
        };
        let written = self.write_lines(text, &runs, (fonts, &[]), style, &mut writer);
        self.runs = runs;
        self.release_tab_stops();
        previous.text.clear();
        previous.text.push_str(text);
        previous.runs.clear();
        previous.runs.extend_from_slice(given);
        written.map(|()| true)
    }

    /// Finds the runs with the fonts that fallback gives the text again from the grapheme cluster
    /// boundary before `changed` on, and returns the first offset where the runs differ from the
    /// old ones, or `changed` when that comes first. Without fallback, the runs are the style runs
    /// `given`.
    fn find_font_runs(
        &mut self,
        text: &str,
        given: &[StyleRun],
        fallback: &mut Fallback<'_>,
        changed: u32,
    ) -> u32 {
        let mut runs = Vec::with_capacity(self.runs.len());
        let mut changed = changed;
        if fallback.cache.is_some() {
            let from = (0..changed)
                .rev()
                .find(|&offset| self.analysis.is_grapheme_boundary(offset))
                .unwrap_or(0);
            for run in self.runs.iter().take_while(|run| run.range.start < from) {
                push_run(
                    &mut runs,
                    run.range.start..run.range.end.min(from),
                    run.font,
                    run.style,
                );
            }
            let before = from.checked_sub(1).and_then(|last| {
                let base = given.get(given.partition_point(|run| run.range.end <= last))?;
                let font = runs.last()?;
                Some((base.font, font.font))
            });
            self.fall_back_from(text, given, &[], (from, before), &mut runs, fallback);
            changed = changed.min(first_style_difference(&self.runs, &runs).unwrap_or(changed));
        } else {
            runs.extend_from_slice(given);
        }
        self.runs = runs;
        changed
    }

    /// Shapes the text again from the first item that reads text at `changed` or after it, which is
    /// the first offset where the text, its style runs, its analysis, its fallback fonts or its
    /// items differ from the version that the typesetter's glyphs and boundaries belong to, whose
    /// items are `old_items`. An item reads the text up to
    /// [`SHAPING_CONTEXT`](super::SHAPING_CONTEXT) characters after it, which HarfRust takes as
    /// context. An item that starts with a mark that moves at the start of a right-to-left line
    /// also reads up to the last character that [`Item::line_end_mark`](super::Item) records, and a
    /// change there counts as a change at the item's start, because it can move the mark. Returns
    /// the offset before which the glyphs and boundaries are the old ones, or `None` when no item
    /// reads that text.
    ///
    /// The item keeps its old glyphs before a stitch point and takes the rest from shaping the text
    /// from an earlier window start, as [`Self::window`] finds the two, when the new glyphs from a
    /// little after the window start up to the stitch point are the old ones. It does so only when
    /// [`Font::lookup_reach`] gives its font a backward reach of at most [`MAX_BACKWARD_REACH`],
    /// and that reach and the font's backtrack add up to at most two less than [`WINDOW`]. The
    /// stitch point first lies that reach and two clusters before the change, and the window start
    /// [`WINDOW`] clusters before it. The lookups of the font carry a change back by no more than
    /// that reach, so a change can move no glyph before the stitch point, and shaping from the
    /// window start reads everything that a lookup that the change can make apply reads, so it
    /// gives the glyphs that shaping the whole item gives from the stitch point on. When the new
    /// glyphs before the stitch point still differ from the old ones, a stitch point [`WINDOW`]
    /// clusters before the change is tried once, with a window start [`WIDE_WINDOW`] clusters
    /// before it, and after that the items shape again whole.
    ///
    /// Shaping part of an item gives the glyphs of shaping all of it only when no choice that
    /// shaping makes for the whole range changes them. So the item shapes again whole when its
    /// font's matrix slants it, because a slanted font takes positions from shaping without
    /// kerning only when that gives the same glyphs over the whole range, and when HarfRust shapes
    /// it against its direction, as [`shape::keeps_direction`] tells.
    ///
    /// HarfRust's `unsafe_to_concat` flag cannot tell where to shape again, because a `GPOS` pair
    /// lookup sets it on each pair of glyphs that it reads, kerned or not, so SF Pro has it on
    /// every glyph (harfrust 0.16.2, iOS 27.2 simulator, 2026-12-21).
    fn reshape(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        (length, changed): (u32, u32),
        old_items: &[Item],
    ) -> Result<Option<u32>, Error> {
        let changed = self
            .items
            .iter()
            .filter(|item| {
                item.line_end_mark
                    .is_some_and(|mark| mark_read_end(text, mark) > changed)
            })
            .map(|item| item.range.start)
            .fold(changed, u32::min);
        let Some(first) = self
            .items
            .iter()
            .position(|item| context_end(text, item.range.end) > changed)
        else {
            return Ok(None);
        };
        for (item, old) in self.items[..first].iter_mut().zip(old_items) {
            item.glyphs = old.glyphs.clone();
        }
        let item = &self.items[first];
        let instance = &fonts[usize::from(item.font)];
        let reach = instance.font.lookup_reach().filter(|reach| {
            reach.backward <= MAX_BACKWARD_REACH
                && usize::from(reach.backward + 2) + usize::from(reach.backtrack) <= WINDOW
                && item.formula.is_none()
                && instance.matrix.c == 0.0
                && !shape::shapes_fractions_apart(instance)
                && shape::shapes_by_lookups(&instance.font, item.script)
                && shape::keeps_direction(&instance.font, item.script, item.properties().direction)
        });
        let old = old_items
            .get(first)
            .filter(|old| old.range.start == item.range.start);
        if let (Some(reach), Some(old)) = (reach, old) {
            let end = changed.min(old.range.end);
            let mut shaped = Vec::new();
            let reach = usize::from(reach.backward);
            for clusters in [(reach + 2, WINDOW), (WINDOW, WIDE_WINDOW)] {
                let Some(window) = self.window((text, &instance.font, old), end, reach, clusters)
                else {
                    break;
                };
                if self.stitch(text, fonts, length, (first, old), window, &mut shaped)? {
                    return Ok(Some(window.stitch));
                }
            }
        }
        self.reshape_items(text, fonts, (length, changed), first, old_items)
            .map(Some)
    }

    /// Returns the window from which [`Self::reshape`] shapes the text of an item again, given a
    /// change at `end` or after it, where `old` is the item's old version, in a font whose lookups
    /// carry a change back by `reach` glyphs at most. Its stitch point lies `behind` clusters
    /// before `end`, and its start `clusters` clusters before the stitch point, or at the first
    /// boundary before that where shaping the text on each side on its own gives the whole text's
    /// glyphs. Returns `None` when the window reaches the item's start, and when a cluster from
    /// [`MARKED_SPAN`] clusters before the window start up to `end` is one that
    /// [`lookups_read_every_glyph`] does not accept. Each cluster holds a glyph at every step of
    /// shaping, though a later lookup can give it hundreds, so the clusters count and not the
    /// glyphs.
    ///
    /// Every lookup reads each glyph of that text, so each cluster holds glyphs that every lookup
    /// reads, and a lookup that reads across the window start reads no more glyphs than its rules
    /// name, far fewer than HarfRust marks a break unsafe across. The text before the change is the
    /// old text, so its clusters keep their glyphs up to where the change reaches back. The glyphs
    /// are compared from the point that lies `reach` clusters and two more after the window start,
    /// because shaping also takes the positions of a pair of glyphs that Core Text kerns from
    /// shaping again from the cluster before the pair, as [`shape::shape`](crate::shape::shape)
    /// describes.
    fn window(
        &self,
        (text, font, old): (&str, &Font, &Item),
        end: u32,
        reach: usize,
        (behind, clusters): (usize, usize),
    ) -> Option<Window> {
        let start = old.range.start;
        let ahead = reach + 2;
        let classes = font.glyph_classes();
        let old_glyphs = &self.glyphs[old.glyphs.clone()];
        let right_to_left = is_right_to_left(old.level);
        let last = self
            .boundaries
            .partition_point(|boundary| boundary.offset < end);
        let mut counted = 0;
        let mut stitch = None;
        let mut compared_from = None;
        let mut window = None;
        let mut clusters_before = 0;
        for index in (0..last).rev() {
            let boundary = &self.boundaries[index];
            let first = boundary.offset == start;
            if boundary.offset < start {
                return None;
            }
            if boundary.edge && !first {
                continue;
            }
            let next = self
                .boundaries
                .get(index + 1)
                .map_or(end, |next| next.offset);
            let range = boundary.offset..next.min(end);
            let glyphs = cluster_glyphs(old_glyphs, right_to_left, range.clone());
            if !lookups_read_every_glyph(font, classes.as_ref(), &text[bytes(&range)], glyphs) {
                return None;
            }
            if first {
                return window;
            }
            if window.is_some() {
                clusters_before += 1;
                if clusters_before == MARKED_SPAN {
                    return window;
                }
                continue;
            }
            if next <= end {
                counted += 1;
            }
            let Some(stitch) = stitch else {
                if counted == behind {
                    stitch = Some(boundary.offset);
                    counted = 0;
                }
                continue;
            };
            if compared_from.is_none() && counted + ahead >= clusters {
                compared_from = Some(boundary.offset);
            }
            if counted >= clusters && boundary.safe {
                window = Some(Window {
                    start: boundary.offset,
                    compared_from: compared_from?,
                    stitch,
                });
            }
        }
        None
    }

    /// Shapes the text of the item at `first`, whose old version is `old`, from the start of
    /// `window` into `shaped`, and when the new glyphs from the window's comparison point up to
    /// its stitch point are the old ones, takes the new glyphs from the stitch point on, keeps the
    /// old ones before it, and shapes the items after it again. Returns whether it did, and
    /// changes nothing when it did not, also when HarfRust cannot shape the window, because it can
    /// still have room for the glyphs of the whole item.
    fn stitch(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        length: u32,
        (first, old): (usize, &Item),
        window: Window,
        shaped: &mut Vec<ShapedGlyph>,
    ) -> Result<bool, Error> {
        let item = &self.items[first];
        shaped.clear();
        let windowed = shape_text(
            &fonts[usize::from(item.font)],
            text,
            window.start..item.range.end,
            (&item.properties(), &item.line((None, None), false)),
            shaped,
        );
        if windowed.is_err() {
            return Ok(false);
        }
        let right_to_left = is_right_to_left(item.level);
        let before =
            |offset: u32| move |glyph: &ShapedGlyph| (glyph.cluster < offset) != right_to_left;
        let split = |glyphs: &[ShapedGlyph]| {
            [window.compared_from, window.stitch]
                .map(|offset| glyphs.partition_point(before(offset)))
        };
        let old_glyphs = &self.glyphs[old.glyphs.clone()];
        let ([old_from, old_stitch], [new_from, new_stitch]) = (split(old_glyphs), split(shaped));
        let compared = |from: usize, stitch: usize| from.min(stitch)..from.max(stitch);
        let first_new = if right_to_left {
            new_stitch.checked_sub(1)
        } else {
            Some(new_stitch)
        };
        if old_glyphs[compared(old_from, old_stitch)] != shaped[compared(new_from, new_stitch)]
            || first_new
                .and_then(|at| shaped.get(at))
                .is_none_or(|glyph| glyph.cluster != window.stitch)
        {
            return Ok(false);
        }
        let start = old.glyphs.start;
        let new_glyphs = if right_to_left {
            self.glyphs.truncate(old.glyphs.end);
            self.glyphs
                .splice(start..start + old_stitch, shaped.drain(..new_stitch));
            start..start + new_stitch
        } else {
            self.glyphs.truncate(start + old_stitch);
            let kept = self.glyphs.len();
            self.glyphs.extend_from_slice(&shaped[new_stitch..]);
            kept..self.glyphs.len()
        };
        self.items[first].glyphs = start..self.glyphs.len();
        let kept = self
            .boundaries
            .partition_point(|boundary| boundary.offset < window.stitch);
        let mut advance = self.boundaries[kept].advance;
        self.boundaries.truncate(kept);
        let item = &self.items[first];
        add_cluster_boundaries(
            &mut self.boundaries,
            &self.glyphs[new_glyphs],
            item,
            &mut advance,
        );
        end_item(&mut self.boundaries, text, item, &mut advance);
        self.shape_items_from(text, fonts, length, (first + 1, advance))?;
        self.find_last_ends(kept);
        Ok(true)
    }

    /// Shapes the items from the item at `first` on again whole, and returns the first offset
    /// where their glyphs differ from the old ones of `old_items`, or `changed` when that comes
    /// first. An item that starts before `changed` starts where an old item does, because their
    /// items differ from `changed` on at the earliest.
    fn reshape_items(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        (length, changed): (u32, u32),
        first: usize,
        old_items: &[Item],
    ) -> Result<u32, Error> {
        let glyph_start = first
            .checked_sub(1)
            .map_or(0, |last| self.items[last].glyphs.end);
        let old_glyphs = self.glyphs.split_off(glyph_start);
        let item_start = self.items[first].range.start;
        let kept = self
            .boundaries
            .partition_point(|boundary| boundary.offset < item_start);
        let (kept, advance) = match self.boundaries.get(kept) {
            Some(boundary) if boundary.offset == item_start => {
                let advance = boundary.advance;
                self.boundaries.truncate(kept);
                (kept, advance)
            }
            _ => {
                let line = self
                    .line_states
                    .partition_point(|state| state.boundary.0 <= item_start);
                let anchor = line.checked_sub(1).map_or((0, Advance::default()), |line| {
                    self.line_states[line].boundary
                });
                let advance = self.find_boundaries_from(text, length, anchor, first);
                (self.boundaries.len(), advance)
            }
        };
        self.shape_items_from(text, fonts, length, (first, advance))?;
        self.find_last_ends(kept);
        let mut from = changed;
        for (index, item) in self.items.iter().enumerate().skip(first) {
            if item.range.start >= from {
                break;
            }
            let Some(old) = old_items
                .get(index)
                .filter(|old| old.range.start == item.range.start)
            else {
                break;
            };
            let old = &old_glyphs[old.glyphs.start - glyph_start..old.glyphs.end - glyph_start];
            let new = &self.glyphs[item.glyphs.clone()];
            if let Some(difference) = first_glyph_difference(old, new, is_right_to_left(item.level))
            {
                from = from.min(difference);
                break;
            }
        }
        Ok(from)
    }

    /// Finds the boundaries of the shaped clusters again from `anchor`, the offset and the
    /// advance of an old boundary, through the items before the item at `end`, from the glyphs
    /// that those items hold, as [`Self::shape_items`] finds them, and returns the advance after
    /// those items. The boundaries before the anchor are left out.
    fn find_boundaries_from(
        &mut self,
        text: &str,
        length: u32,
        (offset, mut advance): (u32, Advance),
        end: usize,
    ) -> Advance {
        self.boundaries.clear();
        let first = self.items.partition_point(|item| item.range.end <= offset);
        for item in self.items.get(first..end).unwrap_or_default() {
            let glyphs = &self.glyphs[item.glyphs.clone()];
            if item.range.start >= offset {
                self.boundaries
                    .push(Boundary::edge(item.range.start, advance));
                add_cluster_boundaries(&mut self.boundaries, glyphs, item, &mut advance);
            } else {
                let right_to_left = is_right_to_left(item.level);
                let split =
                    glyphs.partition_point(|glyph| (glyph.cluster < offset) != right_to_left);
                let after = if right_to_left {
                    &glyphs[..split]
                } else {
                    &glyphs[split..]
                };
                add_cluster_boundaries(&mut self.boundaries, after, item, &mut advance);
            }
            end_item(&mut self.boundaries, text, item, &mut advance);
        }
        if end == self.items.len() {
            self.boundaries.push(Boundary::edge(length, advance));
        }
        self.find_last_ends(0);
        advance
    }

    /// Frees what a [`ParagraphLayout`] does not keep between two layouts, and the room that what
    /// it keeps has past its length. It always keeps the break iterator. When it `keeps` something
    /// for the next layout, it also keeps the analysis, the items, the runs with their fonts, the
    /// glyphs, the ink of the glyphs that it measured while they are no more than the glyphs of
    /// the paragraph, the states that the lines started from, and the boundaries of the last
    /// [`KEPT_BOUNDARIES`] shaped clusters, as [`Self::find_boundaries_from`] finds the others
    /// again when a change reaches them. The rest is scratch that a layout fills again.
    fn release(&mut self, keeps: bool) {
        let mut kept = Self::new();
        kept.records_lines = self.records_lines;
        kept.table_metrics = self.table_metrics;
        kept.set_break_iterator(self.analyzer.take_break_iterator());
        if keeps {
            let cut = self.boundaries.len().saturating_sub(KEPT_BOUNDARIES);
            self.boundaries.drain(..cut);
            kept.boundaries = mem::take(&mut self.boundaries);
            kept.analysis = mem::take(&mut self.analysis);
            kept.analysis.shrink_to_length();
            kept.items = mem::take(&mut self.items);
            kept.runs = mem::take(&mut self.runs);
            kept.glyphs = mem::take(&mut self.glyphs);
            if self.glyph_info.len() <= kept.glyphs.len() {
                kept.glyph_info = mem::take(&mut self.glyph_info);
                kept.glyph_info.shrink_to_fit();
            }
            kept.line_states = mem::take(&mut self.line_states);
            shrink_to_length(&mut kept.boundaries);
            shrink_to_length(&mut kept.items);
            shrink_to_length(&mut kept.runs);
            shrink_to_length(&mut kept.glyphs);
            shrink_to_length(&mut kept.line_states);
        }
        *self = kept;
    }
}

/// How many boundaries of shaped clusters a [`ParagraphLayout`] keeps between two layouts, from
/// the end of the text back, which covers the windows that [`Typesetter::reshape`] reads after an
/// addition to the end, the clusters before them that [`Typesetter::window`] checks, and the lines
/// that such an addition lays out again.
const KEPT_BOUNDARIES: usize = 1024;

/// How many clusters that [`Typesetter::window`] counts the first window of shaping again spans
/// before its stitch point, and the second one after it.
const WINDOW: usize = 64;

/// How many clusters that [`Typesetter::window`] counts the second window of shaping again spans
/// before its stitch point, which [`Typesetter::reshape`] tries once when the new glyphs of the
/// first one differ from the old ones.
const WIDE_WINDOW: usize = 4 * WINDOW;

/// The widest backward reach that [`Font::lookup_reach`] gives a font whose items
/// [`Typesetter::reshape`] shapes again from a window, which leaves 30 of the [`WINDOW`] clusters
/// of the first window to compare.
///
/// Those clusters also have to be at least as many as the glyphs of the font's backtrack. A lookup
/// that a change makes apply marks the breaks inside the glyphs that it reads unsafe, from its
/// backtrack on, so the comparison finds the breaks before the stitch point whose old marks no
/// longer hold.
const MAX_BACKWARD_REACH: u16 = 32;

/// The most glyphs that HarfRust marks a break unsafe across, which a lookup that reads across a
/// window start of [`Typesetter::window`] has to stay within (harfrust 0.16.2, 2026-12-21).
const MARKED_SPAN: usize = 255;

/// Where [`Typesetter::reshape`] shapes the text of an item again from, where it compares the
/// new glyphs with the old ones from, and its stitch point, before which the item keeps its old
/// glyphs, as [`Typesetter::window`] finds them.
#[derive(Clone, Copy, Debug)]
struct Window {
    start: u32,
    compared_from: u32,
    stitch: u32,
}

/// Returns the end of the last character that shaping reads to decide whether the leading mark
/// that `mark` records moves, as [`Item::line_end_mark`](super::Item) holds it.
fn mark_read_end(text: &str, (_, last): (u32, u32)) -> u32 {
    last + text[index(last)..]
        .chars()
        .next()
        .map_or(0, |character| offset_of(character.len_utf8()))
}

/// Returns whether every lookup of `font`, whose `GDEF` table gives the glyph classes `classes`,
/// reads each glyph of the cluster that holds `text` and that shaping gave `glyphs`. That holds
/// when no character of the cluster is a mark, default ignorable or a conjoining jamo, each has a
/// glyph in the font, and neither those glyphs nor the shaped ones are in the class of marks.
/// Neither is the glyph of the character that mirrors one of them, such as `)` for `(`, because
/// HarfRust takes that glyph in right-to-left text (harfrust 0.16.2, 2026-12-22). Shaping must also
/// read each glyph where it takes back kerning, so none may be a space without an advance, which it
/// takes for a hidden character there and passes over.
///
/// A lookup can pass over marks, as the font classes them or as their characters are when it
/// classes no glyphs, and over default-ignorable characters. Shaping takes the glyph of each such
/// character as it starts, since it composes characters only with marks and conjoining jamo, and
/// in a font that [`Font::lookup_reach`] bounds no substitution makes a glyph a mark.
fn lookups_read_every_glyph(
    font: &Font,
    classes: Option<&ClassDef<'_>>,
    text: &str,
    glyphs: &[ShapedGlyph],
) -> bool {
    let categories = CodePointMapData::<GeneralCategory>::new();
    let ignorable = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    let syllables = CodePointMapData::<HangulSyllableType>::new();
    let mirrors = CodePointMapData::<BidiMirroringGlyph>::new();
    let mark = |glyph: u16| {
        classes.is_some_and(|classes| classes.get(GlyphId::new(u32::from(glyph))) == 3)
    };
    text.chars().all(|character| {
        !GeneralCategoryGroup::Mark.contains(categories.get(character))
            && !ignorable.contains(character)
            && !matches!(
                syllables.get(character),
                HangulSyllableType::LeadingJamo
                    | HangulSyllableType::VowelJamo
                    | HangulSyllableType::TrailingJamo
            )
            && font.glyph(character).is_some_and(|glyph| !mark(glyph))
            && !mirrors
                .get(character)
                .mirroring_glyph
                .and_then(|mirrored| font.glyph(mirrored))
                .is_some_and(mark)
    }) && glyphs.iter().all(|glyph| {
        !mark(glyph.id) && (glyph.x_advance != 0.0 || Some(glyph.id) != font.glyph(' '))
    })
}

/// Returns the glyphs of `glyphs`, the glyphs of an item in visual order, whose clusters start in
/// `range`.
fn cluster_glyphs(
    glyphs: &[ShapedGlyph],
    right_to_left: bool,
    range: Range<u32>,
) -> &[ShapedGlyph] {
    let at =
        |offset: u32| glyphs.partition_point(|glyph| (glyph.cluster < offset) != right_to_left);
    if right_to_left {
        &glyphs[at(range.end)..at(range.start)]
    } else {
        &glyphs[at(range.start)..at(range.end)]
    }
}

/// Returns the first offset, in the order of the text, of a cluster whose glyphs differ between
/// `old` and `new`, the glyphs of one item in visual order, or `None` when they are the same.
fn first_glyph_difference(
    old: &[ShapedGlyph],
    new: &[ShapedGlyph],
    right_to_left: bool,
) -> Option<u32> {
    let same = if right_to_left {
        old.iter()
            .rev()
            .zip(new.iter().rev())
            .take_while(|(old, new)| old == new)
            .count()
    } else {
        old.iter()
            .zip(new)
            .take_while(|(old, new)| old == new)
            .count()
    };
    let cluster = |glyphs: &[ShapedGlyph]| {
        let index = if right_to_left {
            glyphs.len().checked_sub(same + 1)
        } else {
            Some(same)
        };
        index
            .and_then(|index| glyphs.get(index))
            .map(|glyph| glyph.cluster)
    };
    [cluster(old), cluster(new)].into_iter().flatten().min()
}

/// Returns the first byte offset where `new` differs from `old`, on a character boundary, or
/// `None` when they are the same.
fn first_text_difference(old: &str, new: &str) -> Option<u32> {
    const CHUNK: usize = 64;
    if old == new {
        return None;
    }
    let (old, new) = (old.as_bytes(), new.as_bytes());
    let shorter = old.len().min(new.len());
    let same_chunks = old[..shorter]
        .chunks(CHUNK)
        .zip(new[..shorter].chunks(CHUNK))
        .take_while(|(old, new)| old == new)
        .count();
    let mut common = (same_chunks * CHUNK).min(shorter);
    common += old[common..shorter]
        .iter()
        .zip(&new[common..shorter])
        .take_while(|(old, new)| old == new)
        .count();
    while common > 0 && new.get(common).is_some_and(|&byte| byte & 0xC0 == 0x80) {
        common -= 1;
    }
    Some(u32::try_from(common).unwrap_or(u32::MAX))
}

/// Returns the first byte offset where the style runs `new` give a byte another font or style
/// than `old`, or cover bytes that `old` does not, or `None` when they give every byte the same.
fn first_style_difference(old: &[StyleRun], new: &[StyleRun]) -> Option<u32> {
    let (mut old, mut new) = (old.iter().peekable(), new.iter().peekable());
    let mut offset = 0;
    loop {
        match (old.peek(), new.peek()) {
            (None, None) => return None,
            (Some(a), Some(b)) if (a.font, a.style) == (b.font, b.style) => {
                offset = a.range.end.min(b.range.end);
                old.next_if(|run| run.range.end == offset);
                new.next_if(|run| run.range.end == offset);
            }
            _ => return Some(offset),
        }
    }
}

/// Returns the first byte offset where the items `new` shape the text differently from `old`, or
/// `None` when they shape it alike. An item that only ends at another offset differs from the
/// earlier of the two ends.
fn first_item_difference(old: &[Item], new: &[Item]) -> Option<u32> {
    for (old, new) in old.iter().zip(new) {
        if !old.shapes_like(new) {
            return Some(old.range.start.min(new.range.start));
        }
        if old.range.end != new.range.end {
            return Some(old.range.end.min(new.range.end));
        }
    }
    let shorter = old.len().min(new.len());
    [old, new]
        .iter()
        .find_map(|items| items.get(shorter))
        .map(|item| item.range.start)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::ParagraphLayout;
    use crate::font::{self, Font, TableData};
    use crate::held;
    use crate::shape::FontInstance;
    use crate::typesetter::{GlyphInfo, ParagraphStyle, StyleRun};

    /// How many characters from U+4E00 on the font of [`font`] gives glyphs of their own.
    const HAN: u32 = 16_384;

    /// Returns a font at 10 points whose glyphs each advance by 500 units of 1,000 to the em, in
    /// which `a` has glyph 1 and each of the [`HAN`] characters from U+4E00 on has a glyph of its
    /// own.
    fn font() -> Result<FontInstance, font::Error> {
        let count = u16::try_from(2 + HAN).unwrap_or(u16::MAX);
        let numbers = |numbers: &[u32]| -> Vec<u8> {
            numbers.iter().copied().flat_map(u32::to_be_bytes).collect()
        };
        let groups = numbers(&[0x61, 0x61, 1, 0x4E00, 0x4E00 + HAN - 1, 2]);
        let cmap = [
            &[0, 0, 0, 1, 0, 3, 0, 10][..],
            &numbers(&[12, 12 << 16, 16 + 24, 0, 2]),
            &groups,
        ]
        .concat();
        let mut head = vec![0_u8; 54];
        head[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
        head[12..16].copy_from_slice(&0x5F0F_3CF5_u32.to_be_bytes());
        head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
        let mut hhea = vec![0_u8; 36];
        hhea[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
        hhea[4..6].copy_from_slice(&800_i16.to_be_bytes());
        hhea[6..8].copy_from_slice(&(-200_i16).to_be_bytes());
        hhea[34..36].copy_from_slice(&count.to_be_bytes());
        let hmtx = [500_u16, 0].repeat(usize::from(count));
        let tables: HashMap<[u8; 4], TableData> = [
            (*b"cmap", cmap),
            (*b"head", head),
            (*b"hhea", hhea),
            (
                *b"hmtx",
                hmtx.into_iter().flat_map(u16::to_be_bytes).collect(),
            ),
            (
                *b"maxp",
                [&0x0000_5000_u32.to_be_bytes()[..], &count.to_be_bytes()].concat(),
            ),
        ]
        .into_iter()
        .map(|(tag, data)| (tag, TableData::from_owner(data)))
        .collect();
        let font = Font::from_tables(move |tag| tables.get(&tag).cloned())?;
        Ok(FontInstance::with_point_size(font, 10.0))
    }

    /// Returns one style run over `text`.
    fn one_run(text: &str) -> Vec<StyleRun> {
        vec![StyleRun {
            range: 0..u32::try_from(text.len()).unwrap_or(u32::MAX),
            font: 0,
            style: 0,
        }]
    }

    /// Returns the bytes that the lists that `layout` keeps between two layouts take, room past
    /// their lengths included.
    fn kept(layout: &ParagraphLayout) -> usize {
        let typesetter = &layout.typesetter;
        let groups = layout.line_groups.iter().map(|group| {
            held(&group.lines)
                + held(&group.runs)
                + held(&group.glyphs)
                + held(&group.vertical_offsets)
                + held(&group.rectangles)
                + held(&group.strokes)
                + held(&group.formula_pieces)
                + held(&group.pen_positions)
        });
        let previous = layout.previous.as_ref().map_or(0, |previous| {
            previous.text.capacity()
                + held(&previous.runs)
                + held(&previous.items)
                + previous.analysis.held()
                + held(&previous.style.tab_stops)
        });
        held(&typesetter.boundaries)
            + held(&typesetter.items)
            + held(&typesetter.runs)
            + held(&typesetter.glyphs)
            + held(&typesetter.line_states)
            + typesetter.glyph_info.capacity() * size_of::<(u32, GlyphInfo)>()
            + typesetter.analysis.held()
            + held(&layout.line_groups)
            + groups.sum::<usize>()
            + previous
    }

    #[test]
    fn a_paragraph_layout_keeps_what_a_short_version_needs_after_a_long_one()
    -> Result<(), Box<dyn std::error::Error>> {
        let fonts = [font()?];
        let style = ParagraphStyle::default();
        let mut short = ParagraphLayout::new();
        short.lay_out("a", &one_run("a"), &[], &fonts, &style)?;
        let short = kept(&short);
        let letters = "a".repeat(65_536);
        let han: String = (0x4E00..0x4E00 + HAN).filter_map(char::from_u32).collect();
        let letter_runs: Vec<StyleRun> = (0..65_536)
            .map(|at| StyleRun {
                range: at..at + 1,
                font: 0,
                style: 0,
            })
            .collect();
        for (text, runs) in [
            (&letters, one_run(&letters)),
            (&letters, letter_runs),
            (&han, one_run(&han)),
        ] {
            for (shorter, shorter_runs) in [
                ("a", one_run("a")),
                ("a\t", one_run("a\t")),
                ("", Vec::new()),
            ] {
                let mut layout = ParagraphLayout::new();
                layout.lay_out(text, &runs, &[], &fonts, &style)?;
                layout.lay_out(shorter, &shorter_runs, &[], &fonts, &style)?;
                let kept = kept(&layout);
                assert!(
                    kept <= 2 * short,
                    "{shorter:?} after {} runs keeps {kept} bytes against {short}",
                    runs.len()
                );
            }
        }
        Ok(())
    }
    #[test]
    fn an_unchanged_version_adds_nothing_to_what_a_paragraph_layout_keeps()
    -> Result<(), Box<dyn std::error::Error>> {
        let fonts = [font()?];
        let text = "a".repeat(65_536);
        let mut layout = ParagraphLayout::new();
        let mut kept_bytes = || -> Result<usize, Box<dyn std::error::Error>> {
            layout.lay_out(
                &text,
                &one_run(&text),
                &[],
                &fonts,
                &ParagraphStyle::default(),
            )?;
            Ok(kept(&layout))
        };
        let once = kept_bytes()?;
        let twice = kept_bytes()?;
        assert!(twice <= once, "{twice} bytes after {once}");
        Ok(())
    }

    #[test]
    fn a_paragraph_layout_keeps_no_more_runs_than_the_last_version_has()
    -> Result<(), Box<dyn std::error::Error>> {
        let fonts = [font()?];
        let style = ParagraphStyle::default();
        let text = "a".repeat(65_536);
        let runs: Vec<StyleRun> = (0..65_536)
            .map(|at| StyleRun {
                range: at..at + 1,
                font: 0,
                style: 0,
            })
            .collect();
        let mut fresh = ParagraphLayout::new();
        fresh.lay_out(&text, &one_run(&text), &[], &fonts, &style)?;
        let mut layout = ParagraphLayout::new();
        layout.lay_out(&text, &runs, &[], &fonts, &style)?;
        layout.lay_out(&text, &one_run(&text), &[], &fonts, &style)?;
        let (kept, fresh) = (kept(&layout), kept(&fresh));
        assert!(kept < fresh + fresh / 8, "{kept} bytes against {fresh}");
        Ok(())
    }

    #[test]
    fn a_paragraph_layout_keeps_no_room_for_the_rest_of_a_line_that_grew_shorter()
    -> Result<(), Box<dyn std::error::Error>> {
        let fonts = [font()?];
        let style = ParagraphStyle::default();
        let version = |length: u32| {
            let runs: Vec<StyleRun> = (0..length)
                .map(|at| StyleRun {
                    range: at..at + 1,
                    font: 0,
                    style: u16::from(at % 2 == 0),
                })
                .collect();
            (format!("a\n{}", "a".repeat(length as usize - 2)), runs)
        };
        let ((long, long_runs), (short, short_runs)) = (version(4_097), version(12));
        let mut fresh = ParagraphLayout::new();
        fresh.lay_out(&short, &short_runs, &[], &fonts, &style)?;
        let mut layout = ParagraphLayout::new();
        layout.lay_out(&long, &long_runs, &[], &fonts, &style)?;
        layout.lay_out(&short, &short_runs, &[], &fonts, &style)?;
        let (kept, fresh) = (kept(&layout), kept(&fresh));
        assert!(kept < 2 * fresh, "{kept} bytes against {fresh}");
        Ok(())
    }
}
