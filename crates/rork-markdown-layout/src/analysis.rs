//! Text analysis with `parley_engine`, which finds where the lines of a text can break, the bidi
//! level and script of each character, and the text's grapheme clusters and words.
//!
//! Break opportunities follow UAX #14 through ICU4X's line segmenter, with two changes. One keeps
//! a Korean word whole, as TextKit's Hangul word priority does. A Hangul character has no
//! opportunity before it when the grapheme cluster before it starts with a Hangul character. The
//! other follows TextKit 2 around tabs. After a tab, a line can break wherever UAX #14 lets a
//! line break after a character of the class Break After. That holds even after a Hebrew letter,
//! where UAX #14 keeps a tab with the text after it, and after the combining marks that follow a
//! tab, such as a right-to-left mark, which take the tab's class by UAX #14. Before a tab where
//! UAX #14 has no opportunity, the analysis adds one that a line takes only when the tab's stop
//! does not fit or when TextKit 2's push-out moves a tab that ends the line to the next line, as
//! [`BreakOpportunity::before_tab`] tells.
//!
//! Every opportunity lies between grapheme clusters but one. A combining mark or a joiner right
//! after a space shares the space's grapheme cluster, yet UAX #14 gives it the class of a letter
//! and so lets a line break before it. TextKit 2 takes that opportunity and starts the next line
//! with the mark on macOS 27.0.1 and on the iOS 26.5 and 27.2 simulators (2026-12-18), so the
//! analysis keeps it.
//!
//! `parley_engine` offers only the rules of Unicode 15.1, so the analysis takes the opportunities
//! from ICU4X's segmenter for Unicode 18 instead. Those let a line end after the slash in `km/24h`,
//! before the number in `costs .50` and between East Asian text and a quotation mark, and they keep
//! the hyphen of a flag such as `-v` with its letter. Beside the U+00B7 in a name such as `多·达`,
//! the opportunities stay those of Unicode 15.1, because the later rules let no line break before
//! it, where TextKit 2 breaks on macOS 27.0.1 and on the iOS 26.5 and 27.2 simulators (2026-12-21).
//! So do those beside U+0387, the Greek character that is equivalent to it. After a soft hyphen, a
//! line can start where either set of rules lets it.
//!
//! TextKit 2 also breaks at some quotation marks beside other characters, such as before the
//! opening one in `里“word”中`. It picks those marks by the reader's preferred languages, which
//! the analysis does not know, so the analysis follows UAX #14 there.
//!
//! UAX #14 leaves the words of scripts such as Thai, Lao, Khmer and Myanmar to a dictionary, and
//! gives their letters and marks the class SA. The analysis carries no dictionary, so it takes the
//! opportunities between two characters of the class SA from the platform's [`BreakIterator`]. In
//! a paragraph with such characters it also takes the opportunities at quotation marks from there,
//! because TextKit 2 breaks on the outer side of the marks around a word, where UAX #14 does not.
//! Without a break iterator, two characters of the class SA have no opportunity between them, and
//! such text breaks only where other rules allow, such as after a space or a punctuation mark. A
//! mark of the class SA right after a tab is the one exception, because it takes the tab's class
//! as any combining mark does. ICU4X alone would break around a few of them, such as the Lao
//! letter U+0EA3.
//!
//! TextKit 2 fits such text by the composed character sequences of `NSString`, which can be longer
//! than grapheme clusters. In text of the class SA, a composed character sequence also holds every
//! mark after a letter or a digit, such as U+102C, and the letter after a virama that follows a
//! letter or a mark, such as the letter after U+103A or U+17D2, also with a U+200D between them. A
//! virama after a digit and its marks joins no letter. A line ends at an opportunity inside such a
//! sequence only when the whole sequence fits, and a line that breaks inside a word does not split
//! one, on the iOS 26.5 and 27.2 simulators (2026-12-22). When not even the sequence that starts a
//! line fits, the core ends the line at the first opportunity inside it, or after it when it has
//! none. It also ends a sequence at the first grapheme cluster boundary after 32 characters, so
//! that the time that layout takes stays linear in the length of the text.
//!
//! Words follow UAX #29 through ICU4X's word segmenter for scripts that need no dictionary, with
//! two changes that TextKit 2 makes on macOS 27.0.1 and on the iOS 27.2 simulator (2026-12-18).
//! A colon ends a word, as in `key:value`, where UAX #29 and the iOS 26.5 simulator let the colon
//! join two letters, and a Hangul character and a letter or number of another script next to it
//! belong to different words, as in `USB포트`. The colons are U+003A, U+FE55 and U+FF1A. Han and
//! Hiragana text has no word boundaries of that kind, so each of its grapheme clusters is a word of
//! its own, while a run of Katakana is one word. Between two characters of the class SA, the words
//! are the pieces between the opportunities that the [`BreakIterator`] finds, and such a character
//! and a letter or number beside it belong to one word unless that is a Han, Hiragana, Katakana or
//! Hangul character. Without a break iterator, each grapheme cluster of the class SA is a word.
//!
//! Bidi levels follow UAX #9. A line feed, a carriage return or the paragraph separator U+2029
//! ends a paragraph, as in TextKit, and each paragraph takes its own direction. UAX #9 bounds its
//! own work, with at most 125 levels of embedding and 63 bracket pairs open at once. The analysis
//! adds one bound of the same kind, because `parley_engine` takes time quadratic in the number of
//! isolates inside directional overrides. A paragraph whose overrides hold more than 64 isolates
//! treats each of its overrides as an embedding of the same direction, so the characters inside
//! keep their own directions instead of taking the override's.
//!
//! Each character takes a script by UAX #24, and a character whose script is Common, Inherited or
//! Unknown takes the script of the character before it in its paragraph, or of the first character
//! after it that has a script of its own when it starts the paragraph. A later paragraph therefore
//! never changes the scripts of an earlier one. Each grapheme cluster takes the script of its
//! first character that has a script of its own, such as a Devanagari vowel sign after a dotted
//! circle, so the shaping of one cluster never splits between two scripts.
//!
//! Every behavior of `parley_engine` and ICU4X that this module describes is that of
//! `parley_engine` 0.14.0 and `icu_segmenter` 2.4.0, and TextKit's paragraphs are those that
//! `NSString` finds on macOS 27.0.1, all observed on 2026-12-16. TextKit 2's breaks around tabs
//! are those of macOS 27.0.1, observed on 2026-12-17. The word boundaries were observed on
//! 2026-12-17.

use std::iter::Peekable;
use std::ops::Range;
use std::sync::Arc;
use std::{fmt, mem};

use icu_properties::props::{BidiClass, GeneralCategory, GeneralCategoryGroup, LineBreak, Script};
use icu_properties::{CodePointMapData, PropertyNamesShort, PropertyNamesShortBorrowed};
use icu_segmenter::options::LineBreakOptions;
use icu_segmenter::{GraphemeClusterSegmenter, LineSegmenter, LineSegmenterBorrowed};
use parley_engine::{AnalysisDataSources, AnalysisOptions, BaseDirection};

use crate::display_list::WritingDirection;

