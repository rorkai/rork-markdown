//! What a touch in a document means, which is a link, the box of a task or neither.

use std::ops::Range;

use rork_markdown_core::RecordKind;

use super::anchor::{inks_overlap, upper_holds, vertical_extent};
use super::{DocumentLayout, FragmentId, FragmentPlace};
use crate::block_text::{BlockText, DrawnShape, IS_TASK, Link, TextMarkerKind};
use crate::font_state::ElementLayout;

/// A rectangle by its edges.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    /// The left edge.
    pub left: f64,
    /// The top.
    pub top: f64,
    /// The right edge.
    pub right: f64,
    /// The bottom.
    pub bottom: f64,
}

impl Frame {
    /// Returns whether a point lies in the rectangle.
    ///
    /// Points on the left edge and on the top belong to it, and those on the right edge and on the
    /// bottom do not. A point between two rectangles that touch therefore lies in one of them.
    #[must_use]
    pub fn contains(&self, x: f64, y: f64) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    pub(super) fn moved(self, right: f64, down: f64) -> Self {
        Self {
            left: self.left + right,
            top: self.top + down,
            right: self.right + right,
            bottom: self.bottom + down,
        }
    }

    /// Returns the rectangle without what lies left or right of some columns.
    pub(super) fn within(self, columns: &Range<f64>) -> Self {
        Self {
            left: self.left.max(columns.start),
            right: self.right.min(columns.end),
            ..self
        }
    }

    /// Returns the distance from a point to the closest point of the rectangle, which is 0 inside.
    fn distance(&self, x: f64, y: f64) -> f64 {
        let beside = (self.left - x).max(x - self.right).max(0.0);
        let above = (self.top - y).max(y - self.bottom).max(0.0);
        beside.hypot(above)
    }
}

/// The box of a task beside the text of its item.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TaskBox {
    /// The offset in UTF-16 code units of the source where the marker of the task starts, such as
    /// `[ ]`.
    pub marker_start: u32,
    /// Whether the box has a check mark.
    pub is_checked: bool,
    /// Where the box lies, from the top left corner of its fragment. Its top is a whole number.
    pub frame: Frame,
    /// The edge of the item's text that faces the box, which is the left one unless the text runs
    /// from right to left.
    pub text_edge: f64,
    /// Whether the text runs from right to left, so that the box lies right of it.
    pub is_right_to_left: bool,
}

impl TaskBox {
    /// Returns where a touch can mean the box, from the top left corner of its fragment.
    ///
    /// The area ends where the text of the item starts, so on the other side it can reach past the
    /// edge of the document. It is as large as the box and the space beside it, and at least
    /// `shortest_side` wide and high. The areas of close boxes overlap, and text can lie in them.
    fn touch_area(&self, shortest_side: f64) -> Frame {
        let far = if self.is_right_to_left {
            self.frame.right - self.text_edge
        } else {
            self.text_edge - self.frame.left
        };
        let width = far.max(shortest_side);
        let height = (self.frame.bottom - self.frame.top).max(shortest_side);
        let top = f64::midpoint(self.frame.top, self.frame.bottom) - height / 2.0;
        let left = if self.is_right_to_left {
            self.text_edge
        } else {
            self.text_edge - width
        };
        Frame {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    /// Returns the part of its line that the box takes, up to the text of the item.
    fn columns(&self) -> Range<f64> {
        if self.is_right_to_left {
            self.text_edge..self.frame.right
        } else {
            self.frame.left..self.text_edge
        }
    }
}

/// A part of a link on one line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LinkPart {
    /// The index of the link.
    pub(super) link: usize,
    /// The index of the line.
    pub(super) line: usize,
    /// The heights that the line holds and the columns that the link takes there.
    pub(super) frame: Frame,
}

/// The links, the boxes of tasks and the lines of a fragment, for the touches on it.
///
/// Distances count from the top left corner of the fragment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TouchTargets {
    /// The heights that the lines hold and the columns of their text, without the white space at
    /// their ends.
    pub(super) lines: Box<[Frame]>,
    pub(super) links: Box<[Link]>,
    /// The parts of the links, link after link and line after line.
    pub(super) link_parts: Box<[LinkPart]>,
    /// The boxes, each with the index of the line that starts with it.
    pub(super) task_boxes: Box<[(usize, TaskBox)]>,
}

