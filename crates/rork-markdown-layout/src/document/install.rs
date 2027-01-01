//! The results of layouts, which take their places in the document.

use std::sync::Arc;

use super::block::{Block, PlacedFragment};
use super::{
    CardInsets, DocumentLayout, DocumentLayoutChange, Fragment, Host, MeasuredTable, take_serial,
};
use crate::fragment::FragmentLines;
use crate::script_sample::{SampledScript, ScriptSample};
use crate::table::TableColumns;

/// The fragments that a layout of a block gave.
#[derive(Debug)]
pub struct BlockLayoutResult<T> {
    /// The id of the block.
    pub block: u64,
    /// Tells the block apart from an earlier one with the same id.
    pub version: u64,
    /// The revision of the block that was laid out.
    pub revision: u64,
    /// The revision that the block showed when the layout started.
    pub earlier_revision: Option<u64>,
    /// The index of the first element that has a fragment.
    pub first: usize,
    /// The fragments, one for each element from the first one on.
    pub fragments: Vec<Fragment<T>>,
    /// The measures of a table.
    pub table: Option<MeasuredTable>,
    /// Where the card of the block lies.
    pub card_insets: CardInsets,
    /// Whether the block keeps the fragments after these ones, whose elements did not change.
    pub keeps_fragments_after: bool,
    /// Whether the block needs no other layout, because every element has a fragment and the columns
    /// of a table fit every row.
    pub is_complete: bool,
    /// How the sentence of a script lays out, if the job laid one out after the block.
    pub sample: Option<(SampledScript, Arc<ScriptSample>)>,
}

impl<T: FragmentLines> DocumentLayout<T> {
    /// Puts the results of a job in place, unless the document changed its generation since the job
    /// started.
    pub fn install(
        &mut self,
        results: Vec<BlockLayoutResult<T>>,
        generation: u64,
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        if generation != self.generation {
            self.dropped.results.extend(results);
            return self.take_change();
        }
        let anchor = self.locate_anchor(None);
        let mut first_moved = self.blocks.len();
        let mut discarded = Vec::new();
        let mut samples = Vec::new();
        for mut result in results {
            samples.extend(result.sample.take());
            let Some(index) = self.index_of_version(result.block, result.version) else {
                self.dropped.results.push(result);
                continue;
            };
            self.install_block(result, index, host);
            if self.discards_lines {
                discarded.push(index);
            } else {
                self.await_lines(index);
            }
            first_moved = first_moved.min(index);
        }
        if let Some(index) = self.learn_scripts(samples, host) {
            first_moved = first_moved.min(index);
        }
        self.restack(first_moved);
        self.report(anchor, host);
        if self.discards_lines {
            self.discard_lines_of(discarded);
        }
        self.take_change()
    }

