//! The places of the blocks, each below the one above it.

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{RecordKind, TextCounts, TextMetrics};

use super::block::{Block, clearance};
use super::estimate::EstimateMetrics;
use super::{
    CardInsets, CardPlace, DocumentLayout, DocumentStyle, FragmentMetrics, Host, InkOverflow,
};
use crate::script_sample::LineFill;
use crate::style::Padding;

/// The highest or the lowest ink of a block at one of its edges.
#[derive(Clone, Copy, Debug)]
struct InkEdge {
    /// The height of the ink in points from the top of the document.
    y: f64,
    /// Whether a fragment draws the ink whose ink can reach past its lines.
    can_overflow: bool,
}

impl InkOverflow {
    /// Grows to the ink of a fragment.
    fn include(&mut self, fragment: &FragmentMetrics, drawing_shift: f64) {
        let Some((top, bottom)) = fragment.ink else {
            return;
        };
        let shift = if fragment.can_overflow {
            drawing_shift
        } else {
            0.0
        };
        self.above = self.above.max(-top);
        self.below = self.below.max(bottom + shift - fragment.height);
        self.below_advance = self.below_advance.max(bottom - fragment.advance);
    }
}

impl<T> DocumentLayout<T> {
    /// Places the blocks from an index on again, and sets the height of the document.
    pub(super) fn restack(&mut self, first: usize) {
        let follows_marker = first > 0 && self.blocks.get(first - 1).is_some_and(Block::is_marker);
        for index in first - usize::from(follows_marker)..self.blocks.len() {
            self.place(index);
        }
        self.update_height();
    }

    /// Sets the height of the document from the places of its blocks.
    pub(super) fn update_height(&mut self) {
        let Some(last) = self.blocks.last() else {
            let awaited = self.text.awaited.as_ref();
            self.height = awaited.map_or(0.0, |text| self.awaited_height(text, self.width));
            return;
        };
        let height = self.bottom(last);
        let ink = self.lowest_ink(self.blocks.len(), height);
        self.height = height
            + ink.map_or(0.0, |ink| {
                clearance(ink + self.style.drawing_shift - height)
            });
    }

    /// Returns the lowest ink that can reach below a height and that fragments of text in the
    /// blocks before an index draw.
    ///
    /// It looks at the fragments whose boxes end within the ink overflow of the height. A block that
    /// waits for its layout below such a fragment leaves the ink where it lies, so the ink can reach
    /// past that block and past the bottom of the last one.
    ///
    /// The search stops at the nearest block with a height and with ink at its top, because that
    /// block lies clear of all ink above it. Placing every block thus looks at each of them a
    /// bounded number of times.
    fn lowest_ink(&self, end: usize, height: f64) -> Option<f64> {
        let overflow = self.ink_overflow.below;
        if overflow <= 0.0 {
            return None;
        }
        let mut lowest: Option<f64> = None;
        for block in self.blocks[..end].iter().rev() {
            if self.bottom(block) + overflow <= height {
                break;
            }
            for placed in block.fragments.iter().rev() {
                let top = block.top + placed.offset;
                let metrics = placed.metrics();
                if top + metrics.height + overflow <= height {
                    break;
                }
                if let Some((_, bottom)) = metrics.ink.filter(|_| metrics.can_overflow) {
                    let bottom = bottom + top;
                    lowest = Some(lowest.map_or(bottom, |lowest| lowest.max(bottom)));
                }
            }
            if block.height() > 0.0 && self.top_ink(block, block.top).is_some() {
                break;
            }
        }
        lowest
    }

    /// Grows the ink overflow to some fragments of a block.
    pub(super) fn include_fragments(&mut self, index: usize, positions: Range<usize>) {
        for position in positions {
            self.include(index, position);
        }
    }