/// A position where a line can start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BreakOpportunity {
    /// The position, as a byte offset in the analyzed text.
    pub offset: u32,
    /// Whether the line before it must end there, as after a line feed.
    pub mandatory: bool,
    /// Whether it lies before a tab where UAX #14 has no opportunity, so that a line ends there
    /// only when the tab's stop does not fit after the line or when push-out moves a tab that ends
    /// the line to the next line, as in TextKit 2.
    pub before_tab: bool,
}

/// A paragraph of a text and the direction that it takes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ParagraphDirection {
    /// The paragraph's bytes in the analyzed text, including the separator that ends it.
    pub range: Range<u32>,
    /// The direction of the paragraph.
    pub direction: WritingDirection,
}

/// A run of characters that share one bidi level, which UAX #9 calls a level run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct LevelRun {
    /// The run's bytes in the analyzed text, which can reach from one paragraph into the next.
    pub range: Range<u32>,
    /// The bidi level, which is even for left-to-right text and odd for right-to-left text.
    pub level: u8,
}

/// A run of characters that share one script, which shaping takes as the script of its text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ScriptRun {
    /// The run's bytes in the analyzed text.
    pub range: Range<u32>,
    /// The script's ISO 15924 code, such as `*b"Latn"`, or `*b"Zyyy"` when no character of the
    /// run's paragraph has a script of its own.
    pub script: [u8; 4],
}

/// Why text cannot be analyzed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The text is 4 GiB or longer, so a 32-bit byte offset cannot reach all of it.
    TextTooLong,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TextTooLong => "the text is 4 GiB or longer",
        })
    }
}

impl std::error::Error for Error {}

/// The platform's knowledge of where lines can break inside text of the scripts that are written
/// without spaces between words, such as Thai, Lao, Khmer and Burmese, which takes a dictionary.
///
/// An [`Analyzer`] calls it on the thread that analyzes, and analyzers on several threads can call
/// it at the same time.
pub trait BreakIterator: Send + Sync {
    /// Adds to `breaks`, which is empty, the byte offsets in `text` where a line can start, in
    /// increasing order.
    ///
    /// `text` is a paragraph that holds at least one character of such a script. The analyzer
    /// reads only the offsets between two characters of such scripts and those right before and
    /// after a quotation mark, because UAX #14 gives the others, and passes over an offset inside
    /// a grapheme cluster. The same text always gets the same offsets, because a layout can keep
    /// them.
    fn line_breaks(&self, text: &str, breaks: &mut Vec<usize>);
}

/// The results of analyzing a text, which [`Analyzer::analyze`] fills in and line layout reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Analysis {
    paragraph_directions: Vec<ParagraphDirection>,
    break_opportunities: Vec<BreakOpportunity>,
    level_runs: Vec<LevelRun>,
    script_runs: Vec<ScriptRun>,
    grapheme_boundaries: Vec<u64>,
    tab_marks: Vec<u64>,
    joined_clusters: Vec<u64>,
    word_boundaries: Vec<u64>,
}

impl Analysis {
    /// Creates an empty analysis, for [`Analyzer::analyze`] to fill in.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Gives back the room that the lists of the analysis have past their lengths, as
    /// [`shrink_to_length`](crate::shrink_to_length) does, so that an analysis that a layout keeps
    /// for a paragraph that grew shorter holds no more than its text needs.
    pub(crate) fn shrink_to_length(&mut self) {
        crate::shrink_to_length(&mut self.paragraph_directions);
        crate::shrink_to_length(&mut self.break_opportunities);
        crate::shrink_to_length(&mut self.level_runs);
        crate::shrink_to_length(&mut self.script_runs);
        crate::shrink_to_length(&mut self.grapheme_boundaries);
        crate::shrink_to_length(&mut self.tab_marks);
        crate::shrink_to_length(&mut self.joined_clusters);
        crate::shrink_to_length(&mut self.word_boundaries);
    }

    /// Returns the bytes that the lists of the analysis take, room past their lengths included.
    #[cfg(test)]
    pub(crate) fn held(&self) -> usize {
        crate::held(&self.paragraph_directions)
            + crate::held(&self.break_opportunities)
            + crate::held(&self.level_runs)
            + crate::held(&self.script_runs)
            + crate::held(&self.grapheme_boundaries)
            + crate::held(&self.tab_marks)
            + crate::held(&self.joined_clusters)
            + crate::held(&self.word_boundaries)
    }

    /// The paragraphs of the text in order, each with its direction, which together cover all of
    /// it. Empty text has none.
    ///
    /// A line feed, a carriage return or the paragraph separator U+2029 ends a paragraph, as in
    /// TextKit, and belongs to the paragraph that it ends. A carriage return and the line feed
    /// after it end one paragraph together.
    #[must_use]
    pub fn paragraph_directions(&self) -> &[ParagraphDirection] {
        &self.paragraph_directions
    }

    /// The positions inside the text where a line can start, in increasing order.
    ///
    /// Every opportunity lies on a grapheme cluster boundary but the one between a space and a
    /// combining mark or a joiner after it, which share a cluster, as the module describes.
    /// Neither end of the text is included, because a paragraph always starts and ends a line
    /// there. A line feed at the end of the text therefore adds no opportunity.
    #[must_use]
    pub fn break_opportunities(&self) -> &[BreakOpportunity] {
        &self.break_opportunities
    }

    /// The level runs of the text in logical order, which together cover all of it. Empty text
    /// has none.
    ///
    /// Each grapheme cluster takes the level of its first character that rule X9 of UAX #9 does
    /// not remove, or of its first character when X9 removes them all, so a run never splits a
    /// cluster. UAX #9 alone can give the characters of one cluster different levels, as it gives
    /// the Arabic number sign U+0600 and a digit after it. It also leaves the level of a character
    /// that X9 removes, such as the joiner U+200D, to the implementation, so U+200D and a Bengali
    /// vowel sign after U+202E take the right-to-left level of the sign.
    #[must_use]
    pub fn level_runs(&self) -> &[LevelRun] {
        &self.level_runs
    }

    /// The script runs of the text in logical order, which together cover all of it. Each
    /// paragraph starts a new run, and empty text has none.
    #[must_use]
    pub fn script_runs(&self) -> &[ScriptRun] {
        &self.script_runs
    }

    /// Whether a grapheme cluster starts or ends at `offset`, a byte offset in the analyzed text.
    ///
    /// Both ends of the text are boundaries, and an offset past its end is none. Empty text has
    /// no grapheme clusters and so no boundaries.
    #[must_use]
    pub fn is_grapheme_boundary(&self, offset: u32) -> bool {
        has_bit(&self.grapheme_boundaries, offset)
    }

    /// Whether a grapheme cluster that UAX #14 keeps with the tab before it and that holds a
    /// mark starts at `offset`, as U+17B6 after a tab does, or U+0301 after a tab and U+200D.
    /// A grapheme cluster starts there, but Core Text holds the mark in the tab's cluster, and
    /// TextKit 2 never ends a line before it, even where the tab and the mark overflow the line
    /// together. A directional mark such as U+200F also takes the tab's class by UAX #14, but
    /// it is a format character rather than a mark, and Core Text gives it a cluster of its own.
    pub(crate) fn keeps_with_tab(&self, offset: u32) -> bool {
        has_bit(&self.tab_marks, offset)
    }

