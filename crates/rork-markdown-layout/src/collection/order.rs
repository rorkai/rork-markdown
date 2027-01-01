//! Where the sections and the items of an update were before it.

use std::collections::HashMap;

use super::Section;
use super::moving::{EarlierPlaces, longest_run};

/// Where the sections and the items of an update were, and where the earlier ones went.
pub(super) struct Order {
    /// The earlier index of each section, or `None` for a new one.
    pub(super) sections: Vec<Option<usize>>,
    /// The earlier index of each item from top to bottom, or `None` for a new one and for one whose id
    /// comes again.
    pub(super) items: Vec<Option<usize>>,
    /// The new section of each earlier item, or `None` for one that is gone.
    new_sections: Vec<Option<usize>>,
    /// Whether each earlier item is one of the most that can stay while the others go to other places
    /// in the order, or `None` if all of them keep it.
    staying: Option<Vec<bool>>,
}

impl Order {
    pub(super) fn new(sections: &[Section<'_>], earlier: &EarlierPlaces) -> Self {
        let mut order = Self {
            sections: Vec::with_capacity(sections.len()),
            items: Vec::with_capacity(sections.iter().map(|section| section.items.len()).sum()),
            new_sections: vec![None; earlier.items.len()],
            staying: None,
        };
        let (mut next_section, mut next_item) = (0, 0);
        let mut places = vec![0; earlier.items.len()];
        let (mut latest, mut is_kept) = (None, true);
        for (new_section, section) in sections.iter().enumerate() {
            let id_at = |index: usize| Some(earlier.sections.get(index)?.id());
            let found = find(
                section.id,
                &mut next_section,
                id_at,
                &earlier.section_indexes,
            );
            order.sections.push(found);
            for item in section.items {
                let id_at = |index: usize| Some(earlier.items.get(index)?.id);
                let found = find(item.id, &mut next_item, id_at, &earlier.indexes);
                let found = found.filter(|&index| order.new_sections[index].is_none());
                if let Some(index) = found {
                    order.new_sections[index] = Some(new_section);
                    places[index] = order.items.len();
                    is_kept &= latest < found;
                    latest = found;
                }
                order.items.push(found);
            }
        }
        if !is_kept {
            order.staying = Some(order.most_that_stay(&places));
        }
        order
    }

    /// Returns which earlier items can stay, for the new places of all of them.
    fn most_that_stay(&self, places: &[usize]) -> Vec<bool> {
        let left = (0..places.len()).filter(|&index| self.new_sections[index].is_some());
        let (indexes, places): (Vec<usize>, Vec<usize>) =
            left.map(|index| (index, places[index])).unzip();
        let mut staying = vec![false; self.new_sections.len()];
        for index in longest_run(&places) {
            staying[indexes[index]] = true;
        }
        staying
    }

    /// Whether the items that are left have the same order as before.
    pub(super) fn is_kept(&self) -> bool {
        self.staying.is_none()
    }

    /// Whether an earlier item is left.
    pub(super) fn keeps_items(&self) -> bool {
        self.new_sections.iter().any(Option::is_some)
    }

    /// Returns the new section of an earlier item, or `None` if the item is gone.
    pub(super) fn new_section(&self, earlier: usize) -> Option<usize> {
        self.new_sections[earlier]
    }

    /// Returns whether something that closes can lie below an earlier item, which is still there and
    /// keeps its place in the order.
    pub(super) fn stays(&self, earlier: usize) -> bool {
        self.staying.as_ref().is_none_or(|staying| staying[earlier])
    }
}

/// Returns the index of an id, and looks first at the one after the latest that it found.
///
/// Most updates keep the order of most items, and that one is then the right one. A look into the
/// table waits for memory instead, which takes several times as long with many items.
pub(super) fn find(
    id: u64,
    next: &mut usize,
    id_at: impl Fn(usize) -> Option<u64>,
    indexes: &HashMap<u64, usize>,
) -> Option<usize> {
    let index = if id_at(*next) == Some(id) {
        *next
    } else {
        *indexes.get(&id)?
    };
    *next = index + 1;
    Some(index)
}