    /// Grows the ink overflow to a fragment, and keeps its open formulas that show their source.
    fn include(&mut self, index: usize, position: usize) {
        let block = &self.blocks[index];
        let metrics = block.fragments[position].metrics();
        let shift = self.style_of(block).drawing_shift;
        self.ink_overflow.include(metrics, shift);
        for formula in &metrics.open_formulas {
            if let Err(place) = self.source_formulas.binary_search(formula) {
                Arc::make_mut(&mut self.source_formulas).insert(place, *formula);
            }
        }
    }

    /// Moves a block to just below the block above it, in the style of its fragments.
    ///
    /// Markers that are higher than the first line of their card start above the card.
    pub(super) fn place(&mut self, index: usize) {
        self.blocks[index].top = self.placed_top(index);
        if self.blocks[index].is_marker() && !self.blocks[index].fragments.is_empty() {
            let offset = self.marker_offset(index);
            let block = &mut self.blocks[index];
            block.top += offset.min(0.0);
            block.fragments[0].offset = offset.max(0.0);
        }
        self.blocks[index].marker_height = match self.marker_beside(index) {
            Some(marker) => self.blocks[marker].height() + self.marker_offset(marker).min(0.0),
            None => 0.0,
        };
    }

    /// Returns the index of the markers beside a card.
    fn marker_beside(&self, card: usize) -> Option<usize> {
        let above = card.checked_sub(1)?;
        self.is_beside_card(above).then_some(above)
    }

    /// Returns whether a block holds the markers beside the card below it, and so takes no room.
    fn is_beside_card(&self, index: usize) -> bool {
        let card = self.blocks.get(index + 1);
        self.blocks[index].is_marker() && card.is_some_and(|card| !card.is_marker())
    }

    /// Returns the index of the block that a block goes below.
    ///
    /// Markers take no room of their own, so their card goes below the block above them.
    pub(super) fn index_above(&self, index: usize) -> Option<usize> {
        self.marker_beside(index).unwrap_or(index).checked_sub(1)
    }

    /// Returns how far the markers beside a card lie below the top of the card, so that their
    /// baseline is that of the card's first line.
    ///
    /// That line is the name of the language, or the first line of code on a card without a header.
    /// Beside a table it is the first line of the header row. Beside a view of the app, the markers
    /// start at the top of the view.
    fn marker_offset(&self, marker: usize) -> f64 {
        let first_baseline = |block: &Block<T>| {
            let first = block.fragments.first();
            first.and_then(|first| first.metrics().first_baseline)
        };
        let marker_baseline = first_baseline(&self.blocks[marker]);
        let card = self
            .blocks
            .get(marker + 1)
            .filter(|card| !card.is_in_view());
        let Some((marker_baseline, card)) = marker_baseline.zip(card) else {
            return 0.0;
        };
        let header = self.style_of(card).code_header_baseline;
        let is_code = card.elements.kind() == Some(RecordKind::Code);
        let baseline = header.filter(|_| is_code).or_else(|| {
            let baseline = first_baseline(card)?;
            Some(self.padding(card).top + baseline)
        });
        baseline.map_or(0.0, |baseline| (baseline - marker_baseline).round())
    }

    /// Returns the top of a block below the block above it, in the style of its fragments.
    ///
    /// The block moves down by whole points where ink would reach into the ink above it. Markers
    /// start at the top of their card. If their baseline puts them above it, the card moves down to
    /// leave room for them.
    pub(super) fn placed_top(&self, index: usize) -> f64 {
        let block = &self.blocks[index];
        if self.is_beside_card(index) {
            let card = &self.blocks[index + 1];
            let padding = if card.height() > 0.0 {
                self.padding(card).top
            } else {
                0.0
            };
            return self.placed_top(index + 1) - padding;
        }
        let above = self.index_above(index);
        let mut top = above.map_or(0.0, |above| self.bottom(&self.blocks[above]));
        if block.height() <= 0.0 {
            return top;
        }
        if top > 0.0 {
            let mut above = (0..index).rev();
            let above = above
                .find(|&above| self.blocks[above].height() > 0.0 && !self.is_beside_card(above));
            if let Some(above) = above {
                top += Self::spacing(&self.blocks[above], self.style_of(block));
            }
        }
        if let Some(marker) = self.marker_beside(index) {
            top += (-self.marker_offset(marker)).max(0.0);
        }
        top += self.padding(block).top;
        top + self.ink_clearance(index, top)
    }

