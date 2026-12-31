//! The layout of a document before its first frame.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use super::block::Block;
use super::queue::LayoutJob;
use super::request::{BlockRequest, Limit, TableMeasuring};
use super::view::CodeView;
use super::{
    BlockLayoutResult, CardInsets, DocumentLayout, DocumentLayoutChange, DocumentStyle, Fragment,
    FrameHost, Host, MeasuredTable, TextElement,
};
use crate::fragment::FragmentLines;
use crate::table::AvailableTableWidth;

/// How much of a document has been laid out and shown.
#[derive(Debug, Default)]
pub(super) struct FirstLayout {
    /// Whether any block has been laid out since the document forgot its blocks.
    pub(super) has_fragments: bool,
    pub(super) has_been_drawn: bool,
    /// Whether the blocks came after the document waited for them.
    ///
    /// Until a view draws such a document, it keeps the estimated heights that match the height it
    /// had while it waited. Its first layout then lays out only the visible elements.
    pub(super) arrived_with_estimates: bool,
    frame: FirstFrame,
}

/// How far the first frame of a document is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FirstFrame {
    /// Nothing was laid out for it, or every block was.
    #[default]
    Waits,
    /// The layout from the top left blocks with estimated heights.
    LacksBlocks,
    /// A view laid out its visible area.
    HasLayout,
}

impl FirstLayout {
    /// Records that the document lost every fragment before a view showed the next ones.
    pub(super) const fn forget_fragments(&mut self) {
        self.has_fragments = false;
        self.frame = FirstFrame::Waits;
    }

    /// Records that a view lays out its visible area, and returns whether it does so for the first
    /// time.
    pub(super) fn start_frame(&mut self) -> bool {
        std::mem::replace(&mut self.frame, FirstFrame::HasLayout) != FirstFrame::HasLayout
    }
}

/// The job that lays out the first screen of a document ahead of the rest.
#[derive(Debug, Default)]
pub(super) struct FirstScreen {
    /// Whether the latest change brought the blocks that the document waited for, and the host did
    /// not take their job yet.
    pub(super) is_due: bool,
    /// The job that a layout of the visible area prepared, until the host takes it.
    job: Option<LayoutJob>,
    /// The generation of the job whose results the document waits for.
    awaited: Option<u64>,
    /// The generation whose first screen no frame has shown yet.
    unseen: Option<u64>,
}

impl FirstScreen {
    /// Drops the job that the host did not take, because its results would be outdated.
    pub(super) fn forget_job(&mut self) {
        self.job = None;
    }
}

/// The blocks that documents laid out before their first frame, for other documents with the same
/// text.
///
/// An app can create two views for one row of a list in the same frame, one that measures the row
/// and one that shows it. The first layouts of a frame share their time, so the first view can leave
/// none for the second. The second one takes the finished blocks from here instead of estimating
/// their heights, so both views have the same height.
///
/// A document finds only blocks that its own layout would give it. A host drops this value in the
/// next frame, so that a view that goes away frees its text as soon as it does without it.
#[derive(Debug)]
pub struct RecentLayouts<T> {
    /// The blocks by their ids, which a document with the same text gives them too.
    blocks: HashMap<u64, Vec<RecentBlock<T>>>,
}

impl<T> Default for RecentLayouts<T> {
    fn default() -> Self {
        Self {
            blocks: HashMap::new(),
        }
    }
}

/// A block whose every element is laid out, with what its layout depended on.
#[derive(Debug)]
struct RecentBlock<T> {
    width: f64,
    style: Arc<DocumentStyle>,
    appearance: u64,
    source_formulas: Arc<Vec<u32>>,
    card_insets: CardInsets,
    available_table_width: Option<AvailableTableWidth>,
    fragments: Vec<Fragment<T>>,
    table: Option<MeasuredTable>,
}

impl<T: Clone> RecentBlock<T> {
    fn share(&self) -> Self {
        Self {
            style: Arc::clone(&self.style),
            source_formulas: Arc::clone(&self.source_formulas),
            card_insets: self.card_insets.clone(),
            fragments: self.fragments.clone(),
            table: self.table.clone(),
            ..*self
        }
    }
}

