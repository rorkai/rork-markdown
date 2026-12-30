//! The blocks that wait for a layout, and those that a job takes next.

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use rork_markdown_core::RecordKind;

use super::elements::script_of;
use super::request::{BlockRequest, TableMeasuring};
use super::{BlockLayoutResult, DocumentLayout, Host, LayoutElements};

/// The least text in half ems that a job takes when it takes blocks away from the visible area.
///
/// On an iPhone 17 Pro simulator with iOS 27.2, a job of this size takes about 30 ms (2026-12-21). A
/// block that a scroll shows while a job runs waits about that long for the next one.
const SMALLEST_JOB_TEXT: usize = 32_768;

/// The most jobs that lay out the text that waits away from the visible area.
///
/// Such a job takes at least this share of the most text that waited, or all the text that waits
/// there, so that the work to pick and install the blocks of all jobs grows linearly with the
/// document.
const LARGEST_JOB_COUNT: usize = 16;

/// The most blocks in the group at the edge of the text of a job that it sorts by their distance.
///
/// Blocks that a change adds after the first layout have no height until a job lays them out, so a
/// large addition puts them all at one distance.
const LARGEST_SORTED_GROUP: usize = 64;

/// The most groups that a job divides the blocks away from the visible area into.
const GROUP_COUNT: usize = 1_024;

/// The blocks that wait for a layout.
#[derive(Debug, Default)]
pub(super) struct Queue {
    /// The first element that waits in each block, by the id of the block.
    first_elements: BTreeMap<u64, usize>,
    /// The blocks that waited away from the visible area when the current round of jobs began and
    /// that no job has taken since.
    due: HashSet<u64>,
    /// The most text in half ems that waited since the queue was last empty or a generation started.
    most_text: usize,
    /// Whether the last job took only blocks near the visible area while others waited.
    took_near_blocks_alone: bool,
}

impl Queue {
    pub(super) fn is_empty(&self) -> bool {
        self.first_elements.is_empty()
    }

    /// Returns the first element of a block that waits.
    pub(super) fn first(&self, block: u64) -> Option<usize> {
        self.first_elements.get(&block).copied()
    }

    /// Lets a block wait from an element on.
    pub(super) fn set(&mut self, block: u64, element: usize) {
        self.first_elements.insert(block, element);
    }

    /// Lets a block wait from an element on, or from an earlier one that waits already.
    pub(super) fn add(&mut self, block: u64, element: usize) {
        let first = self.first_elements.entry(block).or_insert(element);
        *first = element.min(*first);
    }

    pub(super) fn remove(&mut self, block: u64) {
        self.first_elements.remove(&block);
    }

    pub(super) fn clear(&mut self) {
        self.first_elements.clear();
    }

    /// Forgets the jobs so far.
    ///
    /// The next job then takes the blocks near the visible area alone, and the jobs after it take
    /// their share of the text that waits from then on.
    fn start_again(&mut self) {
        self.due.clear();
        self.most_text = 0;
        self.took_near_blocks_alone = false;
    }

    /// Records that a job took a block.
    fn take(&mut self, block: u64) {
        self.first_elements.remove(&block);
        self.due.remove(&block);
    }
}

/// Blocks to lay out on another thread.
#[derive(Clone, Debug)]
pub struct LayoutJob {
    pub(super) generation: u64,
    pub(super) blocks: Vec<BlockRequest<'static>>,
}

impl LayoutJob {
    /// Returns the generation of the document that made the job, which
    /// [`install`](DocumentLayout::install) takes with the results.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Returns the blocks in the order that the job lays them out in.
    #[must_use]
    pub fn blocks(&self) -> &[BlockRequest<'static>] {
        &self.blocks
    }

    /// Lays out the blocks until the host stops the job.
    ///
    /// The results of a job that stopped early are incomplete. A host stops a job only once the
    /// document has another generation, because it then drops the results.
    #[must_use]
    pub fn run<T>(&self, host: &mut dyn LayoutElements<T>) -> Vec<BlockLayoutResult<T>> {
        let mut results = Vec::with_capacity(self.blocks.len());
        for block in &self.blocks {
            if !host.should_continue() {
                break;
            }
            let mut result = block.layout_down(0, None, host);
            let laid_out = block.elements().get(..result.fragments.len());
            let laid_out = laid_out.unwrap_or_default();
            if let Some(script) = block.sampled_script
                && let Some(element) = laid_out.first()
                && script_of(laid_out) == Some(script)
            {
                let sample = host.sample(script, element, &block.style);
                result.sample = sample.map(|sample| (script, sample));
            }
            results.push(result);
        }
        results
    }
}

/// A block that waits for a layout away from the visible area.
#[derive(Clone, Copy, Debug)]
struct FarBlock {
    /// The distance in points between the block and the nearest area that counts as near.
    distance: f64,
    index: usize,
    first_element: usize,
    /// The text from that element to the end of the block, in half ems.
    text: usize,
}