    /// Returns the space below a block, which for a view of the app is that between any two blocks.
    fn spacing(block: &Block<T>, style: &DocumentStyle) -> f64 {
        if block.is_in_view() || block.is_plain_text() {
            style.spacing.other
        } else {
            style.spacing.of(&block.elements)
        }
    }

    /// Returns the whole points that a block moves down by, so that ink stays clear of the ink
    /// above it if the block were placed at a height.
    ///
    /// The ink of a block of text is that of its first or its last fragment. A card, a view and a
    /// block with a background count as ink across their frames, and so does a block above whose last
    /// element has no fragment. The ink of an earlier block counts too where it reaches past the
    /// blocks in between. The top of the document counts as ink above the first block. The block
    /// moves only when the ink of a fragment on one side can reach past its lines.
    fn ink_clearance(&self, index: usize, top: f64) -> f64 {
        let Some(lower) = self.top_ink(&self.blocks[index], top) else {
            return 0.0;
        };
        let above = self.index_above(index);
        let mut upper = above.map_or(
            InkEdge {
                y: 0.0,
                can_overflow: false,
            },
            |above| {
                let above = &self.blocks[above];
                self.bottom_ink(above).unwrap_or_else(|| InkEdge {
                    y: self.bottom(above),
                    can_overflow: false,
                })
            },
        );
        let ink = self.lowest_ink(above.map_or(0, |above| above + 1), lower.y);
        if let Some(y) = ink.filter(|&ink| ink > upper.y) {
            upper = InkEdge {
                y,
                can_overflow: true,
            };
        }
        if upper.can_overflow || lower.can_overflow {
            clearance(upper.y - lower.y)
        } else {
            0.0
        }
    }

    /// Returns the highest ink of a block if it were placed at a height, or `None` when it has no
    /// fragment.
    ///
    /// It is that of the first fragment, also when elements before it wait for their layout, because
    /// ink from above can reach past the space that the document keeps for them.
    fn top_ink(&self, block: &Block<T>, top: f64) -> Option<InkEdge> {
        if self.frames_ink(block) {
            return Some(InkEdge {
                y: top - self.padding(block).top,
                can_overflow: false,
            });
        }
        let first = block.fragments.first()?;
        let (ink, _) = first.metrics().ink?;
        Some(InkEdge {
            y: top + first.offset + ink,
            can_overflow: first.metrics().can_overflow,
        })
    }

    /// Returns the lowest ink of a block with the room below it, or `None` when its last element has
    /// no fragment.
    fn bottom_ink(&self, block: &Block<T>) -> Option<InkEdge> {
        if self.frames_ink(block) {
            return Some(InkEdge {
                y: self.bottom(block),
                can_overflow: false,
            });
        }
        let last = block.fragments.last()?;
        let (_, ink) = last.metrics().ink?;
        let clear_ink = last.metrics().clear_ink;
        let ink = clear_ink.map_or(ink, |(_, bottom)| bottom.max(ink));
        (block.fragments_end() == block.elements.len()).then_some(InkEdge {
            y: block.top + last.offset + ink,
            can_overflow: last.metrics().can_overflow,
        })
    }

    /// Returns whether a block counts as ink across its frame.
    ///
    /// A block that a change turns into such a block or out of one moves, so that its frame stays
    /// clear of the ink above it.
    pub(super) fn frames_ink(&self, block: &Block<T>) -> bool {
        block.is_in_view()
            || block.card().is_some()
            || Self::has_background(block, self.style_of(block))
    }

