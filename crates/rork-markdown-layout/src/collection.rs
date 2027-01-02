//! Where the items of a scrolling collection lie, while they come, go and change their sizes.
//!
//! A [`CollectionLayout`] stacks [sections](Section) of items from top to bottom. An item can be a
//! document or a view of the app. The layout knows only its id, its size and the space around it,
//! so an app can own its documents, and all items follow the same rules.
//!
//! A section is a run of neighboring items in one box, whose background the app can draw. The box
//! can be narrower than the view and lie at one side of it. A plain list is one section with every
//! item in it.
//!
//! The layout also keeps the reader's place. That place is an item with a distance in it, and never
//! an offset. Items above it can therefore come, go and change their heights, and the view can
//! change its size, while the reader sees the same text. Each call that can move the content
//! returns how far the host has to move its offset with it. An
//! [`EndFollower`](crate::end_follower::EndFollower) decides whether the reader goes to the end
//! after that, by the [distance](CollectionLayout::distance_to_end) that the layout tells.
//!
//! A [selection](CollectionLayout::select) can go over several items. The layout knows the order of
//! its ends and the part of each item, and [`CopiedItems`] joins the texts of these parts.
//!
//! # Examples
//!
//! ```
//! use rork_markdown_layout::collection::{
//!     CollectionLayout, ContentChange, Item, ItemSize, Section, Viewport,
//! };
//!
//! let items = [1, 2, 3, 4].map(|id| Item { id, estimated_height: 100.0, ..Item::default() });
//! let mut layout = CollectionLayout::new();
//! let _ = layout.set_viewport(Viewport { width: 400.0, height: 200.0, ..Viewport::default() });
//! let _ = layout.set_sections([Section { id: 1, items: &items, ..Section::default() }]);
//! layout.scroll(120.0);
//!
//! // The first item gets its height, and the reader goes on with the second one.
//! let size = ItemSize {
//!     height: 130.0,
//!     content: ContentChange::Scaled,
//!     extent: None,
//!     is_estimated: false,
//! };
//! let change = layout.set_size(1, size);
//! assert_eq!(change.offset_shift, 30.0);
//! assert_eq!(layout.offset(), 150.0);
//! ```

mod copy;
mod moving;
mod opening;
mod order;
mod section;
mod selection;

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

pub use copy::CopiedItems;
use moving::{EarlierPlaces, EdgeDistances, MovingIndexes, overlap, with_moving};
pub use opening::CollectionUpdate;
use opening::{ClosingSection, EarlierSections, space_of};
use order::Order;
pub use section::{HorizontalAlignment, Item, Margins, Section, SectionPlace};
use section::{PlacedItem, PlacedSection};
pub use selection::{CollectionPosition, CollectionSelection, ItemPosition};

use crate::end_follower::EndDistance;
pub use crate::geometry::Extent;

/// What the content of an item did when its height changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContentChange {
    /// The content at the reader's place moved down in the item by this distance, which a document
    /// reports as its [`anchor_shift`](crate::document::DocumentLayoutChange::anchor_shift).
    Moved(f64),
    /// Nothing tells where the content went, as in a view of the app or after another document took
    /// the place of the earlier one. The same part of the height then stays above the reader's place,
    /// and a box that [hugs its content](Section::hugs_content) keeps no earlier width.
    Scaled,
}

impl ContentChange {
    /// Returns how far the reader's place lies below the top of an item after the item changed its
    /// height.
    fn distance(self, earlier: f64, earlier_height: f64, height: f64) -> f64 {
        match self {
            Self::Moved(shift) if shift.is_finite() => earlier + shift,
            Self::Moved(_) => earlier,
            Self::Scaled if earlier <= 0.0 => earlier,
            Self::Scaled if earlier >= earlier_height => height + (earlier - earlier_height),
            Self::Scaled => earlier / earlier_height * height,
        }
    }
}

