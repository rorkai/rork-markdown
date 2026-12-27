//! New widths, styles and images, after which the blocks need another layout.

use std::sync::Arc;

use super::block::Block;
use super::{
    DocumentLayout, DocumentLayoutChange, DocumentStyle, FragmentId, Host, InkOverflow,
    LARGEST_FRAME_ELEMENT,
};

/// The height that a block takes at a new width until it is laid out there.
#[derive(Clone, Copy, Debug)]
struct Estimate {
    height: f64,
    /// The width that the height belongs to if the block keeps it.
    earlier_width: Option<f64>,
}

impl<T> DocumentLayout<T> {
    /// Lays out the whole document again at a new width in points.
    ///
    /// Until a view has drawn the document, the call also drops the fragments at the old width and
    /// estimates the height of each block at the new one. A view that measures the document at
    /// several widths before it shows it then gets the first layout at the width that it shows. With
    /// [`estimates_new_widths`](super::DocumentOptions::estimates_new_widths), the call does so for
    /// a document that a view has drawn too.
    pub fn set_width(&mut self, width: f64, host: &mut dyn Host) -> DocumentLayoutChange {
        let width = width.max(0.0);
        if width.total_cmp(&self.width).is_eq() {
            return self.take_change();
        }
        let estimates = (self.first_layout.has_been_drawn && self.options.estimates_new_widths)
            .then(|| self.estimates_at_width(width, host));
        let drops_fragments = !self.first_layout.has_been_drawn || estimates.is_some();
        let anchor = if estimates.is_none() {
            self.locate_anchor(None)
        } else {
            self.locate_anchor_in_element()
        };
        self.width = width;
        let first_resized = self.resize_views(host);
        if first_resized < self.blocks.len() {
            self.restack(first_resized);
        }
        if drops_fragments {
            self.drop_fragments_at_old_width(estimates.as_deref(), host);
            self.restack(0);
        }
        if first_resized < self.blocks.len() || drops_fragments {
            self.report(anchor, host);
        }
        for block in &mut self.blocks {
            if !block.is_in_view() {
                block.revision += 1;
            }
        }
        self.invalidate_all();
        self.take_change()
    }

    /// Gives the views the heights that they had at the width of the document before, and returns
    /// the first block whose height changed.
    fn resize_views(&mut self, host: &mut dyn Host) -> usize {
        let mut first_resized = self.blocks.len();
        for index in 0..self.blocks.len() {
            if self.blocks[index].view.is_none() {
                continue;
            }
            let width = self.card_column_width(index, host);
            let was_shown = self.blocks[index].is_in_view();
            let Some(view) = &mut self.blocks[index].view else {
                continue;
            };
            if let Some(height) = view.height_at(width) {
                if view.height == Some(height) {
                    continue;
                }
                view.height = Some(height);
                if !was_shown {
                    self.drop_fragments(index, host);
                }
                first_resized = first_resized.min(index);
            } else if self.forget_empty_height(index, host) {
                first_resized = first_resized.min(index);
            }
        }
        first_resized
    }

    /// Drops the fragments at the old width, except those that a block keeps until it is laid out
    /// again.
    fn drop_fragments_at_old_width(&mut self, estimates: Option<&[Estimate]>, host: &mut dyn Host) {
        self.ink_overflow = InkOverflow::default();
        for index in 0..self.blocks.len() {
            if self.blocks[index].is_in_view() {
                continue;
            }
            let estimate = estimates.and_then(|estimates| estimates.get(index));
            if estimate.is_some() && self.keeps_fragments_at_new_width(&self.blocks[index]) {
                let count = self.blocks[index].fragments.len();
                self.include_fragments(index, 0..count);
                self.blocks[index].earlier_width = estimate.and_then(|new| new.earlier_width);
                continue;
            }
            self.clear_fragments(index);
            if let Some(estimate) = estimate {
                self.blocks[index].set_estimate(estimate.height);
                self.blocks[index].earlier_width = estimate.earlier_width;
            } else {
                self.estimate_whole_block(index, host);
            }
        }
        if !self.first_layout.has_been_drawn {
            self.first_layout.forget_fragments();
        }
    }

    /// Estimates the height of the document at another width from its height at the current one.
    pub fn height_at_width(&self, width: f64, host: &mut dyn Host) -> f64 {
        let width = width.max(0.0);
        if self.blocks.is_empty()
            && let Some(text) = self.text.awaited
        {
            return text.estimated_height(&self.style.body, width, 0.0);
        }
        let blocks = self.blocks_on_screen(width, host);
        blocks
            .unwrap_or(0..self.blocks.len())
            .fold(self.height, |height, index| {
                height + self.growth_at_width(index, width, host)
            })
    }

    /// Returns the height that a block gains at another width.
    pub(super) fn growth_at_width(&self, index: usize, width: f64, host: &mut dyn Host) -> f64 {
        let block = &self.blocks[index];
        if block.is_in_view() || block.is_marker() {
            0.0
        } else {
            self.estimate_at_width(index, width, host) - block.fragments_height()
        }
    }