impl TouchTargets {
    /// Finds the links and the boxes of a text that is laid out.
    #[must_use]
    pub fn from_layout(text: &BlockText, layout: &ElementLayout) -> Self {
        let lines = &layout.fragment.lines;
        let link_parts = layout.fragment.links.iter().filter_map(|extent| {
            let (top, bottom) = lines.get(extent.line)?.held;
            Some(LinkPart {
                link: extent.source as usize,
                line: extent.line,
                frame: Frame {
                    left: extent.left,
                    top,
                    right: extent.right,
                    bottom,
                },
            })
        });
        let shapes = text.drawn_shapes();
        let task_boxes = layout.shapes().into_iter().filter_map(|extent| {
            let DrawnShape::Marker(marker) = shapes.get(extent.source as usize)? else {
                return None;
            };
            let TextMarkerKind::TaskBox {
                is_checked,
                source_start,
            } = marker.kind
            else {
                return None;
            };
            let line = lines.get(extent.line)?;
            let (left, text_edge) = if line.is_right_to_left {
                (extent.right - marker.height, extent.left)
            } else {
                (extent.left, extent.right)
            };
            let top = (line.baseline - marker.ascent).round();
            let task_box = TaskBox {
                marker_start: source_start,
                is_checked,
                frame: Frame {
                    left,
                    top,
                    right: left + marker.height,
                    bottom: top + marker.height,
                },
                text_edge,
                is_right_to_left: line.is_right_to_left,
            };
            Some((extent.line, task_box))
        });
        Self {
            lines: lines
                .iter()
                .map(|line| Frame {
                    left: line.left,
                    top: line.held.0,
                    right: line.left + line.width,
                    bottom: line.held.1,
                })
                .collect(),
            links: text.links.as_slice().into(),
            link_parts: link_parts.collect(),
            task_boxes: task_boxes.collect(),
        }
    }

    /// Returns whether a point lies on the text of a line or on the number or the bullet of an
    /// item, but not on the part of a line that a box takes.
    fn has_text(&self, x: f64, y: f64) -> bool {
        self.lines.iter().enumerate().any(|(index, line)| {
            let mut boxes = self.task_boxes.iter();
            line.contains(x, y)
                && !boxes.any(|(line, task_box)| *line == index && task_box.columns().contains(&x))
        })
    }
}

/// What a host keeps for a fragment, when the document finds the links and the boxes in it.
pub trait Touchable {
    /// Returns the links and the boxes of the fragment.
    fn touch_targets(&self) -> &TouchTargets;
}

/// What lies on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CardContent {
    /// The block with this id, or a view of the app in its place.
    Block(u64),
    /// A line that holds a part of a formula wider than the line.
    Line {
        /// The fragment that holds the line.
        fragment: FragmentId,
        /// The index of the line.
        line: usize,
    },
}

/// A card on the screen, which covers the text around it and hides what it scrolls out of sight.
///
/// A host knows its borders and how far the reader scrolled it. Distances count from the top left
/// corner of the document.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedCard {
    /// What lies on the card.
    pub content: CardContent,
    /// Where the card lies, with its borders.
    pub frame: Frame,
    /// The columns between its borders, where its content shows.
    pub columns: Range<f64>,
    /// How far the reader scrolled the card, which is how far its content moved to the left. It is
    /// negative when the content moved to the right.
    pub offset: f64,
}

/// How far a finger can be from the box of a task.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TaskReach {
    /// The shortest side of the area around a box in which a touch can mean the box.
    pub shortest_side: f64,
    /// How far that area can reach past the left edge of the document.
    pub past_left: f64,
    /// How far that area can reach past the right edge of the document.
    pub past_right: f64,
}