    /// Whether the grapheme cluster that starts at `offset` belongs to the same composed character
    /// sequence as the one before it, as the module describes for text of the class SA.
    pub(crate) fn joins_cluster_before(&self, offset: u32) -> bool {
        has_bit(&self.joined_clusters, offset)
    }

    /// Whether a word starts or ends at `offset`, a byte offset in the analyzed text, by the word
    /// boundaries of UAX #29 with the changes that the module describes.
    ///
    /// The analysis carries no dictionary, so every grapheme cluster of Han or Hiragana text
    /// starts a word of its own, and so does every grapheme cluster of a script such as Thai when
    /// the analyzer has no [`BreakIterator`]. Both ends of the text and of each paragraph are
    /// boundaries, and an offset past the end of the text is none. Empty text has no words and so
    /// no boundaries.
    #[must_use]
    pub fn is_word_boundary(&self, offset: u32) -> bool {
        has_bit(&self.word_boundaries, offset)
    }

    /// Adds the character in `character`, of the paragraph that starts at `paragraph_start`, to
    /// the script runs. `code` is the script that the character gives its grapheme cluster, which
    /// starts at `cluster_start`, or `None` when it gives none, and a cluster that takes a script
    /// after its first character moves into a run of that script as a whole.
    fn add_to_script_runs(
        &mut self,
        character: Range<u32>,
        (paragraph_start, cluster_start): (u32, u32),
        code: Option<[u8; 4]>,
    ) {
        let end = character.end;
        let run = self
            .script_runs
            .last_mut()
            .filter(|run| run.range.end > paragraph_start);
        match (run, code) {
            (Some(run), None) => run.range.end = end,
            (Some(run), Some(code)) if run.script == code => run.range.end = end,
            (Some(run), Some(code)) if run.script == COMMON => {
                run.range.end = end;
                run.script = code;
            }
            (Some(run), Some(code)) if run.range.start < cluster_start => {
                run.range.end = cluster_start;
                self.script_runs.push(ScriptRun {
                    range: cluster_start..end,
                    script: code,
                });
            }
            (Some(run), Some(code)) => {
                run.range.end = end;
                run.script = code;
            }
            (None, code) => self.script_runs.push(ScriptRun {
                range: character,
                script: code.unwrap_or(COMMON),
            }),
        }
    }

    /// Adds the character in `character`, whose bidi level is `level`, to the level runs. A
    /// character that does not start a grapheme cluster stays in the run of its cluster.
    fn add_to_level_runs(&mut self, character: Range<u32>, level: u8, grapheme_start: bool) {
        match self.level_runs.last_mut() {
            Some(run) if run.level == level || !grapheme_start => run.range.end = character.end,
            _ => self.level_runs.push(LevelRun {
                range: character,
                level,
            }),
        }
    }

