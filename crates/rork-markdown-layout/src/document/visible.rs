//! The layout of the visible area while a frame waits for it.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use super::anchor::{ANCHOR_TOLERANCE, AnchorPlace};
use super::block::{Block, PlacedFragment, distance};
use super::request::{Limit, TableMeasuring};
use super::{
    BlockLayoutResult, DocumentLayout, DocumentLayoutChange, DocumentStyle, FrameHost,
    LARGEST_FRAME_ELEMENT, take_serial,
};
use crate::fragment::FragmentLines;

/// How a view shows the visible area of a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleAreaOptions {
    /// Whether the visible area moves with the content at the anchor, which lies at the top of the
    /// area or below it.
    ///
    /// Only a view that scrolls by the distance that
    /// [`anchor_shift`](DocumentLayoutChange::anchor_shift) reports sets it.
    pub follows_anchor: bool,
    /// Whether several views on the screen show the document.
    ///
    /// A block then keeps the fragments of its latest text, because another view can show them.
    pub is_shared: bool,
    /// The most UTF-16 code units in an element that the frame lays out, which is 2,048 by default.
    ///
    /// A longer element waits for a job, and its place in the visible area stays blank until then.
    /// The first frame after a change that dropped every fragment can take a larger number, because
    /// the system still shows an earlier picture and a late frame looks better than a blank one.
    /// The larger number counts only in the visible area.
    pub longest_element: usize,
}

impl Default for VisibleAreaOptions {
    fn default() -> Self {
        Self {
            follows_anchor: false,
            is_shared: false,
            longest_element: LARGEST_FRAME_ELEMENT,
        }
    }
}

/// Where new fragments of a block go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// Above the fragments of the block, which move to follow them.
    Above,
    /// Below the fragments of the block.
    Below,
    /// In place of the fragments of the block.
    InPlace,
}

/// One layout of the visible area.
#[derive(Debug)]
struct Pass {
    /// Where the anchor was before the layout, or `None` when the visible area does not follow it.
    anchor: Option<AnchorPlace>,
    is_shared: bool,
    longest_element: usize,
    /// The index of the first block with new fragments, whose place and those below it can change.
    first_change: Option<usize>,
    /// The number of rows of each table that the pass laid out, by the id of the block.
    ///
    /// The pass can come back to a table, such as for the rows above the anchor and then for those
    /// below it, and together these visits lay out no more rows than one frame has time for.
    rows: HashMap<u64, usize>,
}

impl Pass {
    /// Records that a block got new fragments.
    fn change(&mut self, index: usize) {
        self.first_change = Some(self.first_change.map_or(index, |first| first.min(index)));
    }

    fn rows(&self, block: u64) -> usize {
        self.rows.get(&block).copied().unwrap_or(0)
    }

    fn add_rows<T>(&mut self, result: &BlockLayoutResult<T>) {
        if result.table.is_some() {
            *self.rows.entry(result.block).or_default() += result.fragments.len();
        }
    }
}

impl<T> Block<T> {
    /// Returns whether a part of the document shows elements of the block that have only an
    /// estimated height.
    ///
    /// A block without fragments counts only if its estimated height is more than zero. A block that
    /// a change adds after the first layout has no height until it is laid out, unless it takes the
    /// place of text that showed.
    pub(super) fn shows_estimate(&self, visible: &Range<f64>) -> bool {
        if self.is_in_view() {
            return false;
        }
        let Some((first, last)) = self.fragments.first().zip(self.fragments.last()) else {
            return self.estimate() > 0.0;
        };
        let top = visible.start.max(self.top);
        let bottom = visible.end.min(self.top + self.height());
        self.first_fragment > 0 && top < self.top + first.offset
            || self.is_partial && bottom > self.top + last.offset + last.metrics().height
    }

    /// Returns whether the block shows laid-out content at its top.
    ///
    /// A block above it can then get its height without moving that content, and the view lays out
    /// the visible part of that block from its bottom up. Above an estimated top, the blocks keep
    /// their estimates, so the anchor keeps following the text below them.
    fn has_exact_top(&self) -> bool {
        self.is_in_view() || !self.fragments.is_empty() && self.first_fragment == 0
    }
}