    /// Puts the new fragments of a block in place after those that it keeps, and before those whose
    /// elements did not change.
    ///
    /// The result is in the latest style. A result that the block already shows only brings back the
    /// lines that the document discarded, unless its columns are those of an estimate, and an older
    /// one changes nothing. Neither does one that
    /// stopped before the end of its elements if the block has fewer elements now, as after an edit
    /// that turned a list into a paragraph. If the fragments that the result builds on are gone, the
    /// block is laid out again whole. If the fragments of the block are in an earlier style, the
    /// result replaces them all.
    pub(super) fn install_block(
        &mut self,
        result: BlockLayoutResult<T>,
        index: usize,
        host: &mut dyn Host,
    ) {
        let block = &self.blocks[index];
        let shows_result =
            block.shown_revision == Some(result.revision) && block.shows_every_element(&self.style);
        if shows_result
            && block.lacks_lines()
            && columns(result.table.as_ref()) == columns(block.table.as_ref())
        {
            self.install_lines(result, index);
            return;
        }
        let end = result.first.saturating_add(result.fragments.len());
        let is_outdated = block.is_in_view()
            || result.revision < block.first_shown_revision
            || !result.is_complete && end > block.elements.len()
            || block.shown_revision.is_some_and(|shown| {
                result.revision < shown
                    || result.revision == shown
                        && !block.is_partial
                        && Arc::ptr_eq(self.style_of(block), &self.style)
            });
        if is_outdated {
            self.dropped.results.push(result);
            return;
        }
        let Some(kept) = self.kept_fragment_count(block, &result) else {
            self.queue.set(result.block, 0);
            self.dropped.results.push(result);
            return;
        };
        let mut added = result.fragments;
        let shown = added.drain(..(kept - result.first).min(added.len()));
        self.dropped.fragments.extend(shown);
        let added_count = added.len();
        self.changed.add(index);
        let mut placed = Vec::with_capacity(added_count);
        for fragment in added {
            placed.push(PlacedFragment {
                serial: take_serial(),
                fragment,
                offset: 0.0,
            });
        }
        let block = &mut self.blocks[index];
        let end_of_removed = if result.keeps_fragments_after {
            block.fragments.len().min(kept + added_count)
        } else {
            block.fragments.len()
        };
        if block.fragments.is_empty() {
            block.fragments.reserve_exact(added_count);
        }
        let mut lacking_count = 0;
        let removed = block.fragments.splice(kept..end_of_removed, placed);
        for placed in removed {
            lacking_count += usize::from(placed.fragment.value.is_none());
            self.dropped.fragments.push(placed.fragment);
        }
        block.lacking_count -= lacking_count;
        block.stack_fragments(kept);
        block.first_fragment = 0;
        block.shown_revision = Some(result.revision);
        let changed_from =
            (result.revision != block.revision).then(|| self.queue.first(block.id).unwrap_or(0));
        block.keep_table(result.table, &self.style, changed_from);
        block.fragments_style = Some(Arc::clone(&self.style));
        block.fragments_width = Some(self.width);
        block.fragments_insets = result.card_insets;
        block.is_partial = !result.is_complete;
        if result.is_complete {
            block.set_estimate(0.0);
            if result.revision == block.revision {
                self.queue.remove(block.id);
            }
        } else {
            let shown = block.fragments.len();
            self.queue.add(block.id, shown);
            self.estimate_from(index, shown, host);
        }
        self.show_script(index, kept..kept + added_count);
        self.include_fragments(index, kept..kept + added_count);
        self.first_layout.has_fragments = true;
    }

    /// Returns how many fragments of a block stay in front of those of a result, or `None` when the
    /// result does not fit after them.
    ///
    /// A result of the revision that the block shows only adds the fragments that the block lacks. A
    /// block whose first fragments are missing or in an earlier style, or whose table has other
    /// columns, takes only a whole result. A result that keeps the fragments after it fits only if
    /// it is complete and the block still shows the fragments that it was made for.
    fn kept_fragment_count(
        &self,
        block: &Block<T>,
        result: &BlockLayoutResult<T>,
    ) -> Option<usize> {
        let shows_revision = block.shown_revision == Some(result.revision);
        let has_same_columns = || columns(result.table.as_ref()) == columns(block.table.as_ref());
        let kept = if result.keeps_fragments_after {
            let fits = result.is_complete
                && result.earlier_revision == block.shown_revision
                && block.shows_every_element(&self.style);
            fits.then_some(result.first)?
        } else if block.first_fragment != 0
            || !Arc::ptr_eq(self.style_of(block), &self.style)
            || shows_revision && !has_same_columns()
        {
            return (result.first == 0).then_some(0);
        } else if shows_revision {
            block.fragments.len()
        } else if result.earlier_revision == block.shown_revision || result.first == 0 {
            result.first
        } else {
            return None;
        };
        (result.first <= kept && kept <= block.fragments.len()).then_some(kept)
    }
}

fn columns(table: Option<&MeasuredTable>) -> Option<&TableColumns> {
    table.map(|table| table.measures.columns())
}