/// A new size of an item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemSize {
    /// The height without the margins.
    pub height: f64,
    /// What the content did.
    pub content: ContentChange,
    /// From where to where the content reaches, or `None` when it takes the whole width.
    ///
    /// Only a section that [hugs its content](Section::hugs_content) needs it. An extent whose
    /// edges are not finite numbers in their order counts as `None`.
    pub extent: Option<Extent>,
    /// Whether the height can still change without new content, as in a document that waits for its
    /// lines at another width.
    pub is_estimated: bool,
}

/// The part of the scroll view that shows the content.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Viewport {
    /// The width that the sections and their margins share.
    pub width: f64,
    /// The height of the scroll view.
    pub height: f64,
    /// How much of its top a bar covers. The reader reads from the lower edge of the bar.
    pub top_inset: f64,
    /// How much of its bottom a bar or the keyboard covers.
    pub bottom_inset: f64,
    /// Whether the leading edge is the right one.
    pub is_right_to_left: bool,
}

/// Where an item lies, without its margins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemPlace {
    /// The id of the item.
    pub id: u64,
    /// The number of items above this one.
    pub index: usize,
    /// The id of its section.
    pub section_id: u64,
    /// The distance from the left edge of the view.
    pub left: f64,
    /// The distance from the top of the content.
    pub top: f64,
    /// The width that the box of the section leaves the item.
    pub width: f64,
    /// The height.
    pub height: f64,
    /// The height from the top that shows, which is less than `height` while the item opens, closes or
    /// gets higher, and more while it gets lower.
    pub shown_height: f64,
    /// The distance of the content from the left edge of the view.
    ///
    /// It differs from `left` in a box that is narrower than it can be. The part of the content that
    /// its [`Extent`] names then lies between the edges of the item.
    pub content_left: f64,
    /// The width to lay out the content at, which is the largest one that the item can have.
    pub content_width: f64,
    /// Whether the height is an estimate, as before the item gets its first size.
    pub is_estimated: bool,
    /// How far to the right of its place the item shows, or to the left if it is less than 0, while it
    /// moves there.
    pub translation_x: f64,
    /// How far below its place the item shows, or above it if it is less than 0, while it moves there.
    pub translation_y: f64,
    /// How opaque the item is, from 0 to 1. It is less than 1 while all of its section comes or goes.
    pub opacity: f64,
}

/// Where in the view a scroll to an item puts it, together with its margins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollPosition {
    /// The top of the item is at the top of the part that no bar covers.
    Top,
    /// The middle of the item is in the middle of that part.
    Center,
    /// The bottom of the item is at the bottom of that part.
    Bottom,
}

/// What a call changed for the scroll view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[must_use = "the scroll view has to follow the content in the same frame"]
pub struct CollectionLayoutChange {
    /// How far the offset has to move, so that the reader sees the same content.
    pub offset_shift: f64,
    /// The height that the content had before, or `None` when it did not change.
    pub earlier_height: Option<f64>,
}

/// Where the content lies in the view at one moment, as distances from the top edge of the view.
///
/// A host takes it before the view gets another size. [`CollectionLayout::distance_moved_since`]
/// then tells how far the content has to slide in the animation of the new size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaceInView {
    /// The top of the content.
    pub content_top: f64,
    /// The end of the content.
    pub content_end: f64,
    /// The text at the reader's place, or `None` without items.
    pub text: Option<TextInView>,
    /// Whether all of the content fits between the insets.
    pub shows_all: bool,
}

/// The text at the reader's place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInView {
    /// The id of the item that holds the text or lies below it.
    pub item: u64,
    /// The distance of the text from the top edge of the view.
    ///
    /// That is the top inset, or more while an end of the content keeps the view from scrolling that
    /// far.
    pub top: f64,
}

/// What the reader sees at the top of the part that no bar covers.
#[derive(Clone, Copy, Debug)]
struct Place {
    /// The id of an item.
    id: u64,
    /// How far the place lies below the top of the item, or a negative distance above it.
    distance: f64,
}

impl Place {
    /// Takes a distance after the item changed the largest one that it can hold.
    ///
    /// Items that close between this one and the next can hold the place too, and the distance is
    /// larger then.
    fn set_distance(&mut self, distance: f64, earlier_largest: f64, largest: f64) {
        let below = (self.distance - earlier_largest).max(0.0);
        self.distance = distance.min(largest + below);
    }
}