    /// Returns the first offset where this analysis and `other`, the analysis of another text,
    /// differ in anything that line layout reads, or `None` when they are the same. Two runs or
    /// paragraphs that differ only in where they end differ from the earlier of their ends.
    pub(crate) fn first_difference(&self, other: &Self) -> Option<u32> {
        let Self {
            paragraph_directions,
            break_opportunities,
            level_runs,
            script_runs,
            grapheme_boundaries,
            tab_marks,
            joined_clusters,
            word_boundaries,
        } = self;
        let opportunity = break_opportunities
            .iter()
            .zip(&other.break_opportunities)
            .find(|(old, new)| old != new)
            .map(|(old, new)| old.offset.min(new.offset))
            .or_else(|| {
                let shorter = break_opportunities
                    .len()
                    .min(other.break_opportunities.len());
                [break_opportunities, &other.break_opportunities]
                    .iter()
                    .find_map(|opportunities| opportunities.get(shorter))
                    .map(|opportunity| opportunity.offset)
            });
        [
            first_run_difference(paragraph_directions, &other.paragraph_directions, |run| {
                (run.range.clone(), run.direction)
            }),
            opportunity,
            first_run_difference(level_runs, &other.level_runs, |run| {
                (run.range.clone(), run.level)
            }),
            first_run_difference(script_runs, &other.script_runs, |run| {
                (run.range.clone(), run.script)
            }),
            first_bit_difference(grapheme_boundaries, &other.grapheme_boundaries),
            first_bit_difference(tab_marks, &other.tab_marks),
            first_bit_difference(joined_clusters, &other.joined_clusters),
            first_bit_difference(word_boundaries, &other.word_boundaries),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn mark_grapheme_boundary(&mut self, offset: u32) {
        set_bit(&mut self.grapheme_boundaries, offset);
    }

    fn keep_with_tab(&mut self, offset: u32) {
        set_bit(&mut self.tab_marks, offset);
    }

    /// Records that the grapheme cluster at `offset` belongs to the composed character sequence of
    /// the one before it. Most text has no such cluster, so the set takes room only once it does.
    fn join_cluster(&mut self, offset: u32) {
        if self.joined_clusters.is_empty() {
            self.joined_clusters
                .resize(self.grapheme_boundaries.len(), 0);
        }
        set_bit(&mut self.joined_clusters, offset);
    }

    fn mark_word_boundary(&mut self, offset: u32) {
        set_bit(&mut self.word_boundaries, offset);
    }

    /// Takes the text in each range of `formulas` as an inline formula, which is one word and one
    /// grapheme cluster, except that a line can start at each offset of `breaks`, which also
    /// starts a grapheme cluster there.
    ///
    /// The formulas lie in the order of the text without overlapping, each between two grapheme
    /// clusters, and `breaks` lie inside them in increasing order. The bidi levels stay as the
    /// analysis resolved them.
    ///
    /// UAX #14 attaches a formula's U+2066 to the character before it as a combining mark, so the
    /// break before a formula that follows a Han character lies right after the U+2066. That
    /// break moves before the U+2066, where a line can end before the formula.
    pub(crate) fn hold_formulas(
        &mut self,
        formulas: impl Iterator<Item = Range<u32>> + Clone,
        breaks: &[u32],
    ) {
        for range in formulas.clone() {
            for offset in range.start + 1..range.end {
                clear_bit(&mut self.grapheme_boundaries, offset);
                clear_bit(&mut self.tab_marks, offset);
                clear_bit(&mut self.joined_clusters, offset);
                clear_bit(&mut self.word_boundaries, offset);
            }
        }
        for &offset in breaks {
            self.mark_grapheme_boundary(offset);
        }
        let mut held = formulas.peekable();
        let mut last_kept = None;
        self.break_opportunities.retain_mut(|opportunity| {
            while held
                .next_if(|range| range.end <= opportunity.offset)
                .is_some()
            {}
            if let Some(range) = held.peek().filter(|range| range.start < opportunity.offset) {
                if opportunity.offset != range.start + ISOLATE_START_LENGTH
                    || last_kept == Some(range.start)
                {
                    return false;
                }
                opportunity.offset = range.start;
            }
            last_kept = Some(opportunity.offset);
            true
        });
        let kept = self.break_opportunities.len();
        self.break_opportunities
            .resize(kept + breaks.len(), BreakOpportunity::default());
        let (mut read, mut write, mut pending) = (kept, kept + breaks.len(), breaks.len());
        while pending > 0 {
            write -= 1;
            if read > 0 && self.break_opportunities[read - 1].offset > breaks[pending - 1] {
                read -= 1;
                self.break_opportunities[write] = self.break_opportunities[read];
            } else {
                pending -= 1;
                self.break_opportunities[write] = BreakOpportunity {
                    offset: breaks[pending],
                    mandatory: false,
                    before_tab: false,
                };
            }
        }
    }
}

/// Returns the byte offsets in `text` where its grapheme clusters end, in increasing order.
///
/// The ends are the boundaries after the start of the text that [`Analysis::is_grapheme_boundary`]
/// finds in text without inline formulas, so each style run of such text ends at one of them. The
/// clusters are the extended grapheme clusters of UAX #29, which breaks before and after every
/// character that ends a paragraph but keeps a carriage return and the line feed after it in one
/// cluster, so the clusters of the whole text are those of its paragraphs.
/// The last end is the length of the text, and empty text has none.
pub fn grapheme_cluster_ends(text: &str) -> impl Iterator<Item = usize> + '_ {
    GraphemeClusterSegmenter::new().segment_str(text).skip(1)
}

/// ICU4X's line segmenter for the rules of Unicode 18.
const LINE_SEGMENTER: LineSegmenterBorrowed<'static> =
    LineSegmenter::new_neo_for_non_complex_scripts(LineBreakOptions::default());

/// The length of U+2066 in UTF-8, which starts every inline formula.
const ISOLATE_START_LENGTH: u32 = 3;

/// Returns whether `bits`, a bit for each byte offset of the text, has the bit of `offset` set.
fn has_bit(bits: &[u64], offset: u32) -> bool {
    let word = usize::try_from(offset / 64).unwrap_or(usize::MAX);
    bits.get(word)
        .is_some_and(|bits| bits & (1 << (offset % 64)) != 0)
}

/// Returns the first offset where the runs `old` and `new` differ, given each run's range and
/// value, or `None` when they are the same. A run that only ends at another offset differs from
/// the earlier of the two ends, and a run that only one of them holds differs from its start.
fn first_run_difference<T, V: PartialEq>(
    old: &[T],
    new: &[T],
    parts: impl Fn(&T) -> (Range<u32>, V),
) -> Option<u32> {
    for (old, new) in old.iter().zip(new) {
        let ((old_range, old_value), (new_range, new_value)) = (parts(old), parts(new));
        if old_range.start != new_range.start || old_value != new_value {
            return Some(old_range.start.min(new_range.start));
        }
        if old_range.end != new_range.end {
            return Some(old_range.end.min(new_range.end));
        }
    }
    let shorter = old.len().min(new.len());
    [old, new]
        .iter()
        .find_map(|runs| runs.get(shorter))
        .map(|run| parts(run).0.start)
}

/// Returns the first offset whose bit differs between `old` and `new`, two sets with a bit for
/// each byte offset of a text, or `None` when they hold the same bits.
fn first_bit_difference(old: &[u64], new: &[u64]) -> Option<u32> {
    (0..old.len().max(new.len())).find_map(|word| {
        let differ = old.get(word).copied().unwrap_or(0) ^ new.get(word).copied().unwrap_or(0);
        (differ != 0).then(|| {
            u32::try_from(word * 64)
                .unwrap_or(u32::MAX)
                .saturating_add(differ.trailing_zeros())
        })
    })
}

/// Sets the bit of `offset` in `bits`, a bit for each byte offset of the text.
fn set_bit(bits: &mut [u64], offset: u32) {
    let word = usize::try_from(offset / 64).unwrap_or(usize::MAX);
    if let Some(bits) = bits.get_mut(word) {
        *bits |= 1 << (offset % 64);
    }
}

/// Clears the bit of `offset` in `bits`, a bit for each byte offset of the text.
fn clear_bit(bits: &mut [u64], offset: u32) {
    let word = usize::try_from(offset / 64).unwrap_or(usize::MAX);
    if let Some(bits) = bits.get_mut(word) {
        *bits &= !(1 << (offset % 64));
    }
}

/// Analyzes text, keeping its memory from one text to the next.
///
/// # Examples
///
/// ```
/// use rork_markdown_layout::analysis::{Analysis, Analyzer, BreakOpportunity};
///
/// let mut analyzer = Analyzer::new();
/// let mut analysis = Analysis::new();
/// analyzer.analyze("Hello, world", None, &mut analysis)?;
/// let opportunity = BreakOpportunity {
///     offset: 7,
///     mandatory: false,
///     before_tab: false,
/// };
/// assert_eq!(analysis.break_opportunities(), [opportunity]);
/// # Ok::<(), rork_markdown_layout::analysis::Error>(())
/// ```
#[derive(Default)]
pub struct Analyzer {
    parley: parley_engine::Analyzer,
    analysis: parley_engine::Analysis,
    isolate_directions: Vec<bool>,
    open_isolates: Vec<Option<usize>>,
    directional_status: Vec<DirectionalStatus>,
    rewritten_text: String,
    break_iterator: Option<Arc<dyn BreakIterator>>,
    has_dictionary_breaks: bool,
    dictionary_breaks: Vec<usize>,
}

impl Analyzer {
    /// Creates an analyzer with empty buffers, which then grow to fit the longest paragraph that
    /// it analyzes.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Gives the analyzer the platform's break iterator, in place of any earlier one, or takes it
    /// away with `None`. Every later analysis takes the opportunities between two characters of the
    /// class SA from it, as the module describes.
    pub fn set_break_iterator(&mut self, break_iterator: Option<Arc<dyn BreakIterator>>) {
        self.break_iterator = break_iterator;
    }

    /// Takes the break iterator away and returns it, for an analyzer that replaces this one.
    pub(crate) fn take_break_iterator(&mut self) -> Option<Arc<dyn BreakIterator>> {
        self.break_iterator.take()
    }

