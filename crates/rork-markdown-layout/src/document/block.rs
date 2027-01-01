//! A block of a document with its fragments and its place.

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{Record, RecordKind};

use super::elements::Elements;
use super::estimate::EstimatedHeights;
use super::view::CodeView;
use super::{DocumentStyle, INK_TOLERANCE, TextElement};
use crate::collection::Extent;
use crate::content::PLAIN_TEXT_PART;
use crate::script_sample::SampledScript;
use crate::table::{TableColumns, TableMeasures};

/// The sizes of a laid-out element that decide where it and its neighbors go, in points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FragmentMetrics {
    /// The height of the box that holds every line.
    pub height: f64,
    /// The distance from the top of the box to where the next element of the block starts.
    pub advance: f64,
    /// The space above the element when another one of its block comes before it.
    pub leading_spacing: f64,
    /// The heights of the ink, from the top of the box, or `None` without ink.
    pub ink: Option<(f64, f64)>,
    /// The heights of the ink that other fragments stay clear of, or `None` without such ink.
    ///
    /// It leaves out what glyphs draw past their line to join the lines around it. Below the
    /// underline of a formula, it goes on past the ink by the [room](crate::fragment::Line::room)
    /// of the line.
    pub clear_ink: Option<(f64, f64)>,
    /// Whether ink can reach past the lines that draw it, which is so for all text but that of a
    /// table row.
    pub can_overflow: bool,
    /// The baseline of the first line, or `None` without lines.
    pub first_baseline: Option<f64>,
    /// From where to where the lines reach, or `None` for an element that draws across the width of
    /// the document, such as a code block, and for one without lines.
    pub extent: Option<Extent>,
    /// Whether the content is wider than the document, so that a display formula scrolls on a card.
    pub is_wide: bool,
    /// The formulas that show their source although they have not closed, by the
    /// [starts](rork_markdown_core::Record::start) of their records.
    pub open_formulas: Box<[u32]>,
}

/// A laid-out element of a block.
#[derive(Clone, Debug)]
pub struct Fragment<T> {
    /// The element that the fragment shows, which can be older than that of the document.
    pub element: Arc<TextElement>,
    /// The sizes of the fragment.
    pub metrics: FragmentMetrics,
    /// What the host keeps for the fragment, such as the object that draws its lines, or `None`
    /// after [`discard_lines`](super::DocumentLayout::discard_lines) until the lines are back.
    pub value: Option<T>,
}

/// A fragment with its place in its block.
#[derive(Clone, Debug)]
pub(super) struct PlacedFragment<T> {
    pub(super) serial: u64,
    pub(super) fragment: Fragment<T>,
    /// The distance from the top of the block.
    pub(super) offset: f64,
}

impl<T> PlacedFragment<T> {
    pub(super) fn metrics(&self) -> &FragmentMetrics {
        &self.fragment.metrics
    }

    /// Returns the distance from the top of the block to the bottom of the fragment.
    pub(super) fn bottom(&self) -> f64 {
        self.offset + self.metrics().height
    }
}

/// Where the card of a code block or a table inside lists and quotes lies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardInsets {
    /// The space between the card and the edge of the document where the text around it starts.
    pub leading: f64,
    /// The quotes around the card, by the indexes of their records in the block, and the distances
    /// of their rules from that edge.
    pub quote_rules: Vec<(u32, f64)>,
    /// Whether the text around the card starts at the right.
    pub is_right_to_left: bool,
}

impl CardInsets {
    /// Creates the insets from where the text starts in each list, item and quote around a card.
    ///
    /// `starts` holds the distances in the order of
    /// [`card_containers`](TextElement::card_containers), as
    /// [`card_insets`](crate::block_text::card_insets) returns them.
    #[must_use]
    pub fn new(element: &TextElement, starts: &[f64], is_right_to_left: bool) -> Self {
        let mut insets = Self {
            is_right_to_left,
            ..Self::default()
        };
        let containers = element.card_containers.iter().zip(&element.containers);
        for ((record, container), start) in containers.zip(starts) {
            if record.kind == RecordKind::Quote {
                insets.quote_rules.push((container.record, insets.leading));
            }
            insets.leading = *start;
        }
        insets
    }

    /// Returns the space to the left of the card.
    #[must_use]
    pub fn left(&self) -> f64 {
        if self.is_right_to_left {
            0.0
        } else {
            self.leading
        }
    }

    /// Returns the space to the right of the card.
    #[must_use]
    pub fn right(&self) -> f64 {
        if self.is_right_to_left {
            self.leading
        } else {
            0.0
        }
    }
}