impl<T> DocumentLayout<T> {
    /// Returns whether any block waits for a layout that the next job gives it.
    ///
    /// A block that [keeps the height of an earlier width](Self::keep_heights_off_screen) gets its job
    /// only after [`update_heights_off_screen`](Self::update_heights_off_screen).
    #[must_use]
    pub fn needs_job(&self) -> bool {
        let mut waiting = self.queue.first_elements.keys();
        waiting.any(|&id| {
            let block = self.index(id).map(|index| &self.blocks[index]);
            block.is_some_and(|block| !block.keeps_earlier_height())
        })
    }

    /// Returns the next blocks that wait for a layout, for another thread to lay them out, or `None`
    /// when none wait.
    ///
    /// The blocks within a screen of the visible area or of the
    /// [area at the end of the scroll view](Self::set_scroll_end_area) count as near. If near
    /// blocks and others wait, the job has only the near ones, unless the last job did so.
    /// Otherwise it also has those of the others that are nearest to the visible area. Blocks that
    /// keep changing or arriving do not hold the others back.
    ///
    /// The blocks go on changing while the job runs. A host runs one of these jobs at a time, hands
    /// its results to [`install`](Self::install) and then takes the next one.
    #[must_use]
    pub fn take_job(&mut self, host: &mut dyn Host) -> Option<LayoutJob> {
        let mut blocks: Vec<_> = self
            .take_next_blocks()
            .into_iter()
            .map(|(index, first)| {
                let end = self.end_of_changed_elements(index, first, host);
                let last = end.unwrap_or(self.blocks[index].elements.len());
                let mut request = self.request(index, first..last, &self.style, host);
                request.keeps_fragments_after = end.is_some();
                request.measuring = TableMeasuring::EveryRow;
                request.for_job()
            })
            .collect();
        self.add_sentences(&mut blocks, &|document, block| {
            document.queue.first(block.id).is_some()
        });
        (!blocks.is_empty()).then_some(LayoutJob {
            generation: self.generation,
            blocks,
        })
    }

    /// Makes the results of the jobs that run now outdated.
    pub(super) fn start_generation(&mut self) {
        self.generation += 1;
        self.queue.start_again();
        self.first_screen.forget_job();
    }

    /// Records that something other than the text of a block changed from an element on, so that the
    /// block waits for a layout unless a view of the app shows it.
    pub(super) fn invalidate(&mut self, index: usize, element: usize) {
        let block = &mut self.blocks[index];
        if let Some(first) = block.invalidate(element) {
            self.queue.add(block.id, first);
        }
    }

    /// Returns the index after the last element that a job needs to lay out again, or `None` if it
    /// needs every element from the first one that waits.
    ///
    /// The fragments after the last change stay only if the block shows the layout from right before
    /// it, with every element in the style and at the width of the job. The columns of a table
    /// depend on every row, so a job lays out all rows of a table from the first one that waits.
    fn end_of_changed_elements(
        &self,
        index: usize,
        first: usize,
        host: &mut dyn Host,
    ) -> Option<usize> {
        let block = &self.blocks[index];
        let changed = block.changed_elements.as_ref()?;
        let width = block.fragments_width;
        let is_kept = changed.revision == block.revision
            && changed.range.start == first
            && block.shown_revision == block.revision.checked_sub(1)
            && block.shows_every_element(&self.style)
            && block.fragments.len() == block.elements.len()
            && width.is_some_and(|width| width.total_cmp(&self.width).is_eq())
            && block.elements.kind() != Some(RecordKind::Table)
            && block.fragments_insets == Self::insets(block, &self.style, self.width, host);
        is_kept.then_some(changed.range.end)
    }