    /// Returns whether a block draws a background behind its text and its padding.
    fn has_background(block: &Block<T>, style: &DocumentStyle) -> bool {
        !block.is_in_view()
            && !block.is_plain_text()
            && block.elements.kind() != Some(RecordKind::Code)
            && style.has_background.of(&block.elements)
    }

    /// Returns the padding around the content of a block, which a view of the app does not have.
    ///
    /// Ink such as a tall stack of accents can reach past the box of its text. In a block with a
    /// background and in a code block or a display formula on a card, the padding grows by whole
    /// points at an edge where the ink does so. The background or the card then holds all of the ink,
    /// and the padding of the style stays between them. Ink that joins the lines around it uses that
    /// padding instead. The bottom padding also holds what drawing moves the ink down by.
    pub(super) fn padding(&self, block: &Block<T>) -> Padding {
        if block.is_in_view() {
            return Padding::default();
        }
        let style = self.style_of(block);
        let mut padding = style.padding.of(&block.elements);
        let is_code = block.elements.kind() == Some(RecordKind::Code) && !block.is_plain_text();
        if !Self::has_background(block, style) && !is_code && !block.is_wide_formula() {
            return padding;
        }
        if let Some(first) = block.fragments.first()
            && first.metrics().can_overflow
            && let Some((ink, _)) = first.metrics().ink
        {
            let clear_ink = first.metrics().clear_ink;
            let clear_ink = clear_ink.map_or(f64::INFINITY, |(top, _)| top);
            padding.top += clearance(-(first.offset + clear_ink))
                .max(clearance(-(first.offset + ink) - padding.top));
        }
        if let Some(last) = block.fragments.last()
            && last.metrics().can_overflow
            && let Some((_, ink)) = last.metrics().ink
        {
            let clear_ink = last.metrics().clear_ink;
            let clear_ink = clear_ink.map_or(f64::NEG_INFINITY, |(_, bottom)| bottom.min(ink));
            let height = block.height();
            let overlap = last.offset + ink - height;
            padding.bottom += clearance(last.offset + clear_ink - height)
                .max(clearance(overlap + style.drawing_shift - padding.bottom));
        }
        padding
    }

    /// Returns the style that places a block, which is that of its fragments.
    pub(super) fn style_of<'a>(&'a self, block: &'a Block<T>) -> &'a Arc<DocumentStyle> {
        block.fragments_style().unwrap_or(&self.style)
    }

    /// Returns whether the fragments of a block are those of an earlier width or style.
    pub(super) fn has_earlier_layout(&self, block: &Block<T>) -> bool {
        let width = block.fragments_width;
        width.is_some_and(|width| width.total_cmp(&self.width).is_ne())
            || !Arc::ptr_eq(self.style_of(block), &self.style)
    }

    /// Returns the distance from the top of the document to the end of the padding of a block, or to
    /// the end of the markers beside it when they reach further down.
    ///
    /// A block without height has no padding.
    pub(super) fn bottom(&self, block: &Block<T>) -> f64 {
        let height = block.height();
        let padding = if height > 0.0 {
            self.padding(block).bottom
        } else {
            0.0
        };
        (block.top + height + padding).max(self.marker_bottom(block))
    }

    /// Returns the distance from the top of the document to the start of the padding of a block.
    ///
    /// A block without height has no padding.
    pub(super) fn top_with_padding(&self, block: &Block<T>) -> f64 {
        if block.height() > 0.0 {
            block.top - self.padding(block).top
        } else {
            block.top
        }
    }

    /// Returns the distance from the top of the document to the end of a block without its padding,
    /// or to the end of the markers beside it when they reach further down.
    ///
    /// It never falls from one block to the next, so a search can divide the blocks by it. Only
    /// markers whose card has no layout yet end below the blocks after them, and a search can miss
    /// them until the card has one.
    pub(super) fn content_bottom(&self, block: &Block<T>) -> f64 {
        (block.top + block.height()).max(self.marker_bottom(block))
    }