/// The measures of a table with the rows that changed since.
#[derive(Clone, Debug)]
pub struct MeasuredTable {
    /// The widths of the rows and the columns that fit them.
    pub measures: Arc<TableMeasures>,
    /// The rows that changed since the table was measured, or `None` when none did.
    ///
    /// The range has no end when every row after the first changed one can have changed.
    pub changed_rows: Option<Range<usize>>,
    /// The width that the table had when its images were measured, or `None` if it showed their
    /// alternative texts.
    pub width_for_images: Option<f64>,
}

impl MeasuredTable {
    /// Records that some rows changed since the table was measured.
    pub(super) fn discard_rows(&mut self, rows: Range<usize>) {
        self.changed_rows = Some(match &self.changed_rows {
            Some(changed) => changed.start.min(rows.start)..changed.end.max(rows.end),
            None => rows,
        });
    }
}

/// The elements that a change gave a block, when elements after them stayed the same.
#[derive(Clone, Debug)]
pub(super) struct ChangedElements {
    /// The revision before the change, or before the first one of several that a job takes at once.
    pub(super) earlier_revision: u64,
    /// The revision that the change made.
    pub(super) revision: u64,
    pub(super) range: Range<usize>,
}

/// The estimated height of the text of a block that has no fragment.
#[derive(Clone, Copy, Debug, Default)]
struct TextEstimate {
    height: f64,
    /// Whether the document had not learned the script of the text yet.
    ///
    /// It says nothing about a height of zero.
    is_early: bool,
}

/// A block of a document, or one part of a list or a quote that a card divides.
#[derive(Debug)]
pub(super) struct Block<T> {
    pub(super) id: u64,
    /// Tells the block apart from an earlier one with the same id.
    pub(super) version: u64,
    /// Counts the changes after which the block needs another layout, such as new elements, new
    /// colors of its code or a new width.
    ///
    /// A new style does not count. The fragments keep the style that they were laid out in until a
    /// job replaces them.
    pub(super) revision: u64,
    /// The revision that the fragments show, or `None` before the first layout.
    pub(super) shown_revision: Option<u64>,
    /// The first revision that the block can show, because some of its text before that is in other
    /// parts of the same list or quote now, or because a job for the first screen has this one.
    pub(super) first_shown_revision: u64,
    /// The first revision with the latest boxes of the images, or `None` if they never changed.
    pub(super) images_revision: Option<u64>,
    /// The part whose text can go on in this one, because a change split this one off.
    pub(super) part_above: Option<u64>,
    /// The style that the fragments were laid out in.
    pub(super) fragments_style: Option<Arc<DocumentStyle>>,
    pub(super) fragments_width: Option<f64>,
    pub(super) fragments_insets: CardInsets,
    /// The elements of the last change, or `None` if it reached the end of the block.
    pub(super) changed_elements: Option<ChangedElements>,
    /// The latest elements, which can be ahead of the fragments.
    pub(super) elements: Elements,
    pub(super) estimated_heights: EstimatedHeights,
    pub(super) fragments: Vec<PlacedFragment<T>>,
    pub(super) table: Option<MeasuredTable>,
    pub(super) table_style: Option<Arc<DocumentStyle>>,
    /// The index of the element that the first fragment shows. The elements before it have only an
    /// estimated height.
    pub(super) first_fragment: usize,
    /// Whether the block has elements without a fragment.
    pub(super) is_partial: bool,
    /// The number of fragments whose lines the document discarded and that lack them since.
    pub(super) lacking_count: usize,
    /// The estimated height of the elements below the fragments, or of the whole block before it
    /// has any.
    estimate: TextEstimate,
    /// The width of the document that the height of the block belongs to while the block waits for
    /// [`update_heights_off_screen`](super::DocumentLayout::update_heights_off_screen), or `None`
    /// if it does not wait.
    ///
    /// It is an earlier one, except for a block that a view showed until the latest width.
    pub(super) earlier_width: Option<f64>,
    pub(super) top: f64,
    /// The distance from the top of the card to the end of the markers beside it, or 0 without them.
    pub(super) marker_height: f64,
    /// The number of lines that the latest call of the code highlighter received.
    pub(super) highlighted_lines: Option<usize>,
    /// Whether the block shows colors of the code highlighter.
    pub(super) has_code_colors: bool,
    /// Whether a later block or the end of the document closed the code block.
    pub(super) is_closed: bool,
    pub(super) view: Option<CodeView>,
}