    /// Takes the blocks for the next job out of the queue, and returns their indexes from top to
    /// bottom with the first element to lay out.
    ///
    /// A job that takes blocks away from the visible area takes them until their text reaches
    /// [`SMALLEST_JOB_TEXT`] or a [`LARGEST_JOB_COUNT`]th of the most text that waited, whichever is
    /// more, or all of them if their text fits. Those that waited when the current round of jobs
    /// began come first, until each of them was in a job. A new round then begins with every block
    /// that waits.
    ///
    /// A block counts as near if any part of its box or of the ink overflow around it lies near. If
    /// no view set a visible area, every block does.
    fn take_next_blocks(&mut self) -> Vec<(usize, usize)> {
        let screen = self.visible_height;
        let visible = self.anchor..self.anchor + screen;
        let shown = [Some(visible), self.scroll_end_area.clone()];
        let shown = shown.into_iter().flatten();
        let areas: Vec<Range<f64>> = shown
            .map(|area| area.start - screen..area.end + screen)
            .filter(|area| !area.is_empty())
            .collect();
        let mut taken = Vec::new();
        let (mut due, mut others) = (Vec::new(), Vec::new());
        let (mut waiting_text, mut far_text) = (0, 0);
        for (&id, &first_element) in &self.queue.first_elements {
            let Some(index) = self.index(id) else {
                continue;
            };
            let block = &self.blocks[index];
            if block.keeps_earlier_height() {
                continue;
            }
            let counts = block.elements.counts(first_element..block.elements.len());
            let text = counts.half_ems;
            waiting_text += text;
            let distance = self.distance_to(&areas, index);
            if distance <= 0.0 {
                taken.push((index, first_element));
                continue;
            }
            far_text += text;
            let far = FarBlock {
                distance,
                index,
                first_element,
                text,
            };
            if self.queue.due.contains(&id) {
                due.push(far);
            } else {
                others.push(far);
            }
        }
        self.queue.most_text = self.queue.most_text.max(waiting_text);
        if due.is_empty() {
            std::mem::swap(&mut due, &mut others);
            self.queue.due = due.iter().map(|far| self.blocks[far.index].id).collect();
        }
        let takes_near_blocks_alone =
            !taken.is_empty() && !due.is_empty() && !self.queue.took_near_blocks_alone;
        if !takes_near_blocks_alone {
            let share = self.queue.most_text.div_ceil(LARGEST_JOB_COUNT);
            let least = SMALLEST_JOB_TEXT.max(share);
            let budget = if far_text > least { least } else { usize::MAX };
            let text = take_nearest(&mut due, budget, screen, &mut taken);
            if text < budget {
                take_nearest(&mut others, budget - text, screen, &mut taken);
            }
        }
        for (index, _) in &taken {
            self.queue.take(self.blocks[*index].id);
        }
        self.queue.took_near_blocks_alone = takes_near_blocks_alone;
        if self.queue.is_empty() {
            self.queue.due.clear();
            self.queue.most_text = 0;
        }
        taken.sort_unstable();
        taken
    }

    /// Returns the distance in points between a block with the ink overflow around it and the
    /// nearest of some areas, or 0 without areas.
    fn distance_to(&self, areas: &[Range<f64>], index: usize) -> f64 {
        let block = &self.blocks[index];
        let top = block.top - self.ink_overflow.above;
        let bottom = block.top + block.height() + self.ink_overflow.below;
        let distances = areas
            .iter()
            .map(|area| (area.start - bottom).max(top - area.end).max(0.0));
        distances.reduce(f64::min).unwrap_or(0.0)
    }
}

/// Moves the blocks nearest to the visible area to `taken` until their text reaches `budget`, and
/// returns their text in half ems.
///
/// The blocks form groups by their distance in steps of a screen, or of a [`GROUP_COUNT`]th of the
/// largest distance if that is more. The function takes whole groups, the nearest first, and then
/// the blocks of the next group by their distance, the earlier block first when two are as far, until
/// the text reaches the budget. If that group holds more than [`LARGEST_SORTED_GROUP`] blocks, it
/// takes the whole group instead. Its time thus grows linearly with the number of blocks.
fn take_nearest(
    blocks: &mut Vec<FarBlock>,
    budget: usize,
    screen: f64,
    taken: &mut Vec<(usize, usize)>,
) -> usize {
    if blocks.is_empty() {
        return 0;
    }
    let farthest = blocks
        .iter()
        .fold(0.0, |farthest: f64, far| farthest.max(far.distance));
    #[expect(clippy::cast_precision_loss, reason = "the number of groups is small")]
    let height = screen.max(farthest / GROUP_COUNT as f64).max(1.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a distance is not negative, and the group stays below the number of groups"
    )]
    let group = |far: &FarBlock| GROUP_COUNT.min((far.distance / height) as usize);
    let mut group_texts = vec![0_usize; GROUP_COUNT + 1];
    for far in blocks.iter() {
        group_texts[group(far)] += far.text;
    }
    let mut edge = 0;
    let mut text = 0;
    while edge < GROUP_COUNT && text + group_texts[edge] < budget {
        text += group_texts[edge];
        edge += 1;
    }
    let mut at_edge: Vec<FarBlock> = Vec::new();
    for far in blocks.drain(..) {
        let group = group(&far);
        if group < edge {
            taken.push((far.index, far.first_element));
        } else if group == edge {
            at_edge.push(far);
        }
    }
    let takes_group = at_edge.len() > LARGEST_SORTED_GROUP;
    if !takes_group {
        at_edge.sort_by(|a, b| {
            let distances = a.distance.total_cmp(&b.distance);
            distances.then(a.index.cmp(&b.index))
        });
    }
    for far in at_edge {
        if !takes_group && text >= budget {
            break;
        }
        text += far.text;
        taken.push((far.index, far.first_element));
    }
    text
}
