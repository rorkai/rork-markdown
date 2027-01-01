//! A selection that goes over several items.

use std::cmp::Ordering;
use std::collections::HashMap;

use super::{CollectionLayout, ItemPlace, PlacedItem};
use crate::document::{TextPosition, TextSelection};

/// A place in an item.
///
/// A document has places in its text. A view of the app has only its two edges, so a selection holds
/// all of it or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemPosition {
    /// Above everything that the item shows, now and later.
    Start,
    /// A place in the text of a document.
    Text(TextPosition),
    /// Below everything that the item shows, now and later.
    End,
}

impl ItemPosition {
    /// Returns the place in the text, or `None` at an edge of the item.
    #[must_use]
    pub const fn text(self) -> Option<TextPosition> {
        match self {
            Self::Text(position) => Some(position),
            Self::Start | Self::End => None,
        }
    }
}

/// A place in a collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CollectionPosition {
    /// The id of the item.
    pub item: u64,
    /// The place in the item.
    pub position: ItemPosition,
}

/// The selected part of a collection, from its start to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollectionSelection {
    /// Where the selection starts.
    pub start: CollectionPosition,
    /// Where the selection ends.
    pub end: CollectionPosition,
}

impl CollectionLayout {
    /// Returns the order of two places, or `None` when the collection no longer has one of them.
    ///
    /// Only a document knows the order of two places in its text, so `text_order` gives it when both
    /// lie in the text of the same item. A [`DocumentLayout`](crate::document::DocumentLayout) has it
    /// as [`position_order`](crate::document::DocumentLayout::position_order).
    pub fn position_order(
        &self,
        first: CollectionPosition,
        second: CollectionPosition,
        text_order: impl FnOnce(TextPosition, TextPosition) -> Option<Ordering>,
    ) -> Option<Ordering> {
        let items = self.index(first.item)?.cmp(&self.index(second.item)?);
        if items.is_ne() {
            return Some(items);
        }
        match (first.position, second.position) {
            (ItemPosition::Text(first), ItemPosition::Text(second)) => text_order(first, second),
            (first, second) if first == second => Some(Ordering::Equal),
            (ItemPosition::Start, _) | (_, ItemPosition::End) => Some(Ordering::Less),
            _ => Some(Ordering::Greater),
        }
    }

    /// Selects everything between two places, in whichever order they come, and returns the
    /// selection.
    ///
    /// `text_order` is that of [`position_order`](Self::position_order). When the collection no
    /// longer has one of the places, the selection ends.
    pub fn select(
        &mut self,
        first: CollectionPosition,
        second: CollectionPosition,
        text_order: impl FnOnce(TextPosition, TextPosition) -> Option<Ordering>,
    ) -> Option<CollectionSelection> {
        let order = self.position_order(first, second, text_order);
        self.selection = order.map(|order| {
            let (start, end) = if order.is_gt() {
                (second, first)
            } else {
                (first, second)
            };
            CollectionSelection { start, end }
        });
        self.selection
    }

    /// Selects everything, from the start of the first item to the end of the last one.
    ///
    /// The selection holds the text that arrives in the last item later, and not the items that come
    /// below it.
    pub fn select_all(&mut self) -> Option<CollectionSelection> {
        let mut items = self.items.iter().filter(|item| !item.closes());
        let edges = items
            .next()
            .map(|first| (first, items.next_back().unwrap_or(first)));
        self.selection = edges.map(|(first, last)| CollectionSelection {
            start: CollectionPosition {
                item: first.id,
                position: ItemPosition::Start,
            },
            end: CollectionPosition {
                item: last.id,
                position: ItemPosition::End,
            },
        });
        self.selection
    }

    /// Ends the selection.
    pub const fn end_selection(&mut self) {
        self.selection = None;
    }

    /// Returns the selection.
    #[must_use]
    pub const fn selection(&self) -> Option<CollectionSelection> {
        self.selection
    }

    /// Returns the selected part of an item, or `None` when the selection leaves it out.
    ///
    /// An end of the part that is `None` lies at the edge of the item. In a view of the app both do.
    #[must_use]
    pub fn selection_in(&self, id: u64) -> Option<TextSelection> {
        self.part_of(&self.selection?, id)
    }