impl<T> Block<T> {
    pub(super) fn new(id: u64, version: u64, elements: Elements) -> Self {
        Self {
            id,
            version,
            revision: 0,
            shown_revision: None,
            first_shown_revision: 0,
            images_revision: None,
            part_above: None,
            fragments_style: None,
            fragments_width: None,
            fragments_insets: CardInsets::default(),
            changed_elements: None,
            elements,
            estimated_heights: EstimatedHeights::default(),
            fragments: Vec::new(),
            table: None,
            table_style: None,
            first_fragment: 0,
            is_partial: false,
            lacking_count: 0,
            estimate: TextEstimate::default(),
            earlier_width: None,
            top: 0.0,
            marker_height: 0.0,
            highlighted_lines: None,
            has_code_colors: false,
            is_closed: false,
            view: None,
        }
    }

    /// Returns whether the block holds text that the parser did not read.
    pub(super) fn is_plain_text(&self) -> bool {
        self.id & PLAIN_TEXT_PART != 0
    }

    /// Returns whether the block has a thematic break without a layout, which would tell how wide the
    /// block is.
    pub(super) fn waits_for_thematic_break(&self) -> bool {
        let is_break = |record: &Record| record.kind == RecordKind::ThematicBreak;
        let elements = self.elements.items().iter().skip(self.fragments_end());
        !self.is_plain_text() && elements.flat_map(|element| &element.records).any(is_break)
    }

    /// Returns whether a view of the app shows the block in place of its fragments, which it then
    /// lacks.
    pub(super) fn is_in_view(&self) -> bool {
        self.view.as_ref().is_some_and(CodeView::is_shown)
    }

    /// Returns whether the app draws the block in a view of its own, also while the view has no height
    /// and the built-in block still shows.
    ///
    /// The text of the document leaves the block out from then on. Otherwise a copy of the text would
    /// depend on which views the reader has scrolled to.
    pub(super) fn has_view(&self) -> bool {
        self.view.is_some()
    }

    pub(super) fn is_marker(&self) -> bool {
        self.elements.is_marker()
    }

    /// Returns the number of elements with a text, those of the latest text and those that the
    /// fragments still show after an edit removed them. A block that the app draws has none.
    pub(super) fn text_element_count(&self) -> usize {
        if self.has_view() {
            return 0;
        }
        let shown = self.first_fragment + self.fragments.len();
        self.elements.len().max(shown)
    }

    /// Returns the number of elements that a screen reader reads, which is one for a block that the app
    /// draws.
    pub(super) fn read_element_count(&self) -> usize {
        if self.has_view() {
            1
        } else {
            self.text_element_count()
        }
    }

    /// Returns the columns of the table that the block shows.
    pub(super) fn columns(&self) -> Option<&TableColumns> {
        let table = self.table.as_ref().filter(|_| !self.fragments.is_empty());
        table.map(|table| table.measures.columns())
    }

    /// Returns the kind of the card that the fragments draw on, or `None` without a card.
    pub(super) fn card(&self) -> Option<CardKind> {
        if self.is_plain_text() || self.is_in_view() {
            return None;
        }
        if self.elements.kind() == Some(RecordKind::Code) {
            return Some(CardKind::Code);
        }
        if self.columns().is_some() {
            return Some(CardKind::Table);
        }
        self.is_wide_formula().then_some(CardKind::Formula)
    }

    /// Returns whether the block is a display formula that is wider than the document.
    pub(super) fn is_wide_formula(&self) -> bool {
        self.elements.kind() == Some(RecordKind::Math)
            && self
                .fragments
                .first()
                .is_some_and(|first| first.metrics().is_wide)
    }

    /// Returns the style of the fragments, or `None` without fragments.
    ///
    /// The block keeps its place in this style when the document gets another one.
    pub(super) fn fragments_style(&self) -> Option<&Arc<DocumentStyle>> {
        let style = self.fragments_style.as_ref();
        style.filter(|_| !self.fragments.is_empty())
    }

    /// Returns whether the block shows every element of the text that it shows, in the latest
    /// style.
    pub(super) fn shows_every_element(&self, latest: &Arc<DocumentStyle>) -> bool {
        self.first_fragment == 0
            && !self.is_partial
            && self
                .fragments_style()
                .is_some_and(|style| Arc::ptr_eq(style, latest))
    }

    /// Returns whether any fragment lacks its lines.
    pub(super) const fn lacks_lines(&self) -> bool {
        self.lacking_count > 0
    }