impl<T: FragmentLines> DocumentLayout<T> {
    /// Returns whether a view should lay out a part of the document before it draws it.
    ///
    /// That is so before the [first layout](Self::needs_first_layout), after the document
    /// [discarded its lines](Self::discard_lines) and while the part shows elements that have only an
    /// estimated height or that lack their lines. A scroll can show such elements before a job
    /// reaches them, as when a scroll view keeps showing its end while the document grows.
    ///
    /// While a job lays out the first screen, the part needs no layout and stays blank where the
    /// blocks of that job are.
    #[must_use]
    pub fn needs_layout(&self, visible: Range<f64>) -> bool {
        !self.waits_for_first_screen()
            && (self.needs_first_layout()
                || self.discards_lines
                || self
                    .blocks_with_content_in(&visible)
                    .any(|block| block.shows_estimate(&visible))
                || self.lacks_lines_in(visible))
    }

    /// Returns whether every block in a part of the document shows its latest text in the latest
    /// style, and none of them an estimated height or text without its lines.
    ///
    /// After a new width or style, a block keeps its fragments until it is laid out again. A block
    /// that a view of the app shows counts as laid out.
    #[must_use]
    pub fn has_current_layout(&self, visible: Range<f64>) -> bool {
        self.blocks_with_content_in(&visible).all(|block| {
            block.is_in_view()
                || block.is_current()
                    && Arc::ptr_eq(self.style_of(block), &self.style)
                    && !block.shows_estimate(&visible)
        }) && !self.lacks_lines_in(visible)
    }

    /// Returns the blocks whose content or markers reach into a part of the document.
    fn blocks_with_content_in(&self, visible: &Range<f64>) -> impl Iterator<Item = &Block<T>> {
        let first = self.first_block_below(visible.start);
        let blocks = self.blocks[first..].iter();
        blocks.take_while(|block| block.top < visible.end)
    }

    /// Lays out the elements in the visible area while a frame waits for them.
    ///
    /// The first time, it then lays out blocks from the top while the host lets it
    /// [continue](super::LayoutElements::should_continue). A view calls this before it first draws
    /// the document, so that its first frame shows text. The rest of the document keeps its
    /// estimated height until a job lays it out. If a scroll shows a block with an estimated height
    /// before then, the view calls this again for the new area. Such a call reports a change only
    /// if it laid out anything.
    ///
    /// If the visible area follows the anchor, elements above the text at the anchor go in from the
    /// bottom up, so that text stays in place. The visible area then moves with it, and blocks above
    /// that it reaches are laid out from their bottom up too. If estimated space stays above those
    /// elements in the visible area and they come out shorter than their estimates, that space
    /// takes the difference instead. The text in view then stays where it was, so the anchor cannot
    /// cross the estimated space to text above it before a job lays it out.
    ///
    /// If the visible area reaches the end of the document and the text there comes out shorter than
    /// its estimate, the end moves up. The same call then also lays out the text above, as far as a
    /// view at the new end shows it. A long element or a long table still waits for a job there.
    ///
    /// After [`discard_lines`](Self::discard_lines), this also brings back the lines in the visible
    /// area. They come back whatever the options say, so no text stays blank, and the rest of them
    /// waits for the next jobs.
    ///
    /// While no frame has shown the first screen that a job laid out, this prepares another such
    /// job for the visible blocks instead, which
    /// [`take_first_screen_job`](Self::take_first_screen_job) gives. The view draws nothing of the
    /// document until that job ends. It still lays out here when the area meets only blocks deep
    /// inside, which such a job does not take.
    pub fn layout_visible(
        &mut self,
        visible: Range<f64>,
        options: VisibleAreaOptions,
        host: &mut dyn FrameHost<T>,
    ) -> DocumentLayoutChange {
        if self.discards_lines {
            self.restore_lines();
        }
        if self.awaits_first_frame() && self.prepare_first_screen_job(&visible, host) {
            return self.take_change();
        }
        let is_first = self.first_layout.start_frame();
        let anchor = self.locate_anchor(options.follows_anchor.then_some(visible.end));
        let followed = anchor.filter(|_| options.follows_anchor);
        let mut pass = Pass {
            anchor: followed,
            is_shared: options.is_shared,
            longest_element: options.longest_element,
            first_change: is_first.then_some(0),
            rows: HashMap::new(),
        };
        let end = self.height;
        let mut shown = self.layout_area(&visible, &mut pass, host);
        let at_end = self.area_at_raised_end(&visible, end, &mut pass);
        if let Some(at_end) = &at_end {
            shown = self.layout_area(at_end, &mut pass, host);
        }
        if is_first && !self.first_layout.arrived_with_estimates {
            self.layout_rest(options.longest_element.min(LARGEST_FRAME_ELEMENT), host);
        }
        if let Some(first) = pass.first_change {
            self.restack(first);
        }
        let estimated = self.learn_shown_scripts(shown.end, host);
        if let Some(first) = estimated {
            self.restack(first);
        }
        let (drawn, followed) = match at_end {
            Some(_) => (&shown, None),
            None => (&visible, followed),
        };
        let has_restored = self.restore_visible_lines(drawn, followed, host);
        if pass.first_change.is_some() || estimated.is_some() || has_restored {
            self.report(anchor, host);
        }
        self.take_change()
    }

