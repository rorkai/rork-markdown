//! Items and boxes that move to other places over some frames.
//!
//! An update puts everything at its new place at once. What the reader sees starts where it was, and
//! the distance between the two goes to 0.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::CollectionLayout;
use super::opening::{TOLERANCE, spring};
use super::order::find;
use super::section::{PlacedItem, PlacedSection};

/// A distance that goes to 0.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Distance {
    points: f64,
    /// The change of the distance per second.
    speed: f64,
}

impl Distance {
    pub(super) fn points(self) -> f64 {
        self.points
    }

    /// Takes another distance and goes on from there at the same speed.
    fn start(&mut self, points: f64) {
        self.points = points;
        self.end_if_close();
    }

    fn advance(&mut self, seconds: f64) {
        (self.points, self.speed) = spring(self.points, self.speed, seconds);
        self.end_if_close();
    }

    fn end_if_close(&mut self) {
        if self.points.abs() < TOLERANCE {
            *self = Self::default();
        }
    }

    fn is_at_rest(self) -> bool {
        self.points == 0.0
    }
}

/// How far an item shows from its place.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Translation {
    pub(super) x: Distance,
    pub(super) y: Distance,
}

impl Translation {
    pub(super) fn is_at_rest(self) -> bool {
        self.x.is_at_rest() && self.y.is_at_rest()
    }

    pub(super) fn advance(&mut self, seconds: f64) {
        self.x.advance(seconds);
        self.y.advance(seconds);
    }
}

/// How far the edges of a box show from their places.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct EdgeDistances {
    pub(super) left: Distance,
    pub(super) right: Distance,
    pub(super) top: Distance,
    pub(super) bottom: Distance,
}

impl EdgeDistances {
    pub(super) fn is_at_rest(self) -> bool {
        [self.left, self.right, self.top, self.bottom]
            .into_iter()
            .all(Distance::is_at_rest)
    }

    pub(super) fn advance(&mut self, seconds: f64) {
        for edge in [
            &mut self.left,
            &mut self.right,
            &mut self.top,
            &mut self.bottom,
        ] {
            edge.advance(seconds);
        }
    }
}

/// The items and the sections from before an update, with the part of the content that showed.
pub(super) struct EarlierPlaces {
    pub(super) items: Vec<PlacedItem>,
    pub(super) indexes: HashMap<u64, usize>,
    pub(super) sections: Vec<PlacedSection>,
    pub(super) section_indexes: HashMap<u64, usize>,
    pub(super) offset: f64,
    /// Whether the update is animated and one of the items is left.
    pub(super) keeps_items: bool,
    /// Whether the items that are left have the same order as before.
    pub(super) keeps_order: bool,
}

impl EarlierPlaces {
    /// Returns a section, which is the one at `next` if the order is the same as before.
    fn section(&self, id: u64, next: &mut usize) -> Option<&PlacedSection> {
        let id_at = |index: usize| Some(self.sections.get(index)?.id());
        let index = find(id, next, id_at, &self.section_indexes)?;
        Some(&self.sections[index])
    }

    /// Returns which of two sections showed the larger part of itself, by their indexes.
    pub(super) fn section_that_shows_more(
        &self,
        first: Option<usize>,
        second: usize,
    ) -> Option<usize> {
        let part = |index: usize| self.sections[index].part;
        first
            .filter(|&first| part(first) > part(second))
            .or(Some(second))
    }

    /// Returns the items that showed a part, from top to bottom.
    fn shown_items(&self, height: f64) -> impl Iterator<Item = &PlacedItem> {
        let shown = self.offset..self.offset + height;
        self.items
            .iter()
            .filter(move |item| overlap(&item.shown_heights(), &shown))
    }
}

/// The indexes of what opens, closes, moves or changes its height, from top to bottom.
///
/// A frame of an animation looks only at these, however many items nobody sees.
#[derive(Clone, Debug, Default)]
pub(super) struct MovingIndexes {
    pub(super) items: Vec<usize>,
    pub(super) sections: Vec<usize>,
}

impl MovingIndexes {
    pub(super) const fn is_empty(&self) -> bool {
        self.items.is_empty() && self.sections.is_empty()
    }

    pub(super) fn add_item(&mut self, index: usize) {
        if let Err(place) = self.items.binary_search(&index) {
            self.items.insert(place, index);
        }
    }

    /// Returns the items from one on.
    pub(super) fn items_from(&self, first: usize) -> &[usize] {
        &self.items[self.items.partition_point(|&index| index < first)..]
    }
}