    /// Returns the distance from the top of the document to the end of the markers beside a card or
    /// a view, or to the top of a block without them.
    ///
    /// A card that is not laid out yet takes no room, and neither do its markers.
    fn marker_bottom(&self, block: &Block<T>) -> f64 {
        let height = block.height();
        if block.marker_height <= 0.0 || (!block.is_in_view() && height <= 0.0) {
            return block.top;
        }
        self.top_with_padding(block) + block.marker_height
    }

    /// Returns where the card lies that the fragments of a block were laid out for, or where the card
    /// of a block without fragments will lie.
    pub(super) fn shown_insets(&self, block: &Block<T>, host: &mut dyn Host) -> CardInsets {
        if block.fragments.is_empty() {
            Self::insets(block, &self.style, self.width, host)
        } else {
            block.fragments_insets.clone()
        }
    }

    /// Returns where the card of a block lies in a style and a width of the document, which is
    /// across the whole width outside lists and quotes.
    pub(super) fn insets(
        block: &Block<T>,
        style: &Arc<DocumentStyle>,
        width: f64,
        host: &mut dyn Host,
    ) -> CardInsets {
        let first = block.elements.items().first();
        let Some(first) = first.filter(|_| block.elements.has_card_containers()) else {
            return CardInsets::default();
        };
        let starts = host.card_insets(first, style, width);
        CardInsets::new(first, &starts, block.elements.is_right_to_left())
    }

    /// Returns the width that the card of a block can take, which is what the text of the lists and
    /// quotes around it leaves of the document.
    ///
    /// The card of a table or a formula keeps the width that its fragments fit until they are laid
    /// out again.
    pub(super) fn card_column_width(&self, index: usize, host: &mut dyn Host) -> f64 {
        let block = &self.blocks[index];
        let columns = self.card_columns(block, &self.shown_insets(block, host));
        columns.end - columns.start
    }

    fn card_columns(&self, block: &Block<T>, insets: &CardInsets) -> Range<f64> {
        let keeps_width = block.columns().is_some() || block.is_wide_formula();
        let width = block.fragments_width.filter(|_| keeps_width);
        let width = width.unwrap_or(self.width);
        let left = insets.left().min(width);
        left..left.max(width - insets.right())
    }

    /// Returns where a block lies between the edges of the document, or `None` when the document
    /// has no block with the id.
    ///
    /// Before the block has fragments, the lists and the quotes around it decide it in the latest
    /// style. The card of a table or a formula keeps the width that its fragments fit until they are
    /// laid out again.
    pub fn card_place(&self, id: u64, host: &mut dyn Host) -> Option<CardPlace> {
        let block = &self.blocks[self.index(id)?];
        let insets = self.shown_insets(block, host);
        let columns = self.card_columns(block, &insets);
        let width = columns.end - columns.start;
        let view = block.view.as_ref();
        Some(CardPlace {
            view: view.map(|view| view.serial),
            needs_height: view.is_some_and(|view| view.height_at(width).is_none()),
            insets,
            columns,
        })
    }

    /// Estimates the height of some elements of a block at a width of the document.
    pub(super) fn estimate(
        &self,
        index: usize,
        elements: Range<usize>,
        width: f64,
        host: &mut dyn Host,
    ) -> f64 {
        let fill = self.fill(&self.blocks[index], width);
        self.estimate_with(index, elements, width, fill, host)
    }

    /// Estimates the height of some elements of a block at a width of the document.
    ///
    /// `fill` tells how their text fills the lines at that width.
    pub(super) fn estimate_with(
        &self,
        index: usize,
        elements: Range<usize>,
        width: f64,
        fill: Option<LineFill>,
        host: &mut dyn Host,
    ) -> f64 {
        let block = &self.blocks[index];
        let metrics = EstimateMetrics::new(self.style_of(block), &block.elements, fill);
        let width = self.estimate_width(block, width, host);
        metrics.height(&block.elements, elements, width, host)
    }