/// A link under a touch.
#[derive(Clone, Debug, PartialEq)]
pub struct TouchedLink<'a> {
    /// The fragment that holds the link.
    pub fragment: FragmentId,
    /// The offsets of the link in the text of the fragment, in UTF-16 code units.
    pub range: Range<u32>,
    /// The address, with its backslash escapes and character references resolved.
    pub destination: &'a str,
    /// The parts of the link that show, line after line, from the top left corner of the document.
    pub frames: Vec<Frame>,
}

/// The box of a task that a touch means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchedTaskBox {
    /// The fragment that holds the box.
    pub fragment: FragmentId,
    /// The box, with its place in the fragment.
    pub task_box: TaskBox,
    /// Where the box lies, from the top left corner of the document.
    pub frame: Frame,
    /// Where a touch can mean the box, from the top left corner of the document.
    ///
    /// A touch there means something else on text, on a card and closer to another box.
    pub touch_area: Frame,
}

impl<T: Touchable> DocumentLayout<T> {
    /// Returns the link that a touch means, or `None` when it means none.
    ///
    /// This is the link whose text lies at the point. Without one there, it is the closest link whose
    /// text lies less than `reach` points away, because a finger often lands a little beside a short
    /// link. With a `reach` of 0, only the text at the point counts. A host whose links have a reach
    /// asks without it first and then for the [box](Self::task_box_at) at the point, so that a box
    /// comes before a link beside it. Of links that are equally close, the upper one counts, or the
    /// one that comes first in the text.
    ///
    /// A height belongs to the fragment whose box or ink holds it. Where the box of one fragment and
    /// the ink of another both do, it belongs to the ink, so marks that rise into a link above them
    /// do not open that link. Where the ink of two fragments overlaps, the links of both count.
    ///
    /// `cards` holds the cards up to `reach` points above and below the point, and can hold others. A
    /// link that a card scrolls out of sight does not count. At a point on a card, or on a view of
    /// the app in the place of a block, no link beside the card does either. A link can go on above or
    /// below on a line with a card of its own, so its frames are right only with the cards of all its
    /// lines.
    #[must_use]
    pub fn link_at(
        &self,
        x: f64,
        y: f64,
        reach: f64,
        cards: &[PlacedCard],
    ) -> Option<TouchedLink<'_>> {
        let owners = self.owners(y);
        let covering = cards.iter().find(|card| card.frame.contains(x, y));
        let nearby = self.drawn_in(y - reach..(y + reach).next_up());
        let mut shortest = reach;
        let mut closest = None;
        for place in &nearby {
            let (top, bottom) = vertical_extent(place.top, &place.fragment.metrics);
            let is_at_height = top <= y && y < bottom;
            if is_at_height && owners.iter().all(|owner| owner.id != place.id) {
                continue;
            }
            let targets = place.fragment.value.as_ref().map(T::touch_targets);
            for part in targets.map_or(&[][..], |targets| &targets.link_parts) {
                let (top, bottom) = (place.top + part.frame.top, place.top + part.frame.bottom);
                if y + reach < top || bottom < y - reach {
                    continue;
                }
                let frame = shown_part(place, part, cards);
                let distance = if frame.contains(x, y) {
                    -1.0
                } else if frame.left < frame.right
                    && (covering.is_none() || card_of(place, part, cards) == covering)
                {
                    frame.distance(x, y)
                } else {
                    continue;
                };
                if distance < shortest {
                    shortest = distance;
                    closest = Some((place, part.link));
                }
            }
        }
        let (place, link) = closest?;
        touched_link(place, link, cards)
    }

    /// Returns the fragments whose boxes or ink overlap some heights, from top to bottom.
    fn drawn_in(&self, heights: Range<f64>) -> Vec<FragmentPlace<'_, T>> {
        self.fragments_drawing_in(heights).collect()
    }

    /// Returns the fragments that a height belongs to, as [`link_at`](Self::link_at) describes, from
    /// top to bottom.
    fn owners(&self, y: f64) -> Vec<FragmentPlace<'_, T>> {
        let mut owners: Vec<FragmentPlace<'_, T>> = Vec::new();
        for place in self.drawn_in(y..y.next_up()) {
            if let Some(upper) = owners.last() {
                let upper = (upper.top, &upper.fragment.metrics);
                let lower = (place.top, &place.fragment.metrics);
                if inks_overlap(upper, lower) {
                    owners.push(place);
                    continue;
                }
                if upper_holds(y, upper, lower) {
                    continue;
                }
            }
            owners.clear();
            owners.push(place);
        }
        owners
    }

    /// Returns the box of a task that a touch at a point means, or `None` when it means none.
    ///
    /// This is the closest box whose area holds the point. No box counts on text, on a link or on a
    /// card, because the reader sees something else there. The point can lie beside the document, as
    /// far as `reach` says.
    ///
    /// `cards` holds the cards at the height of the point, and can hold others. The text of a table
    /// or a code block without a card counts like any other text.
    #[must_use]
    pub fn task_box_at(
        &self,
        x: f64,
        y: f64,
        reach: &TaskReach,
        cards: &[PlacedCard],
    ) -> Option<TouchedTaskBox> {
        let half = reach.shortest_side / 2.0;
        let heights = y - half..(y + half).next_up();
        let nearby = self.drawn_in(heights);
        let boxes = nearby.iter().flat_map(|place| {
            let targets = place.fragment.value.iter().map(T::touch_targets);
            let boxes = targets.flat_map(|targets| &targets.task_boxes);
            boxes.map(|(_, task_box)| self.place_task_box(place, task_box, reach))
        });
        let distance = |task_box: &TouchedTaskBox| task_box.frame.distance(x, y);
        let closest = boxes
            .filter(|task_box| task_box.touch_area.contains(x, y))
            .min_by(|first, second| distance(first).total_cmp(&distance(second)))?;
        let is_on_card = |place: &FragmentPlace<'_, T>| {
            let content = CardContent::Block(place.id.block);
            cards.iter().any(|card| card.content == content)
        };
        let is_covered = cards.iter().any(|card| card.frame.contains(x, y))
            || self.owners(y).iter().any(|place| {
                let targets = place.fragment.value.as_ref().map(T::touch_targets);
                !is_on_card(place)
                    && targets.is_some_and(|targets| targets.has_text(x, y - place.top))
            })
            || self.link_at(x, y, 0.0, cards).is_some();
        (!is_covered).then_some(closest)
    }

    /// Returns where the text of the link lies that holds an offset of a fragment, line after line.
    ///
    /// The result is empty without a link there and while the fragment has no layout. `cards` are as
    /// in [`link_at`](Self::link_at), so the places that a card hides are left out.
    #[must_use]
    pub fn link_frames(
        &self,
        fragment: FragmentId,
        offset: u32,
        cards: &[PlacedCard],
    ) -> Vec<Frame> {
        let found = self.fragment(fragment).and_then(|place| {
            let targets = place.fragment.value.as_ref()?.touch_targets();
            let index = targets
                .links
                .partition_point(|link| link.range.end <= offset);
            let link = targets.links.get(index)?;
            let holds = link.range.contains(&offset);
            holds.then(|| frames_of(&place, targets, index, cards))
        });
        found.unwrap_or_default()
    }

    /// Returns where the box of a task lies in the document, or `None` while its fragment has no
    /// layout.
    ///
    /// `marker_start` is that of the [`TaskBox`].
    #[must_use]
    pub fn task_box_frame(&self, fragment: FragmentId, marker_start: u32) -> Option<Frame> {
        let place = self.fragment(fragment)?;
        let targets = place.fragment.value.as_ref()?.touch_targets();
        let boxes = &targets.task_boxes;
        let index =
            boxes.binary_search_by_key(&marker_start, |(_, task_box)| task_box.marker_start);
        Some(boxes[index.ok()?].1.frame.moved(0.0, place.top))
    }

    fn place_task_box(
        &self,
        place: &FragmentPlace<'_, T>,
        task_box: &TaskBox,
        reach: &TaskReach,
    ) -> TouchedTaskBox {
        let area = task_box.touch_area(reach.shortest_side);
        TouchedTaskBox {
            fragment: place.id,
            task_box: *task_box,
            frame: task_box.frame.moved(0.0, place.top),
            touch_area: area
                .moved(0.0, place.top)
                .within(&(-reach.past_left..self.width() + reach.past_right)),
        }
    }
}

