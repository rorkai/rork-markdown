//! The runs of `*`, `_` and `~` and the brackets that wait for a match, and how runs match into
//! emphasis and strikethrough.
//!
//! Runs and brackets sit in one list in the order they start. A run that can close matches as
//! soon as no bracket waits before it, because a bracket that later turns into a link keeps the
//! runs inside it from matching runs outside. While a bracket waits, the runs after it wait too,
//! and they match once the bracket turns into a link or into text.
//!
//! A run of `~` is one or two bytes long and makes a strikethrough with the nearest run of `~`
//! before it that can open for it. When the two runs differ in length, neither makes a
//! strikethrough, and the runs between them stop waiting too.
//!
//! Each entry also records how deep the records shown between it and the entry before it nest,
//! so that a match can tell whether its emphasis would nest deeper than the model allows without
//! looking at those records.

use crate::document::RecordKind;
use crate::model::{Wrap, at, record};
use crate::source::Source;

/// The index that marks no entry.
const NONE: usize = usize::MAX;

/// The number of lower bounds for openers, one for each key that [`Run::key`] returns.
const KEYS: usize = 18;

/// A run of delimiters or a bracket in the list.
#[derive(Clone, Copy, Debug)]
struct Entry {
    start: usize,
    end: usize,
    mark: Mark,
    previous: usize,
    next: usize,
    live: bool,
    /// The height of the tallest record shown between the previous live entry and this one.
    inner: u8,
}

#[derive(Clone, Copy, Debug)]
enum Mark {
    Run(Run),
    Bracket { image: bool },
}

impl Mark {
    /// Returns the number of delimiters in the run, or 1 for a bracket.
    fn length(self) -> usize {
        match self {
            Self::Run(run) => run.length,
            Self::Bracket { .. } => 1,
        }
    }
}

/// A run of `*`, `_` or `~`.
#[derive(Clone, Copy, Debug)]
struct Run {
    byte: u8,
    length: usize,
    /// The delimiters that matches used from the run's start, as a closing run.
    left: usize,
    /// The delimiters that matches used from the run's end, as an opening run.
    right: usize,
    open: bool,
    close: bool,
}

impl Run {
    fn remaining(&self) -> usize {
        self.length - self.left - self.right
    }

    /// Returns which entry of the lower bounds for openers a closing run uses. Runs that differ
    /// in this way can match different openers.
    fn key(&self) -> usize {
        let byte = match self.byte {
            b'*' => 0,
            b'_' => 1,
            _ => 2,
        };
        byte * 6 + usize::from(self.open) * 3 + self.length % 3
    }
}

/// A bracket that waits for its `]`.
#[derive(Clone, Copy, Debug)]
pub struct Bracket {
    pub index: usize,
    pub start: usize,
    /// The end of the `[` or the `![`, where the text inside the brackets starts.
    pub end: usize,
    pub image: bool,
    /// Whether the bracket can still start a link, which it cannot once a link formed after it.
    pub active: bool,
}

/// A bracket in the list that waits for its `]`.
#[derive(Clone, Copy, Debug)]
struct OpenBracket {
    index: usize,
    /// The height of the tallest record shown between this bracket and the next one that
    /// waits, or the last live entry for the innermost bracket.
    ///
    /// While a bracket waits, only new entries and the innermost bracket's own link change the
    /// heights after it, so this keeps a refused link from reading every entry after its bracket
    /// again.
    after: u8,
}

/// An emphasis, a strong emphasis or a strikethrough that two runs make, by byte offsets into the
/// document.
#[derive(Clone, Copy, Debug)]
pub struct Match {
    pub kind: RecordKind,
    pub start: usize,
    pub content_start: usize,
    pub content_end: usize,
    pub end: usize,
    /// How many levels deep the match nests, with its own.
    pub height: u8,
}

impl Match {
    /// Returns the container of the match.
    pub fn wrap(&self, source: &Source) -> Wrap {
        Wrap {
            record: record(self.kind, at(source, self.start), at(source, self.end)),
            content_start: at(source, self.content_start),
            content_end: at(source, self.content_end),
        }
    }
}

/// The runs and brackets that wait for a match, in the order they start.
#[derive(Clone, Debug)]
pub struct Delimiters {
    entries: Vec<Entry>,
    /// The index of `entries[0]`. Indices only grow, so that the list drops its entries once
    /// none of them waits any more.
    base: usize,
    last: usize,
    /// The brackets that wait, the innermost last.
    brackets: Vec<OpenBracket>,
    /// The runs before this index matched or failed to match as closing runs.
    settled: usize,
    /// For each kind of closing run, the index below which no run can open for it.
    bottoms: [usize; KEYS],
    /// For each kind of closing run, the index below which [`opens_for`](Self::opens_for) found
    /// no run that opens for it.
    searched: [usize; KEYS],
    /// For each kind of closing run, the run that [`opens_for`](Self::opens_for) last found to
    /// open for it, or `NONE`.
    found: [usize; KEYS],
    /// Brackets for links that start before this index cannot start links any more.
    inactive: usize,
    /// The height of the tallest record shown after the last live entry.
    tail: u8,
}