/// Returns the indexes of a range, and those around it that move and that `shows` picks, in their order.
pub(super) fn with_moving(
    range: Range<usize>,
    moving: &[usize],
    shows: impl Fn(usize) -> bool,
) -> impl Iterator<Item = usize> {
    let (above, rest) = moving.split_at(moving.partition_point(|&index| index < range.start));
    let below = &rest[rest.partition_point(|&index| index < range.end)..];
    let indexes = above.iter().copied().chain(range.clone());
    indexes
        .chain(below.iter().copied())
        .filter(move |index| range.contains(index) || shows(*index))
}

/// Where the items and the boxes that move show in the view, by their indexes.
pub(super) struct MovingPlaces {
    items: Vec<(usize, f64)>,
    sections: Vec<(usize, Range<f64>)>,
}

/// Returns whether some heights share a part with others.
pub(super) fn overlap(heights: &Range<f64>, others: &Range<f64>) -> bool {
    heights.start.max(others.start) < heights.end.min(others.end)
}

/// Returns how far some heights have to move to get to a view, or 0 if they are in it.
fn distance_to_view(heights: &Range<f64>, view_height: f64) -> f64 {
    (-heights.end).max(0.0) + (view_height - heights.start).min(0.0)
}

/// Returns whether nothing shows between two places, which are heights in a view.
fn is_outside(from: &Range<f64>, to: &Range<f64>, view_height: f64) -> bool {
    from.end.max(to.end) <= TOLERANCE || from.start.min(to.start) >= view_height - TOLERANCE
}

/// Returns how far the top and the bottom of a box show from their new places when they start at their
/// earlier ones.
///
/// An edge that nobody sees goes with the other one, because what is out of the view can change its
/// height at once. Without an edge in the view, both go with the content by its distance.
fn distances_of_edges(
    earlier: &Range<f64>,
    new: &Range<f64>,
    content: f64,
    view_height: f64,
) -> (f64, f64) {
    let distance = |earlier: f64, new: f64| {
        let is_seen = !is_outside(&(earlier..earlier), &(new..new), view_height);
        is_seen.then_some(earlier - new)
    };
    let top = distance(earlier.start, new.start);
    let bottom = distance(earlier.end, new.end);
    (
        top.or(bottom).unwrap_or(content),
        bottom.or(top).unwrap_or(content),
    )
}

fn shifted(heights: Range<f64>, distance: f64) -> Range<f64> {
    heights.start + distance..heights.end + distance
}

impl CollectionLayout {
    /// Has everything that the reader saw before an update or sees now go from where it was to its
    /// place.
    ///
    /// Something that comes from far away comes in from the edge of the view. Without an animation, only
    /// what moved before goes on, and everything else is at its place.
    pub(super) fn move_from(&mut self, earlier: &EarlierPlaces) {
        let offset = self.offset();
        let height = self.viewport.height;
        let mut moved: HashSet<usize> = earlier
            .shown_items(height)
            .filter_map(|item| self.indexes.get(&item.id).copied())
            .collect();
        let first = self.first_below(offset);
        let shown = self.items[first..]
            .iter()
            .take_while(|item| item.top < offset + height);
        moved.extend(first..first + shown.count());
        for (index, item) in self.items.iter_mut().enumerate() {
            if !item.translation.is_at_rest() && !moved.contains(&index) {
                item.translation = Translation::default();
            }
        }
        for index in moved {
            let item = self.items[index];
            let Some(&earlier_index) = earlier.indexes.get(&item.id) else {
                continue;
            };
            let earlier_item = &earlier.items[earlier_index];
            if !earlier.keeps_items && earlier_item.translation.is_at_rest() {
                continue;
            }
            let heights = shifted(earlier_item.shown_heights(), -earlier.offset);
            let start = heights.start + distance_to_view(&heights, height);
            let left = self.content_left(&item, &self.sections[item.section]);
            let earlier_section = &earlier.sections[earlier_item.section];
            let earlier_left = self.content_left(earlier_item, earlier_section)
                + earlier_item.translation.x.points();
            let translation = &mut self.items[index].translation;
            translation.x.start(earlier_left - left);
            translation.y.start(start - (item.top - offset));
        }
        self.move_boxes_from(earlier, offset);
        self.find_what_moves();
        self.stop_what_nobody_sees();
    }

