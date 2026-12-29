//! Remembers which blocks changed, for a reader that goes over the document again after a change.

/// How many changes a document tells apart. A reader that missed more goes over the whole document,
/// and a document without a reader keeps no more than these.
const LIMIT: usize = 32;

/// Where the blocks of a document changed.
#[derive(Debug, Default)]
pub(super) struct ChangedBlocks {
    /// The number of changes so far.
    count: u64,
    /// For the latest changes, the number of the change and the index of the first block that
    /// changed then or later. Both ascend.
    firsts: Vec<(u64, usize)>,
}

impl ChangedBlocks {
    /// Records that a block changed or that the blocks from its index on are others.
    pub(super) fn add(&mut self, index: usize) {
        self.count += 1;
        while self.firsts.pop_if(|(_, first)| *first >= index).is_some() {}
        self.firsts.push((self.count, index));
        if self.firsts.len() > LIMIT {
            self.firsts[0].0 = self.firsts.remove(1).0;
        }
    }

    /// Returns the number of changes so far, which a reader gives to [`since`](Self::since) later.
    pub(super) const fn count(&self) -> u64 {
        self.count
    }

    /// Returns the index of a block above which nothing changed since there were `count` changes, or
    /// `None` when nothing changed at all.
    pub(super) fn since(&self, count: u64) -> Option<usize> {
        let mut later = self.firsts.iter().filter(|(change, _)| *change > count);
        later.next().map(|&(_, first)| first)
    }
}