/// The sections and the items of a collection with their places.
#[derive(Clone, Debug)]
pub struct CollectionLayout {
    sections: Vec<PlacedSection>,
    items: Vec<PlacedItem>,
    /// The indexes of the items by their ids.
    indexes: HashMap<u64, usize>,
    /// The indexes of the sections by their ids.
    section_indexes: HashMap<u64, usize>,
    viewport: Viewport,
    place: Option<Place>,
    /// Whether the last scroll went up.
    scrolls_up: bool,
    selection: Option<CollectionSelection>,
    /// What opens, closes, moves or changes its height.
    moving: MovingIndexes,
    /// The item that stays where the reader sees it while heights change.
    held: Option<u64>,
    /// Whether other sizes named the item that stays, and not an update of the sections.
    is_held_for_sizes: bool,
    /// The items that closed in the latest step.
    closed_items: Vec<u64>,
}

impl Default for CollectionLayout {
    fn default() -> Self {
        Self::new()
    }
}

impl CollectionLayout {
    /// Creates a layout without items, whose reader starts at the top of the first ones.
    #[must_use]
    pub fn new() -> Self {
        Self {
            sections: Vec::new(),
            items: Vec::new(),
            indexes: HashMap::new(),
            section_indexes: HashMap::new(),
            viewport: Viewport::default(),
            place: None,
            scrolls_up: false,
            selection: None,
            moving: MovingIndexes::default(),
            held: None,
            is_held_for_sizes: false,
            closed_items: Vec::new(),
        }
    }