    fn move_boxes_from(&mut self, earlier: &EarlierPlaces, offset: f64) {
        let height = self.viewport.height;
        let mut next = 0;
        for section in &mut self.sections {
            let earlier_section = earlier.section(section.id(), &mut next);
            let earlier_section = earlier_section
                .filter(|section| earlier.keeps_items || !section.edges.is_at_rest());
            let Some(earlier_section) = earlier_section else {
                continue;
            };
            let heights = shifted(earlier_section.shown_heights(), -earlier.offset);
            let place = shifted(section.top..section.bottom(), -offset);
            let is_shown = place.start < height && place.end > 0.0;
            if !is_shown && !overlap(&heights, &(0.0..height)) {
                section.edges = EdgeDistances::default();
                continue;
            }
            let distance = distance_to_view(&heights, height);
            let heights = shifted(heights, distance);
            let content = self.items[section.items.clone()]
                .iter()
                .map(|item| item.translation.y.points())
                .find(|distance| *distance != 0.0);
            let content = content.unwrap_or(0.0);
            let (top, mut bottom) = distances_of_edges(&heights, &place, content, height);
            if heights.is_empty() {
                bottom = top;
            }
            let columns = earlier_section.shown_columns();
            let right = section.left + section.width;
            let edges = &mut section.edges;
            edges.left.start(columns.start - section.left);
            edges.right.start(columns.end - right);
            edges.top.start(top);
            edges.bottom.start(bottom);
        }
    }

    /// Gives a box the width of its items.
    ///
    /// A box that moves to a side goes on from where it shows with all its items. In any other one, only
    /// the items that move there do.
    pub(super) fn fit_section(&mut self, index: usize) {
        let section = &self.sections[index];
        let columns = section.shown_columns();
        let moves = !section.edges.left.is_at_rest() || !section.edges.right.is_at_rest();
        let left = |layout: &Self, item: usize| {
            layout.content_left(&layout.items[item], &layout.sections[index])
        };
        let lefts: Vec<(usize, f64)> = section
            .items
            .clone()
            .map(|item| (item, self.items[item].translation.x))
            .filter(|(_, distance)| moves || !distance.is_at_rest())
            .map(|(item, distance)| (item, left(self, item) + distance.points()))
            .collect();
        let section = &mut self.sections[index];
        section.fit(&self.items, &self.viewport);
        if moves {
            let right = section.left + section.width;
            section.edges.left.start(columns.start - section.left);
            section.edges.right.start(columns.end - right);
        }
        for (item, shown) in lefts {
            let distance = shown - left(self, item);
            self.items[item].translation.x.start(distance);
            self.moving.add_item(item);
        }
    }

    /// Returns whether an item is on the way to another place.
    ///
    /// Nothing below an item that leaves the view may then change its place at once, because it can
    /// still show in the view.
    pub(super) fn moves_items(&self) -> bool {
        let mut items = self.moving.items.iter();
        items.any(|&index| !self.items[index].translation.is_at_rest())
    }

    /// Looks at everything for what opens, closes, moves or changes its height.
    pub(super) fn find_what_moves(&mut self) {
        let items = self.items.iter().enumerate();
        let sections = self.sections.iter().enumerate();
        self.moving.items.clear();
        self.moving.items.extend(
            items
                .filter(|(_, item)| item.moves() || !item.translation.is_at_rest())
                .map(|(index, _)| index),
        );
        self.moving.sections.clear();
        self.moving.sections.extend(
            sections
                .filter(|(_, section)| section.moves())
                .map(|(index, _)| index),
        );
    }

    /// Forgets what came to rest, and lets go of the item that stays once nothing moves.
    pub(super) fn forget_what_rests(&mut self) {
        self.moving.items.retain(|&index| {
            let item = &self.items[index];
            item.moves() || !item.translation.is_at_rest()
        });
        let sections = &self.sections;
        self.moving
            .sections
            .retain(|&index| sections[index].moves());
        self.held = self.held.filter(|_| !self.moving.is_empty());
    }

    /// Returns where everything that moves shows in the view.
    pub(super) fn what_moves(&self) -> MovingPlaces {
        let offset = self.offset();
        let items = self.moving.items.iter();
        let sections = self.moving.sections.iter();
        MovingPlaces {
            items: items
                .map(|&index| (index, &self.items[index]))
                .filter(|(_, item)| !item.translation.is_at_rest())
                .map(|(index, item)| (index, item.shown_heights().start - offset))
                .collect(),
            sections: sections
                .map(|&index| (index, &self.sections[index]))
                .filter(|(_, section)| !section.edges.is_at_rest())
                .map(|(index, section)| (index, shifted(section.shown_heights(), -offset)))
                .collect(),
        }
    }

