//! New widths, styles and images, after which the blocks need another layout.

use std::mem;
use std::sync::Arc;

use rork_markdown_core::RecordKind;

use super::block::Block;
use super::estimate::EstimateMetrics;
use super::{
    DocumentLayout, DocumentLayoutChange, DocumentStyle, Host, InkOverflow, LARGEST_FRAME_ELEMENT,
    TextPosition,
};
use crate::fragment::FragmentLines;
use crate::script_sample::LineFill;

/// The fragments that a document keeps at a new width or in a new style until the new ones are
/// there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeptFragments {
    /// Every one, so that the views go on showing the earlier layout.
    #[default]
    All,
    /// Those of the blocks that hold a part of the [selection](DocumentLayout::set_selection) or a
    /// fragment of an element with more than 2,048 UTF-16 code units.
    ///
    /// A list that asks a row for its height as soon as the width of the row changes needs the new
    /// heights of the other blocks at once. A copy still has all of the selected text. A frame lays
    /// out no element of that length by default, so nothing would show in its place.
    SelectedOrLong,
    /// None, so that the next frame shows only the new width and style.
    None,
}

/// The width and the style that a document gets, and what it keeps of its layout.
#[derive(Clone, Copy, Debug)]
pub(super) struct NextLayout<'a> {
    pub(super) width: f64,
    pub(super) style: &'a Arc<DocumentStyle>,
    pub(super) kept: KeptFragments,
}

/// The height that a block takes at a new width or in a new style until it is laid out again.
#[derive(Clone, Copy, Debug)]
struct Estimate {
    height: f64,
    /// The width that the height belongs to if the block is off screen and waits with its layout.
    width_off_screen: Option<f64>,
}

impl<T: FragmentLines> DocumentLayout<T> {
    /// Lays out the whole document again at a new width in points, in a new style or both.
    ///
    /// A block that keeps its fragments also keeps their style and its height until it is laid out
    /// again. A block without any takes the new padding and spacing at once. A block that loses its
    /// fragments gets an estimated height, which follows from the height that it had.
    ///
    /// Until a view has drawn the document, a new width drops every fragment, whatever `kept` says.
    /// A view that measures the document at several widths before it shows it then gets the first
    /// layout at the width that it shows. A new style drops them too, unless `kept` is
    /// [`All`](KeptFragments::All).
    ///
    /// The document compares styles by their `Arc`, and with an equal width and the same `Arc` the
    /// call does nothing. A host therefore shares one only between styles that lay out every
    /// element alike. It passes a new one after any other change, such as that of a color, which
    /// the [`DocumentStyle`] does not hold. Fragments of an earlier style count as laid out again
    /// when the document gets the same `Arc` back.
    ///
    /// The views of the app need a new measurement in a new style.
    ///
    /// # The line of the reader
    ///
    /// A reader reads on from the first line that starts at the [anchor](Self::anchor) or below it.
    /// Once a view has drawn the document, this line keeps its distance from the anchor in the layout
    /// of a new width. It also does in that of a new style, unless `kept` is
    /// [`All`](KeptFragments::All). If every line of the element at the anchor starts above it, the
    /// end of the element keeps its distance. Until the new layout is there, the anchor stays at the
    /// same part of the estimated height, or where it is if the element keeps its fragment.
    ///
    /// With [`All`](KeptFragments::All), the element at the anchor can also have only an estimated
    /// height. Its lines are not known then, so the anchor follows the text that is laid out there
    /// at each change, as without a new width.
    ///
    /// The document follows this text until the host moves the anchor by 1 or more in all. Until
    /// then, another new width keeps the same text in place, even if it is now in the middle of a
    /// line. The text therefore does not move by a line each time a phone turns and turns back. The
    /// document looks for a line again if a new style moved the text within its element, or if the
    /// element is gone.
    ///
    /// Hosts round scroll positions, so a line also counts if it starts less than 1 above the
    /// anchor. The anchor follows this text by whole numbers, so the text can be up to half of 1 away
    /// from its place if the lengths of the host are fractions. These numbers are in the unit that
    /// the host lays out in, which can be a point or a pixel.
    pub fn set_width_and_style(
        &mut self,
        width: f64,
        style: Arc<DocumentStyle>,
        kept: KeptFragments,
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        let width = width.max(0.0);
        let is_new_width = width.total_cmp(&self.width).is_ne();
        let is_new_style = !Arc::ptr_eq(&style, &self.style);
        if !is_new_width && !is_new_style {
            return self.take_change();
        }
        let has_been_drawn = self.first_layout.has_been_drawn;
        let drops_fragments = kept != KeptFragments::All || is_new_width && !has_been_drawn;
        let next = NextLayout {
            width,
            style: &style,
            kept,
        };
        let estimates =
            (drops_fragments && has_been_drawn).then(|| self.next_estimates(&next, host));
        let line = if estimates.is_none() && is_new_width && has_been_drawn {
            self.locate_line_at_anchor()
        } else {
            None
        };
        let anchor = if estimates.is_some() {
            self.locate_anchor_by_text()
        } else {
            line.or_else(|| self.locate_anchor(None))
        };
        self.width = width;
        self.style = style;
        let mut first_moved = self.blocks.len();
        if is_new_style {
            self.samples = self.samples.in_new_style();
            first_moved = self.restyle_views(host);
        }
        if is_new_width {
            first_moved = first_moved.min(self.resize_views(host));
        }
        if drops_fragments {
            self.drop_earlier_fragments(kept, estimates.as_deref(), host);
            first_moved = 0;
        }
        let has_moved = is_new_style || drops_fragments || first_moved < self.blocks.len();
        if has_moved {
            self.restack(first_moved);
        }
        if has_moved || line.is_some() {
            self.report(anchor, host);
        }
        if is_new_width {
            for block in &mut self.blocks {
                if !block.is_in_view() {
                    block.revision += 1;
                }
            }
        }
        self.invalidate_all();
        self.take_change()
    }

