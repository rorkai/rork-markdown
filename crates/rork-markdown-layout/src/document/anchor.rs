//! The place of the reader, which a change keeps where it is.

use std::ops::Range;
use std::sync::Arc;

use super::block::{Block, PlacedFragment};
use super::{DocumentLayout, FragmentMetrics, Host, INK_TOLERANCE};

/// Where the anchor is before a change.
#[derive(Clone, Copy, Debug)]
pub(super) enum AnchorPlace {
    /// The anchor lies in a block, or above it in blocks without fragments or in ink that rises from
    /// it.
    Inside(AnchorInBlock),
    /// The anchor lies in an element whose estimated height takes the place of its fragment.
    InElement(ElementPart),
    /// The anchor lies above the text of a block, at a distance below the top of its padding.
    ///
    /// It then stays where it is when the padding changes, as when a view of the app starts to show
    /// the block.
    AboveText {
        block: BlockVersion,
        below_padding: f64,
    },
    /// The anchor lies below the document, so it moves with its height.
    Below { height: f64 },
}

impl AnchorPlace {
    /// Returns the id of the block whose place the anchor follows, or `None` below the document.
    pub(super) const fn block(&self) -> Option<u64> {
        match self {
            Self::Inside(inside) => Some(inside.block.id),
            Self::InElement(part) => Some(part.block.id),
            Self::AboveText { block, .. } => Some(block.id),
            Self::Below { .. } => None,
        }
    }

    /// Returns whether the anchor keeps its distance to the fragments of a block when fragments
    /// above them change.
    pub(super) fn follows<T>(&self, block: &Block<T>) -> bool {
        matches!(self, Self::Inside(inside)
            if inside.element.is_some() && inside.block == BlockVersion::new(block))
    }
}

/// A block, unless another one has taken its id since.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BlockVersion {
    id: u64,
    version: u64,
}

impl BlockVersion {
    fn new<T>(block: &Block<T>) -> Self {
        Self {
            id: block.id,
            version: block.version,
        }
    }
}

/// The distances from the anchor to the block that holds it and to the first fragment that ends
/// below it, which are negative where the anchor lies above.
#[derive(Clone, Copy, Debug)]
pub(super) struct AnchorInBlock {
    block: BlockVersion,
    below_block: f64,
    /// The index of the element of the fragment, or `None` when no fragment ends below the anchor.
    element: Option<usize>,
    below_fragment: f64,
    /// Whether the anchor lies in the ink of the fragment outside its box, which keeps it within the
    /// ink or the box of the fragment that replaces it.
    is_in_ink: bool,
}

/// A part of the height of an element, from 0 to 1.
///
/// The text moves within an element about as the height of the element changes, so the anchor stays
/// close to its text while only the estimate is known.
#[derive(Clone, Copy, Debug)]
pub(super) struct ElementPart {
    block: BlockVersion,
    element: usize,
    part: f64,
    /// The anchor when the part was found.
    anchor: f64,
}

/// A fragment with the block that holds it.
type Owned<'a, T> = (&'a Block<T>, usize, &'a PlacedFragment<T>);

impl<T> DocumentLayout<T> {
    /// Returns where the anchor is, or `None` when it is at the top of the document or above it.
    ///
    /// If the anchor lies in estimated space, it follows the first fragment or view below it in the
    /// visible area. That space is a block without fragments, the estimated end of a block, or the
    /// space above a block whose top is estimated. Blocks that get their heights above that text then
    /// grow or shrink at their top, so the text in view does not move.
    ///
    /// The visible area ends at `visible_bottom`, or at the height that the view set.
    pub(super) fn locate_anchor(&self, visible_bottom: Option<f64>) -> Option<AnchorPlace> {
        let anchor = self.anchor;
        if anchor.is_nan() || anchor <= 0.0 {
            return None;
        }
        let below = AnchorPlace::Below {
            height: self.height,
        };
        if anchor >= self.height {
            return Some(below);
        }
        if let Some(part) = self.anchor_in_element
            && part.anchor.total_cmp(&anchor).is_eq()
            && self.awaits_element(&part)
        {
            return Some(AnchorPlace::InElement(part));
        }
        if let Some(place) = self.locate_anchor_in_ink() {
            return Some(place);
        }
        let index = self.first_block_below(anchor);
        let Some(block) = self.blocks.get(index) else {
            return Some(below);
        };
        let bottom = visible_bottom.unwrap_or(anchor + self.visible_height);
        if anchor < block.top {
            let has_estimated_top = block.fragments.is_empty() || block.first_fragment > 0;
            let text = (!block.is_in_view() && has_estimated_top)
                .then(|| self.locate_anchor_above_text(index, bottom))
                .flatten();
            return Some(text.unwrap_or_else(|| self.above_text(block)));
        }
        let position = block.first_fragment_below(anchor);
        let placed = block.fragments.get(position);
        if placed.is_none()
            && !block.is_in_view()
            && let Some(text) = self.locate_anchor_above_text(index + 1, bottom)
        {
            return Some(text);
        }
        Some(AnchorPlace::Inside(AnchorInBlock {
            block: BlockVersion::new(block),
            below_block: anchor - block.top,
            element: placed.map(|_| block.first_fragment + position),
            below_fragment: anchor - block.top - placed.map_or(0.0, |placed| placed.offset),
            is_in_ink: false,
        }))
    }

