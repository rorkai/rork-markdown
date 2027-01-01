//! Items that open, close or change their heights over some frames.

use std::collections::HashMap;
use std::f64::consts::TAU;
use std::ops::Range;

use super::section::PlacedItem;
use super::{CollectionLayout, CollectionLayoutChange, Place, Section};

/// How long an item takes to open or to close, in seconds.
const DURATION: f64 = 0.35;

/// The longest time that one step covers, in seconds.
///
/// A late frame then delays the motion. A step for all of its time would show as a jump.
const LONGEST_STEP: f64 = 1.0 / 30.0;

/// How close to its final height an item has to be to take it, in points.
const TOLERANCE: f64 = 0.25;

/// The highest item, as a part of the height of the view, that comes back on the screen when the
/// item below it closes around the reader.
const HIGHEST_TITLE: f64 = 0.25;

/// How a collection takes other sections or sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CollectionUpdate {
    /// The id of the item that stays where the reader sees it, such as the title of a row that opens.
    ///
    /// Without one, the item of an earlier update stays as long as heights change. If there is none,
    /// or if the collection does not have the item before and after, the text at the reader's place
    /// stays. An item that came with other sizes stays only until the next update of the sections.
    pub anchor: Option<u64>,
    /// Whether heights change over some frames.
    ///
    /// A new item opens if its section was there before with one of the items that it has now. An item
    /// that is gone closes if its section is still there with another one. All others come and go at
    /// once, and so does what is outside the view. Items that open or close already go on in any case.
    ///
    /// The items below one with another size follow it to their new places.
    pub is_animated: bool,
}

/// How much of an item shows while it opens or closes.
///
/// The part follows a critically damped spring, so it keeps its speed when the item turns around.
#[derive(Clone, Copy, Debug)]
pub(super) struct Opening {
    /// The part of the height that shows, from 0 to 1.
    part: f64,
    /// The change of the part per second.
    speed: f64,
    /// Whether the item closes, and goes away then.
    pub(super) closes: bool,
    /// The part that showed when the item began to close.
    closing_start: f64,
    /// The height from the top of the item down to the lower edge of the view, which is the one from
    /// the start while the item closes.
    ///
    /// Nobody sees more of the item than that, so a long item opens as fast as one that fits.
    space: f64,
    /// Whether the item turned around after the latest step, while it closed.
    has_reopened: bool,
}

impl Opening {
    /// An item that begins to open.
    pub(super) const CLOSED: Self = Self {
        part: 0.0,
        speed: 0.0,
        closes: false,
        closing_start: 1.0,
        space: 0.0,
        has_reopened: false,
    };

    /// Returns an item that begins to close, or goes on with it.
    fn closing(opening: Option<Self>, space: f64) -> Self {
        let opening = opening.unwrap_or(Self {
            part: 1.0,
            space,
            ..Self::CLOSED
        });
        if opening.closes {
            return opening;
        }
        Self {
            closes: true,
            closing_start: opening.part,
            ..opening
        }
    }

    /// Returns the item once it opens again, or goes on with it.
    pub(super) fn reopened(self) -> Self {
        Self {
            closes: false,
            has_reopened: self.has_reopened || self.closes,
            ..self
        }
    }

    /// Returns the height that shows of an item.
    pub(super) fn shown(&self, height: f64) -> f64 {
        self.part * height.min(self.space)
    }

    /// Takes the space that the view has for the item now.
    ///
    /// The view can have moved while the item closed, and the item then still shows as much as before.
    fn set_space(&mut self, space: f64, height: f64) {
        let scale = height.min(self.space) / height.min(space);
        if std::mem::take(&mut self.has_reopened) && scale.is_finite() {
            self.part = (self.part * scale).min(1.0);
            self.speed *= scale;
        }
        self.space = space;
    }

    /// Whether the item has not begun to open yet.
    fn is_new(&self) -> bool {
        self.part == 0.0 && !self.closes
    }

