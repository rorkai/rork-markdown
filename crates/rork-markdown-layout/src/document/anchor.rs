//! The place of the reader, which a change keeps where it is.

use std::ops::Range;

use super::block::{Block, PlacedFragment};
use super::{DocumentLayout, Fragment, FragmentMetrics, Host, INK_TOLERANCE};
use crate::fragment::{FragmentLines, LineStart};

/// How far the anchor can move without a scroll, in the unit of the layout.
///
/// Hosts round the offsets of their scroll views, so a line at the anchor can also start this much
/// above it.
pub(super) const ANCHOR_TOLERANCE: f64 = 1.0;

/// Where the anchor is before a change.
#[derive(Clone, Copy, Debug)]
pub(super) enum AnchorPlace {
    /// The anchor lies in a block, or above it in blocks without fragments or in ink that rises from
    /// it.
    Inside(AnchorInBlock),
    /// The anchor lies in or above an element that gets another layout.
    InElement(PlaceInElement),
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
            Self::InElement(place) => Some(place.block.id),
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

/// The place of the anchor in or above an element that gets another layout.
///
/// A reader reads on from the first line that starts at the anchor or below it, so that line keeps
/// its distance from the anchor. The lines above it break at new places and can move.
#[derive(Clone, Copy, Debug)]
pub(super) struct PlaceInElement {
    block: BlockVersion,
    element: usize,
    /// The anchor when the document found this place, moved with it since.
    ///
    /// The distances count from here. The host can have moved the anchor by less than
    /// [`ANCHOR_TOLERANCE`] since.
    anchor: f64,
    /// The part of the height of the element above the anchor, from 0 to 1.
    ///
    /// The text moves within an element about as the height of the element changes, so the anchor
    /// stays close to its text while only the estimate is known.
    part: f64,
    /// How far the anchor lies above the element, or 0 if it does not.
    above: f64,
    /// The text that the reader reads on from, or `None` for an element without lines.
    text: Option<ReadText>,
}

/// The text that a reader reads on from.
#[derive(Clone, Copy, Debug)]
struct ReadText {
    /// The offset where its line started when the document found it, or `None` for the end of the
    /// element.
    start: Option<u32>,
    /// Its distance from the anchor.
    ///
    /// The anchor moves by whole numbers only. This is the distance before that, so that many new
    /// widths do not add up to a move.
    below_anchor: f64,
}

impl ReadText {
    /// Returns the first line of a fragment that starts less than [`ANCHOR_TOLERANCE`] above an
    /// anchor or below it, or the end of the fragment when every line starts above it.
    ///
    /// The anchor counts from the top of the fragment. The result is `None` without lines.
    fn new<T: FragmentLines>(fragment: &Fragment<T>, anchor: f64) -> Option<Self> {
        let line = lines(fragment).find(|line| line.top > anchor - ANCHOR_TOLERANCE);
        let start = line.map(|line| line.text_start);
        Some(Self {
            start,
            below_anchor: top_of(start, fragment)? - anchor,
        })
    }