impl<T: Clone> RecentLayouts<T> {
    /// Creates a value without blocks.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the blocks of another value, which both then share.
    pub fn add(&mut self, other: &Self) {
        for (id, blocks) in &other.blocks {
            let own = self.blocks.entry(*id).or_default();
            own.extend(blocks.iter().map(RecentBlock::share));
        }
    }

    /// Returns the layout of a block whose layout depended on equal values.
    fn find(&self, request: &BlockRequest<'_>, appearance: u64) -> Option<BlockLayoutResult<T>> {
        let elements = request.elements();
        let found = self.blocks.get(&request.block)?.iter().find(|block| {
            block.appearance == appearance
                && block.width.total_cmp(&request.width).is_eq()
                && (Arc::ptr_eq(&block.style, &request.style) || block.style == request.style)
                && block.source_formulas == request.source_formulas
                && block.card_insets == request.card_insets
                && block.available_table_width == request.available_table_width()
                && block.fragments.len() == elements.len()
                && block
                    .fragments
                    .iter()
                    .zip(elements)
                    .all(|(fragment, element)| is_same(&fragment.element, element))
        })?;
        let fragments = found.fragments.iter().zip(elements);
        let fragments = fragments.map(|(fragment, element)| Fragment {
            element: Arc::clone(element),
            ..fragment.clone()
        });
        Some(request.result(
            request.range.start,
            fragments.collect(),
            found.table.clone(),
        ))
    }

    /// Keeps a block that a document laid out.
    fn keep(&mut self, request: &BlockRequest<'_>, appearance: u64, result: &BlockLayoutResult<T>) {
        let blocks = self.blocks.entry(request.block).or_default();
        blocks.push(RecentBlock {
            width: request.width,
            style: Arc::clone(&request.style),
            appearance,
            source_formulas: Arc::clone(&request.source_formulas),
            card_insets: request.card_insets.clone(),
            available_table_width: request.available_table_width(),
            fragments: result.fragments.clone(),
            table: result.table.clone(),
        });
    }
}

fn is_same(first: &Arc<TextElement>, second: &Arc<TextElement>) -> bool {
    Arc::ptr_eq(first, second) || first == second
}

impl<T: FragmentLines> DocumentLayout<T> {
    /// Returns whether the document has blocks that a view should lay out before it first draws
    /// them.
    ///
    /// That is so until a view first [lays out its visible area](Self::layout_visible), while
    /// nothing is laid out or [`layout_from_top`](Self::layout_from_top) left blocks with estimated
    /// heights.
    #[must_use]
    pub fn needs_first_layout(&self) -> bool {
        !self.blocks.is_empty()
            && match self.first_layout.frame {
                FirstFrame::Waits => !self.first_layout.has_fragments,
                FirstFrame::LacksBlocks => true,
                FirstFrame::HasLayout => false,
            }
    }