    fn target(&self) -> f64 {
        if self.closes { 0.0 } else { 1.0 }
    }

    fn advance(&mut self, seconds: f64) {
        let left;
        (left, self.speed) = spring(self.part - self.target(), self.speed, seconds);
        self.part = (self.target() + left).clamp(0.0, 1.0);
    }

    fn is_at_rest(&self, height: f64) -> bool {
        (self.target() - self.part).abs() * height.min(self.space) < TOLERANCE
    }
}

/// How far the height that shows is from the one that the content needs, after the content got
/// another height.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Lag {
    /// The distance, which is less than 0 for content that got higher.
    height: f64,
    /// The change of the distance per second.
    speed: f64,
    /// The largest height of the item that somebody can see, which reaches down to the lower edge of
    /// the view at the latest change if the top of the item stays.
    ///
    /// A large change therefore takes as long as a small one.
    space: f64,
}

impl Lag {
    /// Takes a new height without a change of what shows.
    pub(super) fn note_change(&mut self, shown: f64, height: f64, space: f64) {
        self.space = space.max(0.0);
        self.height = shown.min(self.space) - height.min(self.space);
        self.end_if_close();
    }

    pub(super) fn is_at_rest(&self) -> bool {
        self.height == 0.0
    }

    /// Returns the height that shows of an item.
    pub(super) fn shown(&self, height: f64) -> f64 {
        if self.is_at_rest() {
            return height;
        }
        (height.min(self.space) + self.height).max(0.0)
    }

    fn advance(&mut self, seconds: f64) {
        (self.height, self.speed) = spring(self.height, self.speed, seconds);
        self.end_if_close();
    }

    fn end_if_close(&mut self) {
        if self.height.abs() < TOLERANCE {
            *self = Self::default();
        }
    }
}

/// Returns a distance and its change per second after some time, as a critically damped spring moves
/// it to 0.
fn spring(distance: f64, speed: f64, seconds: f64) -> (f64, f64) {
    let rate = TAU / DURATION;
    let push = speed + rate * distance;
    let decay = (-rate * seconds).exp();
    let distance = (distance + push * seconds) * decay;
    (distance, (speed - rate * push * seconds) * decay)
}

/// Returns the largest height of an item that somebody can see while its height changes.
///
/// Above an item that stays, the lower edge of the item stays and all of it comes past.
pub(super) fn space_of(item: &PlacedItem, index: usize, fixed: Option<usize>, end: f64) -> f64 {
    if fixed.is_some_and(|fixed| index < fixed) {
        f64::INFINITY
    } else {
        end - item.outer_heights().start
    }
}