    /// Analyzes `text` and replaces what `analysis` held with the result.
    ///
    /// `direction` is the direction of every paragraph in `text`, or `None` to give each
    /// paragraph the direction of its first strong character, as UAX #9 does. A paragraph without
    /// a strong character is then left to right.
    ///
    /// Each mandatory break of UAX #14, such as after a line feed or the line separator U+2028,
    /// ends a line. A carriage return and the line feed after it end one line together.
    ///
    /// The time and memory it takes grow in proportion to the length of `text`, apart from what the
    /// [`BreakIterator`] takes for the text that it gets.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TextTooLong`] when `text` is 4 GiB or longer. `analysis` is unchanged
    /// after an error.
    pub fn analyze(
        &mut self,
        text: &str,
        direction: Option<WritingDirection>,
        analysis: &mut Analysis,
    ) -> Result<(), Error> {
        u32::try_from(text.len()).map_err(|_| Error::TextTooLong)?;
        let options = AnalysisOptions {
            base_direction: match direction {
                None => BaseDirection::Auto,
                Some(WritingDirection::LeftToRight) => BaseDirection::Ltr,
                Some(WritingDirection::RightToLeft) => BaseDirection::Rtl,
            },
            ..AnalysisOptions::default()
        };
        analysis.paragraph_directions.clear();
        analysis.break_opportunities.clear();
        analysis.level_runs.clear();
        analysis.script_runs.clear();
        analysis.grapheme_boundaries.clear();
        analysis.tab_marks.clear();
        analysis.joined_clusters.clear();
        analysis.word_boundaries.clear();
        if !text.is_empty() {
            analysis.grapheme_boundaries.resize(text.len() / 64 + 1, 0);
            analysis.tab_marks.resize(text.len() / 64 + 1, 0);
            analysis.word_boundaries.resize(text.len() / 64 + 1, 0);
        }
        let mut start = 0;
        while start < text.len() {
            let end = paragraph_end(text, start);
            self.find_dictionary_breaks(&text[start..end]);
            self.analyze_paragraph(text, start..end, &options, analysis);
            start = end;
        }
        analysis.mark_grapheme_boundary(byte_offset(text.len()));
        analysis.mark_word_boundary(byte_offset(text.len()));
        Ok(())
    }

    /// Analyzes the paragraph of `text` in `range`, which [`Self::find_dictionary_breaks`] read
    /// last, and adds the result to `analysis`.
    fn analyze_paragraph(
        &mut self,
        text: &str,
        range: Range<usize>,
        options: &AnalysisOptions<'_>,
        analysis: &mut Analysis,
    ) {
        let paragraph = &text[range.clone()];
        let rewritten = rewrite_explicit_formatting(
            paragraph,
            &mut self.isolate_directions,
            &mut self.open_isolates,
            &mut self.directional_status,
            &mut self.rewritten_text,
        );
        self.parley.analyze(
            if rewritten {
                &self.rewritten_text
            } else {
                paragraph
            },
            options,
            &mut self.analysis,
            &AnalysisDataSources::default(),
        );
        self.start_paragraph(&range, analysis);
        let line_breaks = CodePointMapData::<LineBreak>::new();
        let script_names = PropertyNamesShort::<Script>::new();
        let levels = self.analysis.bidi_levels();
        let mut mandatory_at = None;
        let mut after_hangul_cluster = false;
        let mut dictionary_breaks = self.dictionary_breaks();
        let mut sequence = ComposedSequence::default();
        let mut after_tab = AfterTab::Other;
        let mut after_space = false;
        let mut characters = paragraph.char_indices().peekable();
        let mut line_starts = LineStarts::new(LINE_SEGMENTER.segment_str(paragraph));
        let mut cluster_start = 0;
        let mut tab_cluster = None;
        let mut cluster_has_script = false;
        let mut index = 0;
        while let Some((start, character)) = characters.next() {
            let offset = byte_offset(range.start + start);
            let end = byte_offset(range.start + start + character.len_utf8());
            let info = self.analysis.char_info().get(index);
            let grapheme_start = info.is_none_or(|info| info.is_grapheme_start());
            let hangul = info.is_some_and(|info| info.script == Script::Hangul);
            let class = line_breaks.get(character);
            let resolved = resolved_class(character, class);
            let wraps_in_15_1 = info.is_some_and(|info| info.is_soft_wrap_opportunity());
            let can_start_line =
                line_starts.can_start_line(start, (character, resolved), wraps_in_15_1);
            let with_tab = after_tab != AfterTab::Other && resolved == LineBreak::CombiningMark;
            let joins_tab = with_tab || after_tab != AfterTab::Other && resolved == LineBreak::ZWJ;
            let leaves_space =
                after_space && matches!(resolved, LineBreak::CombiningMark | LineBreak::ZWJ);
            let dictionary_break = dictionary_breaks.can_start_line(start, class);
            if sequence.takes(character, class, grapheme_start) && grapheme_start {
                analysis.join_cluster(offset);
            }
            if start > 0 {
                let kept_together = after_hangul_cluster && hangul || with_tab;
                let wraps = (grapheme_start || leaves_space)
                    && (after_tab == AfterTab::Tab && breaks_after_tab(character, resolved)
                        || dictionary_break.unwrap_or(!kept_together && can_start_line));
                let mandatory = mandatory_at == Some(offset);
                let tab = grapheme_start && character == '\t';
                let opportunity = break_opportunity(offset, mandatory, wraps, tab);
                analysis.break_opportunities.extend(opportunity);
            }
            after_tab = after_tab.then(character, resolved);
            after_space = character == ' ';
            let next = characters.peek().map(|&(_, next)| next);
            if ends_line(character, next) {
                mandatory_at = Some(end);
            }

            if grapheme_start {
                after_hangul_cluster = hangul;
                analysis.mark_grapheme_boundary(offset);
                tab_cluster = joins_tab.then_some(offset);
                cluster_start = offset;
                cluster_has_script = false;
            }
            if let Some(cluster) = tab_cluster
                && is_mark(character)
            {
                analysis.keep_with_tab(cluster);
            }
            let script = info.map_or(Script::Unknown, |info| info.script);
            let code = (!cluster_has_script
                && !matches!(script, Script::Common | Script::Inherited | Script::Unknown))
            .then(|| script_code(script_names, script));
            cluster_has_script |= code.is_some();
            analysis.add_to_script_runs(
                offset..end,
                (byte_offset(range.start), cluster_start),
                code,
            );

            let level = if grapheme_start && !levels.is_empty() {
                cluster_level(&paragraph[start..], index, &self.analysis)
            } else {
                levels.get(index).map_or(0, |level| level.to_u8())
            };
            analysis.add_to_level_runs(offset..end, level, grapheme_start);
            index += 1;
        }
        self.mark_word_boundaries(paragraph, range.start, analysis);
    }

    /// Returns where lines can start in the paragraph that [`Self::find_dictionary_breaks`] read.
    fn dictionary_breaks(&self) -> DictionaryBreaks<impl Iterator<Item = usize> + '_> {
        DictionaryBreaks {
            line_starts: self.dictionary_breaks.iter().copied().peekable(),
            is_complete: self.has_dictionary_breaks,
            after_complex_context: false,
            after_quotation_mark: false,
        }
    }

    /// Asks the break iterator where a line can start in `paragraph` when the paragraph holds a
    /// character of the class SA, and records whether it did, with the offsets that it found.
    fn find_dictionary_breaks(&mut self, paragraph: &str) {
        self.dictionary_breaks.clear();
        let asked = self
            .break_iterator
            .as_ref()
            .filter(|_| paragraph.chars().any(is_complex_context));
        self.has_dictionary_breaks = asked.is_some();
        if let Some(break_iterator) = asked {
            break_iterator.line_breaks(paragraph, &mut self.dictionary_breaks);
        }
    }

