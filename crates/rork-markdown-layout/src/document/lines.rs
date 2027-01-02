//! The lines of the text, which a document can let go of while no view shows it.

use std::ops::Range;
use std::sync::Arc;

use super::anchor::AnchorPlace;
use super::block::Block;
use super::request::LARGEST_SAMPLED_SCREEN;
use super::{
    BlockLayoutResult, DocumentLayout, Fragment, FragmentId, FrameHost, LARGEST_FRAME_ELEMENT,
    take_serial,
};
use crate::fragment::FragmentLines;

impl<T: FragmentLines> DocumentLayout<T> {
    /// Lets go of the lines of the text to free their memory while no view shows the document.
    ///
    /// The document keeps its height, every place in it and the line that the reader reads on from.
    /// [`take_dropped`](Self::take_dropped) gives the lines to the host. Some of them stay.
    ///
    /// - Those of an element with more than 2,048 UTF-16 code units, which would take a frame too
    ///   long to lay out again.
    /// - Those of a table with so many columns that a frame has no time for a screen of its rows.
    /// - Those of a block that holds a part of the [selection](Self::set_selection).
    /// - Those of a block that waits for another layout.
    ///
    /// The document also lets go of the lines that later jobs bring. This ends with the next
    /// [`layout_visible`](Self::layout_visible), which brings back the lines that the view shows
    /// before it draws, and with [`restore_lines`](Self::restore_lines). Jobs then lay out the rest.
    pub fn discard_lines(&mut self) {
        self.discards_lines = true;
        self.discard_lines_of(0..self.blocks.len());
    }

    /// Lets go of the lines of the blocks at some indexes, unless they stay.
    pub(super) fn discard_lines_of(&mut self, indexes: impl IntoIterator<Item = usize>) {
        self.keep_text_at_anchor();
        for index in indexes {
            let block = &self.blocks[index];
            if !block.is_laid_out(&self.style) {
                continue;
            }
            self.queue.remove(block.id);
            if self.is_selected(block) || !block.fits_in_frame() {
                continue;
            }
            let block = &mut self.blocks[index];
            for placed in &mut block.fragments {
                let fragment = &mut placed.fragment;
                if fragment.element.text.len() > LARGEST_FRAME_ELEMENT {
                    continue;
                }
                if let Some(value) = fragment.value.take() {
                    block.lacking_count += 1;
                    self.dropped.fragments.push(Fragment {
                        element: Arc::clone(&fragment.element),
                        metrics: fragment.metrics.clone(),
                        value: Some(value),
                    });
                }
            }
        }
    }

    /// Lets the text whose lines the document [discarded](Self::discard_lines) wait for a job, before
    /// a view shows it again.
    ///
    /// The heights stay exact meanwhile, so the document does not count as
    /// [estimated](Self::is_height_estimated).
    pub fn restore_lines(&mut self) {
        self.discards_lines = false;
        for index in 0..self.blocks.len() {
            self.await_lines(index);
        }
    }

    /// Lets a block wait for a job if it lacks lines.
    pub(super) fn await_lines(&mut self, index: usize) {
        let block = &self.blocks[index];
        if block.lacks_lines() {
            self.queue.add(block.id, 0);
        }
    }

    /// Returns whether a view that draws some heights of the document would miss lines there.
    pub(super) fn lacks_lines_in(&self, heights: Range<f64>) -> bool {
        let mut shown = self.fragments_drawing_in(heights);
        shown.any(|place| place.fragment.value.is_none())
    }

    /// Lays out the text again whose lines a view misses in the visible area, and returns whether
    /// there was any.
    ///
    /// The text has the look that it had, so it keeps its size. Only an image can have another size
    /// by now. The blocks then move, which can bring more text without lines into the area. The area
    /// itself moves with `anchor`, the place of the anchor before the frame, if it follows that.
    pub(super) fn restore_visible_lines(
        &mut self,
        visible: &Range<f64>,
        anchor: Option<AnchorPlace>,
        host: &mut dyn FrameHost<T>,
    ) -> bool {
        let mut has_restored = false;
        loop {
            let shift = anchor.map_or(0.0, |place| self.anchor_shift(&place, host));
            let shown = self.fragments_drawing_in(visible.start + shift..visible.end + shift);
            let lacking = shown.filter(|place| place.fragment.value.is_none());
            let lacking: Vec<FragmentId> = lacking.map(|place| place.id).collect();
            let mut first_moved = None;
            for block in lacking.chunk_by(|above, below| above.block == below.block) {
                let Some(index) = self.index(block[0].block) else {
                    continue;
                };
                for &id in block {
                    if let Some(laid_out) = self.lay_out_as_shown(id, host) {
                        has_restored = true;
                        if self.set_lines(index, id.element, laid_out) {
                            first_moved = first_moved.or(Some(index));
                        }
                    }
                }
                self.forget_restored(index);
            }
            let Some(first) = first_moved else {
                return has_restored;
            };
            self.restack(first);
        }
    }

    /// Gives a block the lines that it lacks from a layout of the text that it shows.
    pub(super) fn install_lines(&mut self, result: BlockLayoutResult<T>, index: usize) {
        for (element, fragment) in (result.first..).zip(result.fragments) {
            let shown = self.blocks[index].fragment(element);
            if shown.is_some_and(|placed| placed.fragment.value.is_none()) {
                self.set_lines(index, element, fragment);
            } else {
                self.dropped.fragments.push(fragment);
            }
        }
        self.forget_restored(index);
    }

    /// Replaces a fragment without lines, and returns whether the size changed.
    ///
    /// The fragments below it in the block follow a new size. The blocks below it stay.
    fn set_lines(&mut self, index: usize, element: usize, fragment: Fragment<T>) -> bool {
        let block = &mut self.blocks[index];
        let position = element - block.first_fragment;
        let placed = &mut block.fragments[position];
        let has_moved = placed.fragment.metrics != fragment.metrics;
        placed.fragment = fragment;
        block.lacking_count -= 1;
        if has_moved {
            let serial = take_serial();
            self.changed.add(index);
            let block = &mut self.blocks[index];
            block.fragments[position].serial = serial;
            block.stack_fragments(position);
            self.include_fragments(index, position..position + 1);
        }
        has_moved
    }

    /// Takes a block out of the queue that has every line again and waited for nothing else.
    fn forget_restored(&mut self, index: usize) {
        let block = &self.blocks[index];
        if block.is_laid_out(&self.style) && !block.lacks_lines() {
            self.queue.remove(block.id);
        }
    }
}

impl<T> Block<T> {
    /// Returns whether a frame has time for a screen of the block, which is not so for a table with
    /// many cells in each row.
    fn fits_in_frame(&self) -> bool {
        self.table.as_ref().is_none_or(|table| {
            let screen = usize::from(LARGEST_SAMPLED_SCREEN).min(self.fragments.len());
            screen <= table.measures.largest_frame_row_count()
        })
    }
}
