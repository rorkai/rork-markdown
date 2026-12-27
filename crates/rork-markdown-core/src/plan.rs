//! Plans the operations that change one block, following the writer rules of
//! `docs/PatchFormat.md`.
//!
//! The plan pairs the records that stay in place and gives every other change a run under the
//! deepest record whose children it touches, which keeps each run as small and as late as the
//! format allows. Updates then carry the new kinds, flags and values of records that stay, and the
//! ancestor entries of the runs carry their new sizes and ends. Runs merge only when the format
//! requires it.

use std::cmp::Ordering;
use std::ops::Range;

use crate::document::Record;
use crate::patch::{Ancestor, Encoder};

/// The most Replaces that one patch sends for one block, as `docs/PatchFormat.md` allows.
const MAX_REPLACES: usize = 8;

/// Writes the Updates and Replaces that turn a block's emitted records into its new records.
///
/// The roots of both trees start at the same offset and pass [`compatible`]. Every record before
/// a hint index is the same in both trees or, when its subtree reaches the hint, keeps its start
/// and depth. `hint_path` lists the old records whose subtrees reach the hint, as [`hint_path`]
/// returns them, and is empty for a hint of 0. The comparison skips the subtrees that end before
/// the hint.
pub fn write_block(
    encoder: &mut Encoder<'_>,
    id: u64,
    old: &[Record],
    new: &[Record],
    hint_path: &[usize],
) {
    let mut planner = Planner {
        old,
        new,
        hint_path,
        path: Vec::new(),
        chains: Vec::new(),
        groups: Vec::new(),
        updates: Vec::new(),
    };
    planner.pair(Pair { old: 0, new: 0 });
    planner.merge_until_valid();
    planner.emit(encoder, id);
}

/// Returns whether a record can stay in place while another takes its kind, flags, values and
/// range end.
///
/// When either record is a segment, both must be childless and end at the same offset, because a
/// segment whose end moves and a record that gains or loses children both need a run.
pub fn compatible(old: &Record, new: &Record) -> bool {
    if old.kind.is_segment() || new.kind.is_segment() {
        old.end == new.end && size(old) == 1 && size(new) == 1
    } else {
        true
    }
}

/// Returns the number of records in a record's subtree, which is at least 1 even for a record
/// whose size is wrong.
pub fn size(record: &Record) -> usize {
    (record.size as usize).max(1)
}

/// Returns the records whose subtrees reach index `hint`, from the root down, which are the
/// record just before `hint` and its ancestors.
///
/// `parents` holds the parent of each record, as [`update_parents`] keeps it, so the walk takes
/// one step for each level and never visits a sibling.
pub fn hint_path(parents: &[usize], hint: usize) -> Vec<usize> {
    let mut path = Vec::new();
    let mut next = hint.checked_sub(1);
    while let Some(record) = next {
        path.push(record);
        next = (record > 0).then(|| parents[record]);
    }
    path.reverse();
    path
}

/// Replaces the parents of the records from index `from` on with those of `records`, keeping the
/// parents before it.
///
/// The records before `from` must keep their places in the tree, as they do before a writer's
/// hint, so that their parents still hold. A root counts as its own parent, and each other record
/// gets a parent that comes before it, even in a tree whose sizes are wrong.
pub fn update_parents(parents: &mut Vec<usize>, records: &[Record], from: usize) {
    let mut open: Vec<(usize, usize)> = hint_path(parents, from)
        .into_iter()
        .map(|record| (record, record + size(&records[record])))
        .collect();
    parents.truncate(from);
    for (index, record) in records.iter().enumerate().skip(from) {
        while open.last().is_some_and(|&(_, end)| end <= index) {
            open.pop();
        }
        parents.push(open.last().map_or(0, |&(parent, _)| parent));
        open.push((index, index + size(record)));
    }
}

/// The index of a record in the old tree and of its counterpart in the new tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pair {
    old: usize,
    new: usize,
}

/// A run of sibling subtrees that one Replace removes and inserts.
#[derive(Clone, Debug)]
struct Group {
    /// The range in `Planner::chains` of the pairs from the root down to the run's parent.
    chain: Range<usize>,
    old: Range<usize>,
    new: Range<usize>,
}

struct Planner<'a> {
    old: &'a [Record],
    new: &'a [Record],
    hint_path: &'a [usize],
    path: Vec<Pair>,
    chains: Vec<Pair>,
    groups: Vec<Group>,
    updates: Vec<Pair>,
}