impl Delimiters {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            base: 0,
            last: NONE,
            brackets: Vec::new(),
            settled: 0,
            bottoms: [0; KEYS],
            searched: [0; KEYS],
            found: [NONE; KEYS],
            inactive: 0,
            tail: 0,
        }
    }

    /// Empties the stack for new content and keeps the buffers that it grew.
    pub fn clear(&mut self) {
        let Self {
            entries,
            base,
            last,
            brackets,
            settled,
            bottoms,
            searched,
            found,
            inactive,
            tail,
        } = self;
        entries.clear();
        *base = 0;
        *last = NONE;
        brackets.clear();
        *settled = 0;
        *bottoms = [0; KEYS];
        *searched = [0; KEYS];
        *found = [NONE; KEYS];
        *inactive = 0;
        *tail = 0;
    }

    /// Returns the bytes that the list reserves on the heap.
    pub fn memory(&self) -> usize {
        self.entries.capacity() * size_of::<Entry>()
            + self.brackets.capacity() * size_of::<OpenBracket>()
    }

    /// Notes a record of the given height that shows after the last entry.
    pub fn note(&mut self, height: u8) {
        self.tail = self.tail.max(height);
    }

    /// Adds a run of `byte` that covers `start..end`, which holds at most two bytes for `~`, and
    /// returns its index.
    pub fn push_run(
        &mut self,
        start: usize,
        end: usize,
        byte: u8,
        open: bool,
        close: bool,
    ) -> usize {
        self.push(Entry {
            start,
            end,
            mark: Mark::Run(Run {
                byte,
                length: end - start,
                left: 0,
                right: 0,
                open,
                close,
            }),
            previous: NONE,
            next: NONE,
            live: true,
            inner: 0,
        })
    }

    /// Returns how many delimiters of the run at `index` still wait for a match.
    pub fn remaining(&self, index: usize) -> usize {
        let entry = index
            .checked_sub(self.base)
            .and_then(|index| self.entries.get(index));
        match entry {
            Some(Entry {
                live: true,
                mark: Mark::Run(run),
                ..
            }) => run.remaining(),
            _ => 0,
        }
    }

    /// Adds a bracket that covers `start..end`, which is `[` or `![`.
    pub fn push_bracket(&mut self, start: usize, end: usize, image: bool) -> usize {
        let index = self.push(Entry {
            start,
            end,
            mark: Mark::Bracket { image },
            previous: NONE,
            next: NONE,
            live: true,
            inner: 0,
        });
        self.brackets.push(OpenBracket { index, after: 0 });
        index
    }

    fn push(&mut self, mut entry: Entry) -> usize {
        if self.last == NONE {
            self.base += self.entries.len();
            self.entries.clear();
        }
        let index = self.base + self.entries.len();
        entry.previous = self.last;
        entry.inner = self.tail;
        if let Some(innermost) = self.brackets.last_mut() {
            innermost.after = innermost.after.max(entry.inner);
        }
        if self.last != NONE {
            self.get_mut(self.last).next = index;
        }
        self.entries.push(entry);
        self.last = index;
        self.tail = 1;
        index
    }

    fn get(&self, index: usize) -> &Entry {
        &self.entries[index - self.base]
    }

    fn get_mut(&mut self, index: usize) -> &mut Entry {
        &mut self.entries[index - self.base]
    }

    /// Returns the innermost bracket that waits, if any does.
    pub fn bracket(&self) -> Option<Bracket> {
        let &OpenBracket { index, .. } = self.brackets.last()?;
        let entry = self.get(index);
        let Mark::Bracket { image } = entry.mark else {
            return None;
        };
        Some(Bracket {
            index,
            start: entry.start,
            end: entry.end,
            image,
            active: image || index >= self.inactive,
        })
    }

    /// Returns whether a run of `byte` that can close, `length` bytes long and pushed now, would
    /// find a run before it that opens for it, while no bracket waits.
    ///
    /// Whether a run opens for a kind of closing run depends only on the two runs, so a run that
    /// did not open for it never starts to. A search that finds nothing keeps its bound, and
    /// later searches for that kind read only the entries pushed since. A search that finds a run
    /// keeps it, and later searches for that kind find it again at once while it waits. A match
    /// that takes it also drops every entry after it that the search read, so no entry is read
    /// twice.
    pub fn opens_for(&mut self, byte: u8, length: usize, open: bool) -> bool {
        let run = Run {
            byte,
            length,
            left: 0,
            right: 0,
            open,
            close: true,
        };
        let key = run.key();
        let floor = self.bottoms[key].max(self.searched[key]);
        let found = self.found[key];
        if found != NONE && found >= floor && found >= self.base && self.get(found).live {
            return true;
        }
        let mut opener = self.last;
        while opener != NONE && opener >= floor {
            if let Mark::Run(other) = self.get(opener).mark
                && other.open
                && other.byte == byte
                && !rule_of_three(&other, &run)
            {
                self.found[key] = opener;
                return true;
            }
            opener = self.get(opener).previous;
        }
        self.searched[key] = self.base + self.entries.len();
        false
    }

    /// Drops the innermost bracket, whose `]` shows as text, and matches the runs that waited
    /// for it once no bracket waits any more.
    pub fn drop_bracket(&mut self, limit: u8, matches: &mut Vec<Match>) {
        if let Some(dropped) = self.brackets.pop() {
            self.remove(dropped.index);
            if let Some(innermost) = self.brackets.last_mut() {
                innermost.after = innermost.after.max(dropped.after);
            }
        }
        self.settle(limit, matches);
    }

    /// Drops every bracket, at the end of the content, and matches the runs that waited.
    pub fn drop_brackets(&mut self, limit: u8, matches: &mut Vec<Match>) {
        while let Some(dropped) = self.brackets.pop() {
            self.remove(dropped.index);
        }
        self.settle(limit, matches);
    }

    /// Matches the runs that wait to close, once no bracket waits.
    ///
    /// Emphasis may nest at most `limit` levels deep, counting the levels of the records inside
    /// it.
    pub fn settle(&mut self, limit: u8, matches: &mut Vec<Match>) {
        if !self.brackets.is_empty() {
            return;
        }
        let mut index = self.settled.max(self.base);
        while index < self.base + self.entries.len() && !self.get(index).live {
            index += 1;
        }
        let mut closer = if index < self.base + self.entries.len() {
            index
        } else {
            NONE
        };
        let mut bottoms = self.bottoms;
        while closer != NONE {
            let next = self.get(closer).next;
            self.close(closer, 0, &mut bottoms, limit, matches);
            closer = next;
        }
        self.bottoms = bottoms;
        self.settled = self.base + self.entries.len();
    }

    /// Turns the innermost bracket into a link or an image whose text ends where the shown
    /// records end, and returns the height of the link, or returns `None` and changes nothing
    /// when the link would nest deeper than `limit` levels.
    ///
    /// The runs inside the brackets match among themselves first, and every entry from the
    /// bracket on leaves the list. A link keeps the brackets before it from starting links.
    pub fn link(&mut self, limit: u8, matches: &mut Vec<Match>) -> Option<u8> {
        let &OpenBracket {
            index: bracket,
            after,
        } = self.brackets.last()?;
        if after.max(self.tail).saturating_add(1) > limit {
            return None;
        }
        self.brackets.pop();
        let mut bottoms = [bracket + 1; KEYS];
        let mut closer = self.get(bracket).next;
        while closer != NONE {
            let next = self.get(closer).next;
            self.close(closer, bracket + 1, &mut bottoms, limit - 1, matches);
            closer = next;
        }
        let height = self.inside(bracket).saturating_add(1);
        let before = self.get(bracket).inner;
        let previous = self.get(bracket).previous;
        let mut entry = bracket;
        while entry != NONE {
            self.get_mut(entry).live = false;
            entry = self.get(entry).next;
        }
        if previous == NONE {
            self.last = NONE;
        } else {
            self.get_mut(previous).next = NONE;
            self.last = previous;
        }
        self.tail = before.max(height);
        if matches!(self.get(bracket).mark, Mark::Bracket { image: false }) {
            self.inactive = bracket;
        }
        Some(height)
    }

    /// Returns what [`link`](Self::link) returns and the matches that it makes, and leaves the
    /// list as it is. Returns `None` too when the brackets hold more than `most` delimiters and
    /// brackets, because that many can match one by one.
    pub fn preview_link(&mut self, limit: u8, most: usize, matches: &mut Vec<Match>) -> Option<u8> {
        let waiting = *self.brackets.last()?;
        let from = waiting.index - self.base;
        let mut left = most;
        for entry in &self.entries[from..] {
            left = left.checked_sub(entry.mark.length())?;
        }
        let kept = self.entries[from..].to_vec();
        let (last, inactive, tail) = (self.last, self.inactive, self.tail);
        let height = self.link(limit, matches)?;
        self.entries.truncate(from);
        self.entries.extend(kept);
        let previous = self.get(waiting.index).previous;
        if previous != NONE {
            self.get_mut(previous).next = waiting.index;
        }
        self.brackets.push(waiting);
        (self.last, self.inactive, self.tail) = (last, inactive, tail);
        Some(height)
    }

    /// Returns the height of the tallest record shown after a live entry.
    ///
    /// This reads every entry after it, so only a link that then takes those entries out of the
    /// list calls it.
    fn inside(&self, index: usize) -> u8 {
        let mut height = self.tail;
        let mut entry = self.get(index).next;
        while entry != NONE {
            height = height.max(self.get(entry).inner);
            entry = self.get(entry).next;
        }
        height
    }

    /// Matches a closing run with the runs before it, down to the entry at `bottom`, until it has
    /// no delimiters left or no run before it opens for it.
    fn close(
        &mut self,
        closer: usize,
        bottom: usize,
        bottoms: &mut [usize; KEYS],
        limit: u8,
        matches: &mut Vec<Match>,
    ) {
        loop {
            let entry = *self.get(closer);
            let Mark::Run(run) = entry.mark else {
                return;
            };
            if !entry.live || !run.close || run.remaining() == 0 {
                return;
            }
            let key = run.key();
            let floor = bottom.max(bottoms[key]);
            let mut opener = entry.previous;
            let tilde = run.byte == b'~';
            while opener != NONE && opener >= floor {
                if let Mark::Run(other) = self.get(opener).mark
                    && other.open
                    && other.byte == run.byte
                    && !rule_of_three(&other, &run)
                {
                    break;
                }
                opener = self.get(opener).previous;
            }
            if opener != NONE
                && opener >= floor
                && tilde
                && matches!(self.get(opener).mark, Mark::Run(other) if other.remaining() != run.remaining())
            {
                let mut entry = closer;
                while entry != opener {
                    let previous = self.get(entry).previous;
                    self.remove(entry);
                    entry = previous;
                }
                self.remove(opener);
                return;
            }
            if opener == NONE || opener < floor {
                bottoms[key] = closer;
                if !run.open {
                    self.remove(closer);
                }
                return;
            }
            let open_entry = *self.get(opener);
            let Mark::Run(mut open_run) = open_entry.mark else {
                return;
            };
            let mut run = run;
            let used = if tilde {
                run.remaining()
            } else if open_run.remaining() >= 2 && run.remaining() >= 2 {
                2
            } else {
                1
            };
            let mut content = entry.inner;
            let mut between = open_entry.next;
            while between != closer {
                content = content.max(self.get(between).inner);
                let next = self.get(between).next;
                self.unlink(between);
                between = next;
            }
            let height = content.saturating_add(1);
            let content_start = open_entry.end - open_run.right;
            let content_end = entry.start + run.left;
            if height <= limit {
                matches.push(Match {
                    kind: if tilde {
                        RecordKind::Strikethrough
                    } else if used == 2 {
                        RecordKind::Strong
                    } else {
                        RecordKind::Emphasis
                    },
                    start: content_start - used,
                    content_start,
                    content_end,
                    end: content_end + used,
                    height,
                });
                self.get_mut(closer).inner = height;
            } else {
                self.get_mut(closer).inner = content.max(1);
            }
            open_run.right += used;
            run.left += used;
            self.get_mut(opener).mark = Mark::Run(open_run);
            self.get_mut(closer).mark = Mark::Run(run);
            if open_run.remaining() == 0 {
                self.remove(opener);
            }
            if run.remaining() == 0 {
                self.remove(closer);
                return;
            }
        }
    }

    /// Takes an entry out of the list, whose text stays where it shows.
    fn remove(&mut self, index: usize) {
        let inner = self.get(index).inner;
        let next = self.get(index).next;
        if next == NONE {
            self.tail = self.tail.max(inner);
        } else {
            let entry = self.get_mut(next);
            entry.inner = entry.inner.max(inner);
        }
        self.unlink(index);
    }

    fn unlink(&mut self, index: usize) {
        let Entry { previous, next, .. } = *self.get(index);
        if previous != NONE {
            self.get_mut(previous).next = next;
        }
        if next == NONE {
            self.last = previous;
        } else {
            self.get_mut(next).previous = previous;
        }
        self.get_mut(index).live = false;
    }
}

/// Returns whether two runs cannot match because of the rule of three in `CommonMark`, which
/// keeps a run that can both open and close from matching a run when their lengths add up to a
/// multiple of three, unless both lengths are multiples of three.
fn rule_of_three(opener: &Run, closer: &Run) -> bool {
    (opener.close || closer.open)
        && (opener.length + closer.length).is_multiple_of(3)
        && !(opener.length.is_multiple_of(3) && closer.length.is_multiple_of(3))
}
