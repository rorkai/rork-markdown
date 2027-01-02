//! The changes of the text, which replace, add and remove blocks.

use std::sync::Arc;

use rork_markdown_core::TextCounts;

use super::block::{Block, ChangedElements};
use super::elements::{CodeExcerpt, Elements};
use super::samples::Samples;
use super::{AwaitedChange, DocumentLayout, DocumentLayoutChange, Host, InkOverflow, TextElement};
use crate::content::{
    ChangedPart, DocumentContent, DocumentContentChange, PART_BLOCK_BITS, PLAIN_TEXT_PART,
    PartChange,
};
use crate::fragment::FragmentLines;

/// A change of the text with the elements that it gave the parts of the document.
///
/// It no longer needs the [`DocumentContent`] that changed, so it can move from the thread that
/// parsed the text to the one that shows it. Several documents can
/// [apply](DocumentLayout::apply_update) the same one.
#[derive(Clone, Debug, Default)]
pub struct DocumentUpdate {
    /// The changed parts, each with the number of its elements in `elements`.
    parts: Vec<(ChangedPart, usize)>,
    elements: Vec<Arc<TextElement>>,
    removed: Vec<u64>,
}

impl DocumentUpdate {
    /// Takes the elements of a change, which `content` holds right after the change.
    #[must_use]
    pub fn new(content: &DocumentContent, change: &DocumentContentChange) -> Self {
        let mut update = Self {
            removed: change.removed.clone(),
            ..Self::default()
        };
        for part in PartUpdate::of_change(content, change) {
            update.parts.push((part.part, part.elements.len()));
            update.elements.extend_from_slice(part.elements);
        }
        update
    }

    fn parts(&self) -> Vec<PartUpdate<'_>> {
        let mut rest = self.elements.as_slice();
        let parts = self.parts.iter().map(|&(part, count)| {
            let (elements, others) = rest.split_at(count);
            rest = others;
            PartUpdate { part, elements }
        });
        parts.collect()
    }
}

/// A changed part with its elements from the first one that changed to the last one that did.
#[derive(Clone, Copy, Debug)]
pub(super) struct PartUpdate<'a> {
    pub(super) part: ChangedPart,
    pub(super) elements: &'a [Arc<TextElement>],
}

impl<'a> PartUpdate<'a> {
    fn of_change(content: &'a DocumentContent, change: &DocumentContentChange) -> Vec<Self> {
        let parts = change.parts.iter();
        parts
            .filter_map(|&part| {
                let (_, elements) = content.part(part.index)?;
                let elements = elements.elements();
                let first = match part.change {
                    PartChange::Elements { from, .. } => from,
                    PartChange::New | PartChange::Replaced => 0,
                };
                let end = elements.len().checked_sub(part.same_element_count)?;
                let elements = elements.get(first..end)?;
                Some(Self { part, elements })
            })
            .collect()
    }
}

impl<T: FragmentLines> DocumentLayout<T> {
    /// Applies a change of the text, which `content` holds right after the change.
    ///
    /// Set `starts_over` to `true` if the change replaces the whole text and names every part as
    /// new. The document then drops the blocks that it has. `is_complete` tells whether the text is
    /// final now.
    ///
    /// The first blocks after [`wait_for_blocks`](Self::wait_for_blocks) need a job for the visible
    /// area, which [`take_first_screen_job`](Self::take_first_screen_job) gives.
    pub fn apply(
        &mut self,
        content: &DocumentContent,
        change: &DocumentContentChange,
        starts_over: bool,
        is_complete: bool,
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        let updates = PartUpdate::of_change(content, change);
        self.apply_parts(&updates, &change.removed, starts_over, is_complete, host)
    }

    /// Applies a change of the text that no longer needs its content, as [`apply`](Self::apply)
    /// does.
    pub fn apply_update(
        &mut self,
        update: &DocumentUpdate,
        starts_over: bool,
        is_complete: bool,
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        let parts = update.parts();
        self.apply_parts(&parts, &update.removed, starts_over, is_complete, host)
    }