impl Planner<'_> {
    /// Compares a record that stays in place with its counterpart and walks their children.
    ///
    /// The children pair up by start. Each stretch of unmatched children forms a group under
    /// this record, and each matched child is compared in turn, so a change on either side of an
    /// unchanged child does not send that child again unless a later merge needs it. Groups come
    /// out in document order, with a deeper group first when two runs start at the same index.
    fn pair(&mut self, at: Pair) {
        let (old, new) = (self.old[at.old], self.new[at.new]);
        if old.kind != new.kind || old.flags != new.flags || old.values != new.values {
            self.updates.push(at);
        }
        if old.kind.is_segment() {
            return;
        }
        let first = self.first_children(at, self.path.len());
        self.path.push(at);
        let groups = self.groups.len();
        let children = Children {
            old: self.old,
            new: self.new,
            cursor: first,
            end: Pair {
                old: at.old + size(&old),
                new: at.new + size(&new),
            },
        };
        let mut run: Option<(Pair, Pair)> = None;
        for step in children {
            match step {
                Step::Unmatched { at, after } => {
                    run = Some((run.map_or(at, |(start, _)| start), after));
                }
                Step::Matched(child) => {
                    if let Some((start, end)) = run.take() {
                        self.push_group(start.old..end.old, start.new..end.new);
                    }
                    self.pair(child);
                }
            }
        }
        if let Some((start, end)) = run {
            self.push_group(start.old..end.old, start.new..end.new);
        }
        if self.groups.len() == groups && old.end != new.end {
            let (old_end, new_end) = (at.old + size(&old), at.new + size(&new));
            self.push_group(old_end..old_end, new_end..new_end);
        }
        self.path.pop();
    }

    /// Returns the first children of a pair that the comparison has to look at, given how many
    /// levels below the root the pair sits.
    ///
    /// When the pair holds one record on the hint's path at the same index in both trees, the
    /// children before the next record on the path are the same in both trees, so the comparison
    /// starts at that record. A pair at different indices paired a hinted record with another
    /// sibling, which the hint says nothing about, so it starts at the first children.
    fn first_children(&self, at: Pair, depth: usize) -> Pair {
        match (self.hint_path.get(depth), self.hint_path.get(depth + 1)) {
            (Some(&record), Some(&child)) if record == at.old && record == at.new => Pair {
                old: child,
                new: child,
            },
            _ => Pair {
                old: at.old + 1,
                new: at.new + 1,
            },
        }
    }

    fn push_group(&mut self, old: Range<usize>, new: Range<usize>) {
        let start = self.chains.len();
        self.chains.extend_from_slice(&self.path);
        self.groups.push(Group {
            chain: start..self.chains.len(),
            old,
            new,
        });
    }

    fn chain(&self, group: &Group) -> &[Pair] {
        &self.chains[group.chain.clone()]
    }

    /// Merges groups until every Replace leaves valid ranges and the block has at most eight.
    ///
    /// Both passes take time in proportion to the number of groups, apart from sorting the gaps
    /// between them, so a block with many scattered changes does not make the writer quadratic.
    fn merge_until_valid(&mut self) {
        self.rebuild(&[]);
        if self.groups.len() > MAX_REPLACES {
            let joins = self.joins();
            self.rebuild(&joins);
        }
    }

    /// Returns, for each group, whether it joins the group before it so that at most eight
    /// remain.
    ///
    /// The groups stay apart at the seven gaps where merging two neighbors would send the most
    /// records that no group sends already, and the earlier gap wins a tie, so a merge sends
    /// again as few unchanged records as it can. A merge under a shallow record also holds the
    /// groups that share its children with the two neighbors, so their records do not count
    /// against it. Each gap counts on its own, because choosing the best seven together is a
    /// search that grows faster than the number of groups.
    fn joins(&self) -> Vec<bool> {
        let groups = &self.groups;
        let records = |group: &Group| group.old.len() + group.new.len();
        let mut sent = vec![0];
        for group in groups {
            sent.push(sent[sent.len() - 1] + records(group));
        }
        let depths: Vec<usize> = groups
            .windows(2)
            .map(|pair| shared_depth(self.chain(&pair[0]), self.chain(&pair[1])))
            .collect();
        let held = held_groups(&depths);
        let mut widest: Vec<(usize, usize)> = Vec::with_capacity(MAX_REPLACES);
        for index in 1..groups.len() {
            let merged = self.merged(&groups[index - 1], &groups[index]);
            let range = &held[index - 1];
            let width = records(&merged).saturating_sub(sent[range.end] - sent[range.start]);
            let rank = widest.partition_point(|&(wider, _)| wider >= width);
            if rank < MAX_REPLACES - 1 {
                widest.insert(rank, (width, index));
                widest.truncate(MAX_REPLACES - 1);
            }
        }
        let mut joins = vec![true; groups.len()];
        joins[0] = false;
        for &(_, index) in &widest {
            joins[index] = false;
        }
        joins
    }

    /// Rebuilds the groups in document order, merging a group into the one before it when
    /// `joins` asks for it or when the two would leave ranges out of order.
    ///
    /// A merged run can hold groups on either side of the two it came from, and those groups
    /// disappear into it.
    fn rebuild(&mut self, joins: &[bool]) {
        let groups = std::mem::take(&mut self.groups);
        let mut output: Vec<Group> = Vec::with_capacity(groups.len());
        let mut next = 0;
        while let Some(group) = groups.get(next) {
            let mut group = group.clone();
            let mut join = joins.get(next).copied().unwrap_or(false);
            next += 1;
            while let Some(last) = output.pop() {
                if !join && !self.conflicts(&last, &group) {
                    output.push(last);
                    break;
                }
                join = false;
                group = self.merged(&last, &group);
                while output
                    .last()
                    .is_some_and(|earlier| self.holds(&group, earlier))
                {
                    output.pop();
                }
                while groups
                    .get(next)
                    .is_some_and(|later| self.holds(&group, later))
                {
                    next += 1;
                }
            }
            output.push(group);
        }
        self.groups = output;
    }

    /// Returns whether a group's Replace would leave ranges out of order until the next group's
    /// Replace.
    ///
    /// A Replace gives each record on its chain the end that the record has after the patch
    /// once no later Replace names the record. Before that, it gives the larger of the record's
    /// old end and the end of what now lies under it, which is the end it gives the record's
    /// child on the chain or, for the run's parent, the end of the run's records. That holds
    /// every child whether it has changed yet or not, and never passes the larger of the record's
    /// old end and its end after the patch. The old end fits before the record's old next
    /// sibling, so the only range that this can break is that of the next sibling, when a later
    /// group removes it and the record's end after the patch reaches past its start. The check at
    /// the record's last naming catches that case, and the merged run holds every run inside the
    /// record.
    fn conflicts(&self, group: &Group, next: &Group) -> bool {
        let chain = self.chain(group);
        let shared = shared_depth(chain, self.chain(next));
        (shared.max(1)..chain.len()).any(|depth| {
            let (parent, record) = (chain[depth - 1], chain[depth]);
            let sibling = record.old + size(&self.old[record.old]);
            sibling < parent.old + size(&self.old[parent.old])
                && self.old[sibling].start < self.new[record.new].end
        })
    }

    /// Returns the group whose run holds the runs of two groups, under the deepest record that
    /// holds both, where `a` comes before `b` in document order.
    fn merged(&self, a: &Group, b: &Group) -> Group {
        let (chain_a, chain_b) = (self.chain(a), self.chain(b));
        let shared = shared_depth(chain_a, chain_b);
        let (old_start, new_start) = chain_a
            .get(shared)
            .map_or((a.old.start, a.new.start), |child| (child.old, child.new));
        let (old_end, new_end) = chain_b.get(shared).map_or((b.old.end, b.new.end), |child| {
            (
                child.old + size(&self.old[child.old]),
                child.new + size(&self.new[child.new]),
            )
        });
        Group {
            chain: a.chain.start..a.chain.start + shared,
            old: old_start..old_end,
            new: new_start..new_end,
        }
    }

    /// Returns whether the run of `outer` holds the run of `inner`, so that sending `outer`
    /// sends `inner` too.
    fn holds(&self, outer: &Group, inner: &Group) -> bool {
        let depth = outer.chain.len() - 1;
        let parent = self.chains[outer.chain.end - 1];
        let chain = self.chain(inner);
        if chain.get(depth) != Some(&parent) {
            return false;
        }
        chain.get(depth + 1).map_or(
            outer.old.start <= inner.old.start
                && inner.old.end <= outer.old.end
                && outer.new.start <= inner.new.start
                && inner.new.end <= outer.new.end,
            |child| outer.old.contains(&child.old),
        )
    }

    /// Writes the Updates at their old indices and then the Replaces in document order.
    fn emit(&self, encoder: &mut Encoder<'_>, id: u64) {
        for update in &self.updates {
            if !self
                .groups
                .iter()
                .any(|group| group.old.contains(&update.old))
            {
                encoder.update(id, update.old, &self.new[update.new]);
            }
        }
        let mut ancestors = Vec::new();
        for (index, group) in self.groups.iter().enumerate() {
            let chain = self.chain(group);
            let next = self.groups.get(index + 1).map(|next| self.chain(next));
            let (inserted, removed) =
                self.groups[..index]
                    .iter()
                    .fold((0, 0), |(inserted, removed), earlier| {
                        (inserted + earlier.new.len(), removed + earlier.old.len())
                    });
            ancestors.clear();
            for (depth, record) in chain.iter().enumerate() {
                let mut shift = (0, 0);
                let mut growth = (group.new.len(), group.old.len());
                for earlier in &self.groups[..index] {
                    let counts = if self.chain(earlier).get(depth) == Some(record) {
                        &mut growth
                    } else {
                        &mut shift
                    };
                    counts.0 += earlier.new.len();
                    counts.1 += earlier.old.len();
                }
                ancestors.push(Ancestor {
                    index: (record.old + shift.0).saturating_sub(shift.1),
                    size: (size(&self.old[record.old]) + growth.0).saturating_sub(growth.1),
                    end: 0,
                });
            }
            let mut child_end = self.new[group.new.clone()]
                .iter()
                .map(|record| record.end)
                .max();
            for (depth, record) in chain.iter().enumerate().rev() {
                let last = next.is_none_or(|next| next.get(depth) != Some(record));
                let end = if last {
                    self.new[record.new].end
                } else {
                    child_end.map_or(self.old[record.old].end, |child_end: u32| {
                        child_end.max(self.old[record.old].end)
                    })
                };
                ancestors[depth].end = end;
                child_end = Some(end);
            }
            encoder.replace(
                id,
                (group.old.start + inserted).saturating_sub(removed),
                group.old.len(),
                &self.new[group.new.clone()],
                &ancestors,
            );
        }
    }
}