    /// Returns how the text of a block fills its lines at a width of the document, or `None` until
    /// the document learned its script.
    ///
    /// A block whose fragments have an earlier style has none, because the samples belong to the
    /// latest one.
    pub(super) fn fill(&self, block: &Block<T>, width: f64) -> Option<LineFill> {
        if self.samples.is_empty() {
            return None;
        }
        let script = block.elements.script()?;
        let is_latest = Arc::ptr_eq(self.style_of(block), &self.style);
        self.samples.fill(script, width).filter(|_| is_latest)
    }

    /// Estimates the height of a text whose blocks the document waits for.
    ///
    /// Each of its paragraphs counts as a block, so only the space between blocks separates them.
    pub(super) fn awaited_height(&self, text: &TextCounts, width: f64) -> f64 {
        let metrics = TextMetrics {
            paragraph_spacing: 0.0,
            ..self.style.body
        };
        text.estimated_height(&metrics, width, 0.0)
    }

    /// Estimates the height of every element of a block in a style and at a width of the document,
    /// as if the block had no fragments and the document had learned no script.
    pub(super) fn estimate_in_style(
        &self,
        index: usize,
        style: &Arc<DocumentStyle>,
        width: f64,
        host: &mut dyn Host,
    ) -> f64 {
        let block = &self.blocks[index];
        let elements = &block.elements;
        let leading = if elements.kind() == Some(RecordKind::Table) {
            Self::insets(block, style, width, host).leading
        } else {
            0.0
        };
        let metrics = EstimateMetrics::new(style, elements, None);
        metrics.height(elements, 0..elements.len(), width - leading, host)
    }

    /// Estimates the height of every element of a block, and gives it to the block.
    pub(super) fn estimate_whole_block(&mut self, index: usize, host: &mut dyn Host) {
        self.estimate_from(index, 0, host);
    }

    /// Estimates the height of the elements of a block from one on, and gives it to the block.
    pub(super) fn estimate_from(&mut self, index: usize, first: usize, host: &mut dyn Host) {
        let count = self.blocks[index].elements.len();
        let estimate = self.estimate(index, first.min(count)..count, self.width, host);
        let block = &self.blocks[index];
        let is_early =
            block.elements.wraps_like_paragraphs() && self.fill(block, self.width).is_none();
        self.samples.has_unlearned |= is_early;
        let block = &mut self.blocks[index];
        block.set_estimate(estimate);
        block.set_early_estimate(is_early);
    }

    /// Returns the width that the text of a block wraps at in an estimate, for a width of the
    /// document.
    fn estimate_width(&self, block: &Block<T>, width: f64, host: &mut dyn Host) -> f64 {
        if block.elements.kind() == Some(RecordKind::Table) {
            width - self.shown_insets(block, host).leading
        } else {
            width
        }
    }

    /// Returns the distance from the top of a block to the top of one of its elements, or to the
    /// bottom of the last one for the number of elements.
    ///
    /// The first call after a change sums the estimated heights from the first changed element on.
    pub(super) fn element_top(&mut self, index: usize, element: usize, host: &mut dyn Host) -> f64 {
        let block = &self.blocks[index];
        let fill = self.fill(block, self.width);
        let metrics = EstimateMetrics::new(self.style_of(block), &block.elements, fill);
        let width = self.estimate_width(block, self.width, host);
        let block = &mut self.blocks[index];
        block
            .estimated_heights
            .sum(&block.elements, width, &metrics, host);
        block.element_top(element)
    }

    /// Lets go of the fragments of a block, which the document then shows nothing of.
    pub(super) fn clear_fragments(&mut self, index: usize) {
        self.changed.add(index);
        let block = &mut self.blocks[index];
        let fragments = block.fragments.drain(..);
        self.dropped
            .fragments
            .extend(fragments.map(|placed| placed.fragment));
        block.lacking_count = 0;
        block.first_fragment = 0;
        block.shown_revision = None;
        block.fragments_width = None;
        block.is_partial = false;
    }
}