    /// Lays out blocks from the top before a view first shows the document, while the host lets it
    /// [continue](super::LayoutElements::should_continue).
    ///
    /// A view whose height is that of the document calls this before it reports its size, so a
    /// document that needs little time has its exact height in the first frame. If the host stops
    /// first, the rest keeps its estimated height, and the first draw still lays out the visible area
    /// with [`layout_visible`](Self::layout_visible). A block that the host stops inside keeps its
    /// estimated height too, so that the first draw can lay out the part of it that is visible.
    /// Blocks in `recent` take no time.
    ///
    /// After the first layout this does nothing. Neither does it for blocks that came after
    /// [`wait_for_blocks`](Self::wait_for_blocks), whose estimated heights add up to the height that
    /// the document kept while it waited for them.
    pub fn layout_from_top(
        &mut self,
        mut recent: Option<&mut RecentLayouts<T>>,
        host: &mut dyn FrameHost<T>,
    ) -> DocumentLayoutChange
    where
        T: Clone,
    {
        if !self.needs_first_layout() || self.first_layout.arrived_with_estimates {
            return self.take_change();
        }
        let anchor = self.locate_anchor(None);
        for index in 0..self.blocks.len() {
            let block = &self.blocks[index];
            if block.is_in_view()
                || block.shown_revision.is_some()
                || self.queue.first(block.id).is_none()
            {
                continue;
            }
            let request = self.request(index, 0..usize::MAX, &self.style, host);
            let Some(result) = Self::first_layout(&request, recent.as_deref_mut(), host) else {
                break;
            };
            self.queue.remove(result.block);
            self.install_block(result, index, host);
        }
        let lacks_blocks = self.blocks.iter().any(|block| {
            !block.is_in_view() && (block.shown_revision.is_none() || block.is_partial)
        });
        self.first_layout.frame = if lacks_blocks {
            FirstFrame::LacksBlocks
        } else {
            FirstFrame::Waits
        };
        self.learn_shown_scripts(f64::NEG_INFINITY, host);
        self.restack(0);
        self.report(anchor, host);
        self.take_change()
    }

    /// Lays out a whole block for the first frame, or takes it from another document.
    ///
    /// The result is `None` if the host stops before the last element, or if an element is too long
    /// for a frame. The columns of a table can depend on its earlier rows, so a table that this
    /// document measured before is not shared.
    fn first_layout(
        request: &BlockRequest<'_>,
        recent: Option<&mut RecentLayouts<T>>,
        host: &mut dyn FrameHost<T>,
    ) -> Option<BlockLayoutResult<T>>
    where
        T: Clone,
    {
        let recent = recent.filter(|_| !request.has_measured_table());
        let mut recent = recent.map(|recent| (recent, host.appearance(request)));
        if let Some((recent, appearance)) = &recent
            && let Some(result) = recent.find(request, *appearance)
        {
            return Some(result);
        }
        if !host.should_continue() {
            return None;
        }
        let result = request.layout_down(0, None, host);
        if !result.is_complete {
            return None;
        }
        if let Some((recent, appearance)) = &mut recent {
            recent.keep(request, *appearance, &result);
        }
        Some(result)
    }

    /// Returns whether the next [`layout_visible`](Self::layout_visible) goes on from the top after
    /// the visible area, for as long as the host lets it.
    #[must_use]
    pub fn goes_on_from_top(&self) -> bool {
        self.first_layout.frame != FirstFrame::HasLayout
            && !self.first_layout.arrived_with_estimates
    }

    /// Adds the blocks that show their latest text with all of its lines to `recent`, for other
    /// documents with the same text.
    ///
    /// A host does so with a document that it laid out ahead, once no block
    /// [waits](Self::has_waiting_blocks) any more.
    pub fn share_blocks(&self, recent: &mut RecentLayouts<T>, host: &mut dyn FrameHost<T>)
    where
        T: Clone,
    {
        for (index, block) in self.blocks.iter().enumerate() {
            if block.is_in_view() || !block.is_laid_out(&self.style) || block.lacks_lines() {
                continue;
            }
            let request = self.request(index, 0..usize::MAX, &self.style, host);
            let appearance = host.appearance(&request);
            let fragments = block.fragments.iter().map(|placed| placed.fragment.clone());
            let result = request.result(0, fragments.collect(), block.table.clone());
            recent.keep(&request, appearance, &result);
        }
    }

    /// Returns whether a job lays out the first screen of the document.
    ///
    /// The blocks still have estimated heights and places, so a view draws nothing of them until the
    /// job ends.
    #[must_use]
    pub fn waits_for_first_screen(&self) -> bool {
        self.first_screen.awaited == Some(self.generation)
    }

    /// Returns whether no frame has shown the first screen that a job laid out or lays out now.
    pub(super) fn awaits_first_frame(&self) -> bool {
        self.first_screen.unseen == Some(self.generation)
    }