/// Returns how many pairs two chains share from the root down.
fn shared_depth(a: &[Pair], b: &[Pair]) -> usize {
    a.iter().zip(b).take_while(|(a, b)| a == b).count()
}

/// Returns, for each gap between neighboring groups, the range of groups that one run holds
/// when it merges the two groups beside the gap.
///
/// `depths` gives how many records of their chains each pair of neighbors shares. The merged
/// run sits that deep, so it also holds each further group that keeps sharing one more record
/// with its neighbor. Two passes with a stack find where each range stops, in time that grows
/// with the number of gaps.
fn held_groups(depths: &[usize]) -> Vec<Range<usize>> {
    let mut held = vec![0..depths.len() + 1; depths.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (gap, &depth) in depths.iter().enumerate() {
        while stack.last().is_some_and(|&top| depths[top] > depth) {
            stack.pop();
        }
        held[gap].start = stack.last().map_or(0, |&top| top + 1);
        stack.push(gap);
    }
    stack.clear();
    for (gap, &depth) in depths.iter().enumerate().rev() {
        while stack.last().is_some_and(|&top| depths[top] > depth) {
            stack.pop();
        }
        held[gap].end = stack.last().map_or(depths.len() + 1, |&top| top + 1);
        stack.push(gap);
    }
    held
}

/// One step of pairing the children of two records.
enum Step {
    /// Two children that stay in place, at this pair of indices.
    Matched(Pair),
    /// Children that a run must replace, which cover the indices from `at` up to `after` in each
    /// tree.
    Unmatched { at: Pair, after: Pair },
}

/// Pairs the children of an old record with those of a new one by their starts.
struct Children<'a> {
    old: &'a [Record],
    new: &'a [Record],
    cursor: Pair,
    end: Pair,
}