    /// Lays out the elements of an area that have only an estimated height, and returns the area
    /// where it lies once it has moved with the text.
    fn layout_area(
        &mut self,
        area: &Range<f64>,
        pass: &mut Pass,
        host: &mut dyn FrameHost<T>,
    ) -> Range<f64> {
        let anchored = pass
            .anchor
            .and_then(|place| place.block())
            .and_then(|block| self.index(block));
        let first_shown = self.first_block_below(area.start);
        let start = anchored.map_or(first_shown, |anchored| anchored.max(first_shown));
        let mut shown = area.clone();
        self.layout_blocks_down(start, &mut shown, pass, host);
        let moves_shown = self.layout_blocks_up(start, &mut shown, pass, host);
        let grown = (shown.start < area.start)
            .then(|| self.grow_estimate(start, &shown, area.start - shown.start, pass.is_shared))
            .flatten();
        if let Some(grown) = grown {
            pass.change(grown);
            shown = area.clone();
        }
        if (moves_shown || grown.is_some())
            && let Some(first) = pass.first_change
        {
            for index in first + 1..start {
                self.place(index);
            }
            self.layout_blocks_down(start, &mut shown, pass, host);
        }
        shown
    }

    /// Returns what a view that shows the end of the document shows after a pass that raised the end
    /// from `end`, or `None` if the pass did not raise it or the visible area ends above it.
    ///
    /// Text that is shorter than its estimate raises the end, and a scroll view at its end then shows
    /// more of the text above. The pass follows the text that is already laid out there from now on,
    /// so what it adds goes above that text and leaves it in place.
    fn area_at_raised_end(
        &mut self,
        visible: &Range<f64>,
        end: f64,
        pass: &mut Pass,
    ) -> Option<Range<f64>> {
        if pass.first_change.is_none() || visible.end + ANCHOR_TOLERANCE <= end {
            return None;
        }
        self.update_height();
        let rise = end - self.height;
        if rise <= 0.0 {
            return None;
        }
        let area = (visible.start - rise).max(0.0)..visible.end - rise;
        let anchor = std::mem::replace(&mut self.anchor, area.start);
        pass.anchor = self.locate_anchor(Some(area.end));
        self.anchor = anchor;
        Some(area)
    }