impl<T> DocumentLayout<T> {
    /// Returns whether the latest text has a task whose marker starts at an offset of the source,
    /// in UTF-16 code units.
    ///
    /// The task counts even if it is not laid out yet. The call reads every record of the document.
    #[must_use]
    pub fn has_task(&self, marker_start: u32) -> bool {
        let elements = self.blocks.iter().flat_map(|block| block.elements.items());
        let mut records = elements.flat_map(|element| &element.records);
        records.any(|record| {
            record.kind == RecordKind::Item
                && record.flags & IS_TASK != 0
                && record.values[0] == marker_start
        })
    }

    /// Returns whether a block has a link to an address, which is that of a [`TouchedLink`].
    ///
    /// A finger that lifts opens the link that it landed on only then, because the text can change
    /// in between. The link can lie elsewhere by now, and it counts even if it is not laid out yet.
    /// While the document [waits for growth](Self::wait_for_growth), the blocks that the reader
    /// still sees count. The call reads every record of the document.
    #[must_use]
    pub fn has_link(&self, destination: &str) -> bool {
        let mut elements = self.blocks.iter().flat_map(|block| block.elements.items());
        elements.any(|element| {
            element.records.iter().any(|record| {
                record.kind == RecordKind::Link
                    && element.string(record.values[0]) == Some(destination)
            })
        })
    }
}