    /// Returns where the anchor belongs in a layout, from the top of the fragment, or `None` if the
    /// layout has no lines.
    fn anchor_in<T: FragmentLines>(&self, fragment: &Fragment<T>) -> Option<f64> {
        Some(top_of(self.start, fragment)? - self.below_anchor)
    }
}

/// Returns the lines of a fragment that start in its box.
fn lines<T: FragmentLines>(fragment: &Fragment<T>) -> impl Iterator<Item = LineStart> {
    let heights = 0.0..=fragment.metrics.height;
    let lines = fragment.value.iter().flat_map(T::line_starts);
    lines.filter(move |line| heights.contains(&line.top))
}

/// Returns the top of the line that holds an offset, or the height of the fragment without an
/// offset.
///
/// The result is `None` without lines. The last line stands in for a line that streamed text took
/// out of the element again, as the header of a table.
fn top_of<T: FragmentLines>(start: Option<u32>, fragment: &Fragment<T>) -> Option<f64> {
    let mut lines = lines(fragment);
    let first = lines.next()?;
    let Some(start) = start else {
        return Some(fragment.metrics.height);
    };
    let line = lines.take_while(|line| line.text_start <= start).last();
    Some(line.unwrap_or(first).top)
}

/// The text that the reader reads on from in an element without its lines.
#[derive(Clone, Copy, Debug)]
pub(super) struct DiscardedText {
    block: BlockVersion,
    element: usize,
    /// The distance from the top of the element to the anchor.
    from_top: f64,
    text: ReadText,
}

impl PlaceInElement {
    /// Returns whether an anchor that the host sets is still at this place.
    ///
    /// A list view can move the anchor away and back while its rows take their heights, so only the
    /// next change of the document counts and not each anchor that the host sets.
    fn holds(&self, anchor: f64) -> bool {
        (anchor - self.anchor).abs() < ANCHOR_TOLERANCE
    }
}

/// A fragment with the block that holds it.
type Owned<'a, T> = (&'a Block<T>, usize, &'a PlacedFragment<T>);

impl<T: FragmentLines> DocumentLayout<T> {
    /// Returns where the anchor is, or `None` when it is at the top of the document or above it.
    ///
    /// If the anchor lies in estimated space, it follows the first fragment or view below it in the
    /// visible area. That space is a block without fragments, the estimated start or end of a block,
    /// or the space above a block whose top is estimated. Blocks that get their heights above that
    /// text then grow or shrink at their top, so the text in view does not move. Without such text,
    /// the anchor keeps its distance to the top of its block.
    ///
    /// The visible area ends at `visible_bottom`, or at the height that the view set. If that height
    /// is 0, nothing tells which text is in view. The anchor then follows the next fragment of its
    /// block, however far below it lies.
    ///
    /// In an element whose images wait for other boxes, the anchor follows the first line that
    /// starts below it, or else the end of the element.
    pub(super) fn locate_anchor(&self, visible_bottom: Option<f64>) -> Option<AnchorPlace> {
        let place = self.locate_anchor_by_fragment(visible_bottom);
        if let Some(AnchorPlace::Inside(AnchorInBlock { block, element, .. })) = place
            && let Some(element) = element
            && self.awaits_images(block, element)
            && let Some(place) = self.place_in_element(block, element, self.anchor, None)
        {
            return Some(AnchorPlace::InElement(place));
        }
        place
    }

    /// Returns whether an element shows the boxes that its images had before the last change of
    /// them.
    fn awaits_images(&self, block: BlockVersion, element: usize) -> bool {
        let Some(index) = self.index_of_version(block.id, block.version) else {
            return false;
        };
        let block = &self.blocks[index];
        let element = block.elements.items().get(element);
        element.is_some_and(|element| element.has_images)
            && block.shown_revision < block.images_revision
    }