    /// Estimates the height of each block at another width.
    ///
    /// The blocks outside the visible area keep their heights if a host
    /// [asked for that](Self::keep_heights_off_screen).
    fn estimates_at_width(&self, width: f64, host: &mut dyn Host) -> Vec<Estimate> {
        let on_screen = self.blocks_on_screen(width, host);
        let blocks = self.blocks.iter().enumerate();
        blocks
            .map(|(index, block)| {
                if on_screen
                    .as_ref()
                    .is_none_or(|blocks| blocks.contains(&index))
                {
                    Estimate {
                        height: self.estimate_at_width(index, width, host),
                        earlier_width: None,
                    }
                } else {
                    Estimate {
                        height: block.fragments_height(),
                        earlier_width: block.earlier_width.or(Some(self.width)),
                    }
                }
            })
            .collect()
    }

    /// Estimates the height of the fragments of a block at another width.
    ///
    /// An estimate is off by about as much at one width as at another. The height that the block has
    /// therefore scales it, so that the text moves little when its exact height arrives.
    pub(super) fn estimate_at_width(&self, index: usize, width: f64, host: &mut dyn Host) -> f64 {
        let block = &self.blocks[index];
        let elements = 0..block.elements.len();
        let current = block.earlier_width.unwrap_or(self.width);
        let estimate = self.estimate(index, elements.clone(), current, host);
        if estimate <= 0.0 || self.keeps_fragments_at_new_width(block) {
            return block.fragments_height();
        }
        let new_estimate = self.estimate(index, elements, width, host);
        block.fragments_height() * new_estimate / estimate
    }

    /// Returns whether a drawn block keeps its fragments at a new width until it is laid out again.
    ///
    /// A block with an element too long for a frame does, because nothing would show in its place
    /// meanwhile. So does a selected block, because a copy reads its fragments.
    fn keeps_fragments_at_new_width(&self, block: &Block<T>) -> bool {
        let mut fragments = block.fragments.iter();
        self.is_selected(block)
            || fragments.any(|placed| placed.fragment.element.text.len() > LARGEST_FRAME_ELEMENT)
    }

    /// Returns whether a block holds a part of the selection.
    fn is_selected(&self, block: &Block<T>) -> bool {
        let index_of = |id: FragmentId| self.index_of_version(id.block, id.version);
        let selection = self
            .selection
            .and_then(|(first, last)| index_of(first).zip(index_of(last)));
        selection
            .zip(self.index(block.id))
            .is_some_and(|((first, last), index)| (first..=last).contains(&index))
    }

    /// Lays out the whole document again in another style.
    ///
    /// A block with fragments keeps them and their style until it is laid out again. A block without
    /// any takes the new padding and spacing at once, so the document places the blocks again from
    /// the first such block. The views of the app need a new measurement.
    ///
    /// Fragments of an earlier style count as laid out again when the document gets the same `Arc`
    /// back, so a host shares one only between styles that lay out every element alike.
    pub fn set_style(
        &mut self,
        style: Arc<DocumentStyle>,
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        let anchor = self.locate_anchor(None);
        self.style = style;
        for index in 0..self.blocks.len() {
            if let Some(view) = &mut self.blocks[index].view {
                view.forget_heights();
                self.forget_empty_height(index, host);
            }
        }
        let mut blocks = self.blocks.iter();
        if let Some(first) = blocks.position(|block| block.fragments_style().is_none()) {
            self.restack(first);
        } else if self.blocks.is_empty() {
            self.restack(0);
        }
        self.report(anchor, host);
        self.invalidate_all();
        self.take_change()
    }

    /// Lays out the blocks with images again, after the host started to draw images in another way.
    ///
    /// Until then they keep the boxes that they show. Elements without a fragment get new estimated
    /// heights at once.
    pub fn images_changed(&mut self, host: &mut dyn Host) -> DocumentLayoutChange {
        let anchor = self.locate_anchor(None);
        let mut first_changed = self.blocks.len();
        for index in 0..self.block_count {
            let block = &mut self.blocks[index];
            let first = block.elements.first_with_images();
            let Some(first) = first.filter(|_| !block.is_in_view()) else {
                continue;
            };
            block.estimated_heights.discard(first);
            if block.estimate() > 0.0 {
                let count = block.elements.len();
                let elements = block.fragments_end().min(count)..count;
                let estimate = self.estimate(index, elements, self.width, host);
                self.blocks[index].set_estimate(estimate);
                first_changed = first_changed.min(index);
            }
            self.invalidate(index, first);
        }
        self.restack(first_changed);
        self.report(anchor, host);
        self.take_change()
    }

    /// Lets every block that no view of the app shows wait for a layout from its first element on,
    /// and makes the results of the jobs that run now outdated.
    fn invalidate_all(&mut self) {
        self.start_generation();
        for block in &self.blocks {
            if !block.is_in_view() {
                self.queue.set(block.id, 0);
            }
        }
    }
}