    /// Takes the job that lays out the first screen of the document ahead of the rest.
    ///
    /// Blocks that the document [waited for](Self::wait_for_blocks) arrive with this job, because
    /// laying out a screen of text and drawing it would take more than a frame together with their
    /// arrival. A host asks for it right after [`apply`](Self::apply) and
    /// [`layout_visible`](Self::layout_visible), runs it at once and hands the results to
    /// [`install_first_screen`](Self::install_first_screen).
    #[must_use]
    pub fn take_first_screen_job(&mut self, host: &mut dyn Host) -> Option<LayoutJob> {
        if std::mem::take(&mut self.first_screen.is_due) {
            let visible = self.anchor..self.anchor + self.visible_height;
            if self.prepare_first_screen_job(&visible, host) {
                self.first_screen.unseen = Some(self.generation);
            }
        }
        self.first_screen.job.take()
    }

    /// Puts the results of the job for the first screen in place.
    ///
    /// A host does so at the start of a frame, and calls
    /// [`did_show_first_screen`](Self::did_show_first_screen) at the start of the next one.
    pub fn install_first_screen(
        &mut self,
        results: Vec<BlockLayoutResult<T>>,
        generation: u64,
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        if self.first_screen.awaited == Some(generation) {
            self.first_screen.awaited = None;
        }
        self.install(results, generation, host)
    }

    /// Records that a frame has shown the first screen of a generation.
    ///
    /// Until then, [`layout_visible`](Self::layout_visible) prepares another such job, because a
    /// scroll view can move to blocks with estimated heights in the frame that shows the results.
    pub fn did_show_first_screen(&mut self, generation: u64) {
        let screen = &mut self.first_screen;
        if screen.awaited != Some(generation) && screen.unseen == Some(generation) {
            screen.unseen = None;
        }
    }

    /// Returns whether the height of the document can still change without a new change of the text.
    ///
    /// That is so while the document waits for its blocks, for an edit or for the results of a job,
    /// and while a view of the app did not report its height at the width that it has. A host adds
    /// what it waits for itself, such as a view that it builds. Text whose lines the document
    /// [discarded](Self::discard_lines) keeps its height, so it does not count.
    pub fn is_height_estimated(&self, host: &mut dyn Host) -> bool {
        self.is_text_height_estimated()
            || (0..self.blocks.len()).any(|index| {
                let view = self.blocks[index].view.as_ref();
                view.filter(|view| view.is_hosted()).is_some_and(|view| {
                    let width = self.card_column_width(index, host);
                    view.height_at(width).is_none()
                })
            })
    }

    /// Returns whether [`is_height_estimated`](Self::is_height_estimated) for another reason than a
    /// view of the app, which only a host can measure.
    #[must_use]
    pub fn is_text_height_estimated(&self) -> bool {
        self.text.awaited.is_some()
            || self.text.awaited_change.is_some()
            || self.waits_for_first_screen()
            || self.blocks.iter().any(|block| {
                let is_hosted = block.view.as_ref().is_some_and(CodeView::is_hosted);
                !block.is_in_view() && !block.is_laid_out(&self.style)
                    || !is_hosted && block.estimate() > 0.0
            })
    }

    /// Returns whether a block still has an estimated height, or one of an earlier width or style.
    ///
    /// The document then takes another height without new text. A layout job for new text does not
    /// count. Neither does a view of the app without a measurement, because one far from the visible
    /// area waits until the reader scrolls there.
    #[must_use]
    pub fn awaits_heights_for_width(&self) -> bool {
        self.keeps_heights_off_screen()
            || self.text.awaited.is_some()
            || self.blocks.iter().any(|block| self.awaits_height(block))
    }

    fn awaits_height(&self, block: &Block<T>) -> bool {
        if block.view.as_ref().is_some_and(CodeView::is_hosted) {
            return false;
        }
        let table = block.table.as_ref();
        block.estimate() > 0.0
            || block.first_fragment > 0
            || table.is_some_and(|table| table.measures.is_estimate())
            || self.has_earlier_layout(block)
    }