    /// Adds to `analysis` the direction that `parley_engine` found for the paragraph in `range`,
    /// and the break before it where a line must end, unless the paragraph starts the text.
    fn start_paragraph(&self, range: &Range<usize>, analysis: &mut Analysis) {
        analysis.paragraph_directions.push(ParagraphDirection {
            range: byte_offset(range.start)..byte_offset(range.end),
            direction: if self.analysis.paragraph_level().is_rtl() {
                WritingDirection::RightToLeft
            } else {
                WritingDirection::LeftToRight
            },
        });
        if range.start > 0 {
            analysis.break_opportunities.push(BreakOpportunity {
                offset: byte_offset(range.start),
                mandatory: true,
                before_tab: false,
            });
        }
    }

    /// Marks in `analysis` each word boundary that `parley_engine` found in `paragraph`, the
    /// paragraph that starts at byte `start` of the analyzed text, and each one that the module
    /// adds around a colon and between Hangul and another script. Between two characters of the
    /// class SA that the break iterator read, the offsets that it found are the boundaries. A mark
    /// or a format character stays with the character before it.
    fn mark_word_boundaries(&self, paragraph: &str, start: usize, analysis: &mut Analysis) {
        let categories = CodePointMapData::<GeneralCategory>::new();
        let infos = self.analysis.char_info();
        let mut dictionary_breaks = self.dictionary_breaks.iter().copied().peekable();
        let mut part_before = WordPart::Other;
        let mut before = None;
        for ((offset, character), info) in paragraph.char_indices().zip(infos) {
            let category = categories.get(character);
            let letter = GeneralCategoryGroup::Letter.contains(category)
                || GeneralCategoryGroup::Number.contains(category);
            let part = if self.has_dictionary_breaks && is_complex_context(character) {
                WordPart::Dictionary
            } else if letter && !joins_no_dictionary_word(info.script) {
                WordPart::Letter
            } else {
                WordPart::Other
            };
            while dictionary_breaks.next_if(|&at| at < offset).is_some() {}
            let word_boundary = match (part_before, part) {
                (WordPart::Dictionary, WordPart::Dictionary) => {
                    dictionary_breaks.next_if_eq(&offset).is_some() && info.is_grapheme_start()
                }
                (WordPart::Dictionary, WordPart::Letter)
                | (WordPart::Letter, WordPart::Dictionary) => false,
                _ => info.is_word_boundary(),
            };
            if GeneralCategoryGroup::Mark.contains(category) || category == GeneralCategory::Format
            {
                if part == WordPart::Dictionary || character == '\u{200B}' {
                    part_before = part;
                }
                if word_boundary {
                    analysis.mark_word_boundary(byte_offset(start + offset));
                }
                continue;
            }
            part_before = part;
            let hangul = letter && info.script == Script::Hangul;
            let splits = before.is_some_and(|(colon, letter_before, hangul_before)| {
                colon || is_colon(character) || letter && letter_before && hangul != hangul_before
            });
            if word_boundary || splits {
                analysis.mark_word_boundary(byte_offset(start + offset));
            }
            before = Some((is_colon(character), letter, hangul));
        }
    }
}

/// Prints none of the analyzer's buffers, so that text from an earlier analysis never reaches a
/// log.
impl fmt::Debug for Analyzer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Analyzer").finish_non_exhaustive()
    }
}

/// What a character adds to a word of a paragraph that the break iterator read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WordPart {
    /// A character of the class SA, whose words the break iterator found.
    Dictionary,
    /// A letter or number that forms one word with a character of the class SA beside it.
    Letter,
    /// Any other character.
    Other,
}

/// Returns whether a letter of `script` never belongs to the word of a character of the class SA
/// beside it.
fn joins_no_dictionary_word(script: Script) -> bool {
    matches!(
        script,
        Script::Han | Script::Hiragana | Script::Katakana | Script::Hangul
    )
}

/// Returns the bidi level of the grapheme cluster that starts with the first character of `rest`,
/// whose index among the characters of the paragraph that `analysis` covers is `index`, as
/// [`Analysis::level_runs`] describes.
fn cluster_level(rest: &str, index: usize, analysis: &parley_engine::Analysis) -> u8 {
    let classes = CodePointMapData::<BidiClass>::new();
    let source = rest
        .chars()
        .enumerate()
        .take_while(|&(ahead, _)| {
            ahead == 0
                || analysis
                    .char_info()
                    .get(index + ahead)
                    .is_some_and(|info| !info.is_grapheme_start())
        })
        .find(|&(_, character)| !removed_by_rule_x9(classes.get(character)))
        .map_or(index, |(ahead, _)| index + ahead);
    analysis
        .bidi_levels()
        .get(source)
        .map_or(0, |level| level.to_u8())
}

/// Returns whether rule X9 of UAX #9 removes a character of bidi class `class`, which leaves the
/// character's level to the implementation.
fn removed_by_rule_x9(class: BidiClass) -> bool {
    matches!(
        class,
        BidiClass::LeftToRightEmbedding
            | BidiClass::RightToLeftEmbedding
            | BidiClass::LeftToRightOverride
            | BidiClass::RightToLeftOverride
            | BidiClass::PopDirectionalFormat
            | BidiClass::BoundaryNeutral
    )
}

/// An entry of the directional status stack of UAX #9, without the levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DirectionalStatus {
    Embedding,
    Override,
    Isolate,
}

/// The ISO 15924 code of the script Common.
const COMMON: [u8; 4] = *b"Zyyy";

/// Returns the ISO 15924 code of `script`, or that of Common when ICU4X has none for it.
fn script_code(names: PropertyNamesShortBorrowed<'static, Script>, script: Script) -> [u8; 4] {
    names
        .get(script)
        .and_then(|name| name.as_bytes().try_into().ok())
        .unwrap_or(COMMON)
}

/// Returns whether `character` is a colon that ends a word, as the module describes.
fn is_colon(character: char) -> bool {
    matches!(character, ':' | '\u{FE55}' | '\u{FF1A}')
}

/// The most isolates that the directional overrides of one paragraph can hold before the
/// analysis treats those overrides as embeddings.
const MAX_OVERRIDDEN_ISOLATES: usize = 64;

const FIRST_STRONG_ISOLATE: char = '\u{2068}';
const LEFT_TO_RIGHT_OVERRIDE: char = '\u{202D}';
const RIGHT_TO_LEFT_OVERRIDE: char = '\u{202E}';