    /// Returns whether the block shows every element of its latest text in the latest style.
    ///
    /// Such a block waits for a job only if it lacks lines.
    pub(super) fn is_laid_out(&self, latest: &Arc<DocumentStyle>) -> bool {
        self.is_current() && self.shows_every_element(latest)
    }

    /// Returns the height of the view, or of the fragments and the estimate below them.
    pub(super) fn height(&self) -> f64 {
        let view = self.view.as_ref().filter(|view| view.is_shown());
        view.and_then(|view| view.height)
            .unwrap_or_else(|| self.fragments_height())
    }

    /// Returns the estimated height of the elements below the fragments, or of the whole block before
    /// it has any.
    pub(super) const fn estimate(&self) -> f64 {
        self.estimate.height
    }

    /// Returns the script of the text below the fragments if the document had not learned it yet when
    /// it estimated the height of that text.
    pub(super) fn unlearned_script(&self) -> Option<SampledScript> {
        let is_early = self.estimate.is_early && self.estimate.height > 0.0;
        is_early.then(|| self.elements.script())?
    }

    /// Records whether the document estimated the height of the text before it learned the script.
    pub(super) const fn set_early_estimate(&mut self, is_early: bool) {
        self.estimate.is_early = is_early;
    }

    /// Gives the elements below the fragments another estimated height, after which the block no
    /// longer keeps the height of an earlier width.
    pub(super) const fn set_estimate(&mut self, estimate: f64) {
        self.estimate.height = estimate;
        self.earlier_width = None;
    }

    /// Returns whether the block keeps the height of an earlier width, and no job lays it out.
    pub(super) const fn keeps_earlier_height(&self) -> bool {
        self.earlier_width.is_some()
    }

    /// Returns the height of the fragments and the estimated height of the elements below them.
    pub(super) fn fragments_height(&self) -> f64 {
        self.fragments.last().map_or(0.0, PlacedFragment::bottom) + self.estimate.height
    }

    /// Returns the index of the element after the last one that has a fragment.
    pub(super) fn fragments_end(&self) -> usize {
        self.first_fragment + self.fragments.len()
    }

    /// Returns the fragment of the element at an index.
    pub(super) fn fragment(&self, element: usize) -> Option<&PlacedFragment<T>> {
        let position = element.checked_sub(self.first_fragment)?;
        self.fragments.get(position)
    }

    /// Returns the position of the first fragment that ends below a height of the document.
    pub(super) fn first_fragment_below(&self, height: f64) -> usize {
        self.fragments
            .partition_point(|placed| self.top + placed.offset + placed.metrics().height <= height)
    }

    /// Returns whether the fragments show the latest elements.
    pub(super) fn is_current(&self) -> bool {
        self.shown_revision == Some(self.revision)
    }

    /// Records that something other than the text of the elements from an index on changed.
    ///
    /// The block needs a layout from the returned element on. It is `None` for a block that a view of
    /// the app shows.
    pub(super) fn invalidate(&mut self, element: usize) -> Option<usize> {
        if self.is_in_view() {
            return None;
        }
        self.revision += 1;
        let first = if self.first_fragment == 0 {
            element.min(self.fragments.len())
        } else {
            0
        };
        Some(first)
    }

    /// Replaces the elements from an index on, but not the last `same_count` of them.
    pub(super) fn replace_elements(
        &mut self,
        first: usize,
        items: &[Arc<TextElement>],
        same_count: usize,
    ) {
        self.elements.replace(first, items, same_count);
        self.estimated_heights.discard(first);
        self.discard_rows(first..usize::MAX);
    }

    /// Records that the latest revision comes from a change of some elements.
    ///
    /// If the block still waits for the layout of the change before it, a job takes both at once.
    pub(super) fn elements_changed(&mut self, range: Range<usize>) {
        let earlier_revision = self.revision - 1;
        let waiting = self.changed_elements.take().filter(|changed| {
            changed.revision == earlier_revision
                && self.shown_revision == Some(changed.earlier_revision)
        });
        self.changed_elements = Some(match waiting {
            Some(changed) => ChangedElements {
                revision: self.revision,
                range: changed.range.start.min(range.start)..changed.range.end.max(range.end),
                ..changed
            },
            None => ChangedElements {
                earlier_revision,
                revision: self.revision,
                range,
            },
        });
    }

    /// Records that some rows of a table changed.
    pub(super) fn discard_rows(&mut self, rows: Range<usize>) {
        if let Some(table) = &mut self.table {
            table.discard_rows(rows);
        }
    }