    /// Returns what [`locate_anchor`](Self::locate_anchor) does for images that keep their boxes.
    fn locate_anchor_by_fragment(&self, visible_bottom: Option<f64>) -> Option<AnchorPlace> {
        let anchor = self.anchor;
        if let Some(place) = self.anchor_in_element
            && place.holds(anchor)
            && self.awaits_element(&place)
        {
            return Some(AnchorPlace::InElement(place));
        }
        if let Some(read) = self.reader_place
            && read.holds(anchor)
            && let Some(place) = self.anchor_from_element(&read)
        {
            return Some(place);
        }
        if anchor.is_nan() || anchor <= 0.0 {
            return None;
        }
        let below = AnchorPlace::Below {
            height: self.height,
        };
        if anchor >= self.height {
            return Some(below);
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
        let next = block.fragments.get(position);
        let starts_estimated = position == 0 && block.first_fragment > 0 && bottom > anchor;
        let is_in_estimated_space =
            next.is_none_or(|placed| starts_estimated && anchor < block.top + placed.offset);
        if is_in_estimated_space
            && !block.is_in_view()
            && let Some(text) =
                self.locate_anchor_above_text(index + usize::from(next.is_none()), bottom)
        {
            return Some(text);
        }
        let placed = next.filter(|_| !is_in_estimated_space);
        Some(AnchorPlace::Inside(AnchorInBlock {
            block: BlockVersion::new(block),
            below_block: anchor - block.top,
            element: placed.map(|_| block.first_fragment + position),
            below_fragment: anchor - block.top - placed.map_or(0.0, |placed| placed.offset),
            is_in_ink: false,
        }))
    }

    /// Returns where the anchor is from the fragment that the reader reads on from, which can start
    /// below it.
    ///
    /// The result is `None` when the element has no fragment or ends above the anchor, which a
    /// small scroll can do.
    fn anchor_from_element(&self, place: &PlaceInElement) -> Option<AnchorPlace> {
        let index = self.index_of_version(place.block.id, place.block.version)?;
        let block = &self.blocks[index];
        let placed = block.fragment(place.element)?;
        if place.element == 0 && self.anchor < block.top {
            return Some(self.above_text(block));
        }
        let below_fragment = self.anchor - block.top - placed.offset;
        (below_fragment < placed.metrics().height).then_some(AnchorPlace::Inside(AnchorInBlock {
            block: place.block,
            below_block: self.anchor - block.top,
            element: Some(place.element),
            below_fragment,
            is_in_ink: false,
        }))
    }

    fn above_text(&self, block: &Block<T>) -> AnchorPlace {
        AnchorPlace::AboveText {
            block: BlockVersion::new(block),
            below_padding: self.anchor - block.top + self.padding(block).top,
        }
    }

    /// Returns where the anchor is in or above the element with the text that the reader reads on
    /// from, or what [`locate_anchor`](Self::locate_anchor) returns when no fragment holds or
    /// follows the anchor or the block no longer has the element.
    ///
    /// The text is the one from before an earlier new width if the reader has not scrolled since. A
    /// line at a larger width can begin earlier in the text, so a phone that turns and turns back
    /// would otherwise move the text by a line each time.
    pub(super) fn locate_anchor_by_text(&self) -> Option<AnchorPlace> {
        if let Some(place) = self.locate_followed_text() {
            return Some(AnchorPlace::InElement(place));
        }
        let place = self.locate_anchor(None);
        let (block, element) = match place {
            Some(AnchorPlace::Inside(inside)) => (inside.block, inside.element),
            Some(AnchorPlace::AboveText { block, .. }) => (block, Some(0)),
            _ => return place,
        };
        element
            .and_then(|element| self.place_in_element(block, element, self.anchor, None))
            .map_or(place, |place| Some(AnchorPlace::InElement(place)))
    }

    /// Returns the place of the text that the document follows since an earlier new width, or `None`
    /// if the reader has scrolled since or the text has moved in its element.
    fn locate_followed_text(&self) -> Option<PlaceInElement> {
        let place = self.reader_place?;
        if !place.holds(self.anchor) {
            return None;
        }
        self.place_in_element(place.block, place.element, place.anchor, Some(place.text?))
    }

    /// Returns the place of the line that the reader reads on from, or `None` when that line is not
    /// known.
    ///
    /// The element that holds the anchor or comes next below it can have no lines, or only an
    /// estimated height. A line further down says nothing about the place of the reader, because
    /// it moves when that height becomes exact. A line that the document follows already counts
    /// wherever it is, because a larger width can move it further below the anchor.
    pub(super) fn locate_line_at_anchor(&self) -> Option<AnchorPlace> {
        let followed = self.locate_followed_text();
        if let Some(line) = followed.filter(|line| line.text.is_some()) {
            return Some(AnchorPlace::InElement(line));
        }
        let place = self.locate_anchor_by_text()?;
        let AnchorPlace::InElement(line) = place else {
            return None;
        };
        let holds_anchor = line.above <= 0.0;
        (line.text.is_some() && (holds_anchor || self.comes_next(&line))).then_some(place)
    }

    /// Returns whether an element below the anchor has only elements above it that end above the
    /// anchor.
    fn comes_next(&self, place: &PlaceInElement) -> bool {
        let index = self.first_block_below(self.anchor);
        self.blocks.get(index).is_some_and(|block| {
            block.id == place.block.id
                && (place.element == 0 || block.fragment(place.element - 1).is_some())
        })
    }

    /// Returns the place of an anchor in or above an element, or `None` when the element has no
    /// fragment or the latest text of the block does not have it.
    ///
    /// `earlier` is what the reader read on from before an earlier new width. The result is also
    /// `None` when that text has moved in the element since, as in another style.
    fn place_in_element(
        &self,
        block: BlockVersion,
        element: usize,
        anchor: f64,
        earlier: Option<ReadText>,
    ) -> Option<PlaceInElement> {
        let index = self.index_of_version(block.id, block.version)?;
        let holder = &self.blocks[index];
        if element >= holder.elements.len() {
            return None;
        }
        let placed = holder.fragment(element)?;
        let height = placed.metrics().height;
        let from_top = anchor - holder.top - placed.offset;
        let text = if placed.fragment.value.is_none() {
            self.discarded_text(block, element, from_top)
        } else if let Some(text) = earlier {
            let expected = text.anchor_in(&placed.fragment)?;
            if (from_top - expected).abs() >= ANCHOR_TOLERANCE {
                return None;
            }
            Some(text)
        } else {
            ReadText::new(&placed.fragment, from_top)
        };
        Some(PlaceInElement {
            block,
            element,
            anchor,
            part: if height > 0.0 {
                (from_top / height).clamp(0.0, 1.0)
            } else {
                0.0
            },
            above: (-from_top).max(0.0),
            text,
        })
    }

    /// Keeps the text that the reader reads on from, before its element loses its lines.
    ///
    /// Without such text, the document keeps the one from before only while its element still lacks
    /// its lines. The element can otherwise have another layout by now.
    pub(super) fn keep_text_at_anchor(&mut self) {
        let earlier = self.discarded_text.filter(|earlier| {
            let index = self.index_of_version(earlier.block.id, earlier.block.version);
            let placed = index.and_then(|index| self.blocks[index].fragment(earlier.element));
            placed.is_some_and(|placed| placed.fragment.value.is_none())
        });
        self.discarded_text = self.text_to_discard().or(earlier);
    }

    fn text_to_discard(&self) -> Option<DiscardedText> {
        let Some(AnchorPlace::InElement(place)) = self.locate_anchor_by_text() else {
            return None;
        };
        let index = self.index_of_version(place.block.id, place.block.version)?;
        let block = &self.blocks[index];
        let placed = block.fragment(place.element)?;
        Some(DiscardedText {
            block: place.block,
            element: place.element,
            from_top: place.anchor - block.top - placed.offset,
            text: place.text?,
        })
    }

    /// Returns the text that the reader reads on from in an element without its lines, or `None` if
    /// the anchor was at another place when the element lost them.
    fn discarded_text(
        &self,
        block: BlockVersion,
        element: usize,
        from_top: f64,
    ) -> Option<ReadText> {
        let discarded = self.discarded_text.filter(|discarded| {
            discarded.block == block
                && discarded.element == element
                && (discarded.from_top - from_top).abs() < ANCHOR_TOLERANCE
        })?;
        let text = discarded.text;
        Some(ReadText {
            below_anchor: text.below_anchor + discarded.from_top - from_top,
            ..text
        })
    }

    /// Returns whether the element at the anchor waits for its fragment at the width and in the
    /// style of the document.
    fn awaits_element(&self, place: &PlaceInElement) -> bool {
        let index = self.index_of_version(place.block.id, place.block.version);
        let block = index.map(|index| &self.blocks[index]);
        block.is_some_and(|block| {
            place.element < block.elements.len()
                && (self.has_earlier_layout(block) || block.fragment(place.element).is_none())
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
                let place = (block.top + placed.offset, placed.metrics());
                let (top, bottom) = vertical_extent(place.0, place.1);
                let is_held = owner.is_some_and(|(block, _, upper)| {
                    upper_holds(anchor, (block.top + upper.offset, upper.metrics()), place)
                });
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
        let earlier = self.reader_place.filter(|read| read.holds(self.anchor));
        let read = match place {
            Some(AnchorPlace::InElement(place)) => Some(place),
            Some(AnchorPlace::Inside(AnchorInBlock { block, element, .. })) => {
                earlier.filter(|read| read.block == block && Some(read.element) == element)
            }
            Some(AnchorPlace::AboveText { block, .. }) => {
                earlier.filter(|read| read.block == block && read.element == 0)
            }
            _ => None,
        };
        let elsewhere = self.reader_place_elsewhere(host);
        self.anchor += shift;
        self.reader_place = read
            .map(|place| PlaceInElement {
                anchor: place.anchor + shift,
                ..place
            })
            .or(elsewhere);
        self.anchor_in_element = self
            .reader_place
            .filter(|_| matches!(place, Some(AnchorPlace::InElement(_))))
            .filter(|place| self.awaits_element(place));
        if place.is_some_and(|place| !matches!(place, AnchorPlace::Below { .. })) {
            self.pixel_origin += shift;
        }
        self.notify(shift);
    }

    /// Returns the place of the text that the document follows, moved with that text, if the anchor is
    /// somewhere else.
    ///
    /// A list view moves its offset for the new height of a row before it moves the rows below. The anchor is
    /// somewhere else until then, and the document can change in between. Once the anchor is back, the reader
    /// still reads on from the same text. A scroll of the reader does no harm, because the text only counts where
    /// the anchor is.
    fn reader_place_elsewhere(&mut self, host: &mut dyn Host) -> Option<PlaceInElement> {
        let place = self.reader_place.filter(|read| !read.holds(self.anchor))?;
        let index = self.index_of_version(place.block.id, place.block.version)?;
        self.blocks[index].fragment(place.element)?;
        let shift = self.anchor_shift(&AnchorPlace::InElement(place), host);
        Some(PlaceInElement {
            anchor: place.anchor + shift,
            ..place
        })
    }

    /// Returns how far the content at an earlier place of the anchor has moved down.
    pub(super) fn anchor_shift(&mut self, place: &AnchorPlace, host: &mut dyn Host) -> f64 {
        let block = match place {
            AnchorPlace::Below { height } => return self.height - height,
            AnchorPlace::Inside(inside) => inside.block,
            AnchorPlace::InElement(place) => place.block,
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
            AnchorPlace::InElement(place) => {
                let element = place.element;
                if element >= block.elements.len() {
                    return 0.0;
                }
                let block_top = block.top;
                let (top, height) = if let Some(placed) = block.fragment(element) {
                    let height = placed.metrics().height;
                    let top = block_top + placed.offset;
                    let text = place.text.as_ref();
                    if let Some(from_top) = text.and_then(|text| text.anchor_in(&placed.fragment)) {
                        return (top + from_top - place.anchor + 0.5).floor();
                    }
                    (top, height)
                } else {
                    let top = self.element_top(index, element, host);
                    let height = self.element_top(index, element + 1, host) - top;
                    (block_top + top, height)
                };
                let top = top - place.anchor;
                let shift = top + place.part * height - place.above;
                if place.above > 0.0 {
                    (shift + 0.5).floor()
                } else {
                    whole_shift(shift, top..top + height)
                }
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
/// boxes. So do the heights where the ink of both [overlaps](inks_overlap). Each fragment comes with
/// the top of its box.
pub(super) fn upper_holds(
    height: f64,
    upper: (f64, &FragmentMetrics),
    lower: (f64, &FragmentMetrics),
) -> bool {
    let box_bottom = upper.0 + upper.1.height;
    let (upper_ink, lower_ink) = ink_edges(upper, lower);
    let bottom = if inks_overlap(upper, lower) {
        box_bottom.max(lower_ink).min(upper_ink)
    } else {
        box_bottom.max(upper_ink).min(lower_ink)
    };
    height < bottom
}

/// Returns whether the ink of two fragments overlaps by more than [`INK_TOLERANCE`], as that of
/// box-drawing characters does.
pub(super) fn inks_overlap(upper: (f64, &FragmentMetrics), lower: (f64, &FragmentMetrics)) -> bool {
    let (upper_ink, lower_ink) = ink_edges(upper, lower);
    upper_ink > lower_ink + INK_TOLERANCE
}

/// Returns the bottom of the upper fragment's ink and the top of the lower fragment's ink.
fn ink_edges(upper: (f64, &FragmentMetrics), lower: (f64, &FragmentMetrics)) -> (f64, f64) {
    let upper_ink = upper.1.ink.map_or(upper.1.height, |(_, bottom)| bottom);
    let lower_ink = lower.1.ink.map_or(0.0, |(top, _)| top);
    (upper.0 + upper_ink, lower.0 + lower_ink)
}