    /// Returns the height of the content, without the insets.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.sections
            .last()
            .map_or(0.0, |section| section.bottom() + section.shown_margins().1)
    }

    /// Returns the offset of the scroll view at the reader's place.
    ///
    /// It stops at both ends of the content. The place itself stays where it is, so a content that is
    /// shorter for a moment brings the reader back to the same text.
    #[must_use]
    pub fn offset(&self) -> f64 {
        let offset = match self.place {
            None => self.smallest_offset(),
            Some(place) => self.top_of(place).unwrap_or(0.0) - self.viewport.top_inset,
        };
        self.between_ends(offset)
    }

    /// Returns where the content and the reader's place lie in the view now.
    #[must_use]
    pub fn place_in_view(&self) -> PlaceInView {
        let offset = self.offset();
        let text = self.place.and_then(|place| {
            Some(TextInView {
                item: place.id,
                top: self.top_of(place)? - offset,
            })
        });
        PlaceInView {
            content_top: -offset,
            content_end: self.height() - offset,
            text,
            shows_all: self.shows_all(),
        }
    }

    /// Returns how far a place lies below the top of the content.
    fn top_of(&self, place: Place) -> Option<f64> {
        let index = *self.indexes.get(&place.id)?;
        Some(self.items[index].top + self.distance_in(index, place.distance))
    }

    fn shows_all(&self) -> bool {
        self.largest_offset() <= self.smallest_offset()
    }

    /// Returns how far down in the view the reader sees the content move since an earlier moment.
    ///
    /// The text at the reader's place moves with the top inset, or farther when an end of the content
    /// comes into the view. For a reader who `follows_end`, the end moves with the lower edge of the
    /// visible part. Content that fits into the view at both moments moves with its top.
    ///
    /// The result means nothing if the reader or the app scrolled in between, unless the host took a
    /// reader who follows the end there.
    #[must_use]
    pub fn distance_moved_since(&self, earlier: PlaceInView, follows_end: bool) -> f64 {
        let now = self.place_in_view();
        if follows_end && !(now.shows_all && earlier.shows_all) {
            return now.content_end - earlier.content_end;
        }
        match (now.text, earlier.text) {
            (Some(text), Some(earlier_text)) if !follows_end => text.top - earlier_text.top,
            _ => now.content_top - earlier.content_top,
        }
    }

    /// Returns how far the end of the content is below what the view shows at an offset.
    ///
    /// The distance is not exact while an item in the view or below it has an estimated height. While
    /// items open or close, it is the distance after that, and the reachable height is what the content
    /// allows now. A host asks an
    /// [`EndFollower`](crate::end_follower::EndFollower) with it how far to scroll.
    #[must_use]
    pub fn distance_to_end(&self, offset: f64) -> EndDistance {
        let first = self.first_below(offset + self.viewport.top_inset);
        let height = self.coming_distance_to_end(offset).max(0.0);
        let reachable_height = if self.is_animating() {
            (self.largest_offset() - offset).min(height).max(0.0)
        } else {
            height
        };
        EndDistance {
            height,
            reachable_height,
            is_exact: !self.items[first..]
                .iter()
                .any(|item| item.is_estimated && !item.closes()),
        }
    }

    /// Returns the closest offset between both ends of the content.
    fn between_ends(&self, offset: f64) -> f64 {
        offset
            .min(self.largest_offset())
            .max(self.smallest_offset())
    }

    fn smallest_offset(&self) -> f64 {
        -self.viewport.top_inset
    }

    fn largest_offset(&self) -> f64 {
        self.offset_at_end(0.0)
    }

    /// Returns the largest offset for a content that is higher by some points.
    fn offset_at_end(&self, more: f64) -> f64 {
        let end = self.height() + more + self.viewport.bottom_inset - self.viewport.height;
        end.max(self.smallest_offset())
    }

    /// Returns the number of items.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns whether the collection has no items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Returns where an item lies, or `None` when the collection does not have it.
    #[must_use]
    pub fn place(&self, id: u64) -> Option<ItemPlace> {
        let index = *self.indexes.get(&id)?;
        Some(self.place_at(index))
    }

    fn place_at(&self, index: usize) -> ItemPlace {
        let item = &self.items[index];
        let section = &self.sections[item.section];
        let (left, width, content_left) = item.columns(section, self.viewport.is_right_to_left);
        ItemPlace {
            id: item.id,
            index,
            section_id: section.id(),
            left,
            top: item.top,
            width,
            height: item.height,
            shown_height: item.shown_height(),
            content_left,
            content_width: item.content_width,
            is_estimated: item.is_estimated,
            translation_x: item.translation.x.points(),
            translation_y: item.translation.y.points(),
            opacity: section.part,
        }
    }

    fn item(&self, id: u64) -> Option<&PlacedItem> {
        self.indexes.get(&id).map(|&index| &self.items[index])
    }

    /// Returns the items whose places lie in some heights, and those that show there while they move
    /// to another place, in the order of their places.
    pub fn items_in(&self, heights: Range<f64>) -> impl Iterator<Item = ItemPlace> {
        let is_empty = heights.is_empty();
        let first = self
            .items
            .partition_point(|item| is_empty || item.bottom() <= heights.start);
        let end = self.items.partition_point(|item| item.top < heights.end);
        let shows = move |index: usize| {
            let item = &self.items[index];
            !item.translation.is_at_rest() && overlap(&item.shown_heights(), &heights)
        };
        with_moving(first..end.max(first), &self.moving.items, shows)
            .map(|index| self.place_at(index))
    }

    /// Returns the sections whose boxes lie in some heights, and those that show there while they move
    /// to another place, in the order of their places.
    ///
    /// A host draws their backgrounds behind the items.
    pub fn sections_in(&self, heights: Range<f64>) -> impl Iterator<Item = SectionPlace> {
        let is_empty = heights.is_empty();
        let first = self
            .sections
            .partition_point(|section| is_empty || section.bottom() <= heights.start);
        let end = self
            .sections
            .partition_point(|section| section.top < heights.end);
        let shows = move |index: usize| {
            let section = &self.sections[index];
            !section.edges.is_at_rest() && overlap(&section.shown_heights(), &heights)
        };
        with_moving(first..end.max(first), &self.moving.sections, shows)
            .map(|index| self.sections[index].place(index))
    }

    /// Returns the index of the first item that ends below a height.
    fn first_below(&self, height: f64) -> usize {
        self.items.partition_point(|item| item.bottom() <= height)
    }

    /// Returns the heights that no bar covers, at the reader's place.
    fn visible(&self) -> Range<f64> {
        let offset = self.offset();
        let bottom = offset + self.viewport.height - self.viewport.bottom_inset;
        offset + self.viewport.top_inset..bottom
    }

    /// Returns the offset that shows an item, as far as the ends of the content allow it.
    ///
    /// Items on the way get their heights while the view scrolls there, so an animation asks again
    /// in each frame.
    #[must_use]
    pub fn offset_of(&self, id: u64, position: ScrollPosition) -> Option<f64> {
        let item = self.item(id)?.outer_heights();
        let Viewport {
            height,
            top_inset,
            bottom_inset,
            ..
        } = self.viewport;
        let offset = match position {
            ScrollPosition::Top => item.start - top_inset,
            ScrollPosition::Center => {
                f64::midpoint(item.start, item.end) - (height + top_inset - bottom_inset) / 2.0
            }
            ScrollPosition::Bottom => item.end + bottom_inset - height,
        };
        Some(self.between_ends(offset))
    }

    /// Takes the sections with their items in their order.
    ///
    /// Items that the collection had before keep their sizes, also in another section. A section
    /// without items takes no space. A section whose id comes again is left out with its items, and
    /// so is an item whose id comes again. An estimated height that is not a finite number from 0 on
    /// counts as 0. If the item at the reader's place is gone, the reader goes on with the next one
    /// that is still there, or at the end of the content without one. An end of the selection whose
    /// item is gone moves to the edge of the closest item in the selection that is still there.
    pub fn set_sections<'a>(
        &mut self,
        sections: impl IntoIterator<Item = Section<'a>>,
    ) -> CollectionLayoutChange {
        self.update_sections(sections, CollectionUpdate::default())
    }

    /// Takes the sections, and keeps the items of `closing` that are gone from them.
    ///
    /// Returns what the collection had before.
    fn replace_sections(
        &mut self,
        mut sections: Vec<Section<'_>>,
        mut closing: EarlierSections,
    ) -> EarlierPlaces {
        let mut earlier = EarlierPlaces {
            keeps_items: false,
            keeps_order: true,
            offset: self.offset(),
            items: std::mem::take(&mut self.items),
            indexes: std::mem::take(&mut self.indexes),
            sections: std::mem::take(&mut self.sections),
            section_indexes: std::mem::take(&mut self.section_indexes),
        };
        sections.retain(|section| {
            let index = self.section_indexes.insert(section.id, usize::MAX);
            index.is_none()
        });
        let moving_boxes = earlier.sections.iter();
        let moving_boxes: HashMap<u64, EdgeDistances> = moving_boxes
            .filter(|section| !section.edges.is_at_rest())
            .map(|section| (section.id(), section.edges))
            .collect();
        let order = Order::new(&sections, &earlier);
        closing.note_order(&order);
        let opens_new_items = closing.is_animated();
        let mut closing_sections = closing.closing_sections(&earlier, &order);
        self.items.reserve(order.items.len());
        self.indexes.reserve(order.items.len());
        self.sections.reserve(sections.len());
        self.push_closing_sections(closing_sections.below(None));
        let mut earlier_indexes = order.items.iter();
        for (section_index, section) in sections.iter().enumerate() {
            let mut closing = closing.items_of(section_index, &earlier, &order);
            let first = self.items.len();
            let mut shown = order.sections[section_index].filter(|_| !closing.is_empty());
            self.push_closing_items(closing.below(None));
            for item in section.items {
                let known = earlier_indexes.next().copied().flatten();
                let Entry::Vacant(index) = self.indexes.entry(item.id) else {
                    continue;
                };
                index.insert(self.items.len());
                let placed = PlacedItem::new(item, self.sections.len());
                if let Some(index) = known {
                    let section = earlier.items[index].section;
                    shown = earlier.section_that_shows_more(shown, section);
                }
                self.items.push(match known {
                    Some(index) => placed.with_size_of(&earlier.items[index], opens_new_items),
                    None => placed.opened_if(opens_new_items),
                });
                self.push_closing_items(closing.below(Some(item.id)));
            }
            if first < self.items.len() {
                let mut placed = PlacedSection::new(section, first..self.items.len());
                let items = &self.items[first..];
                placed.edges = moving_boxes.get(&section.id).copied().unwrap_or_default();
                placed.closes = items.iter().all(PlacedItem::closes);
                if let Some(shown) = shown {
                    placed.go_on_from(&earlier.sections[shown]);
                } else if opens_new_items {
                    placed.part = 0.0;
                }
                self.section_indexes.insert(section.id, self.sections.len());
                self.sections.push(placed);
            } else {
                self.section_indexes.remove(&section.id);
            }
            self.push_closing_sections(closing_sections.below(Some(section_index)));
        }
        self.find_what_moves();
        self.fit_sections();
        self.stack(0);
        self.keep_ends(&earlier.items, &earlier.indexes);
        if let Some(Place { id, .. }) = self.place
            && !self.indexes.contains_key(&id)
        {
            let index = earlier.indexes.get(&id).copied().unwrap_or(0);
            let next = earlier.items[index..]
                .iter()
                .find(|item| self.indexes.contains_key(&item.id));
            self.place = match next {
                Some(item) => Some(Place {
                    id: item.id,
                    distance: 0.0,
                }),
                None => self.place_of(self.largest_offset()),
            };
        }
        if self.place.is_none() && !self.items.is_empty() {
            self.place = self.place_of(self.smallest_offset());
        }
        earlier.keeps_items = opens_new_items;
        earlier.keeps_order = order.is_kept();
        earlier
    }

    fn push_closing_sections(&mut self, sections: Vec<ClosingSection>) {
        for ClosingSection { mut section, items } in sections {
            let first = self.items.len();
            self.push_closing_items(items);
            section.items = first..self.items.len();
            self.section_indexes
                .insert(section.id(), self.sections.len());
            self.sections.push(section);
        }
    }

    fn push_closing_items(&mut self, items: Vec<PlacedItem>) {
        for mut item in items {
            item.section = self.sections.len();
            self.indexes.insert(item.id, self.items.len());
            self.items.push(item);
        }
    }

    /// Gives an item another size.
    ///
    /// The call changes nothing when the collection does not have the item or when the height is not
    /// a finite number from 0 on.
    pub fn set_size(&mut self, id: u64, size: ItemSize) -> CollectionLayoutChange {
        self.set_sizes([(id, size)])
    }

    /// Gives several items other sizes at once, for example after the scroll view got another
    /// width.
    ///
    /// The call leaves out each item that [`set_size`](Self::set_size) would not change.
    pub fn set_sizes(
        &mut self,
        sizes: impl IntoIterator<Item = (u64, ItemSize)>,
    ) -> CollectionLayoutChange {
        self.update_sizes(sizes, CollectionUpdate::default())
    }

    /// Gives several items other sizes and moves the items below them as the update says.
    ///
    /// The call leaves out each item that [`set_size`](Self::set_size) would not change. If the update
    /// is animated, the host calls [`advance_animation`](Self::advance_animation) in each frame until
    /// [`is_animating`](Self::is_animating) returns `false`.
    ///
    /// The item of an earlier update stays, except for the last one when the update has no anchor and no
    /// animation. A text that grows above it moves it down with the end, as at any other time.
    pub fn update_sizes(
        &mut self,
        sizes: impl IntoIterator<Item = (u64, ItemSize)>,
        update: CollectionUpdate,
    ) -> CollectionLayoutChange {
        let earlier = self.state();
        let offset = self.offset();
        let is_replaced = self.is_held_for_sizes && (update.is_animated || update.anchor.is_some());
        let earlier_held = self.held.filter(|_| !is_replaced);
        let held = earlier_held.or(update.anchor);
        self.is_held_for_sizes |= earlier_held.is_none();
        let anchor = held.and_then(|id| Some((id, self.item(id)?.top - offset)));
        let fixed = anchor.and_then(|(id, _)| self.indexes.get(&id).copied());
        let end = offset + self.viewport.height;
        let moves_items = self.moves_items();
        let mut first = self.items.len();
        let mut changed_sections = BTreeSet::new();
        for (id, size) in sizes {
            let Some(&index) = self.indexes.get(&id).filter(|_| is_length(size.height)) else {
                continue;
            };
            let item = &mut self.items[index];
            let earlier_height = item.height;
            let earlier_largest = item.lowest_distance();
            let space = if moves_items {
                f64::INFINITY
            } else {
                space_of(item, index, fixed, end)
            };
            item.set_size(&size, update.is_animated.then_some(space));
            if item.moves() {
                self.moving.add_item(index);
            }
            changed_sections.insert(item.section);
            if earlier_height.total_cmp(&size.height).is_ne() {
                first = first.min(index);
            }
            if let Some(place) = &mut self.place
                && place.id == id
            {
                let distance = place.distance;
                let distance = size.content.distance(distance, earlier_height, size.height);
                place.set_distance(distance, earlier_largest, item.lowest_distance());
            }
        }
        for section in changed_sections {
            self.fit_section(section);
        }
        self.stack(first);
        let held = anchor.map(|(id, _)| id);
        let has_update = update.is_animated || update.anchor.is_some();
        let is_last = held.is_some() && held == self.items.last().map(|item| item.id);
        self.keep_in_place(anchor.filter(|_| has_update || !is_last));
        self.held = held.filter(|_| self.is_animating());
        self.open_items_outside_the_view();
        self.change_since(earlier)
    }

    /// Takes another size of the scroll view, for example when the phone turns or the keyboard moves.
    ///
    /// The reader's place stays. An item whose content gets
    /// another width waits for a layout again and keeps its height until then.
    pub fn set_viewport(&mut self, viewport: Viewport) -> CollectionLayoutChange {
        let earlier = self.state();
        let viewport = Viewport {
            width: length(viewport.width),
            height: length(viewport.height),
            top_inset: length(viewport.top_inset),
            bottom_inset: length(viewport.bottom_inset),
            is_right_to_left: viewport.is_right_to_left,
        };
        let earlier_viewport = std::mem::replace(&mut self.viewport, viewport);
        let has_other_columns = earlier_viewport.width.total_cmp(&viewport.width).is_ne()
            || earlier_viewport.is_right_to_left != viewport.is_right_to_left;
        if has_other_columns {
            self.fit_sections();
        }
        self.change_since(earlier)
    }

    /// Takes the offset after a scroll by the reader or the app, which chooses another place.
    ///
    /// The host does not call this for the moves that the layout asked for. An offset past an end of
    /// the content, as in a bounce, chooses the place at that end. An offset that is not a finite
    /// number leaves the place as it is.
    pub fn scroll(&mut self, offset: f64) {
        if !offset.is_finite() {
            return;
        }
        let earlier = self.offset();
        if offset < earlier {
            self.scrolls_up = true;
        } else if offset > earlier {
            self.scrolls_up = false;
        }
        self.place = self.place_of(offset);
        self.held = self.held.filter(|&id| self.is_in_view(id));
    }

    /// Returns whether a part of an item is in the view and below the bar at its top.
    fn is_in_view(&self, id: u64) -> bool {
        let offset = self.offset();
        self.item(id).is_some_and(|item| {
            item.bottom() > offset + self.viewport.top_inset
                && item.top < offset + self.viewport.height
        })
    }

    /// Returns what the reader sees at an offset, or `None` without items.
    ///
    /// In an item that closes, the place goes on to the items around it as the item gets lower.
    fn place_of(&self, offset: f64) -> Option<Place> {
        let last = self.items.len().checked_sub(1)?;
        let place = self.between_ends(offset) + self.viewport.top_inset;
        let index = if place > 0.0 {
            self.first_below(place).min(last)
        } else {
            0
        };
        let item = &self.items[index];
        Some(Place {
            id: item.id,
            distance: self.distance_from(index, place - item.top),
        })
    }

    /// Records whether an item waits for a layout, which a new item does.
    pub fn set_needs_layout(&mut self, id: u64, needs_layout: bool) {
        if let Some(&index) = self.indexes.get(&id) {
            self.items[index].needs_layout = needs_layout;
        }
    }

    /// Returns the item to lay out next, or `None` when none within `reach` of the visible heights
    /// waits for a layout.
    ///
    /// Items on the screen come first, from top to bottom. The others follow by their distance, and
    /// one that the reader scrolls away from counts as twice as far.
    #[must_use]
    pub fn next_item(&self, reach: f64) -> Option<ItemPlace> {
        let visible = self.visible();
        let middle = self.first_below(visible.start);
        let is_within = |item: &PlacedItem| item.distance(&visible) <= reach;
        let below = self.items[middle..]
            .iter()
            .take_while(|item| is_within(item))
            .position(|item| item.needs_layout)
            .map(|index| middle + index);
        let above = self.items[..middle]
            .iter()
            .rev()
            .take_while(|item| is_within(item))
            .position(|item| item.needs_layout)
            .map(|index| middle - 1 - index);
        let cost = |index: usize, is_behind: bool| {
            self.items[index].distance(&visible) * if is_behind { 2.0 } else { 1.0 }
        };
        let index = match (above, below) {
            (Some(above), Some(below)) => {
                if cost(above, !self.scrolls_up) < cost(below, self.scrolls_up) {
                    above
                } else {
                    below
                }
            }
            (above, below) => above.or(below)?,
        };
        Some(self.place_at(index))
    }

    /// Returns the items farther than `reach` from the visible heights that have a layout.
    ///
    /// A host can free their layouts and call [`set_needs_layout`](Self::set_needs_layout). They keep
    /// their heights.
    pub fn far_items(&self, reach: f64) -> impl Iterator<Item = ItemPlace> {
        let visible = self.visible();
        let is_far = move |item: &PlacedItem| {
            !item.needs_layout && item.translation.is_at_rest() && item.distance(&visible) > reach
        };
        (0..self.items.len())
            .filter(move |&index| is_far(&self.items[index]))
            .map(|index| self.place_at(index))
    }

    /// Gives every item the width of its content and every section its box.
    fn fit_sections(&mut self) {
        for section in &mut self.sections {
            section.set_content_widths(&mut self.items, &self.viewport);
            section.fit(&self.items, &self.viewport);
        }
    }

    /// Puts the items from one on, and the boxes around them, below each other.
    fn stack(&mut self, first: usize) {
        let Some(item) = self.items.get(first) else {
            return;
        };
        let first_section = item.section;
        let mut top = match first_section.checked_sub(1) {
            Some(above) => self.sections[above].bottom() + self.sections[above].shown_margins().1,
            None => 0.0,
        };
        for section in &mut self.sections[first_section..] {
            section.top = top + section.shown_margins().0;
            let start = section.items.start.max(first);
            top = if start > section.items.start {
                self.items[start - 1].outer_heights().end
            } else {
                section.top
            };
            for item in &mut self.items[start..section.items.end] {
                item.top = top + item.margins.top.min(item.shown_outer_height());
                top += item.shown_outer_height();
            }
            section.height = top - section.top;
            top += section.shown_margins().1;
        }
    }

    fn state(&self) -> (f64, f64) {
        (self.offset(), self.height())
    }

    /// Returns what changed since an earlier state.
    fn change_since(&self, (offset, height): (f64, f64)) -> CollectionLayoutChange {
        CollectionLayoutChange {
            offset_shift: self.offset() - offset,
            earlier_height: height.total_cmp(&self.height()).is_ne().then_some(height),
        }
    }
}

fn is_length(length: f64) -> bool {
    length.is_finite() && length >= 0.0
}

/// Returns a length, or 0 for a number that is none.
fn length(length: f64) -> f64 {
    if is_length(length) { length } else { 0.0 }
}

#[cfg(test)]
mod tests;
