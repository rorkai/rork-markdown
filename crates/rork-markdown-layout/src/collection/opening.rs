//! Items that open, close or change their heights over some frames.

use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;
use std::ops::Range;

use super::moving::{EarlierPlaces, longest_run, overlap};
use super::section::{PlacedItem, PlacedSection};
use super::{CollectionLayout, CollectionLayoutChange, Place, Section, length};

/// How long an item takes to open or to close, in seconds.
const DURATION: f64 = 0.35;

/// The longest time that one step covers, in seconds.
///
/// A late frame then delays the motion. A step for all of its time would show as a jump.
const LONGEST_STEP: f64 = 1.0 / 30.0;

/// How close to its final height or place an item has to be to take it, in points.
pub(super) const TOLERANCE: f64 = 0.25;

/// The highest item, as a part of the height of the view, that comes back on the screen when the
/// item below it closes around the reader.
const HIGHEST_TITLE: f64 = 0.25;

/// How a collection takes other sections or sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CollectionUpdate {
    /// The id of the item that stays where the reader sees it, such as the title of a row that opens.
    ///
    /// Without one, the item of an earlier update stays as long as the collection moves. If there is
    /// none, or if the collection does not have the item before and after, the text at the reader's
    /// place stays. If that text moves to another place among the items, the closest item that does not
    /// stays instead. An item that came with other sizes stays only until the next update of the
    /// sections.
    pub anchor: Option<u64>,
    /// Whether the reader follows the end of the content, and stays there when the text at their place
    /// moves to another place among the items.
    pub follows_end: bool,
    /// Whether the items take their new places and heights over some frames.
    ///
    /// New items open, items that are gone close, and all others go from where they were to their new
    /// places. What is outside the view before and after is there at once, and so is everything if none
    /// of the earlier items is left. Items that move already go on in any case.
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

    /// Takes the space that the view has for the item now, which has no end while other items move to
    /// their places.
    ///
    /// The view can have moved while the item closed, and the item then still shows as much as before.
    /// It also does when the space gets an end or loses it.
    fn set_space(&mut self, space: f64, height: f64) {
        let scale = height.min(self.space) / height.min(space);
        let goes_on = std::mem::take(&mut self.has_reopened)
            || space.is_infinite() != self.space.is_infinite();
        if goes_on && scale.is_finite() {
            self.part = (self.part * scale).min(1.0);
            self.speed *= scale;
        }
        self.space = space;
    }

    /// Returns which part is left of what showed when the item began to close.
    fn left(&self) -> f64 {
        if self.closing_start > 0.0 {
            (self.part / self.closing_start).min(1.0)
        } else {
            0.0
        }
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

    /// Takes the height of content that grew, and shows the growth at once.
    pub(super) fn note_growth(&mut self, shown: f64, height: f64) {
        if !self.is_at_rest() {
            self.note_change(shown, height, self.space);
        }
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
pub(super) fn spring(distance: f64, speed: f64, seconds: f64) -> (f64, f64) {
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
    /// Takes the sections with their items in their order, and opens, closes and moves items as the
    /// update says.
    ///
    /// The rules for ids, sizes, the reader's place and the selection are those of
    /// [`set_sections`](Self::set_sections). An item that closes stays below the closest item above it
    /// that keeps its place in the order, and so does a section. It is no longer part of the selection.
    /// If it comes back meanwhile, it opens again from where it is.
    ///
    /// The host calls [`advance_animation`](Self::advance_animation) in each frame until
    /// [`is_animating`](Self::is_animating) returns `false`.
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
        let closing = if update.is_animated || self.is_animating() {
            EarlierSections::new(self, update.is_animated)
        } else {
            EarlierSections::default()
        };
        let places = self.replace_sections(sections, closing);
        if let Some(place) = place_in_closing
            && self.item(place.id).is_some_and(|item| !item.closes())
        {
            self.place = Some(place);
        }
        if anchor.is_some_and(|(id, _)| self.indexes.contains_key(&id)) {
            self.keep_in_place(anchor);
        } else if let Some(offset) = self.offset_after_moves(&places) {
            let end = self.largest_offset();
            self.place = self.place_of(if update.follows_end { end } else { offset });
        }
        let held = held.filter(|id| self.indexes.contains_key(id));
        self.held = held;
        self.open_items_outside_the_view();
        if places.keeps_items || self.is_animating() {
            self.move_from(&places);
        }
        self.held = held;
        self.forget_what_rests();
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
        let is_new = |index: &usize| {
            let opening = self.items[*index].opening;
            opening.is_some_and(|opening| opening.is_new())
        };
        let Some(fixed) = fixed.filter(|_| self.moving.items.iter().any(is_new)) else {
            return;
        };
        let offset = self.offset();
        let top = self.items[fixed].top - offset;
        let shown = self.coming_view(fixed, offset);
        let outside: Vec<usize> = self
            .coming_heights()
            .into_iter()
            .enumerate()
            .filter(|(_, heights)| heights.end <= shown.start || heights.start >= shown.end)
            .map(|(index, _)| index)
            .filter(is_new)
            .collect();
        let Some(&first) = outside.first() else {
            return;
        };
        let moving = self.what_moves();
        for index in &outside {
            self.items[*index].opening = None;
        }
        self.stack(first);
        if self.open_sections_outside_the_view(&outside) {
            self.stack(first);
        }
        if self.held.is_some() {
            self.place = self.place_of(self.items[fixed].top - top);
        }
        self.go_on_from(moving);
        self.forget_what_rests();
    }

    /// Opens at once the new sections of some items that are open now, and returns whether there is one.
    ///
    /// One that shows for a moment fades in, because other new items push it out of the view.
    fn open_sections_outside_the_view(&mut self, items: &[usize]) -> bool {
        let view = self.offset()..self.offset() + self.viewport.height;
        let mut sections: Vec<usize> = items.iter().map(|&item| self.items[item].section).collect();
        sections.dedup();
        sections.retain(|&index| {
            let section = &self.sections[index];
            let mut items = self.items[section.items.clone()].iter();
            section.part == 0.0
                && items.all(|item| item.opening.is_none())
                && !overlap(&(section.top..section.bottom()), &view)
        });
        for &index in &sections {
            self.sections[index].open_at_once();
        }
        !sections.is_empty()
    }

    /// Returns the heights that the view shows once all items are open or closed, if an item stays
    /// where it is in the view as far as the ends of the content allow it.
    fn coming_view(&self, fixed: usize, offset: f64) -> Range<f64> {
        let item = &self.items[fixed];
        let start = item.outer_heights().start + self.coming_height_above(fixed);
        let start = if item.closes() && self.held.is_none() {
            start - self.height_of_title_above(fixed) - self.viewport.top_inset
        } else {
            offset + start - item.outer_heights().start
        };
        let more = self.coming_height();
        let start = start
            .min(self.offset_at_end(more))
            .max(self.smallest_offset());
        start..start + self.viewport.height
    }

    /// Returns the heights of the items with their margins once all of them are open or closed.
    fn coming_heights(&self) -> Vec<Range<f64>> {
        let mut heights = Vec::with_capacity(self.items.len());
        let mut shift = 0.0;
        for section in &self.sections {
            let (above, below) = section.coming_margins();
            shift += above;
            for item in &self.items[section.items.clone()] {
                let start = item.outer_heights().start + shift;
                let height = item.coming_outer_height();
                shift += item.coming_growth();
                heights.push(start..start + height);
            }
            shift += below;
        }
        heights
    }

    /// Returns by how much the content still grows until every item is open or closed.
    fn coming_height(&self) -> f64 {
        let first = self.sections.first();
        self.coming_height_from(0) + first.map_or(0.0, |section| section.coming_margins().0)
    }

    /// Returns by how much one item and everything below it still grow until every item is open or closed.
    fn coming_height_from(&self, first: usize) -> f64 {
        let items = self.moving.items_from(first).iter();
        let items = items.map(|&index| self.items[index].coming_growth());
        let sections = self.moving.sections.iter();
        let margins = sections
            .map(|&index| &self.sections[index])
            .filter(|section| section.items.end > first)
            .map(|section| {
                let (above, below) = section.coming_margins();
                let is_below = section.items.start > first;
                below + if is_below { above } else { 0.0 }
            });
        items.sum::<f64>() + margins.sum::<f64>()
    }

    /// Returns by how much everything above an item still grows until every item is open or closed.
    fn coming_height_above(&self, index: usize) -> f64 {
        let items = self.moving.items.iter().take_while(|&&above| above < index);
        let items = items.map(|&above| self.items[above].coming_growth());
        let sections = self.moving.sections.iter();
        let margins = sections
            .map(|&section| &self.sections[section])
            .take_while(|section| section.items.start <= index)
            .map(|section| {
                let (above, below) = section.coming_margins();
                above
                    + if section.items.end <= index {
                        below
                    } else {
                        0.0
                    }
            });
        items.sum::<f64>() + margins.sum::<f64>()
    }

    /// Returns whether an item opens, closes, moves or changes its height, so that the host has to
    /// advance the animation in the next frame.
    #[must_use]
    pub const fn is_animating(&self) -> bool {
        !self.moving.is_empty()
    }

    /// Moves on the items that open, close, move or change their heights.
    ///
    /// The item that the latest update named stays where the reader sees it, until a scroll takes it
    /// out of the view. The text at the reader's place stays otherwise. If the item at that place
    /// closes, the reader ends at the item above it.
    ///
    /// `seconds` is the time since the frame of the previous call.
    pub fn advance_animation(&mut self, seconds: f64) -> CollectionLayoutChange {
        self.closed_items.clear();
        if !self.is_animating() {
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
        let seconds = length(seconds).min(LONGEST_STEP);
        let mut first = self.items.len();
        let moves_items = self.moves_items();
        for &index in &self.moving.sections {
            let section = &mut self.sections[index];
            if section.advance(seconds) {
                first = first.min(section.items.start);
            }
        }
        for &index in &self.moving.items {
            let item = &mut self.items[index];
            item.translation.advance(seconds);
            if !item.moves() {
                continue;
            }
            first = first.min(index);
            let earlier_largest = item.lowest_distance();
            item.follow_height(if moves_items {
                f64::INFINITY
            } else {
                space_of(item, index, fixed, end)
            });
            item.lag.advance(seconds);
            if let Some(place) = &mut self.place
                && place.id == item.id
                && !item.closes()
            {
                place.set_distance(place.distance, earlier_largest, item.lowest_distance());
            }
            let start = item.outer_heights().start;
            let rest_height = item.rest_height();
            let height = if item.is_estimated && !item.closes() {
                f64::INFINITY
            } else {
                rest_height
            };
            let Some(opening) = &mut item.opening else {
                continue;
            };
            if !opening.closes {
                let space = if moves_items {
                    f64::INFINITY
                } else {
                    self.viewport.height - (start - offset)
                };
                opening.set_space(space.max(0.0), rest_height);
            }
            opening.advance(seconds);
            if opening.is_at_rest(height) && item.lag.is_at_rest() {
                if opening.closes {
                    (opening.part, opening.speed) = (0.0, 0.0);
                } else {
                    item.opening = None;
                }
            }
        }
        self.stack(first);
        self.keep_in_place(held);
        self.stop_what_nobody_sees();
        self.remove_closed_items();
        self.forget_what_rests();
        self.change_since(earlier)
    }

    /// Returns the ids of the items that closed in the latest call of
    /// [`advance_animation`](Self::advance_animation), whose content the host can free.
    #[must_use]
    pub fn closed_items(&self) -> &[u64] {
        &self.closed_items
    }

    fn remove_closed_items(&mut self) {
        let is_closed = |section: &PlacedSection, item: &PlacedItem| {
            section.lets_go_of_closed_items()
                && item
                    .opening
                    .is_some_and(|opening| opening.closes && opening.part <= 0.0)
        };
        let mut items = self.moving.items.iter().map(|&index| &self.items[index]);
        if !items.any(|item| is_closed(&self.sections[item.section], item)) {
            return;
        }
        let offset = self.offset();
        let mut left = Vec::with_capacity(self.items.len());
        let mut count = 0;
        self.sections.retain_mut(|section| {
            let first = left.len();
            for item in &self.items[section.items.clone()] {
                if is_closed(section, item) {
                    self.closed_items.push(item.id);
                } else {
                    let mut item = *item;
                    item.section = count;
                    left.push(item);
                }
            }
            section.items = first..left.len();
            count += usize::from(!section.items.is_empty());
            !section.items.is_empty()
        });
        self.items = left;
        self.fit_sections();
        self.indexes = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id, index))
            .collect();
        self.find_what_moves();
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
        let left = opening.left();
        start + shown - title - (below - title) * left - item.top
    }

    /// Returns the reader's place for a distance below the top of an item, which
    /// [`distance_in`](Self::distance_in) takes back there.
    pub(super) fn distance_from(&self, index: usize, now: f64) -> f64 {
        let item = &self.items[index];
        let Some(opening) = item.opening.filter(|opening| opening.closes) else {
            return now;
        };
        let left = opening.left();
        if left <= 0.0 {
            return now;
        }
        (now - self.distance_in(index, 0.0)) / left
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

    /// Returns how far the end of the content is below what the view shows at an offset, once every item
    /// is open or closed.
    pub(super) fn coming_distance_to_end(&self, offset: f64) -> f64 {
        let fixed = self.held.or(self.place.map(|place| place.id));
        let fixed = fixed.and_then(|id| self.indexes.get(&id).copied());
        let Some(fixed) = fixed.filter(|_| self.is_animating()) else {
            return self.largest_offset() - offset;
        };
        if self.items[fixed].closes() && self.held.is_none() {
            let moved = self.coming_view(fixed, offset).start - self.offset();
            return self.offset_at_end(self.coming_height()) - offset - moved;
        }
        self.offset_at_end(self.coming_height_from(fixed)) - offset
    }
}

/// The items of each section before an update with an animation, or nothing without one.
#[derive(Default)]
pub(super) struct EarlierSections {
    items: HashMap<u64, Range<usize>>,
    /// Where the items are after the update, by their ids.
    new_places: HashMap<u64, NewPlace>,
    /// The ids of the sections after the update, also of those without items.
    kept_sections: HashSet<u64>,
    /// The ids of the most items that can stay while the others go to other places in the order, or
    /// `None` if all of them keep it.
    staying: Option<HashSet<u64>>,
    /// Whether the update opens and closes items, which it does if an earlier item is left.
    is_animated: bool,
    /// The offset and the height of the view.
    offset: f64,
    height: f64,
}

/// Where an item is after an update.
struct NewPlace {
    /// The id of its section.
    section: u64,
    /// The number of the items above it.
    index: usize,
}

/// Returns how many items some sections have.
pub(super) fn count_of_items(sections: &[Section<'_>]) -> usize {
    sections.iter().map(|section| section.items.len()).sum()
}

impl EarlierSections {
    fn new(layout: &CollectionLayout, is_animated: bool) -> Self {
        let sections = layout.sections.iter();
        Self {
            items: sections
                .map(|section| (section.id(), section.items.clone()))
                .collect(),
            new_places: HashMap::new(),
            kept_sections: HashSet::new(),
            staying: None,
            is_animated,
            offset: layout.offset(),
            height: layout.viewport.height,
        }
    }

    /// Takes the sections of the update with their ids.
    pub(super) fn note_new_sections(
        &mut self,
        sections: &[Section<'_>],
        ids: HashSet<u64>,
        earlier: &[PlacedItem],
    ) {
        if self.items.is_empty() {
            self.is_animated = false;
            return;
        }
        self.kept_sections = ids;
        self.new_places.reserve(count_of_items(sections));
        for section in sections {
            for item in section.items {
                let place = NewPlace {
                    section: section.id,
                    index: self.new_places.len(),
                };
                self.new_places.entry(item.id).or_insert(place);
            }
        }
        let (ids, places): (Vec<u64>, Vec<usize>) = earlier
            .iter()
            .filter_map(|item| Some((item.id, self.new_places.get(&item.id)?.index)))
            .unzip();
        self.is_animated &= !ids.is_empty();
        if !places.is_sorted() {
            let run = longest_run(&places);
            self.staying = Some(run.into_iter().map(|index| ids[index]).collect());
        }
    }

    /// Returns whether an item that closes can lie below another one, which is still there and keeps its
    /// place in the order.
    fn stays(&self, item: &PlacedItem) -> bool {
        let staying = self.staying.as_ref();
        staying.is_none_or(|staying| staying.contains(&item.id))
    }

    /// Whether items open, close and move over some frames.
    pub(super) fn is_animated(&self) -> bool {
        self.is_animated
    }

    /// Returns the items that close in a section, as far as they are in the view.
    pub(super) fn of(&self, section: u64, earlier: &[PlacedItem]) -> ClosingItems {
        let mut closing = ClosingItems {
            opens_new_items: self.is_animated,
            items: HashMap::new(),
        };
        let items = self.items.get(&section);
        let items = items.and_then(|items| earlier.get(items.clone()));
        let mut above = None;
        for item in items.unwrap_or_default() {
            let place = self.new_places.get(&item.id);
            if place.is_some_and(|place| place.section == section) {
                if self.stays(item) {
                    above = Some(item.id);
                }
            } else if let Some(item) = self.closing(item) {
                closing.items.entry(above).or_default().push(item);
            }
        }
        closing
    }

    /// Returns an item that is gone while it closes, or `None` if it is still there or goes at once.
    fn closing(&self, item: &PlacedItem) -> Option<PlacedItem> {
        if self.new_places.contains_key(&item.id) || !(self.is_animated || item.closes()) {
            return None;
        }
        let shift = item.translation.y.points() - self.offset;
        let heights = item.outer_heights();
        let heights = heights.start + shift..heights.end + shift;
        let space = self.height - heights.start;
        (heights.end >= 0.0 && space > 0.0).then(|| {
            let space = if item.translation.is_at_rest() {
                space
            } else {
                f64::INFINITY
            };
            let mut item = *item;
            item.opening = Some(Opening::closing(item.opening, space));
            item
        })
    }

    /// Returns the sections that are gone while their items close, by the closest section above them
    /// that is left and does not move.
    pub(super) fn closing_sections(
        &self,
        earlier: &EarlierPlaces,
    ) -> HashMap<Option<u64>, Vec<ClosingSection>> {
        let mut closing: HashMap<Option<u64>, Vec<ClosingSection>> = HashMap::new();
        if self.items.is_empty() {
            return closing;
        }
        let mut above = None;
        for section in &earlier.sections {
            let items = &earlier.items[section.items.clone()];
            if self.kept_sections.contains(&section.id()) {
                if self.staying.is_none() || items.iter().any(|item| self.stays(item)) {
                    above = Some(section.id());
                }
                continue;
            }
            let items: Vec<PlacedItem> =
                items.iter().filter_map(|item| self.closing(item)).collect();
            if !items.is_empty() {
                let mut section = section.clone();
                section.closes = true;
                let section = ClosingSection { section, items };
                closing.entry(above).or_default().push(section);
            }
        }
        closing
    }
}

/// A section that closes with the items that it still has.
pub(super) struct ClosingSection {
    pub(super) section: PlacedSection,
    pub(super) items: Vec<PlacedItem>,
}

/// The items of one section that close.
pub(super) struct ClosingItems {
    /// Whether new items open.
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