    /// Has everything that moves go on from where it showed, after places changed at once.
    pub(super) fn go_on_from(&mut self, places: MovingPlaces) {
        let offset = self.offset();
        for (index, top) in places.items {
            let item = &mut self.items[index];
            item.translation.y.start(top + offset - item.top);
        }
        for (index, heights) in places.sections {
            let section = &mut self.sections[index];
            let bottom = section.bottom();
            section
                .edges
                .top
                .start(heights.start + offset - section.top);
            section.edges.bottom.start(heights.end + offset - bottom);
        }
    }

    /// Puts everything that left the view for good at its place.
    pub(super) fn stop_what_nobody_sees(&mut self) {
        let offset = self.offset();
        let height = self.viewport.height;
        for &index in &self.moving.items {
            let item = &mut self.items[index];
            if !item.translation.is_at_rest() {
                let place = shifted(item.top..item.bottom(), -offset);
                if is_outside(&shifted(item.shown_heights(), -offset), &place, height) {
                    item.translation = Translation::default();
                }
            }
        }
        for &index in &self.moving.sections {
            let section = &mut self.sections[index];
            if !section.edges.is_at_rest() {
                let place = shifted(section.top..section.bottom(), -offset);
                if is_outside(&shifted(section.shown_heights(), -offset), &place, height) {
                    section.edges = EdgeDistances::default();
                }
            }
        }
    }

    fn content_left(&self, item: &PlacedItem, section: &PlacedSection) -> f64 {
        item.columns(section, self.viewport.is_right_to_left).2
    }

    /// Returns the offset for a reader whose text moved to another place among the items, or `None`
    /// when it did not.
    ///
    /// Most items keep their order, and the others moved. The closest item to the view that did not move
    /// then stays where it was, or comes closer by the space that is gone between the view and it. If no
    /// item tells for sure that it stayed, as after the reverse order, the items in the view stay there
    /// as well as they can. A reader in an item that closes stays in it, unless that is more than a
    /// screen away from there.
    pub(super) fn offset_after_moves(&self, earlier: &EarlierPlaces) -> Option<f64> {
        if earlier.keeps_order {
            return None;
        }
        let reader = self.place?.id;
        let items = earlier.items.iter().enumerate();
        let (before, now): (Vec<usize>, Vec<usize>) = items
            .filter_map(|(index, item)| {
                let now = *self.indexes.get(&item.id)?;
                (!self.items[now].closes()).then_some((index, now))
            })
            .unzip();
        let reader = *earlier.indexes.get(&reader)?;
        let place = before.partition_point(|index| *index < reader);
        let closes = before.get(place) != Some(&reader);
        let stays = items_that_stay(&now);
        if !closes && stays[place] {
            return None;
        }
        let view = earlier.offset..earlier.offset + self.viewport.height;
        let heights = |index: usize| earlier.items[before[index]].shown_heights();
        let order = |index: usize| (index.abs_diff(place), index < place);
        let staying = (0..before.len()).filter(|index| stays[*index]);
        let closest = staying.min_by(|&first, &second| {
            let distance = |index: usize| distance_between(&heights(index), &view);
            let distances = distance(first).total_cmp(&distance(second));
            distances.then_with(|| order(first).cmp(&order(second)))
        });
        let shift = |index: usize| {
            let (before, now) = (&earlier.items[before[index]], &self.items[now[index]]);
            now.outer_heights().start - before.outer_heights().start - before.translation.y.points()
        };
        let offset = if let Some(index) = closest {
            let places = |index: usize| (before[index], now[index]);
            let above = (0..index).rev().find(|index| stays[*index]);
            let below = (index + 1..before.len()).find(|index| stays[*index]);
            let distance = distance_between(&heights(index), &view);
            let gone = if distance <= 0.0 {
                0.0
            } else if heights(index).start >= view.end {
                let gone = self.space_gone(earlier, above.map(places), Some(places(index)), true);
                gone.min(distance)
            } else {
                let gone = self.space_gone(earlier, Some(places(index)), below.map(places), false);
                -gone.min(distance)
            };
            earlier.offset + shift(index) + gone
        } else {
            let shown = (0..before.len()).filter(|index| overlap(&heights(*index), &view));
            let (height, moment) = shown.fold((0.0, 0.0), |(height, moment), index| {
                let item_height = earlier.items[before[index]].shown_outer_height();
                (height + item_height, moment + item_height * shift(index))
            });
            if height <= 0.0 {
                return (!closes).then_some(earlier.offset);
            }
            earlier.offset + moment / height
        };
        let is_close = (self.offset() - offset).abs() <= self.viewport.height;
        (!closes || !is_close).then_some(offset)
    }