    /// Lays out the blocks that wait from the top on while the host goes on, but no element with
    /// more code units than `longest_element`.
    fn layout_rest(&mut self, longest_element: usize, host: &mut dyn FrameHost<T>) {
        for index in 0..self.blocks.len() {
            if !host.should_continue() {
                return;
            }
            let block = &self.blocks[index];
            if self.queue.first(block.id).is_none()
                || block.shown_revision.is_some()
                || block.is_in_view()
                || block.keeps_earlier_height()
                || self.takes_text_from_above(block)
            {
                continue;
            }
            let mut request = self.request(index, 0..usize::MAX, &self.style, host);
            request.longest_element = longest_element;
            let result = request.layout_down(0, None, host);
            if !result.fragments.is_empty() {
                self.queue.remove(result.block);
                self.install_block(result, index, host);
            }
        }
    }

    /// Lays out the visible elements of the blocks from an index on.
    fn layout_blocks_down(
        &mut self,
        start: usize,
        visible: &mut Range<f64>,
        pass: &mut Pass,
        host: &mut dyn FrameHost<T>,
    ) {
        for index in start..self.blocks.len() {
            if pass.first_change.is_some_and(|first| first < index) {
                self.place(index);
            }
            if self.blocks[index].top >= visible.end {
                break;
            }
            if self.layout_visible_elements(index, visible, pass, host) {
                pass.change(index);
            }
        }
    }

    /// Lays out the visible elements of the blocks above an index, from the bottom up, and returns
    /// whether that moved the visible area.
    fn layout_blocks_up(
        &mut self,
        start: usize,
        visible: &mut Range<f64>,
        pass: &mut Pass,
        host: &mut dyn FrameHost<T>,
    ) -> bool {
        let mut moves_visible = false;
        for index in (0..start).rev() {
            let block = &self.blocks[index];
            let below = self.blocks.get(index + 1);
            if !below.is_some_and(Block::has_exact_top)
                || block.top + block.height() <= visible.start
            {
                break;
            }
            let top_below = self.blocks[index + 1].top;
            if self.layout_block_above_anchor(index, visible, pass, host) {
                self.place(index);
                self.place(index + 1);
                let shift = self.blocks[index + 1].top - top_below;
                shift_range(visible, shift);
                pass.change(index);
                moves_visible |= shift != 0.0;
            }
        }
        moves_visible
    }

    /// Returns whether a part that is not laid out can hold text that the part above it still
    /// shows.
    ///
    /// The part above shows its earlier text until a job lays it out again, and the job lays out the
    /// new part too. A frame before that would show the text twice.
    fn takes_text_from_above(&self, block: &Block<T>) -> bool {
        let above = block.part_above.filter(|_| block.shown_revision.is_none());
        let above = above.and_then(|above| self.index(above));
        above.is_some_and(|above| {
            let above = &self.blocks[above];
            above.shown_revision.is_some() && !above.is_current()
        })
    }