impl CollectionLayout {
    /// Takes the sections with their items in their order, and opens and closes items as the update
    /// says.
    ///
    /// The rules for ids, sizes, the reader's place and the selection are those of
    /// [`set_sections`](Self::set_sections). An item that closes keeps its place below the item that
    /// was above it until it is closed. It is no longer part of the selection. If it comes back
    /// meanwhile, it opens again from where it is.
    ///
    /// The host calls [`advance_heights`](Self::advance_heights) in each frame until
    /// [`has_moving_heights`](Self::has_moving_heights) returns `false`.
    pub fn update_sections<'a>(
        &mut self,
        sections: impl IntoIterator<Item = Section<'a>>,
        update: CollectionUpdate,
    ) -> CollectionLayoutChange {
        let earlier = self.state();
        let offset = self.offset();
        let earlier_held = self.held.filter(|_| !self.is_held_for_sizes);
        let held = update.anchor.or(earlier_held);
        self.is_held_for_sizes = false;
        let anchor = held.and_then(|id| Some((id, self.item(id)?.top - offset)));
        let place_in_closing = self.place.and_then(|place| {
            let index = *self.indexes.get(&place.id)?;
            let distance = self.distance_in(index, place.distance);
            self.items[index]
                .closes()
                .then_some(Place { distance, ..place })
        });
        let closing = if update.is_animated || self.has_moving_heights {
            EarlierSections::new(self, update.is_animated)
        } else {
            EarlierSections::default()
        };
        self.replace_sections(sections, closing);
        if let Some(place) = place_in_closing
            && self.item(place.id).is_some_and(|item| !item.closes())
        {
            self.place = Some(place);
        }
        self.keep_in_place(anchor);
        self.held = held.filter(|id| self.has_moving_heights && self.indexes.contains_key(id));
        self.open_items_outside_the_view();
        self.change_since(earlier)
    }

    /// Takes the reader to the place where an item lies as far below the top of the view as before.
    pub(super) fn keep_in_place(&mut self, anchor: Option<(u64, f64)>) {
        if let Some((id, top)) = anchor
            && let Some(item) = self.item(id)
        {
            self.place = self.place_of(item.top - top);
        }
    }

    /// Opens at once the new items that lie outside the view after all others are open.
    ///
    /// New items have no height yet, so all of them would be in the view at the same time, also
    /// thousands of them.
    pub(super) fn open_items_outside_the_view(&mut self) {
        let fixed = self.held.or(self.place.map(|place| place.id));
        let fixed = fixed.and_then(|id| self.indexes.get(&id).copied());
        let Some(fixed) = fixed.filter(|_| self.has_moving_heights) else {
            return;
        };
        let offset = self.offset();
        let top = self.items[fixed].top - offset;
        let shown = self.coming_view(fixed, offset);
        let outside: Vec<usize> = self
            .coming_heights()
            .enumerate()
            .filter(|(_, heights)| heights.end <= shown.start || heights.start >= shown.end)
            .map(|(index, _)| index)
            .filter(|index| {
                let opening = self.items[*index].opening;
                opening.is_some_and(|opening| opening.is_new())
            })
            .collect();
        let Some(&first) = outside.first() else {
            return;
        };
        for index in outside {
            self.items[index].opening = None;
        }
        self.stack(first);
        if self.held.is_some() {
            self.place = self.place_of(self.items[fixed].top - top);
        }
        self.has_moving_heights = self.items.iter().any(PlacedItem::moves);
        self.held = self.held.filter(|_| self.has_moving_heights);
    }

    /// Returns the heights that the view shows once all items are open or closed, if an item stays
    /// where it is in the view as far as the ends of the content allow it.
    fn coming_view(&self, fixed: usize, offset: f64) -> Range<f64> {
        let item = &self.items[fixed];
        let start = self.coming_heights().nth(fixed);
        let start = start.map_or(0.0, |heights| heights.start);
        let start = if item.closes() && self.held.is_none() {
            start - self.height_of_title_above(fixed) - self.viewport.top_inset
        } else {
            offset + start - item.outer_heights().start
        };
        let more: f64 = self
            .items
            .iter()
            .map(|item| item.coming_outer_height() - item.shown_outer_height())
            .sum();
        let start = start
            .min(self.offset_at_end(more))
            .max(self.smallest_offset());
        start..start + self.viewport.height
    }

    /// Returns the heights of the items with their margins once all of them are open or closed.
    fn coming_heights(&self) -> impl Iterator<Item = Range<f64>> {
        self.items.iter().scan(0.0, |shift, item| {
            let start = item.outer_heights().start + *shift;
            let height = item.coming_outer_height();
            *shift += height - item.shown_outer_height();
            Some(start..start + height)
        })
    }

    /// Returns whether an item opens, closes or changes its height, so that the host has to advance
    /// the heights in the next frame.
    #[must_use]
    pub const fn has_moving_heights(&self) -> bool {
        self.has_moving_heights
    }

    /// Moves on the items that open, close or change their heights.
    ///
    /// The item that the latest update named stays where the reader sees it, until a scroll takes it
    /// out of the view. The text at the reader's place stays otherwise. If the item at that place
    /// closes, the reader ends at the item above it.
    ///
    /// `seconds` is the time since the frame of the previous call.
    pub fn advance_heights(&mut self, seconds: f64) -> CollectionLayoutChange {
        self.closed_items.clear();
        if !self.has_moving_heights {
            return CollectionLayoutChange::default();
        }
        let earlier = self.state();
        self.open_items_outside_the_view();
        let offset = self.offset();
        let held = self
            .held
            .and_then(|id| Some((id, self.item(id)?.top - offset)));
        let fixed = held.and_then(|(id, _)| self.indexes.get(&id).copied());
        let end = offset + self.viewport.height;
        let seconds = seconds.clamp(0.0, LONGEST_STEP);
        let mut first = self.items.len();
        for (index, item) in self.items.iter_mut().enumerate() {
            if !item.moves() {
                continue;
            }
            first = first.min(index);
            item.follow_height(space_of(item, index, fixed, end));
            item.lag.advance(seconds);
            if let Some(place) = &mut self.place
                && place.id == item.id
                && !item.closes()
            {
                place.distance = place.distance.min(item.lowest_distance());
            }
            let start = item.outer_heights().start;
            let height = if item.is_estimated {
                f64::INFINITY
            } else {
                item.rest_height()
            };
            let Some(opening) = &mut item.opening else {
                continue;
            };
            if !opening.closes {
                let space = self.viewport.height - (start - offset);
                opening.set_space(space.max(0.0), height);
            }
            opening.advance(seconds);
            if opening.is_at_rest(height) && item.lag.is_at_rest() {
                if opening.closes {
                    opening.part = 0.0;
                } else {
                    item.opening = None;
                }
            }
        }
        self.stack(first);
        self.keep_in_place(held);
        self.remove_closed_items();
        self.has_moving_heights = self.items.iter().any(PlacedItem::moves);
        if !self.has_moving_heights {
            self.held = None;
        }
        self.change_since(earlier)
    }

    /// Returns the ids of the items that closed in the latest call of
    /// [`advance_heights`](Self::advance_heights), whose content the host can free.
    #[must_use]
    pub fn closed_items(&self) -> &[u64] {
        &self.closed_items
    }

    fn remove_closed_items(&mut self) {
        let is_closed = |item: &PlacedItem| {
            item.opening
                .is_some_and(|opening| opening.closes && opening.part <= 0.0)
        };
        if !self.items.iter().any(is_closed) {
            return;
        }
        let offset = self.offset();
        let mut left = Vec::with_capacity(self.items.len());
        for section in &mut self.sections {
            let first = left.len();
            for item in &self.items[section.items.clone()] {
                if is_closed(item) {
                    self.closed_items.push(item.id);
                } else {
                    left.push(*item);
                }
            }
            section.items = first..left.len();
        }
        self.items = left;
        self.fit_sections();
        self.indexes = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id, index))
            .collect();
        self.stack(0);
        if self
            .place
            .is_none_or(|place| !self.indexes.contains_key(&place.id))
        {
            self.place = self.place_of(offset);
        }
    }

    /// Returns how far the reader's place lies below the top of an item.
    ///
    /// The lower edge of an item that closes around the reader goes evenly from where they see it to
    /// the lower edge of a title at the top of the screen, or to the top of the screen without one.
    pub(super) fn distance_in(&self, index: usize, distance: f64) -> f64 {
        let item = &self.items[index];
        let Some(opening) = item.opening.filter(|opening| opening.closes) else {
            return distance;
        };
        let title = self.height_of_title_above(index);
        let shown = item.shown_outer_height();
        let start = item.outer_heights().start;
        let height = item.rest_height().min(opening.space) * opening.closing_start;
        let below = height - item.margins.top.min(height) - distance;
        let left = if opening.closing_start > 0.0 {
            (opening.part / opening.closing_start).min(1.0)
        } else {
            0.0
        };
        start + shown - title - (below - title) * left - item.top
    }

    /// Returns the height from the top of the title above an item down to the item, or 0 without a
    /// title that is low enough to come back on the screen.
    fn height_of_title_above(&self, index: usize) -> f64 {
        let item = &self.items[index];
        self.items[self.sections[item.section].items.start..index]
            .iter()
            .rfind(|item| !item.closes())
            .filter(|title| title.height <= HIGHEST_TITLE * self.viewport.height)
            .map_or(0.0, |title| item.outer_heights().start - title.top)
    }

    /// Returns by how much the end of the content still moves down in the view until every item is
    /// open or closed.
    pub(super) fn coming_height(&self) -> f64 {
        if !self.has_moving_heights {
            return 0.0;
        }
        let fixed = self.held.or(self.place.map(|place| place.id));
        let first = fixed
            .and_then(|id| self.indexes.get(&id))
            .map_or(0, |&index| index + usize::from(self.items[index].closes()));
        self.items[first..]
            .iter()
            .filter(|item| item.moves())
            .map(|item| item.coming_outer_height() - item.shown_outer_height())
            .sum()
    }
}