    /// Forgets the heights of the views, which belong to the style before, and returns the first
    /// block that takes the new padding and spacing at once.
    fn restyle_views(&mut self, host: &mut dyn Host) -> usize {
        for index in 0..self.blocks.len() {
            if let Some(view) = &mut self.blocks[index].view {
                view.forget_heights();
                self.forget_empty_height(index, host);
            }
        }
        let mut blocks = self.blocks.iter();
        blocks
            .position(|block| block.fragments_style().is_none())
            .unwrap_or(self.blocks.len())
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

    /// Drops the fragments of the width and the style before, except those that a drawn document
    /// keeps.
    fn drop_earlier_fragments(
        &mut self,
        kept: KeptFragments,
        estimates: Option<&[Estimate]>,
        host: &mut dyn Host,
    ) {
        self.ink_overflow = InkOverflow::default();
        for index in 0..self.blocks.len() {
            if self.blocks[index].is_in_view() {
                continue;
            }
            let estimate = estimates.and_then(|estimates| estimates.get(index));
            if estimate.is_some() && self.keeps_fragments(&self.blocks[index], kept) {
                let count = self.blocks[index].fragments.len();
                self.include_fragments(index, 0..count);
                self.blocks[index].earlier_width = estimate.and_then(|new| new.width_off_screen);
                continue;
            }
            if !self.blocks[index].fragments.is_empty() {
                self.blocks[index].set_early_estimate(false);
            }
            self.clear_fragments(index);
            if let Some(estimate) = estimate {
                self.blocks[index].set_estimate(estimate.height);
                self.blocks[index].earlier_width = estimate.width_off_screen;
            } else {
                self.estimate_whole_block(index, host);
            }
        }
        if !self.first_layout.has_been_drawn {
            self.first_layout.forget_fragments();
        }
    }

    /// Returns the height that the document takes at another width in the style that it has, once a
    /// view has drawn it.
    ///
    /// It is the height that [`set_width_and_style`](Self::set_width_and_style) then gives the
    /// document if it keeps the same fragments, with two exceptions. The views of the app count
    /// with the heights that they have now. The room around the fragments does too, although some
    /// of it goes with the fragments that the call drops. That is the room for ink outside a box
    /// and for markers above their card, and what the padding and the spacing of an earlier style
    /// took more than those of the latest one.
    pub fn height_at_width(&self, width: f64, kept: KeptFragments, host: &mut dyn Host) -> f64 {
        let width = width.max(0.0);
        if kept == KeptFragments::All || width.total_cmp(&self.width).is_eq() {
            return self.height;
        }
        if self.blocks.is_empty()
            && let Some(text) = self.text.awaited
        {
            return self.awaited_height(&text, width);
        }
        let next = NextLayout {
            width,
            style: &self.style,
            kept,
        };
        let blocks = self.blocks_on_screen(&next, host);
        blocks
            .unwrap_or(0..self.blocks.len())
            .fold(self.height, |height, index| {
                height + self.growth(index, &next, host)
            })
    }

    /// Returns the height that a block gains in the next layout.
    pub(super) fn growth(&self, index: usize, next: &NextLayout<'_>, host: &mut dyn Host) -> f64 {
        let block = &self.blocks[index];
        if block.is_in_view() || block.is_marker() {
            0.0
        } else {
            self.next_estimate(index, next, host) - block.fragments_height()
        }
    }

    /// Estimates the height of each block in the next layout.
    ///
    /// At a new width, the blocks outside the visible area keep their heights if a host
    /// [asked for that](Self::keep_heights_off_screen).
    fn next_estimates(&self, next: &NextLayout<'_>, host: &mut dyn Host) -> Vec<Estimate> {
        let on_screen = if Arc::ptr_eq(next.style, &self.style) {
            self.blocks_on_screen(next, host)
        } else {
            None
        };
        let blocks = self.blocks.iter().enumerate();
        blocks
            .map(|(index, block)| {
                let is_off_screen = on_screen
                    .as_ref()
                    .is_some_and(|blocks| !blocks.contains(&index));
                if is_off_screen && !block.is_in_view() {
                    Estimate {
                        height: block.fragments_height(),
                        width_off_screen: Some(self.width_of_height(block)),
                    }
                } else {
                    Estimate {
                        height: self.next_estimate(index, next, host),
                        width_off_screen: is_off_screen.then_some(next.width),
                    }
                }
            })
            .collect()
    }

    /// Estimates the height of the fragments of a block in the next layout, in whole points.
    ///
    /// An estimate is off by about as much at one width as at another. The height that the block has
    /// therefore scales it, so that the text moves little when its exact height arrives. A block
    /// that a view shows has no such height, and gets the estimate for when the view goes.
    ///
    /// The two estimates have the same error only if both or neither follow a sample. A new style has
    /// no samples yet, so neither does then.
    pub(super) fn next_estimate(
        &self,
        index: usize,
        next: &NextLayout<'_>,
        host: &mut dyn Host,
    ) -> f64 {
        let block = &self.blocks[index];
        if block.is_in_view() {
            return self.estimate_in_style(index, next.style, next.width, host);
        }
        let height = block.fragments_height();
        if height <= 0.0 || self.keeps_fragments(block, next.kept) {
            return height;
        }
        let width = self.width_of_height(block);
        let (estimate, next_estimate) = if let Some((fill, next_fill)) = self.fills(block, next) {
            let elements = &block.elements;
            let metrics = EstimateMetrics::new(next.style, elements, Some(fill));
            let next_metrics = metrics.with_fill(next_fill);
            let all = 0..elements.len();
            (
                metrics.height(elements, all.clone(), width, host),
                next_metrics.height(elements, all, next.width, host),
            )
        } else {
            let elements = 0..block.elements.len();
            (
                self.estimate_with(index, elements, width, None, host),
                self.estimate_in_style(index, next.style, next.width, host),
            )
        };
        if estimate <= 0.0 {
            return height;
        }
        (height * next_estimate / estimate).round().max(1.0)
    }

    /// Returns how the text of a block fills its lines at the width of its height and in the next
    /// layout, or `None` unless the samples hold for both.
    fn fills(&self, block: &Block<T>, next: &NextLayout<'_>) -> Option<(LineFill, LineFill)> {
        let has_samples = !self.samples.is_empty()
            && Arc::ptr_eq(next.style, &self.style)
            && Arc::ptr_eq(next.style, self.style_of(block));
        let script = has_samples.then(|| block.elements.script()).flatten()?;
        let fill = self.samples.fill(script, self.width_of_height(block))?;
        Some((fill, self.samples.fill(script, next.width)?))
    }

    /// Returns the width that the height of a block's fragments belongs to.
    fn width_of_height(&self, block: &Block<T>) -> f64 {
        let width = block.earlier_width.or(block.fragments_width);
        width.unwrap_or(self.width)
    }

    /// Returns whether a block of a drawn document keeps its fragments until it is laid out again.
    fn keeps_fragments(&self, block: &Block<T>, kept: KeptFragments) -> bool {
        match kept {
            KeptFragments::All => true,
            KeptFragments::SelectedOrLong => {
                let mut fragments = block.fragments.iter();
                !block.fragments.is_empty() && self.is_selected(block)
                    || fragments
                        .any(|placed| placed.fragment.element.text.len() > LARGEST_FRAME_ELEMENT)
            }
            KeptFragments::None => false,
        }
    }

    /// Returns whether a block holds a part of the selection.
    pub(super) fn is_selected(&self, block: &Block<T>) -> bool {
        let (Some(selection), Some(index)) = (self.selection, self.index(block.id)) else {
            return false;
        };
        let index_of = |end: Option<TextPosition>, edge: usize| {
            end.map_or(Some(edge), |end| {
                self.index_of_version(end.fragment.block, end.fragment.version)
            })
        };
        let first = index_of(selection.start, 0);
        let last = index_of(selection.end, usize::MAX);
        first
            .zip(last)
            .is_some_and(|(first, last)| (first..=last).contains(&index))
    }

    /// Lays out the elements with images again, after the host started to draw images in another way
    /// or learned the size of a picture.
    ///
    /// With a `source`, only the images with that address changed. A table whose columns stay then
    /// lays out only the rows from the first to the last of them. Until the new layout, the elements
    /// keep the boxes that they show. Elements without a fragment get new estimated heights at once.
    ///
    /// A box across the anchor grows or shrinks above it, so the text below it stays in place.
    pub fn images_changed(
        &mut self,
        source: Option<&str>,
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        let shows_images_in_cells = host.shows_images_in_cells();
        let showed_images_in_cells =
            mem::replace(&mut self.shows_images_in_cells, shows_images_in_cells);
        let anchor = self.locate_anchor(None);
        let mut first_changed = self.blocks.len();
        for index in 0..self.block_count {
            let block = &mut self.blocks[index];
            let shows_images = shows_images_in_cells
                || showed_images_in_cells
                || block.elements.kind() != Some(RecordKind::Table);
            let changed = block.elements.range_with_images(source);
            let Some(changed) = changed.filter(|_| shows_images && !block.is_in_view()) else {
                continue;
            };
            block.estimated_heights.discard(changed.start);
            block.discard_rows(changed.clone());
            if block.estimate() > 0.0 {
                let first = block.fragments_end();
                self.estimate_from(index, first, host);
                first_changed = first_changed.min(index);
            }
            self.invalidate(index, changed.start);
            let block = &mut self.blocks[index];
            block.images_revision = Some(block.revision);
            block.elements_changed(changed);
            self.changed.add(index);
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