    /// Returns whether the rows of a table after some changed ones have widths in a style that still
    /// hold, or whether the block is no table.
    pub(super) fn has_widths_after(&self, rows: &Range<usize>, style: &Arc<DocumentStyle>) -> bool {
        if self.elements.kind() != Some(RecordKind::Table) {
            return true;
        }
        let is_style = self
            .table_style
            .as_ref()
            .is_some_and(|known| Arc::ptr_eq(known, style));
        let table = self.table.as_ref().filter(|_| is_style);
        table.is_some_and(|table| {
            let changed = table.changed_rows.as_ref();
            !table.measures.is_estimate() && changed.is_none_or(|changed| changed.end <= rows.end)
        })
    }

    /// Keeps the measures of the rows that the block now shows, of which those from `changed_from`
    /// on have changed since.
    pub(super) fn keep_table(
        &mut self,
        table: Option<MeasuredTable>,
        style: &Arc<DocumentStyle>,
        changed_from: Option<usize>,
    ) {
        self.table = table;
        if let Some(row) = changed_from {
            self.discard_rows(row..usize::MAX);
        }
        self.table_style = Some(Arc::clone(style));
    }

    /// Moves each fragment from a position on to just below the one before it.
    pub(super) fn stack_fragments(&mut self, start: usize) {
        for position in start.max(1)..self.fragments.len() {
            let above = &self.fragments[position - 1];
            let distance = distance(above.metrics(), self.fragments[position].metrics());
            self.fragments[position].offset = above.offset + distance;
        }
    }

    /// Returns the distance from the top of the block to the top of one of its elements, or to the
    /// bottom of the last one for the number of elements.
    ///
    /// An element that has a fragment of the latest text lies at its exact place. The elements above
    /// the first fragment share the height above it in proportion to their estimated heights, and
    /// those below the last one share the rest of the block in the same way. If the fragments show
    /// an older text, every place is estimated. An estimated place is a whole number of points from
    /// the place that it follows from, rounded down so that the last element keeps a height. The
    /// estimated heights of all elements must have been summed.
    pub(super) fn element_top(&self, element: usize) -> f64 {
        let heights = &self.estimated_heights;
        let count = self.elements.len();
        let shown = self.fragments.first().zip(self.fragments.last());
        let Some((first, last)) = shown.filter(|_| self.is_current()) else {
            let height = self.height().max(0.0);
            return whole_share(height, heights.before(element), heights.before(count));
        };
        if element < self.first_fragment {
            let above = heights.before(self.first_fragment);
            return whole_share(first.offset.max(0.0), heights.before(element), above);
        }
        if let Some(placed) = self.fragment(element) {
            return placed.offset;
        }
        let end = heights.before(self.fragments_end());
        let bottom = last.bottom();
        let below = (self.height() - bottom).max(0.0);
        let above_element = heights.before(element) - end;
        bottom + whole_share(below, above_element, heights.before(count) - end)
    }
}

/// Returns how much of a height goes to the elements that take `estimate` of an estimated `sum`, in
/// whole points and rounded down.
///
/// All elements together take exactly the height, which a product with a quotient can miss.
pub(super) fn whole_share(height: f64, estimate: f64, sum: f64) -> f64 {
    let sum = sum.max(1.0);
    if estimate >= sum {
        height
    } else {
        (estimate * (height / sum)).floor()
    }
}

/// What lies on the card of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CardKind {
    /// The lines of a code block.
    Code,
    /// The rows of a table.
    Table,
    /// A display formula that is wider than the document.
    Formula,
}

/// Returns the distance from the top of a fragment to the top of the next one in its block.
///
/// It grows by whole points where the ink of the lower one would reach more than
/// [`INK_TOLERANCE`] into the ink of the upper one, unless both are rows of a table.
pub(super) fn distance(upper: &FragmentMetrics, lower: &FragmentMetrics) -> f64 {
    let distance = upper.advance + lower.leading_spacing;
    if !upper.can_overflow && !lower.can_overflow {
        return distance;
    }
    let ink = upper.clear_ink.zip(lower.clear_ink);
    distance
        + ink.map_or(0.0, |((_, bottom), (top, _))| {
            clearance(bottom - (distance + top))
        })
}

/// Returns the whole points that end an overlap of ink, or 0 for one of up to [`INK_TOLERANCE`].
pub(super) fn clearance(overlap: f64) -> f64 {
    if overlap > INK_TOLERANCE {
        (overlap - INK_TOLERANCE).ceil()
    } else {
        0.0
    }
}