    fn apply_parts(
        &mut self,
        updates: &[PartUpdate<'_>],
        removed: &[u64],
        starts_over: bool,
        is_complete: bool,
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        self.shows_images_in_cells |= host.shows_images_in_cells();
        let awaited = self.text.awaited.take();
        let awaited_height = awaited.map(|text| self.awaited_height(&text, self.width));
        let is_edit = self.text.awaited_change.take() == Some(AwaitedChange::Edit);
        let completes = is_complete && !self.text.is_complete;
        self.text.is_complete = is_complete;
        if self.text.has_started && (completes || (!starts_over && !is_edit)) {
            self.text.update_count += 1;
        }
        self.text.has_started |= !updates.is_empty();
        let anchor = self.locate_anchor(None);
        let last_block = self
            .block_count
            .checked_sub(1)
            .map(|last| self.blocks[last].id);
        let earlier_height = self.height;
        if starts_over {
            self.forget_blocks();
            self.start_generation();
        }
        let mut first_moved = self.remove_parts(removed);
        first_moved = first_moved.min(self.insert_parts(updates, host));
        first_moved = first_moved.min(self.update_parts(updates, is_edit, host));
        let ids = updates.iter().map(|update| update.part.id);
        let changed: Vec<u64> = ids.filter(|id| id & PLAIN_TEXT_PART == 0).collect();
        let all = starts_over || completes;
        first_moved = first_moved.min(self.update_views(&changed, last_block, all, host));
        self.restack(first_moved);
        if self.height < earlier_height && !starts_over {
            self.estimate_new_parts(updates, host);
        }
        if let Some(height) = awaited_height {
            self.keep_height(height);
            self.first_layout.arrived_with_estimates = !self.blocks.is_empty();
        }
        self.report(anchor, host);
        self.first_screen.is_due =
            awaited_height.is_some() && self.first_layout.arrived_with_estimates;
        self.take_change()
    }

    /// Drops every block, and keeps a height estimated from the new text until its blocks arrive.
    ///
    /// A host calls it when it starts to parse a long document on another thread. The next
    /// [`apply`](Self::apply) scales the estimated heights of the blocks so that the document keeps
    /// its height, and the content around it stays where it is. The document takes another height
    /// if the text has no blocks, or if their padding and spacing alone need all of the height or
    /// more.
    pub fn wait_for_blocks(
        &mut self,
        text: TextCounts,
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        let anchor = self.locate_anchor(None);
        self.forget_blocks();
        self.start_generation();
        self.text.awaited = Some(text);
        self.text.awaited_change = None;
        self.restack(0);
        self.report(anchor, host);
        self.take_change()
    }

    /// Announces that the next change comes from checked or unchecked task boxes and not from more
    /// text at the end.
    pub const fn wait_for_edit(&mut self) {
        self.text.awaited_change = Some(AwaitedChange::Edit);
    }

    /// Announces that the next change comes from text at the end, which another thread reads
    /// together with all of the text before it.
    ///
    /// The blocks stay until then, and the height counts as an estimate.
    pub const fn wait_for_growth(&mut self) {
        self.text.awaited_change = Some(AwaitedChange::Growth);
    }

    /// Gives new parts of the document estimated heights, after a change made it shorter.
    ///
    /// A new part otherwise has no height until it is laid out. A part that takes the place of text
    /// on the screen, as a table does once the line below its header row arrives, would then leave a
    /// gap for a frame. With an estimate, the frame that shows the change lays the part out.
    fn estimate_new_parts(&mut self, updates: &[PartUpdate<'_>], host: &mut dyn Host) {
        let mut first = None;
        for update in updates {
            let index = update.part.index;
            if matches!(update.part.change, PartChange::Elements { .. }) {
                continue;
            }
            let Some(block) = self.blocks.get(index) else {
                continue;
            };
            first = first.or(Some(index));
            if block.fragments.is_empty() && !block.is_in_view() {
                self.estimate_whole_block(index, host);
            }
        }
        if let Some(first) = first {
            self.restack(first);
        }
    }

    /// Scales the estimated heights of the blocks so that the height of the document becomes
    /// `target`.
    ///
    /// The heights of fragments, the padding and the spacing stay as they are, so a target that they
    /// alone reach leaves every estimate alone. Markers beside a card take no room of their own.
    ///
    /// Every estimate becomes a whole number above zero. What rounding takes from one block goes to
    /// the next, so that the error does not grow with the number of blocks.
    fn keep_height(&mut self, target: f64) {
        let blocks = self.blocks.iter().filter(|block| !block.is_marker());
        let estimated = blocks.fold(0.0, |sum, block| sum + block.estimate());
        let fixed = self.height - estimated;
        if estimated <= 0.0 || target <= fixed {
            return;
        }
        let scale = (target - fixed) / estimated;
        let mut rest = 0.0;
        for block in &mut self.blocks {
            if block.estimate() <= 0.0 {
                continue;
            }
            let scaled = block.estimate() * scale;
            if block.is_marker() {
                block.set_estimate(scaled.round().max(1.0));
                continue;
            }
            rest += scaled;
            let estimate = rest.round().max(1.0);
            rest -= estimate;
            block.set_estimate(estimate);
        }
        self.restack(0);
    }

    /// Removes parts, and returns the first index that moved.
    ///
    /// The part above the first of them counts as changed too, because its lists can lose items.
    fn remove_parts(&mut self, ids: &[u64]) -> usize {
        let indexes = ids.iter().filter_map(|&id| self.index(id));
        let Some(first) = indexes.min() else {
            return self.blocks.len();
        };
        self.changed.add(first.saturating_sub(1));
        for id in ids {
            self.indexes.remove(id);
            self.queue.remove(*id);
        }
        let earlier = self.blocks.split_off(first);
        for block in earlier {
            if self.indexes.contains_key(&block.id) {
                self.blocks.push(block);
            } else {
                self.block_count -= usize::from(!block.is_plain_text());
                self.events.extend(block.view_removal());
                self.dropped.blocks.push(block);
            }
        }
        self.index_from(first);
        first
    }

    /// Inserts the new parts of a change, and returns the first index that moved.
    ///
    /// A new part can go on with the text of a changed part above it in the same block, when a card
    /// split that part.
    fn insert_parts(&mut self, updates: &[PartUpdate<'_>], host: &mut dyn Host) -> usize {
        let mut parts = updates.iter().map(|update| update.part);
        let first_new = parts.find(|part| part.change == PartChange::New);
        let count = self.blocks.len();
        let first_moved = first_new.map_or(count, |part| part.index.min(count));
        let mut below = self.blocks.split_off(first_moved).into_iter();
        if self.blocks.is_empty() {
            self.blocks.reserve_exact(updates.len());
        }
        let mut above: Option<(u64, usize)> = None;
        for update in updates {
            let part = update.part;
            above = above
                .filter(|(id, index)| index + 1 == part.index && are_in_same_block(*id, part.id))
                .map(|(id, _)| (id, part.index));
            match part.change {
                PartChange::New => {
                    let elements = Elements::new(update.elements);
                    let mut block = Block::new(part.id, self.next_version, elements);
                    self.next_version += 1;
                    block.part_above = above.map(|(id, _)| id);
                    self.queue.set(part.id, 0);
                    self.block_count += usize::from(!block.is_plain_text());
                    let kept_count = part.index.saturating_sub(self.blocks.len());
                    self.blocks.extend(below.by_ref().take(kept_count));
                    let index = self.blocks.len();
                    self.blocks.push(block);
                    if !self.first_layout.has_fragments {
                        self.estimate_whole_block(index, host);
                    }
                }
                PartChange::Replaced => above = None,
                PartChange::Elements { .. } => above = Some((part.id, part.index)),
            }
        }
        self.blocks.extend(below);
        self.index_from(first_moved);
        if first_new.is_some() {
            self.changed.add(first_moved);
        }
        first_moved
    }

    /// Replaces the changed elements of the parts that the document already had, and returns the
    /// first index whose place can have changed.
    ///
    /// A part that turns from text into the markers beside a card, or into a card, loses its
    /// fragments. Its earlier text would otherwise still show beside the new card for a frame.
    ///
    /// A view of the app keeps the start of its code, because a stream changes code only at its end.
    /// After an edit of the code, the block gets a new view. A block in a list item whose box was
    /// checked has the same code as before, so it keeps its view.
    fn update_parts(
        &mut self,
        updates: &[PartUpdate<'_>],
        is_edit: bool,
        host: &mut dyn Host,
    ) -> usize {
        let mut first_moved = self.blocks.len();
        let mut shorter_parts = Vec::new();
        for update in updates {
            let index = update.part.index;
            if index >= self.blocks.len() {
                continue;
            }
            let block = &self.blocks[index];
            let framed_ink = self.frames_ink(block);
            let edited_code = (is_edit && block.view.is_some())
                .then(|| CodeExcerpt::of_every_line(&block.elements));
            match update.part.change {
                PartChange::New => {
                    let above = self.blocks[index].part_above;
                    shorter_parts.extend(above.and_then(|above| self.index(above)));
                    continue;
                }
                PartChange::Replaced => {
                    self.drop_fragments(index, host);
                    first_moved = first_moved.min(index);
                    shorter_parts.push(index);
                    self.update_part(update, 0, 0, host);
                }
                PartChange::Elements { from, record } => {
                    self.update_part(update, from, record, host);
                }
            }
            if edited_code.is_some_and(|code| !code.matches(&self.blocks[index].elements)) {
                self.blocks[index].is_closed = false;
                if self.remove_view(index, host) {
                    first_moved = first_moved.min(index);
                }
            }
            if self.frames_ink(&self.blocks[index]) != framed_ink {
                first_moved = first_moved.min(index);
            }
        }
        for index in shorter_parts {
            let block = &mut self.blocks[index];
            if block.shown_revision.is_none() {
                block.first_shown_revision = block.revision;
            }
        }
        first_moved
    }

    fn update_part(
        &mut self,
        update: &PartUpdate<'_>,
        first: usize,
        record: usize,
        host: &mut dyn Host,
    ) {
        let index = update.part.index;
        self.changed.add(index);
        let same_count = update.part.same_element_count;
        let block = &mut self.blocks[index];
        let highlighted = Self::highlighted_code(block, record);
        let closed_code = Self::closed_code(block);
        block.replace_elements(first, update.elements, same_count);
        block.revision += 1;
        block.changed_elements = (same_count > 0).then(|| ChangedElements {
            earlier_revision: block.revision - 1,
            revision: block.revision,
            range: first..first + update.elements.len(),
        });
        if !block.is_in_view() {
            self.queue.add(block.id, first);
        }
        self.drop_outdated_colors(index, highlighted.as_ref());
        let block = &self.blocks[index];
        let shows_same_code = closed_code.is_some_and(|code| code.matches(&block.elements));
        if (block.view.is_some() || block.is_closed) && !shows_same_code {
            self.view_code_changed(index, record, host);
        }
    }

    /// Forgets every block, so that the next blocks have estimated heights, as those of a new
    /// document do.
    ///
    /// The document stays marked as drawn, so a measurement at another width still leaves it alone.
    fn forget_blocks(&mut self) {
        self.reset_count += 1;
        self.last_reset_removed_anchor =
            !self.blocks.is_empty() && self.anchor >= 0.0 && self.anchor < self.height;
        self.pixel_origin = 0.0;
        let views = self.blocks.iter().filter_map(Block::view_removal);
        self.events.extend(views);
        self.dropped.blocks.append(&mut self.blocks);
        self.ink_overflow = InkOverflow::default();
        self.source_formulas = Arc::default();
        self.indexes.clear();
        self.queue.clear();
        self.samples = Samples::default();
        self.block_count = 0;
        self.first_layout.forget_fragments();
        self.first_layout.arrived_with_estimates = false;
    }

    /// Records the indexes of the blocks from one on.
    fn index_from(&mut self, first: usize) {
        for (index, block) in self.blocks.iter().enumerate().skip(first) {
            self.indexes.insert(block.id, index);
        }
    }
}

/// Returns whether two parts belong to the same block.
pub(super) fn are_in_same_block(first: u64, second: u64) -> bool {
    (first | second) & PLAIN_TEXT_PART == 0 && (first ^ second) & ((1 << PART_BLOCK_BITS) - 1) == 0
}