    /// Returns how much space is gone below or above the view, between two items that did not move.
    ///
    /// Both items come with their indexes before and after, or as `None` for an end of the content. An
    /// item that closes keeps only the height that the view has room for. The space of one that left the
    /// two counts as far as no other item fills it.
    fn space_gone(
        &self,
        earlier: &EarlierPlaces,
        above: Option<(usize, usize)>,
        below: Option<(usize, usize)>,
        is_below: bool,
    ) -> f64 {
        let (first, first_now) = above.map_or((0, 0), |(index, now)| (index + 1, now + 1));
        let (end, end_now) = below.unwrap_or((earlier.items.len(), self.items.len()));
        let outside = if is_below {
            earlier.offset + self.viewport.height..f64::INFINITY
        } else {
            f64::NEG_INFINITY..earlier.offset
        };
        let (mut gone, mut left, mut removed) = (0.0, 0.0, 0.0);
        for (index, item) in earlier.items.iter().enumerate().take(end).skip(first) {
            let height = height_of(&earlier.items, index..index + 1);
            let start = item.outer_heights().start + item.translation.y.points();
            let hidden = (start + height).min(outside.end) - start.max(outside.start);
            let hidden = hidden.max(0.0);
            match self.indexes.get(&item.id) {
                Some(&now) if self.items[now].closes() => {
                    let rest = height - height_of(&self.items, now..now + 1);
                    removed += rest;
                    gone += if is_below {
                        rest.max(0.0).min(hidden)
                    } else {
                        0.0
                    };
                }
                Some(now) if (first_now..end_now).contains(now) => {}
                Some(_) => left += hidden,
                None => {
                    removed += height;
                    gone += hidden;
                }
            }
        }
        let height = height_of(&earlier.items, first..end);
        let missing = height - height_of(&self.items, first_now..end_now) - removed;
        gone + missing.max(0.0).min(left)
    }
}

/// Returns the height from the top of some items to the top of the one after them.
fn height_of(items: &[PlacedItem], range: Range<usize>) -> f64 {
    let top = |index: usize| {
        let item = items.get(index).map(|item| item.outer_heights().start);
        let end = || items.last().map_or(0.0, |item| item.outer_heights().end);
        item.unwrap_or_else(end)
    };
    top(range.end) - top(range.start)
}

/// Returns how far some heights lie from others, or 0 if they touch.
fn distance_between(heights: &Range<f64>, others: &Range<f64>) -> f64 {
    (others.start - heights.end)
        .max(heights.start - others.end)
        .max(0.0)
}

/// Returns for each number whether every longest run of increasing numbers has it.
fn items_that_stay(numbers: &[usize]) -> Vec<bool> {
    let up_to = lengths_of_runs(numbers.iter().copied());
    let from = lengths_of_runs(numbers.iter().rev().map(|number| usize::MAX - number));
    let longest = up_to.iter().copied().max().unwrap_or(0);
    let lengths = up_to.iter().zip(from.iter().rev());
    let is_in_a_run = lengths.map(|(up_to, from)| up_to + from == longest + 1);
    let is_in_a_run: Vec<bool> = is_in_a_run.collect();
    let mut counts = vec![0_usize; longest + 1];
    for (length, _) in up_to.iter().zip(&is_in_a_run).filter(|(_, is_in)| **is_in) {
        counts[*length] += 1;
    }
    up_to
        .iter()
        .zip(is_in_a_run)
        .map(|(length, is_in)| is_in && counts[*length] == 1)
        .collect()
}

/// Returns the indexes of a longest run of increasing numbers.
pub(super) fn longest_run(numbers: &[usize]) -> HashSet<usize> {
    let lengths = lengths_of_runs(numbers.iter().copied());
    let mut length = lengths.iter().copied().max().unwrap_or(0);
    let mut next = usize::MAX;
    let mut run = HashSet::with_capacity(length);
    for (index, &number) in numbers.iter().enumerate().rev() {
        if length > 0 && lengths[index] == length && number < next {
            run.insert(index);
            (length, next) = (length - 1, number);
        }
    }
    run
}

/// Returns for each number the length of the longest run of increasing numbers that ends there.
fn lengths_of_runs(numbers: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut smallest_ends: Vec<usize> = Vec::new();
    numbers
        .map(|number| {
            let length = smallest_ends.partition_point(|end| *end < number);
            match smallest_ends.get_mut(length) {
                Some(end) => *end = number,
                None => smallest_ends.push(number),
            }
            length + 1
        })
        .collect()
}