    /// Returns the first element of a block that reaches into the visible area.
    ///
    /// It can also be a fragment whose ink reaches into the area below its box.
    fn first_visible_element(
        &mut self,
        index: usize,
        visible_top: f64,
        host: &mut dyn FrameHost<T>,
    ) -> usize {
        let top = self.blocks[index].top;
        let (mut low, mut high) = (0, self.blocks[index].elements.len().saturating_sub(1));
        while low < high {
            let middle = low + (high - low) / 2;
            if top + self.element_top(index, middle + 1, host) > visible_top {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        let block = &self.blocks[index];
        if !block.is_current() {
            return low;
        }
        let mut first = low;
        let end = low.min(block.fragments_end());
        let fragments = &block.fragments[..end.saturating_sub(block.first_fragment)];
        for (position, placed) in fragments.iter().enumerate().rev() {
            let metrics = placed.metrics();
            let reach = placed.offset + metrics.advance + self.ink_overflow.below_advance;
            if top + reach <= visible_top {
                break;
            }
            let ink = metrics.ink.map_or(0.0, |(_, bottom)| bottom);
            if top + placed.offset + ink > visible_top {
                first = block.first_fragment + position;
            }
        }
        first
    }

    /// Lays out the elements of a block that the visible area shows with estimated heights, from
    /// where the area starts to where it ends, and returns whether the block got new fragments.
    ///
    /// The new fragments take the style of those that the block has, or the latest style if it has
    /// none, so the block keeps its place and its padding until a job lays it out in the latest
    /// style. They take the places that their elements have now, so the visible text does not move.
    /// If the visible area starts in fragments, the new ones follow them.
    ///
    /// If the area starts above the fragments and reaches them or the ink that rises from the first
    /// of them, and the anchor that it follows lies in those fragments, the new ones go above them
    /// from the bottom up. They stop once they fill the visible space above the fragments or reach
    /// an element too long for a frame. The earlier fragments then follow the new ones, so the text
    /// in view stays in place, and the visible area moves with the anchor. If it then ends below
    /// the fragments, more of them follow to its end. An area that reaches only that ink does the
    /// same without an anchor, and keeps its place, so the fragment that draws the ink stays.
    ///
    /// Otherwise the new fragments replace those of the block, and the part of the block above them
    /// keeps its height as an estimate. A block that the visible area meets deep inside then does not
    /// lay out everything above in one frame. The next job lays out the whole block.
    ///
    /// In a document that several views show, the block instead keeps the fragments of its latest
    /// text, and the visible area its estimated height until the job.
    fn layout_visible_elements(
        &mut self,
        index: usize,
        visible: &mut Range<f64>,
        pass: &mut Pass,
        host: &mut dyn FrameHost<T>,
    ) -> bool {
        let block = &self.blocks[index];
        let needs_layout = block.shown_revision.is_none() || block.shows_estimate(visible);
        if block.is_in_view() || !needs_layout || self.takes_text_from_above(block) {
            return false;
        }
        let start = self.first_visible_element(index, visible.start, host);
        let block = &self.blocks[index];
        let is_current = block.is_current();
        let first = block.first_fragment;
        let extends = is_current && (first..block.fragments_end()).contains(&start);
        if is_current && !extends && pass.is_shared {
            return false;
        }
        if !extends
            && is_current
            && start < first
            && let Some(placed) = block.fragments.first()
        {
            let first_top = placed.offset;
            let rise = placed.metrics().ink.map_or(0.0, |(top, _)| top.min(0.0));
            let follows = pass.anchor.is_some_and(|anchor| anchor.follows(block));
            let is_below = block.top + first_top >= visible.end;
            if block.top + first_top + rise < visible.end && (follows || is_below) {
                let space = block.top + first_top - visible.start;
                let has_filled = self.layout_elements_up(index, first, space, pass, host);
                if has_filled && follows {
                    let kept = self.blocks[index].fragment(first);
                    shift_range(visible, kept.map_or(0.0, |kept| kept.offset - first_top));
                }
                let extended = self.layout_elements_after(index, visible, pass, host);
                return has_filled || extended;
            }
        }
        let (start, side) = if extends {
            (block.fragments_end(), Side::Below)
        } else {
            (start, Side::InPlace)
        };
        self.layout_elements_down(index, start, side, visible, pass, host)
    }

    /// Lays out more elements of a block after its fragments, to the end of the visible area, and
    /// returns whether the block got new ones.
    ///
    /// Nothing is laid out when the fragments start below the visible area, which only the ink that
    /// rises from them then reaches.
    fn layout_elements_after(
        &mut self,
        index: usize,
        visible: &Range<f64>,
        pass: &mut Pass,
        host: &mut dyn FrameHost<T>,
    ) -> bool {
        let block = &self.blocks[index];
        let first = block.fragments.first().map_or(0.0, |first| first.offset);
        let start = visible.start.max((block.top + first).min(visible.end));
        let below = start..visible.end;
        if below.is_empty() || !block.shows_estimate(&below) {
            return false;
        }
        let end = block.fragments_end();
        self.layout_elements_down(index, end, Side::Below, &below, pass, host)
    }

    /// Lays out the elements of a block from an index to the end of the visible area, after its
    /// fragments or in place of them.
    fn layout_elements_down(
        &mut self,
        index: usize,
        start: usize,
        side: Side,
        visible: &Range<f64>,
        pass: &mut Pass,
        host: &mut dyn FrameHost<T>,
    ) -> bool {
        let id = self.blocks[index].id;
        if start >= self.blocks[index].elements.len() {
            return false;
        }
        self.queue.remove(id);
        let start_top = self.element_top(index, start, host);
        let block = &self.blocks[index];
        let above = block.fragments.last().filter(|_| side == Side::Below);
        let style = Arc::clone(self.style_of(block));
        let top = block.top + above.map_or(start_top, |above| above.offset);
        let mut request = self.request(index, start..usize::MAX, &style, host);
        request.longest_element = pass.longest_element;
        request.joins_rows = side == Side::Below;
        request.measuring = Self::table_measuring(block, visible.end - top);
        request.limit = Limit {
            start: top,
            end: Some(visible.end),
            asks_host: false,
        };
        let result = request.layout_down(pass.rows(id), above.map(PlacedFragment::metrics), host);
        pass.add_rows(&result);
        if result.fragments.is_empty() {
            self.queue.set(id, 0);
            return false;
        }
        if start == 0 && block.shown_revision.is_none() {
            self.install_block(result, index, host);
            return true;
        }
        self.show(index, result, start_top, side, &style, host);
        true
    }

    /// Lays out the visible part of a block above the anchor from its bottom up, and returns whether
    /// the block got new fragments.
    ///
    /// The view keeps the text at the anchor in place, so the block grows or shrinks at its top. If
    /// its fragments reach its end, the new ones go above them. Otherwise the new ones replace them,
    /// from the last element of the block up.
    ///
    /// The fragments fill the space down to where the block must end for the block below it to stay
    /// in place, with the padding and spacing of the latest style of both. A block keeps its place
    /// from before a new style until the document places the blocks again.
    fn layout_block_above_anchor(
        &mut self,
        index: usize,
        visible: &Range<f64>,
        pass: &mut Pass,
        host: &mut dyn FrameHost<T>,
    ) -> bool {
        let block = &self.blocks[index];
        let needs_layout = block.shown_revision.is_none() || block.shows_estimate(visible);
        let shown = block.fragments.first().filter(|_| block.is_current());
        if block.is_in_view() || !needs_layout || shown.is_some() && pass.is_shared {
            return false;
        }
        let count = block.elements.len();
        let height = block.height();
        let gap_below = self.placed_top(index + 1) - block.top - height;
        let top = self.blocks[index + 1].top - gap_below - height;
        let shown = shown.filter(|_| block.fragments_end() == count);
        let end = shown.map_or(count, |_| block.first_fragment);
        let space = top + shown.map_or(height, |first| first.offset) - visible.start;
        space > 0.0 && self.layout_elements_up(index, end, space, pass, host)
    }

    /// Lays out the elements of a block above one of them, from the bottom up, until they fill a
    /// height in points or reach an element too long for a frame, and returns whether the block got
    /// new fragments.
    ///
    /// Fragments of the latest text that start at that element stay and follow the new ones.
    /// Otherwise the new ones replace them. They start at the estimated place of the first of them.
    fn layout_elements_up(
        &mut self,
        index: usize,
        end: usize,
        space: f64,
        pass: &mut Pass,
        host: &mut dyn FrameHost<T>,
    ) -> bool {
        let block = &self.blocks[index];
        let id = block.id;
        let below = block.fragments.first();
        let below = below.filter(|_| block.is_current() && block.first_fragment == end);
        let side = below.map_or(Side::InPlace, |_| Side::Above);
        let style = Arc::clone(self.style_of(block));
        let mut request = self.request(index, 0..end, &style, host);
        request.longest_element = pass.longest_element;
        request.joins_rows = side == Side::Above;
        request.measuring = Self::table_measuring(block, space);
        request.limit = Limit {
            start: 0.0,
            end: Some(space),
            asks_host: false,
        };
        let result = request.layout_up(pass.rows(id), below.map(PlacedFragment::metrics), host);
        pass.add_rows(&result);
        self.queue.set(id, 0);
        if result.fragments.is_empty() {
            return false;
        }
        let top = self.element_top(index, result.first, host);
        self.show(index, result, top, side, &style, host);
        true
    }

    /// Puts new fragments in place that a frame laid out in the style of the block.
    ///
    /// `top` is where the first of them goes in the block unless it goes below the fragments. The
    /// next job lays out the whole block.
    fn show(
        &mut self,
        index: usize,
        result: BlockLayoutResult<T>,
        top: f64,
        side: Side,
        style: &Arc<DocumentStyle>,
        host: &mut dyn FrameHost<T>,
    ) {
        let count = result.fragments.len();
        self.changed.add(index);
        let mut placed: Vec<PlacedFragment<T>> = Vec::with_capacity(count);
        for fragment in result.fragments {
            let serial = take_serial();
            let fragments = &self.blocks[index].fragments;
            let last = fragments.last().filter(|_| side == Side::Below);
            let offset = placed.last().or(last).map_or(top, |above| {
                above.offset + distance(above.metrics(), &fragment.metrics)
            });
            placed.push(PlacedFragment {
                serial,
                fragment,
                offset,
            });
        }
        if side == Side::InPlace {
            self.clear_fragments(index);
        }
        let block = &mut self.blocks[index];
        let first_new = if side == Side::Below {
            block.fragments.len()
        } else {
            block.first_fragment = result.first;
            0
        };
        block.fragments.splice(first_new..first_new, placed);
        block.stack_fragments(first_new + count);
        block.shown_revision = Some(result.revision);
        block.keep_table(result.table, style, None);
        block.fragments_style = Some(Arc::clone(style));
        block.fragments_width = Some(self.width);
        block.fragments_insets = result.card_insets;
        block.is_partial = true;
        let rest = block.fragments_end();
        let shown = block.first_fragment + first_new;
        self.queue.set(block.id, 0);
        self.include_fragments(index, first_new..first_new + count);
        self.estimate_from(index, rest, host);
        self.show_script(index, shown..shown + count);
        self.first_layout.has_fragments = true;
    }

    /// Adds height to the estimated space nearest above the text at the anchor, so that this text
    /// stays in place, and returns the index of the block that got the height.
    ///
    /// The search goes up from the block at the anchor while the blocks reach into the visible area.
    /// A block without fragments has that space, and so has the estimated end of a block above the
    /// one at the anchor and the estimated top of any of them. Fragments of an earlier width or style
    /// still show text, so they count as laid out.
    ///
    /// The result is `None` if fragments fill the visible area above the anchor, or if the space is
    /// above fragments that another view shows.
    fn grow_estimate(
        &mut self,
        start: usize,
        visible: &Range<f64>,
        height: f64,
        is_shared: bool,
    ) -> Option<usize> {
        for index in (0..=start).rev() {
            let block = self.blocks.get_mut(index)?;
            if block.top + block.height() <= visible.start {
                return None;
            }
            if block.is_in_view() || block.is_marker() {
                continue;
            }
            let has_estimated_end = block.fragments_end() < block.elements.len();
            if block.fragments.is_empty() || index < start && has_estimated_end {
                block.set_estimate(block.estimate() + height);
                return Some(index);
            }
            if block.first_fragment > 0 {
                if is_shared {
                    return None;
                }
                for placed in &mut block.fragments {
                    placed.offset += height;
                }
                return Some(index);
            }
        }
        None
    }

    /// Returns how a frame that waits for some rows of a table finds its columns.
    ///
    /// If the table shows rows of an earlier text, a long one leaves its new rows to the job. The
    /// frame knows only estimated places in the new text, so it could replace the rows that the
    /// reader sees with others. Its result would also be newer than that of a job that already runs,
    /// and a fast stream could keep the rest of the table empty until its end.
    fn table_measuring(block: &Block<T>, height: f64) -> TableMeasuring {
        if block.shown_revision.is_some() && !block.is_current() {
            TableMeasuring::Later
        } else {
            TableMeasuring::Rows { height }
        }
    }
}

fn shift_range(range: &mut Range<f64>, shift: f64) {
    *range = range.start + shift..range.end + shift;
}