/// Writes the text that `parley_engine` analyzes in place of `paragraph` to `rewritten_text`
/// and returns `true`, or returns `false` when `paragraph` needs no change.
///
/// `parley_engine` takes time quadratic in the length of the text in two cases. It resolves each
/// first-strong isolate by scanning ahead to the pop directional isolate U+2069 that closes it,
/// which nested isolates repeat. It also scans ahead from each isolate that a directional override
/// holds, because the override hides which character closes the isolate. The rewritten text
/// replaces each first-strong isolate with the left-to-right or right-to-left isolate that UAX #9
/// resolves it to. When the overrides hold more than [`MAX_OVERRIDDEN_ISOLATES`] isolates, it
/// also replaces each override with the embedding of the same direction. Each character that it
/// swaps takes three bytes in UTF-8 and differs from the one it replaces in no Unicode property
/// that the analysis reads other than its bidi class, so every offset and break stays the same.
fn rewrite_explicit_formatting(
    paragraph: &str,
    isolate_directions: &mut Vec<bool>,
    open_isolates: &mut Vec<Option<usize>>,
    directional_status: &mut Vec<DirectionalStatus>,
    rewritten_text: &mut String,
) -> bool {
    if !paragraph.contains([
        FIRST_STRONG_ISOLATE,
        LEFT_TO_RIGHT_OVERRIDE,
        RIGHT_TO_LEFT_OVERRIDE,
    ]) {
        return false;
    }
    let classes = CodePointMapData::<BidiClass>::new();
    isolate_directions.clear();
    open_isolates.clear();
    directional_status.clear();
    let mut overridden_isolates = 0;
    for character in paragraph.chars() {
        let class = classes.get(character);
        match class {
            BidiClass::LeftToRightEmbedding | BidiClass::RightToLeftEmbedding => {
                directional_status.push(DirectionalStatus::Embedding);
            }
            BidiClass::LeftToRightOverride | BidiClass::RightToLeftOverride => {
                directional_status.push(DirectionalStatus::Override);
            }
            BidiClass::PopDirectionalFormat => {
                if directional_status
                    .last()
                    .is_some_and(|&status| status != DirectionalStatus::Isolate)
                {
                    directional_status.pop();
                }
            }
            BidiClass::FirstStrongIsolate
            | BidiClass::LeftToRightIsolate
            | BidiClass::RightToLeftIsolate => {
                if directional_status.last() == Some(&DirectionalStatus::Override) {
                    overridden_isolates += 1;
                }
                directional_status.push(DirectionalStatus::Isolate);
                let first_strong = if class == BidiClass::FirstStrongIsolate {
                    isolate_directions.push(false);
                    Some(isolate_directions.len() - 1)
                } else {
                    None
                };
                open_isolates.push(first_strong);
            }
            BidiClass::PopDirectionalIsolate => {
                if open_isolates.pop().is_some() {
                    while directional_status
                        .pop()
                        .is_some_and(|status| status != DirectionalStatus::Isolate)
                    {
                    }
                }
            }
            BidiClass::ParagraphSeparator => {
                open_isolates.clear();
                directional_status.clear();
            }
            BidiClass::LeftToRight | BidiClass::RightToLeft | BidiClass::ArabicLetter => {
                if let Some(isolate) = open_isolates.last_mut().and_then(Option::take) {
                    isolate_directions[isolate] = class != BidiClass::LeftToRight;
                }
            }
            _ => {}
        }
    }
    let embed_overrides = overridden_isolates > MAX_OVERRIDDEN_ISOLATES;
    if isolate_directions.is_empty() && !embed_overrides {
        return false;
    }
    let mut directions = isolate_directions.iter();
    rewritten_text.clear();
    rewritten_text.extend(paragraph.chars().map(|character| match character {
        FIRST_STRONG_ISOLATE => {
            if directions.next() == Some(&true) {
                '\u{2067}'
            } else {
                '\u{2066}'
            }
        }
        LEFT_TO_RIGHT_OVERRIDE if embed_overrides => '\u{202A}',
        RIGHT_TO_LEFT_OVERRIDE if embed_overrides => '\u{202B}',
        _ => character,
    }));
    true
}

/// The end of the paragraph of `text` that starts at `start`, which lies after the separator
/// that ends it or at the end of `text`. A carriage return and the line feed after it count as
/// one separator.
fn paragraph_end(text: &str, start: usize) -> usize {
    let rest = &text[start..];
    rest.find(['\n', '\r', '\u{2029}'])
        .map_or(text.len(), |index| {
            let separator = &rest[index..];
            let length = if separator.starts_with("\r\n") {
                2
            } else {
                separator.chars().next().map_or(1, char::len_utf8)
            };
            start + index + length
        })
}

/// Returns the opportunity to break a line at `offset`, given whether a line must break there,
/// whether a line can break there by UAX #14 or after a tab, and whether a tab starts there.
fn break_opportunity(
    offset: u32,
    mandatory: bool,
    wraps: bool,
    tab: bool,
) -> Option<BreakOpportunity> {
    let before_tab = tab && !wraps && !mandatory;
    (mandatory || wraps || before_tab).then_some(BreakOpportunity {
        offset,
        mandatory,
        before_tab,
    })
}

/// Returns whether `character` has the class SA of UAX #14, which the property data calls Complex
/// Context.
fn is_complex_context(character: char) -> bool {
    character >= '\u{0E00}'
        && CodePointMapData::<LineBreak>::new().get(character) == LineBreak::ComplexContext
}

/// Returns whether `character` is a virama of the class SA that joins the letter after it to the
/// composed character sequence before it. The Ahom killer U+1172B joins no letter.
fn joins_next_letter(character: char) -> bool {
    matches!(
        character,
        '\u{0E3A}' | '\u{0EBA}' | '\u{1039}' | '\u{103A}' | '\u{17D2}' | '\u{1A60}'
    )
}

/// Returns whether `character` is a nonspacing, spacing or enclosing mark.
fn is_mark(character: char) -> bool {
    matches!(
        CodePointMapData::<GeneralCategory>::new().get(character),
        GeneralCategory::NonspacingMark
            | GeneralCategory::SpacingMark
            | GeneralCategory::EnclosingMark
    )
}

/// Returns `class`, the class of `character`, as UAX #14 resolves it, which turns a character of
/// the class Complex Context into a Combining Mark when it is a nonspacing or spacing mark, such
/// as the Thai vowel sign U+0E34.
fn resolved_class(character: char, class: LineBreak) -> LineBreak {
    let mark = matches!(
        CodePointMapData::<GeneralCategory>::new().get(character),
        GeneralCategory::NonspacingMark | GeneralCategory::SpacingMark
    );
    if class == LineBreak::ComplexContext && mark {
        LineBreak::CombiningMark
    } else {
        class
    }
}

/// Where the lines of one paragraph can start.
struct LineStarts<I: Iterator<Item = usize>> {
    /// The byte offsets where a line can start by the rules of Unicode 18, without those already
    /// passed.
    offsets: Peekable<I>,
    /// The last character before the next one that is neither a combining mark nor a joiner.
    before: Option<char>,
}

impl<I: Iterator<Item = usize>> LineStarts<I> {
    fn new(offsets: I) -> Self {
        Self {
            offsets: offsets.peekable(),
            before: None,
        }
    }

    /// Returns whether a line can start at byte `offset`, before `character`, which UAX #14
    /// resolves to `class`. `wraps_in_15_1` says whether the rules of Unicode 15.1 let it.
    ///
    /// The calls go through every character of the paragraph in order.
    fn can_start_line(
        &mut self,
        offset: usize,
        (character, class): (char, LineBreak),
        wraps_in_15_1: bool,
    ) -> bool {
        while self.offsets.next_if(|&start| start < offset).is_some() {}
        let wraps = self.offsets.peek() == Some(&offset);
        let before = self.before;
        if !matches!(class, LineBreak::CombiningMark | LineBreak::ZWJ) {
            self.before = Some(character);
        }
        match (before, character) {
            (Some('\u{B7}' | '\u{387}'), _) | (_, '\u{B7}' | '\u{387}') => wraps_in_15_1,
            (Some('\u{AD}'), _) => wraps_in_15_1 || wraps,
            _ => wraps,
        }
    }
}