    /// Returns the part of an item in any selection, as [`selection_in`](Self::selection_in) does for
    /// the one of the collection.
    ///
    /// A platform can move an end under a finger and set the selection only when the finger lifts.
    /// It draws the selection of each moment with this call.
    #[must_use]
    pub fn part_of(&self, selection: &CollectionSelection, id: u64) -> Option<TextSelection> {
        self.selected_part(selection, self.index(id)?)
    }

    /// Returns the items that the selection reaches with their selected parts, from top to bottom.
    pub fn selected_items(&self) -> impl Iterator<Item = (ItemPlace, TextSelection)> {
        let indexes = self.selection.and_then(|selection| {
            Some(self.index(selection.start.item)?..self.index(selection.end.item)? + 1)
        });
        let indexes = indexes.unwrap_or_default();
        indexes.filter_map(|index| {
            let part = self.selected_part(&self.selection?, index)?;
            Some((self.place_at(index), part))
        })
    }

    fn selected_part(
        &self,
        selection: &CollectionSelection,
        index: usize,
    ) -> Option<TextSelection> {
        let CollectionSelection { start, end } = selection;
        let start_order = index.cmp(&self.index(start.item)?);
        let end_order = index.cmp(&self.index(end.item)?);
        let is_left_out = self.items[index].closes()
            || start_order.is_lt()
            || end_order.is_gt()
            || (start_order.is_eq() && start.position == ItemPosition::End)
            || (end_order.is_eq() && end.position == ItemPosition::Start);
        (!is_left_out).then(|| TextSelection {
            start: start.position.text().filter(|_| start_order.is_eq()),
            end: end.position.text().filter(|_| end_order.is_eq()),
        })
    }

    /// Takes what a document kept of its selected part after its text changed.
    ///
    /// A document finds it with
    /// [`kept_selection`](crate::document::DocumentText::kept_selection). The whole selection ends
    /// when the document kept nothing, because its text changed before an end of the selection. The
    /// call changes nothing for an item that the selection leaves out.
    pub fn keep_selection(&mut self, id: u64, kept: Option<TextSelection>) {
        if self.selection_in(id).is_none() {
            return;
        }
        let (Some(selection), Some(kept)) = (&mut self.selection, kept) else {
            self.selection = None;
            return;
        };
        for (end, kept) in [
            (&mut selection.start, kept.start),
            (&mut selection.end, kept.end),
        ] {
            if end.item == id
                && let (ItemPosition::Text(position), Some(kept)) = (&mut end.position, kept)
            {
                *position = kept;
            }
        }
    }

    /// Moves each end of the selection whose item is gone to the edge of the closest item inside the
    /// selection that is still there.
    ///
    /// The selection ends when no item is left in it, and when the items came in another order that
    /// puts its end above its start.
    pub(super) fn keep_ends(
        &mut self,
        earlier: &[PlacedItem],
        earlier_indexes: &HashMap<u64, usize>,
    ) {
        let Some(CollectionSelection { start, end }) = self.selection else {
            return;
        };
        let index = |position: CollectionPosition| {
            let index = earlier_indexes.get(&position.item);
            index.copied().unwrap_or(0)
        };
        let is_there = |item: &u64| self.item(*item).is_some_and(|item| !item.closes());
        let selected = earlier.get(index(start)..=index(end)).unwrap_or_default();
        let mut left = selected.iter().map(|item| item.id).filter(is_there);
        let new_start = if is_there(&start.item) {
            Some(start)
        } else {
            left.clone().next().map(|item| CollectionPosition {
                item,
                position: ItemPosition::Start,
            })
        };
        let new_end = if is_there(&end.item) {
            Some(end)
        } else {
            left.next_back().map(|item| CollectionPosition {
                item,
                position: ItemPosition::End,
            })
        };
        self.selection = new_start
            .zip(new_end)
            .map(|(start, end)| CollectionSelection { start, end })
            .filter(|selection| self.index(selection.start.item) <= self.index(selection.end.item));
        if self.selected_items().next().is_none() {
            self.selection = None;
        }
    }

    fn index(&self, id: u64) -> Option<usize> {
        self.indexes.get(&id).copied()
    }
}