/// The items of each section before an update with an animation, or nothing without one.
#[derive(Default)]
pub(super) struct EarlierSections {
    items: HashMap<u64, Range<usize>>,
    /// The sections that the items have after the update, by the ids of the items.
    new_sections: HashMap<u64, u64>,
    /// Whether the update opens and closes items.
    is_animated: bool,
    /// The offset and the height of the view.
    offset: f64,
    height: f64,
}

impl EarlierSections {
    fn new(layout: &CollectionLayout, is_animated: bool) -> Self {
        let sections = layout.sections.iter();
        Self {
            items: sections
                .map(|section| (section.id(), section.items.clone()))
                .collect(),
            new_sections: HashMap::new(),
            is_animated,
            offset: layout.offset(),
            height: layout.viewport.height,
        }
    }

    /// Takes the sections of the update.
    pub(super) fn note_new_sections(&mut self, sections: &[Section<'_>]) {
        if self.items.is_empty() {
            return;
        }
        for section in sections.iter().rev() {
            let items = section.items.iter().rev();
            self.new_sections
                .extend(items.map(|item| (item.id, section.id)));
        }
    }

    /// Returns the items that close in a section, as far as they are in the view.
    ///
    /// None does if the section is new or has none of its items anymore.
    pub(super) fn of(&self, section: u64, earlier: &[PlacedItem]) -> ClosingItems {
        let mut closing = ClosingItems::default();
        let Some(items) = self
            .items
            .get(&section)
            .and_then(|items| earlier.get(items.clone()))
        else {
            return closing;
        };
        let mut above = None;
        let mut stays = false;
        for item in items {
            let new_section = self.new_sections.get(&item.id);
            if new_section == Some(&section) {
                stays = true;
                above = Some(item.id);
            } else if new_section.is_none() && (self.is_animated || item.closes()) {
                let heights = item.outer_heights();
                let space = self.height - (heights.start - self.offset);
                if heights.end >= self.offset && space > 0.0 {
                    let mut item = *item;
                    item.opening = Some(Opening::closing(item.opening, space));
                    closing.items.entry(above).or_default().push(item);
                }
            }
        }
        if !stays {
            closing.items.clear();
        }
        closing.opens_new_items = stays && self.is_animated;
        closing
    }
}

/// The items of one section that close.
#[derive(Default)]
pub(super) struct ClosingItems {
    /// Whether new items of the section open.
    pub(super) opens_new_items: bool,
    /// The items from top to bottom, by the item that stays above them.
    items: HashMap<Option<u64>, Vec<PlacedItem>>,
}

impl ClosingItems {
    /// Returns the items that close directly below another one, or at the top of the section.
    pub(super) fn below(&mut self, id: Option<u64>) -> Vec<PlacedItem> {
        self.items.remove(&id).unwrap_or_default()
    }
}
