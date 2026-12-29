//! A new width that at first changes only the heights of the blocks on the screen.

use std::ops::Range;
use std::sync::Arc;

use super::resize::NextLayout;
use super::{DocumentLayout, DocumentLayoutChange, Host, KeptFragments};
use crate::fragment::FragmentLines;

impl<T: FragmentLines> DocumentLayout<T> {
    /// Returns whether the blocks outside the visible area keep their heights at a new width until
    /// [`update_heights_off_screen`](Self::update_heights_off_screen).
    #[must_use]
    pub const fn keeps_heights_off_screen(&self) -> bool {
        self.earlier_visible_height.is_some()
    }

    /// Makes the blocks outside the visible area keep their heights at a new width until
    /// [`update_heights_off_screen`](Self::update_heights_off_screen).
    ///
    /// A list that animates to a new width calls this, because it moves the rows below a long document
    /// to their new places at once, while its scroll position is still on the way there. The blocks
    /// in the visible area, and those that come into it, still take their new heights at once. The
    /// others wait for their layout until then. Elements that the visible area gets meanwhile and
    /// new blocks do not wait.
    ///
    /// It has an effect only on a new width at which the document drops fragments. In a new style,
    /// every block that loses its fragments takes its new height at once.
    pub const fn keep_heights_off_screen(&mut self) {
        if self.earlier_visible_height.is_none() {
            self.earlier_visible_height = Some(self.visible_height);
        }
    }

    /// Gives the blocks that kept the height of an earlier width an estimate for the current one, and
    /// lets jobs lay them out.
    pub fn update_heights_off_screen(&mut self, host: &mut dyn Host) -> DocumentLayoutChange {
        if self.earlier_visible_height.take().is_none() {
            return self.take_change();
        }
        let anchor = self.locate_anchor(None);
        let style = Arc::clone(&self.style);
        let samples = self.samples.clone();
        let next = NextLayout {
            width: self.width,
            style: &style,
            kept: KeptFragments::None,
            samples: &samples,
        };
        let mut first_changed = None;
        for index in 0..self.blocks.len() {
            let block = &mut self.blocks[index];
            if !block.keeps_earlier_height() {
                continue;
            }
            if block.fragments.is_empty() {
                let estimate = self.next_estimate(index, &next, host);
                self.blocks[index].set_estimate(estimate);
                first_changed = first_changed.or(Some(index));
            } else {
                block.earlier_width = None;
            }
        }
        if let Some(first) = first_changed {
            self.restack(first);
            self.report(anchor, host);
        }
        self.take_change()
    }

    /// Returns the blocks in the visible area at a new width while the others keep their heights, or
    /// `None` if no block does.
    ///
    /// They include the blocks that come into the area because the text around them gets shorter. A
    /// list then gives the document almost its whole new height in one step. A document that begins
    /// in the visible area can move up to the top of it, because what the list shows above it gets
    /// shorter too.
    pub(super) fn blocks_on_screen(
        &self,
        next: &NextLayout<'_>,
        host: &mut dyn Host,
    ) -> Option<Range<usize>> {
        let earlier_height = self.earlier_visible_height?;
        let mut first = self.first_block(|block| self.content_bottom(block) >= self.anchor);
        let mut end = first;
        let mut shrinkage = 0.0;
        let bottom = self.anchor.max(0.0) + self.visible_height.max(earlier_height);
        while end < self.blocks.len() && self.blocks[end].top - shrinkage <= bottom {
            shrinkage += (-self.growth(end, next, host)).max(0.0);
            end += 1;
        }
        let shows_end = self
            .scroll_end_area
            .as_ref()
            .is_some_and(|area| self.anchor > area.start - 1.0);
        while shows_end
            && let Some(above) = first.checked_sub(1)
            && self.content_bottom(&self.blocks[above]) + shrinkage >= self.anchor
        {
            shrinkage += (-self.growth(above, next, host)).max(0.0);
            first = above;
        }
        Some(first..end)
    }
}