/// Where lines can start in one paragraph beside characters of the class SA, by the platform's
/// break iterator.
struct DictionaryBreaks<I: Iterator<Item = usize>> {
    /// The byte offsets where a line of the paragraph can start, without those already passed.
    line_starts: Peekable<I>,
    /// Whether the break iterator read the paragraph.
    is_complete: bool,
    /// Whether the character before has the class SA.
    after_complex_context: bool,
    /// Whether the character before is a quotation mark.
    after_quotation_mark: bool,
}

impl<I: Iterator<Item = usize>> DictionaryBreaks<I> {
    /// Returns whether a line can start before the next character, which starts at `offset` and
    /// has the class `class`, or `None` when UAX #14 decides that. Between two characters of the
    /// class SA, no line starts when no break iterator read the paragraph.
    fn can_start_line(&mut self, offset: usize, class: LineBreak) -> Option<bool> {
        let complex_context = class == LineBreak::ComplexContext;
        let quotation_mark = class == LineBreak::Quotation;
        let between_complex_context =
            mem::replace(&mut self.after_complex_context, complex_context) && complex_context;
        let beside_quotation_mark =
            mem::replace(&mut self.after_quotation_mark, quotation_mark) || quotation_mark;
        while self.line_starts.next_if(|&start| start < offset).is_some() {}
        (between_complex_context || self.is_complete && beside_quotation_mark)
            .then(|| self.line_starts.next_if_eq(&offset).is_some())
    }
}

/// The most characters that the analysis joins into one composed character sequence.
///
/// `NSString` sets no limit, so a letter and U+103A that repeat form one sequence as long as the
/// text (iOS 27.2 simulator, 2026-12-22). A line that breaks inside such a sequence would read all
/// of it, and laying out the lines would take time quadratic in its length. Words hold sequences
/// of a few syllables at most. A sequence that reaches the limit inside a grapheme cluster ends
/// where the cluster does.
const LONGEST_SEQUENCE: usize = 32;

/// What comes right before a character, for the composed character sequences that the module
/// describes.
#[derive(Clone, Copy, Debug, Default)]
struct ComposedSequence {
    /// The character before, or `None` at the start of a paragraph.
    before: Option<char>,
    /// Whether that character has the class SA, or is a U+200D right after such a character.
    complex_context: bool,
    /// Whether the sequence starts with a character of the class NU, such as a Burmese digit.
    after_digit: bool,
    /// Whether that character is a virama that joins a letter after it, or a U+200D after one.
    joins_letter: bool,
    /// The characters of the sequence so far.
    length: usize,
}

impl ComposedSequence {
    /// Returns whether `character`, of the class `class`, belongs to the composed character
    /// sequence of the character before it, and moves past it. `grapheme_start` tells whether the
    /// character starts a grapheme cluster. One inside a cluster always belongs to the sequence,
    /// because no line ends before it.
    fn takes(&mut self, character: char, class: LineBreak, grapheme_start: bool) -> bool {
        let joiner = character == '\u{200D}' && self.complex_context;
        let complex_context = class == LineBreak::ComplexContext || joiner;
        let is_letter = |character: char| {
            GeneralCategoryGroup::Letter
                .contains(CodePointMapData::<GeneralCategory>::new().get(character))
        };
        let joins = !grapheme_start
            || self.length < LONGEST_SEQUENCE
                && (self.joins_letter && is_letter(character)
                    || (self.complex_context || self.after_digit)
                        && complex_context
                        && is_mark(character));
        let after_digit = if joins {
            self.after_digit
        } else {
            class == LineBreak::Numeric
        };
        *self = Self {
            before: Some(character),
            complex_context,
            after_digit,
            joins_letter: joiner && self.joins_letter
                || complex_context
                    && !after_digit
                    && joins_next_letter(character)
                    && self
                        .before
                        .is_some_and(|before| is_letter(before) || is_mark(before)),
            length: if joins { self.length + 1 } else { 1 },
        };
        joins
    }
}

/// What comes right before a character since the last tab, for the breaks after a tab that
/// [`breaks_after_tab`] allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AfterTab {
    /// No tab, or a character after the last tab that UAX #14 does not keep with it.
    Other,
    /// A tab, or a mark that UAX #14 keeps with the tab before it.
    Tab,
    /// U+200D after a tab, after which no line breaks, as after any U+200D. A mark after it still
    /// stays with the tab.
    Joiner,
}

impl AfterTab {
    /// Returns how the last tab bears on the break before the next character once `character`,
    /// whose class is `resolved`, follows. A tab starts the state, a mark or U+200D that UAX #14
    /// keeps with the tab carries it on, and any other character ends it.
    fn then(self, character: char, resolved: LineBreak) -> Self {
        match (self, resolved) {
            _ if character == '\t' => Self::Tab,
            (Self::Tab | Self::Joiner, LineBreak::CombiningMark) => Self::Tab,
            (Self::Tab | Self::Joiner, LineBreak::ZWJ) => Self::Joiner,
            _ => Self::Other,
        }
    }
}

/// Returns whether a line can break between a tab and `character` after it, whose class is
/// `class`. That is where UAX #14 lets a line break after a character of the class Break After,
/// and before the opening quotation marks U+2018 and U+201C, where TextKit 2 also breaks a line
/// after a tab, though not before other opening quotation marks such as guillemets.
fn breaks_after_tab(character: char, class: LineBreak) -> bool {
    if class == LineBreak::Quotation {
        return matches!(character, '\u{2018}' | '\u{201C}');
    }
    !matches!(
        class,
        LineBreak::MandatoryBreak
            | LineBreak::CarriageReturn
            | LineBreak::LineFeed
            | LineBreak::NextLine
            | LineBreak::Space
            | LineBreak::ZWSpace
            | LineBreak::CombiningMark
            | LineBreak::ZWJ
            | LineBreak::WordJoiner
            | LineBreak::ClosePunctuation
            | LineBreak::CloseParenthesis
            | LineBreak::Exclamation
            | LineBreak::InfixNumeric
            | LineBreak::BreakSymbols
            | LineBreak::Quotation
            | LineBreak::BreakAfter
            | LineBreak::Hyphen
            | LineBreak::UnambiguousHyphen
            | LineBreak::Nonstarter
            | LineBreak::ConditionalJapaneseStarter
            | LineBreak::Inseparable
    )
}

/// Whether a line must end after `character` when `next` follows it, by UAX #14's classes BK,
/// CR, LF and NL.
pub(crate) fn ends_line(character: char, next: Option<char>) -> bool {
    match character {
        '\r' => next != Some('\n'),
        '\n' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}' => true,
        _ => false,
    }
}

/// Converts a byte offset that [`Analyzer::analyze`] has already checked to fit in 32 bits.
fn byte_offset(offset: usize) -> u32 {
    u32::try_from(offset).unwrap_or(u32::MAX)
}