    /// Prepares a job that lays out the blocks from a screen above the visible area to a screen
    /// below it, and those around the area at the end of the scroll view, and returns whether any
    /// block needs it.
    ///
    /// Each area reaches a screen beyond what the view shows on each side, because exact heights move
    /// the text. A view that keeps showing the end of the document shows more of the text above when
    /// they are smaller than the estimates.
    ///
    /// A block goes into the job only if its first element reaches into an area, because the job lays
    /// out each block from its first element and stops at the end of the area. A block that an area
    /// meets deeper inside keeps its estimated height, and a frame lays out its visible elements once
    /// the job ends. A block that another job lays out already goes into this one too, because that
    /// job can take much longer. If that job has an earlier text of the block, its result no longer
    /// counts, because the queue does not hold the changes between the two.
    pub(super) fn prepare_first_screen_job(
        &mut self,
        visible: &Range<f64>,
        host: &mut dyn Host,
    ) -> bool {
        let mut blocks = Vec::new();
        let mut next = 0;
        for area in self.first_screen_areas(visible) {
            let mut index = next.max(self.first_block_below(area.start));
            while index < self.blocks.len() && self.blocks[index].top < area.end {
                if self.is_in_first_screen(index, &area, host) {
                    let height = area.end - self.blocks[index].top;
                    let mut request = self.request(index, 0..usize::MAX, &self.style, host);
                    request.measuring = TableMeasuring::Rows { height };
                    request.limit = Limit {
                        end: Some(height),
                        ..Limit::HOST
                    };
                    blocks.push(request.for_job());
                }
                index += 1;
            }
            next = index;
        }
        if blocks.is_empty() {
            return false;
        }
        self.requeue_untaken_blocks();
        for request in &blocks {
            self.queue.remove(request.block);
            if let Some(index) = self.index(request.block) {
                let block = &mut self.blocks[index];
                block.first_shown_revision = block.revision;
            }
        }
        self.add_sentences(&mut blocks, &|_, _| true);
        self.first_screen.awaited = Some(self.generation);
        self.first_screen.job = Some(LayoutJob {
            generation: self.generation,
            blocks,
        });
        true
    }

    /// Lets the blocks of a job for an earlier first screen that the host did not take wait for the
    /// next jobs.
    fn requeue_untaken_blocks(&mut self) {
        let untaken = self.first_screen.job.take();
        for request in untaken.into_iter().flat_map(|job| job.blocks) {
            let block = self.index(request.block).map(|index| &self.blocks[index]);
            if block.is_some_and(|block| !block.is_in_view() && block.shown_revision.is_none()) {
                self.queue.add(request.block, 0);
            }
        }
    }

    /// Returns the visible area and that at the end of the scroll view with a screen above and below
    /// each, from top to bottom and as one where they meet.
    fn first_screen_areas(&self, visible: &Range<f64>) -> Vec<Range<f64>> {
        let shown = [Some(visible.clone()), self.scroll_end_area.clone()];
        let mut shown: Vec<_> = shown
            .into_iter()
            .flatten()
            .filter(|area| !area.is_empty())
            .collect();
        shown.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut areas: Vec<Range<f64>> = Vec::new();
        for area in shown {
            let screen = area.end - area.start;
            let (start, end) = (area.start - screen, area.end + screen);
            if let Some(last) = areas.last_mut().filter(|last| start <= last.end) {
                last.end = last.end.max(end);
            } else {
                areas.push(start..end);
            }
        }
        areas
    }

    /// Returns whether a block without fragments has its first element in an area.
    fn is_in_first_screen(&mut self, index: usize, area: &Range<f64>, host: &mut dyn Host) -> bool {
        let block = &self.blocks[index];
        let waits_from = self.queue.first(block.id).unwrap_or(0);
        if block.is_in_view() || block.shown_revision.is_some() || waits_from != 0 {
            return false;
        }
        let top = block.top;
        top >= area.start
            || block.elements.len() < 2
            || top + self.element_top(index, 1, host) > area.start
    }
}