/// Returns a link of a fragment by its index.
fn touched_link<'a, T: Touchable>(
    place: &FragmentPlace<'a, T>,
    index: usize,
    cards: &[PlacedCard],
) -> Option<TouchedLink<'a>> {
    let targets = place.fragment.value.as_ref()?.touch_targets();
    let link = targets.links.get(index)?;
    Some(TouchedLink {
        fragment: place.id,
        range: link.range.clone(),
        destination: place.fragment.element.string(link.destination)?,
        frames: frames_of(place, targets, index, cards),
    })
}

/// Returns where the reader sees a link of a fragment, line after line.
fn frames_of<T>(
    place: &FragmentPlace<'_, T>,
    targets: &TouchTargets,
    link: usize,
    cards: &[PlacedCard],
) -> Vec<Frame> {
    let first = targets.link_parts.partition_point(|part| part.link < link);
    let parts = targets.link_parts[first..].iter();
    let parts = parts.take_while(|part| part.link == link);
    let frames = parts.map(|part| shown_part(place, part, cards));
    frames.filter(|frame| frame.left < frame.right).collect()
}

/// Returns where the reader sees a part of a link, which has no width when its card hides it.
fn shown_part<T>(place: &FragmentPlace<'_, T>, part: &LinkPart, cards: &[PlacedCard]) -> Frame {
    let frame = part.frame.moved(0.0, place.top);
    card_of(place, part, cards).map_or(frame, |card| {
        frame.moved(-card.offset, 0.0).within(&card.columns)
    })
}

/// Returns the card that a part of a link lies on.
fn card_of<'a, T>(
    place: &FragmentPlace<'_, T>,
    part: &LinkPart,
    cards: &'a [PlacedCard],
) -> Option<&'a PlacedCard> {
    let of = |content| cards.iter().find(|card| card.content == content);
    let of_line = of(CardContent::Line {
        fragment: place.id,
        line: part.line,
    });
    of_line.or_else(|| of(CardContent::Block(place.id.block)))
}