impl Children<'_> {
    /// Orders two children that share a start when one of them is empty and the other is not.
    ///
    /// The empty one comes first when its next sibling on the same side shares its start too,
    /// so that a new or removed empty sibling does not take the place of the unchanged child
    /// after it. Otherwise the two pair up, as they do when a child becomes empty or stops being
    /// empty.
    fn empty_first(&self, old: &Record, new: &Record) -> Ordering {
        let followed = |records: &[Record], at: usize, end: usize| {
            let next = at + size(&records[at]);
            next < end && records[next].start == records[at].start
        };
        let (old_empty, new_empty) = (old.start == old.end, new.start == new.end);
        if old_empty && !new_empty && followed(self.old, self.cursor.old, self.end.old) {
            Ordering::Less
        } else if new_empty && !old_empty && followed(self.new, self.cursor.new, self.end.new) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
}

impl Iterator for Children<'_> {
    type Item = Step;

    fn next(&mut self) -> Option<Step> {
        let old = (self.cursor.old < self.end.old).then(|| &self.old[self.cursor.old]);
        let new = (self.cursor.new < self.end.new).then(|| &self.new[self.cursor.new]);
        let (old, new) = match (old, new) {
            (None, None) => return None,
            (Some(old), Some(new)) => match old
                .start
                .cmp(&new.start)
                .then_with(|| self.empty_first(old, new))
            {
                Ordering::Less => (Some(old), None),
                Ordering::Greater => (None, Some(new)),
                Ordering::Equal => (Some(old), Some(new)),
            },
            pair => pair,
        };
        let at = self.cursor;
        if let Some(old) = old {
            self.cursor.old += size(old);
        }
        if let Some(new) = new {
            self.cursor.new += size(new);
        }
        Some(match (old, new) {
            (Some(old), Some(new)) if compatible(old, new) => Step::Matched(at),
            _ => Step::Unmatched {
                at,
                after: self.cursor,
            },
        })
    }
}
