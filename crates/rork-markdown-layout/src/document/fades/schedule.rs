//! When each word that a document gains starts to fade in.

use std::ops::Range;

use super::FADE_DURATION;

/// The longest time in seconds from an update to the start of its last word.
const LONGEST_DELAY: f64 = 0.25;

/// The longest time in seconds between the starts of two words.
const LONGEST_WORD_DELAY: f64 = 0.03;

/// The shortest time in seconds between the starts of two words, which is one frame of a fade.
///
/// If an update adds more words than that leaves room for, some of them start together.
const SHORTEST_WORD_DELAY: f64 = 1.0 / 60.0;

/// The most starts in one update, which is how often the shortest delay fits into the longest one.
const MOST_STEPS: u32 = 15;

/// The text of some offsets in the source, which starts to fade in at one time.
#[derive(Clone, Debug)]
struct Step {
    source: Range<u32>,
    start: f64,
}

/// The times at which the words of a document start to fade in.
///
/// The schedule names a word by its place in the source text. The source only grows while the
/// document streams, so a word keeps its time in every new layout, and also when later text turns it
/// into a link or a heading.
#[derive(Clone, Debug)]
pub(super) struct Schedule {
    /// The steps that still fade in, in the order of their starts.
    steps: Vec<Step>,
    shown_end: u32,
    latest_start: f64,
    latest_update: f64,
}

impl Schedule {
    /// Starts with a text that shows already up to an offset in the source and does not fade in.
    pub(super) const fn new(shown_end: u32) -> Self {
        Self {
            steps: Vec::new(),
            shown_end,
            latest_start: f64::NEG_INFINITY,
            latest_update: f64::NEG_INFINITY,
        }
    }

    /// Returns the offset in the source up to which the view has shown the document. Only text after
    /// it fades in.
    pub(super) const fn shown_end(&self) -> u32 {
        self.shown_end
    }

    /// Returns when the last word has faded in, or `None` when no word fades in.
    pub(super) fn end(&self) -> Option<f64> {
        self.steps.last().map(|step| step.start + FADE_DURATION)
    }

    /// Schedules the words that an update adds.
    ///
    /// The words start one after another, and after the words of the updates before. They spread over
    /// the time that passed since the last update, which is about when the next one comes. Words that
    /// still wait for their start then never pile up while updates keep coming.
    ///
    /// `words` holds the offsets in the source where the new words start, in order. All of them lie at
    /// or after [`shown_end`](Self::shown_end), and the last one ends at `end`.
    pub(super) fn add(&mut self, words: &[u32], end: u32, now: f64) {
        self.steps.retain(|step| is_running(step.start, now));
        if words.is_empty() {
            return;
        }
        let first = now.max(self.latest_start);
        let last = now + LONGEST_DELAY.min(now - self.latest_update);
        let span = (last - first).max(0.0);
        let room = (span / SHORTEST_WORD_DELAY).round();
        let mut counts = (1..=MOST_STEPS).rev();
        let count = counts.find(|&count| f64::from(count) <= room).unwrap_or(1);
        let count = count.min(u32::try_from(words.len()).unwrap_or(MOST_STEPS));
        let delay = LONGEST_WORD_DELAY.min(span / f64::from(count));
        let first_position = u32::from(self.latest_start > now);
        let word = |step: u32| {
            words
                .get(step as usize * words.len() / count as usize)
                .copied()
        };
        for step in 0..count {
            let Some(source_start) = word(step) else {
                break;
            };
            let source_end = word(step + 1).unwrap_or(end);
            let start = first + delay * f64::from(first_position + step);
            self.steps.push(Step {
                source: source_start..source_start.max(source_end),
                start,
            });
            self.latest_start = start;
        }
        self.latest_update = now;
    }

    /// Notes that the view has shown the document up to an offset in the source.
    pub(super) fn show(&mut self, end: u32) {
        self.shown_end = self.shown_end.max(end);
    }

    /// Returns when the text at an offset in the source starts to fade in, or `None` when it shows
    /// already.
    pub(super) fn start_at(&self, offset: u32, now: f64) -> Option<f64> {
        let mut steps = self.steps.iter().rev();
        let step = steps.find(|step| step.source.contains(&offset))?;
        is_running(step.start, now).then_some(step.start)
    }

    /// Returns whether any text of some offsets in the source still fades in.
    pub(super) fn is_fading(&self, source: &Range<u32>, now: f64) -> bool {
        self.steps.iter().any(|step| {
            let start = step.source.start.max(source.start);
            start < step.source.end.min(source.end) && is_running(step.start, now)
        })
    }

    /// Returns the parts of a text that still fade in with their starts, in the order of the text and
    /// without an overlap.
    ///
    /// `offset_of` returns where the text starts that comes from an offset in the source or after it,
    /// which is `length` when none does.
    pub(super) fn fading_ranges(
        &self,
        length: u32,
        offset_of: impl Fn(u32) -> u32,
        now: f64,
    ) -> Vec<(Range<u32>, f64)> {
        let mut ranges = Vec::new();
        let mut upper = length;
        for step in self.steps.iter().rev() {
            let start = offset_of(step.source.start);
            let end = upper.min(offset_of(step.source.end));
            if start < end && is_running(step.start, now) {
                ranges.push((start..end, step.start));
            }
            upper = upper.min(start);
        }
        ranges.reverse();
        ranges
    }
}

/// Returns whether content that starts to fade in at a time has not faded in yet.
pub(super) fn is_running(start: f64, now: f64) -> bool {
    start + FADE_DURATION > now
}