    fn above_text(&self, block: &Block<T>) -> AnchorPlace {
        AnchorPlace::AboveText {
            block: BlockVersion::new(block),
            below_padding: self.anchor - block.top + self.padding(block).top,
        }
    }

    /// Returns where the anchor is as a part of the height of the element that holds it, or what
    /// [`locate_anchor`](Self::locate_anchor) returns when no fragment holds it or the block no
    /// longer has the element.
    pub(super) fn locate_anchor_in_element(&self) -> Option<AnchorPlace> {
        let place = self.locate_anchor(None);
        let Some(AnchorPlace::Inside(inside)) = place else {
            return place;
        };
        let block = self.index(inside.block.id).map(|index| &self.blocks[index]);
        let element = inside.element;
        let Some((element, block)) = element.zip(block) else {
            return place;
        };
        let Some(placed) = block
            .fragment(element)
            .filter(|_| element < block.elements.len())
        else {
            return place;
        };
        let height = placed.metrics().height;
        let part = if height > 0.0 {
            (inside.below_fragment / height).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Some(AnchorPlace::InElement(ElementPart {
            block: inside.block,
            element,
            part,
            anchor: self.anchor,
        }))
    }

    /// Returns whether the element that holds the anchor waits for its fragment at the width and in
    /// the style of the document.
    fn awaits_element(&self, part: &ElementPart) -> bool {
        let index = self.index_of_version(part.block.id, part.block.version);
        let block = index.map(|index| &self.blocks[index]);
        block.is_some_and(|block| {
            let is_current = block
                .fragments_width
                .is_some_and(|width| width.total_cmp(&self.width).is_eq())
                && Arc::ptr_eq(self.style_of(block), &self.style);
            part.element < block.elements.len()
                && (!is_current || block.fragment(part.element).is_none())
        })
    }

    /// Returns where the anchor is in a fragment whose ink reaches above or below its box to the
    /// anchor, if that ink holds the anchor.
    ///
    /// Of the fragments whose boxes or ink reach the anchor, it belongs to the one that a point
    /// there belongs to. The anchor then keeps its distance to that fragment while it changes,
    /// because the document places its neighbors clear of its ink.
    fn locate_anchor_in_ink(&self) -> Option<AnchorPlace> {
        let overflow = &self.ink_overflow;
        if overflow.above <= 0.0 && overflow.below <= 0.0 {
            return None;
        }
        let anchor = self.anchor;
        let mut owner: Option<Owned<'_, T>> = None;
        let start = anchor - overflow.below;
        let end = start + (overflow.below + overflow.above);
        let first = self.first_block_below(start);
        for block in self.blocks[first..]
            .iter()
            .take_while(|block| block.top < end)
        {
            let first = block.first_fragment_below(start);
            for (index, placed) in block.fragments.iter().enumerate().skip(first) {
                if block.top + placed.offset >= end {
                    break;
                }
                let (top, bottom) = vertical_extent(block.top + placed.offset, placed.metrics());
                let is_held =
                    owner.is_some_and(|upper| upper_holds(anchor, upper, (block, index, placed)));
                if bottom > anchor && top < anchor && !is_held {
                    owner = Some((block, index, placed));
                }
            }
        }
        let (block, position, placed) = owner?;
        let top = block.top + placed.offset;
        if anchor >= top && anchor < top + placed.metrics().height {
            return None;
        }
        Some(AnchorPlace::Inside(AnchorInBlock {
            block: BlockVersion::new(block),
            below_block: anchor - block.top,
            element: Some(block.first_fragment + position),
            below_fragment: anchor - top,
            is_in_ink: true,
        }))
    }

    /// Returns where the anchor is above the first fragment or view from a block on, if its box or
    /// ink starts above the bottom of the visible area.
    ///
    /// The blocks before that text have no fragments. The ink of later ones never rises into such a
    /// block, because the document places them clear of it.
    fn locate_anchor_above_text(&self, start: usize, bottom: f64) -> Option<AnchorPlace> {
        for block in self.blocks.get(start..)? {
            if block.top - self.ink_overflow.above >= bottom {
                return None;
            }
            if let Some(first) = block.fragments.first() {
                let rise = first.metrics().ink.map_or(0.0, |(top, _)| top.min(0.0));
                return (block.top + first.offset + rise < bottom).then(|| {
                    AnchorPlace::Inside(AnchorInBlock {
                        block: BlockVersion::new(block),
                        below_block: self.anchor - block.top,
                        element: Some(block.first_fragment),
                        below_fragment: self.anchor - block.top - first.offset,
                        is_in_ink: false,
                    })
                });
            }
            if block.top >= bottom {
                return None;
            }
            if block.is_in_view() {
                return Some(self.above_text(block));
            }
        }
        None
    }

    /// Moves the anchor with the content that it was at, and records how far it moved.
    pub(super) fn report(&mut self, place: Option<AnchorPlace>, host: &mut dyn Host) {
        let shift = place.map_or(0.0, |place| self.anchor_shift(&place, host));
        self.anchor += shift;
        self.anchor_in_element = match place {
            Some(AnchorPlace::InElement(part)) => {
                let anchor = self.anchor;
                Some(ElementPart { anchor, ..part }).filter(|part| self.awaits_element(part))
            }
            _ => None,
        };
        if place.is_some_and(|place| !matches!(place, AnchorPlace::Below { .. })) {
            self.pixel_origin += shift;
        }
        self.notify(shift);
    }

    /// Returns how far the content at an earlier place of the anchor has moved down.
    fn anchor_shift(&mut self, place: &AnchorPlace, host: &mut dyn Host) -> f64 {
        let block = match place {
            AnchorPlace::Below { height } => return self.height - height,
            AnchorPlace::Inside(inside) => inside.block,
            AnchorPlace::InElement(part) => part.block,
            AnchorPlace::AboveText { block, .. } => *block,
        };
        let Some(index) = self.index_of_version(block.id, block.version) else {
            return 0.0;
        };
        let anchor = self.anchor;
        let block = &self.blocks[index];
        match place {
            AnchorPlace::Below { .. } => 0.0,
            AnchorPlace::AboveText { below_padding, .. } => {
                block.top - self.padding(block).top + below_padding - anchor
            }
            AnchorPlace::Inside(inside) => {
                let placed = inside.element.and_then(|element| block.fragment(element));
                let Some(placed) = placed else {
                    return block.top + inside.below_block.min(block.height()) - anchor;
                };
                let metrics = placed.metrics();
                let (top, bottom) = metrics.ink.unwrap_or_default();
                let reach = metrics.height.max(bottom);
                let rise = if inside.is_in_ink {
                    top.min(0.0)
                } else {
                    inside.below_fragment
                };
                block.top + placed.offset + inside.below_fragment.max(rise).min(reach) - anchor
            }
            AnchorPlace::InElement(ElementPart { element, part, .. }) => {
                if *element >= block.elements.len() {
                    return 0.0;
                }
                let block_top = block.top;
                let (top, height) = if let Some(placed) = block.fragment(*element) {
                    (placed.offset, placed.metrics().height)
                } else {
                    let top = self.element_top(index, *element, host);
                    (top, self.element_top(index, element + 1, host) - top)
                };
                let top = block_top + top - anchor;
                whole_shift(top + part * height, top..top + height)
            }
        }
    }
}

/// Rounds how far the anchor moves to a place in an element, whose heights count from the anchor.
///
/// Whole distances keep the text sharp on a host whose lengths are whole pixels. The anchor can
/// itself be a fraction, as a scroll position is. Half a point always goes down, so that an anchor
/// that has reached its place stays there at the next change. It stays inside the element, because
/// it would otherwise go on following this one while a view shows the element beside it.
pub(super) fn whole_shift(shift: f64, element: Range<f64>) -> f64 {
    let rounded = (shift + 0.5).floor();
    if rounded < element.start {
        rounded + 1.0
    } else if rounded >= element.end && !element.is_empty() {
        rounded - 1.0
    } else {
        rounded
    }
}

/// Returns the heights that the box and the ink of a fragment span together, for a box that starts
/// at `top`.
pub(super) fn vertical_extent(top: f64, fragment: &FragmentMetrics) -> (f64, f64) {
    let (ink_top, ink_bottom) = fragment.ink.unwrap_or_default();
    (
        top + ink_top.min(0.0),
        top + fragment.height.max(ink_bottom),
    )
}

/// Returns whether a height that two fragments reach belongs to the upper one.
///
/// The ink of each fragment belongs to it, and the rest of the heights that both reach go by their
/// boxes. So do the heights where the ink of both overlaps by more than [`INK_TOLERANCE`], as that of
/// box-drawing characters does.
fn upper_holds<T>(height: f64, upper: Owned<'_, T>, lower: Owned<'_, T>) -> bool {
    let (upper_top, upper_metrics) = (upper.0.top + upper.2.offset, upper.2.metrics());
    let (lower_top, lower_metrics) = (lower.0.top + lower.2.offset, lower.2.metrics());
    let box_bottom = upper_top + upper_metrics.height;
    let upper_ink = upper_top
        + upper_metrics
            .ink
            .map_or(upper_metrics.height, |(_, bottom)| bottom);
    let lower_ink = lower_top + lower_metrics.ink.map_or(0.0, |(top, _)| top);
    let bottom = if upper_ink <= lower_ink + INK_TOLERANCE {
        box_bottom.max(upper_ink).min(lower_ink)
    } else {
        box_bottom.max(lower_ink).min(upper_ink)
    };
    height < bottom
}
