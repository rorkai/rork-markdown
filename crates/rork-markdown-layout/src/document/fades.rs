//! How the content that a document gains fades in.
//!
//! [`Fades`] decides what is new, when each word starts and which part of a fragment fades. It has
//! no clock, so the host passes the time in seconds. The host runs the fade, in which a word goes
//! from nothing to its full opacity in [`FADE_DURATION`].
//!
//! Nothing fades in that the view showed before, and text never fades twice. Only content near the
//! visible area fades. A block on a card, such as code or a table, fades in as a whole when it is
//! new, and so does a new row of a table.

mod schedule;

use std::cell::OnceCell;
use std::collections::HashMap;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::RecordKind;

use self::schedule::{Schedule, is_running};
use super::{DocumentLayout, FragmentId, FragmentPlace, Frame};
use crate::block_text::BlockText;
use crate::content::TextElement;
use crate::excerpt::{SelectedText, SourceOffsets};
use crate::geometry::grapheme_cluster_ends;

/// The time in seconds that a word takes to fade in.
pub const FADE_DURATION: f64 = 0.25;

/// A place to the left, to the right, above and below everything that a fragment can draw.
const FAR: f64 = 1_000_000.0;

/// The largest gap between two characters that still count as next to each other.
const TOUCHING_DISTANCE: f64 = 0.5;

/// Gives the texts that fade in with their lines.
pub trait FadingTexts {
    /// Returns the text of an element as the document shows it, with
    /// [what each record shows](BlockText::record_ranges).
    ///
    /// The result is `None` when the platform cannot build that text again, such as while a new style
    /// waits for its layout.
    fn text(&mut self, element: FragmentId) -> Option<Arc<BlockText>>;

    /// Returns the lines of an element, or `None` when the platform has none.
    fn lines(&mut self, element: FragmentId) -> Option<Arc<dyn FadingLines>>;
}

/// The lines of an element in the order of the text, which are those of its cells in a table row.
///
/// Distances count from the top left corner of the element.
pub trait FadingLines {
    /// Returns the number of lines.
    fn count(&self) -> usize;

    /// Returns a line by its index, which is less than [`count`](Self::count).
    fn line(&self, index: usize) -> FadingLine;

    /// Returns the grapheme clusters of a line in the order of the text, each with its offsets in the
    /// text of the element and its left and right edges.
    fn clusters(&self, index: usize) -> Vec<(Range<u32>, Range<f64>)>;
}

/// A line of an element that text fades into.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FadingLine {
    /// The offset of the first character of the line in the text of the element.
    pub text_start: u32,
    /// The top of what a selection covers on the line.
    pub top: f64,
    /// The bottom of what a selection covers on the line.
    pub bottom: f64,
}

/// The parts of a fragment that fade in, while the rest of it shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FadingAreas {
    /// The parts in the coordinates of the fragment, which can reach past it and do not overlap.
    pub areas: Vec<FadeArea>,
    /// When everything outside the areas starts to fade in, or `None` when it shows.
    pub rest: Option<f64>,
}

/// A part of a fragment that fades in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FadeArea {
    /// Where the part lies.
    pub frame: Frame,
    /// The time in seconds at which it starts to fade in.
    pub start: f64,
}

/// When the content that one view of a document gained fades in.
///
/// The view calls [`update`](Self::update) after each change of the document and before it draws the
/// change. All times count in seconds from one moment, which the view chooses.
#[derive(Default)]
pub struct Fades {
    schedule: Option<Schedule>,
    resets: u64,
    /// When the new cards and views of the app started to fade in, by their blocks.
    ///
    /// A card can show before its first text arrives, and a view of the app before the text above it.
    /// Both start after the text that the view has shown then, and they would count as new again.
    blocks: HashMap<u64, f64>,
    /// The latest texts that new words fade into, by their fragments.
    texts: HashMap<FragmentId, FadingText>,
}

/// Prints none of the text, so that it never reaches a log.
impl fmt::Debug for Fades {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Fades")
            .field("schedule", &self.schedule)
            .field("texts", &self.texts.len())
            .finish_non_exhaustive()
    }
}

impl Fades {
    /// Finds the content that the document gained since the last call, and schedules its fade.
    ///
    /// The first call for a document only notes where its text ends, because nothing in it is new to
    /// the reader, unless the document is still empty. Another text in the same document starts over
    /// in the same way. Content that arrives outside `heights`, which the view draws, does not fade
    /// in either.
    ///
    /// Returns whether earlier content that still fades in shows at once now.
    pub fn update<T>(
        &mut self,
        document: &DocumentLayout<T>,
        heights: Range<f64>,
        texts: &mut dyn FadingTexts,
        now: f64,
    ) -> bool {
        let resets = document.resets().0;
        let is_complete = document.text.is_complete;
        let shown_end = self.schedule.as_ref().map(Schedule::shown_end);
        let is_replaced = shown_end
            .is_some_and(|shown_end| self.resets != resets || shown_end == 0 && is_complete);
        if is_replaced {
            self.forget();
        }
        self.resets = resets;
        if heights.is_empty() {
            self.forget();
            if document.height() <= 0.0 && !is_complete {
                self.schedule = Some(Schedule::new(0));
                self.resets = resets;
            }
            return shown_end.is_some();
        }
        let Some(mut schedule) = self.schedule.take() else {
            let shown_end = shown_end_at_first(document, &heights, texts);
            self.schedule = Some(Schedule::new(shown_end));
            return is_replaced;
        };
        let new = self.new_content(document, &heights, texts, schedule.shown_end());
        schedule.add(&new.words, new.words_end, now);
        schedule.show(new.end);
        for (block, source) in new.blocks {
            if let Some(start) = schedule.start_at(source, now) {
                self.blocks.insert(block, start);
            }
        }
        self.blocks.retain(|&block, start| {
            let source = source_of(document, block);
            is_running(*start, now)
                || source.is_some_and(|source| {
                    source.start >= schedule.shown_end()
                        || schedule.start_at(source.start, now).is_some()
                })
        });
        self.texts
            .retain(|_, text| schedule.is_fading(&text.source, now));
        self.schedule = Some(schedule);
        false
    }

    /// Shows everything that still fades in, and forgets what the view has shown.
    ///
    /// A view calls it when it stops showing the document, so that nothing fades in when the reader
    /// comes back.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Returns when the last word has faded in, or `None` when nothing fades in.
    #[must_use]
    pub fn end(&self) -> Option<f64> {
        self.schedule.as_ref()?.end()
    }

    /// Returns when a card, a view of the app or the background of a block starts to fade in, or
    /// `None` when it shows at once.
    #[must_use]
    pub fn start_of_block<T>(
        &self,
        document: &DocumentLayout<T>,
        block: u64,
        now: f64,
    ) -> Option<f64> {
        self.end()?;
        match self.blocks.get(&block) {
            Some(&start) => is_running(start, now).then_some(start),
            None => self.start_at(source_of(document, block)?.start, now),
        }
    }

    /// Returns when a formula with a card of its own fades in, or `None` when it shows at once.
    ///
    /// `formula` is the offset in the source where its record starts.
    #[must_use]
    pub fn start_of_formula(&self, formula: u32, now: f64) -> Option<f64> {
        self.start_at(formula, now)
    }

    /// Returns when an image fades in, or `None` when it shows at once.
    ///
    /// `image` is the offset in the source where its record starts. The `!` there shows as text until
    /// the rest of the image arrives, so the image is new from the `[` on.
    #[must_use]
    pub fn start_of_image(&self, image: u32, now: f64) -> Option<f64> {
        self.start_at(image.checked_add(1)?, now)
    }

    /// Returns which parts of a fragment fade in.
    ///
    /// A fragment that is new fades in with its first word, except for the words that start later.
    /// What starts together with the card of the fragment fades in with the card, so it gives no area.
    ///
    /// `heights` are those of the document whose lines the view draws.
    pub fn areas<T>(
        &mut self,
        document: &DocumentLayout<T>,
        fragment: FragmentId,
        heights: &Range<f64>,
        texts: &mut dyn FadingTexts,
        now: f64,
    ) -> FadingAreas {
        self.found_areas(document, fragment, heights, texts, now)
            .unwrap_or_default()
    }

    fn found_areas<T>(
        &mut self,
        document: &DocumentLayout<T>,
        id: FragmentId,
        heights: &Range<f64>,
        texts: &mut dyn FadingTexts,
        now: f64,
    ) -> Option<FadingAreas> {
        let fragment = document.fragment(id)?;
        let element = &fragment.fragment.element;
        let source = source_of_element(element)?;
        if !self.schedule.as_ref()?.is_fading(&source, now) {
            return None;
        }
        let card = fragment
            .card
            .and_then(|_| self.start_of_block(document, id.block, now));
        self.keep_text(&fragment, texts);
        let schedule = self.schedule.as_ref()?;
        let text = self.texts.get(&fragment.id)?;
        let rest = schedule.start_at(source.start, now);
        let mut ranges =
            schedule.fading_ranges(text.length(), |offset| text.offset_of(offset), now);
        ranges.retain(|(_, start)| Some(*start) != card && Some(*start) != rest);
        let mut areas = Vec::new();
        if !ranges.is_empty()
            && let Some(lines) = texts.lines(id)
        {
            let heights = heights.start - fragment.top..heights.end - fragment.top;
            areas = areas_of(&ranges, &*lines, text, is_row(element), &heights);
        }
        Some(FadingAreas {
            areas,
            rest: rest.filter(|_| rest != card),
        })
    }

    /// Finds what a document has after an offset in the source up to which the view showed it.
    ///
    /// A row that joins a table fades in as one piece, and so does a card that is new. The text of a
    /// block that waits for its layout stays new when a view of the app below it shows first.
    fn new_content<T>(
        &mut self,
        document: &DocumentLayout<T>,
        heights: &Range<f64>,
        texts: &mut dyn FadingTexts,
        shown_end: u32,
    ) -> NewContent {
        let mut blocks = Vec::new();
        let mut words = Vec::new();
        let mut end = shown_end;
        let fragments = document.fragments_drawing_in(heights.clone());
        for fragment in fragments.filter(|fragment| fragment.fragment.value.is_some()) {
            let element = &fragment.fragment.element;
            let Some(source) = source_of_element(element).filter(|source| source.end > shown_end)
            else {
                continue;
            };
            self.keep_text(&fragment, texts);
            let Some(text) = self.texts.get(&fragment.id) else {
                continue;
            };
            end = end.max(text.end().unwrap_or(source.start + 1));
            let card = fragment
                .card
                .and_then(|_| source_of(document, fragment.id.block))
                .filter(|card| {
                    card.start >= shown_end && !self.blocks.contains_key(&fragment.id.block)
                });
            if let Some(card) = card {
                words.push(card.start);
                blocks.push((fragment.id.block, card.start));
            } else if source.start < shown_end {
                words.extend(text.words_from(shown_end));
            } else {
                words.push(source.start);
                if !is_row(element) {
                    words.extend(text.words_from(shown_end).skip(1));
                }
            }
        }
        let waiting = first_waiting_start(document, heights);
        let mut words_end = end;
        for block in document.blocks_in(heights.clone()) {
            let Some(source) = source_of(document, block.id).filter(|_| block.is_in_view) else {
                continue;
            };
            if source.start >= shown_end && !self.blocks.contains_key(&block.id) {
                words.push(source.start);
                blocks.push((block.id, source.start));
            }
            words_end = words_end.max(source.end);
            if waiting.is_none_or(|waiting| source.start < waiting) {
                end = end.max(source.end);
            }
        }
        if waiting.is_none() && heights.end < document.height() {
            end = end.max(source_end(document));
        }
        words.sort_unstable();
        words.dedup();
        NewContent {
            words,
            words_end,
            end,
            blocks,
        }
    }

    /// Finds where the text of a fragment comes from, unless that is known.
    fn keep_text<T>(&mut self, fragment: &FragmentPlace<'_, T>, texts: &mut dyn FadingTexts) {
        let known = self.texts.get(&fragment.id);
        if known.is_some_and(|text| text.serial == fragment.serial) {
            return;
        }
        let text = texts.text(fragment.id);
        match text.and_then(|text| FadingText::new(fragment, text)) {
            Some(text) => self.texts.insert(fragment.id, text),
            None => self.texts.remove(&fragment.id),
        };
    }

    fn start_at(&self, offset: u32, now: f64) -> Option<f64> {
        self.schedule.as_ref()?.start_at(offset, now)
    }
}

/// What a document gained since the view showed it last, by offsets in the source.
struct NewContent {
    /// Where the new words start, in order. A block that fades in as a whole counts as a word.
    words: Vec<u32>,
    /// Where the last word ends.
    words_end: u32,
    /// Up to where the view shows the document now.
    end: u32,
    /// The blocks of the new cards and views of the app, with their starts.
    blocks: Vec<(u64, u32)>,
}

/// The text of a fragment with the offsets in the source that it comes from.
struct FadingText {
    /// The serial of the layout that the text belongs to.
    serial: u64,
    text: Arc<BlockText>,
    /// Where the grapheme clusters of the text end, once something needs them.
    cluster_ends: OnceCell<Vec<usize>>,
    source: Range<u32>,
    offsets: SourceOffsets,
}

impl FadingText {
    fn new<T>(fragment: &FragmentPlace<'_, T>, text: Arc<BlockText>) -> Option<Self> {
        let element = &fragment.fragment.element;
        let offsets = SourceOffsets::new(&SelectedText::whole(element, &text));
        Some(Self {
            serial: fragment.serial,
            cluster_ends: OnceCell::new(),
            source: source_of_element(element)?,
            offsets,
            text,
        })
    }

    fn length(&self) -> u32 {
        u32::try_from(self.text.text.len()).unwrap_or(u32::MAX)
    }

    /// Returns the offset in the source after the last code unit that the text comes from, or `None`
    /// without text.
    ///
    /// The parser holds back the end of a text that can still change its meaning, such as the text of
    /// a link without an address. The offset lies before the text that waits.
    fn end(&self) -> Option<u32> {
        self.offsets.end_of_all()
    }

    /// Returns where the text starts that comes from an offset in the source or after it, or the
    /// length of the text when none does.
    ///
    /// If that text starts inside a grapheme cluster, the text after the cluster counts, because a
    /// cluster shows only as a whole.
    fn offset_of(&self, source: u32) -> u32 {
        let start = self.offsets.offset_of(source);
        let units = &self.text.text;
        let starts_cluster = match (start.checked_sub(1), units.get(start)) {
            (Some(before), Some(&unit)) => unit < FIRST_MARK && units[before] < FIRST_PREPENDED,
            _ => true,
        };
        let start = if starts_cluster {
            start
        } else {
            let ends = self
                .cluster_ends
                .get_or_init(|| grapheme_cluster_ends(units));
            let next = ends.partition_point(|&end| end < start);
            ends.get(next).copied().unwrap_or(units.len())
        };
        u32::try_from(start).unwrap_or(u32::MAX)
    }

    /// Returns where the words start that come from an offset in the source or after it, as offsets
    /// in the source.
    ///
    /// A word ends at white space. The first word of a paragraph starts with the break before it. A
    /// formula or an image belongs to one word. If the offset lies inside a word, the rest of that
    /// word counts as the first one.
    fn words_from(&self, source: u32) -> impl Iterator<Item = u32> {
        let units = &self.text.text;
        let first = self.offset_of(source) as usize;
        let mut last = None;
        (first..units.len()).filter_map(move |index| {
            let source = self.offsets.source_of(index)?;
            let before = index.checked_sub(1).filter(|_| index > first);
            let before = before.map(|before| units[before]);
            let is_break = units[index] == PARAGRAPH_BREAK;
            let starts_word = !is_white_space(units[index])
                && before.is_none_or(|unit| is_white_space(unit) && unit != PARAGRAPH_BREAK);
            let is_new = last != Some(source) && (is_break || starts_word);
            is_new.then(|| {
                last = Some(source);
                source
            })
        })
    }
}

/// U+000A, which ends a paragraph in the text of an element.
const PARAGRAPH_BREAK: u16 = 0x0A;

/// U+0300, below which no code unit goes on with the grapheme cluster of the one before it.
const FIRST_MARK: u16 = 0x0300;

/// U+0600, below which no code unit joins its grapheme cluster to the one after it.
const FIRST_PREPENDED: u16 = 0x0600;

/// Returns the areas of the ranges of a text that fade in, in order, on the lines in some heights.
///
/// The area of a word is as tall as its line. If a line is new, the areas at its ends reach to the
/// sides, and all of them reach up to the line above. The rule of a quote, a thematic break or the
/// box of a task then fades in with the text beside it. The first line is as old as the fragment, and
/// the first line of a paragraph as the break before it, because an empty paragraph shows these
/// already. The lines of a row lie side by side in its cells, so none of them reaches further.
fn areas_of(
    ranges: &[(Range<u32>, f64)],
    lines: &dyn FadingLines,
    text: &FadingText,
    is_row: bool,
    heights: &Range<f64>,
) -> Vec<FadeArea> {
    let mut areas = Vec::new();
    let count = lines.count();
    for index in 0..count {
        let line = lines.line(index);
        let end = if index + 1 < count {
            lines.line(index + 1).text_start
        } else {
            u32::MAX
        };
        let is_on_line =
            |(range, _): &&(Range<u32>, f64)| range.start < end && range.end > line.text_start;
        let mut on_line = ranges.iter().filter(is_on_line).peekable();
        let Some(&(first, start)) = on_line.peek() else {
            continue;
        };
        if line.top >= heights.end || line.bottom <= heights.start {
            continue;
        }
        let before = line.text_start.checked_sub(1);
        let paragraph_break =
            before.filter(|&before| text.text.text.get(before as usize) == Some(&PARAGRAPH_BREAK));
        let first_new = paragraph_break.unwrap_or(line.text_start);
        let is_new = !is_row && index > 0 && first.start <= first_new;
        let mut pieces = pieces(on_line, lines.clusters(index));
        let mut top = line.top;
        if is_new {
            top = top.min(lines.line(index - 1).bottom);
            match &mut pieces[..] {
                [(first, _), .., (last, _)] => {
                    first.start = first.start.min(-FAR);
                    last.end = last.end.max(FAR);
                }
                _ => pieces = vec![(-FAR..FAR, *start)],
            }
        }
        for (columns, start) in pieces {
            let area = FadeArea {
                frame: Frame {
                    left: columns.start,
                    top,
                    right: columns.end,
                    bottom: line.bottom,
                },
                start,
            };
            match areas.last_mut() {
                Some(last) if goes_on(last, &area) => last.frame.bottom = area.frame.bottom,
                _ => areas.push(area),
            }
        }
    }
    areas
}

/// Returns the columns of some ranges on a line from left to right, where the clusters of a range that
/// lie side by side are one piece.
fn pieces<'a>(
    ranges: impl Iterator<Item = &'a (Range<u32>, f64)>,
    clusters: Vec<(Range<u32>, Range<f64>)>,
) -> Vec<(Range<f64>, f64)> {
    let mut clusters = clusters.into_iter().peekable();
    let mut found: Vec<(Range<f64>, f64)> = Vec::new();
    for (range, start) in ranges {
        while clusters
            .next_if(|(text, _)| text.end <= range.start)
            .is_some()
        {}
        while let Some((_, columns)) = clusters.next_if(|(text, _)| text.start < range.end) {
            if columns.start < columns.end {
                found.push((columns, *start));
            }
        }
    }
    found.sort_by(|(first, _), (second, _)| first.start.total_cmp(&second.start));
    let mut pieces: Vec<(Range<f64>, f64)> = Vec::new();
    for (columns, start) in found {
        match pieces.last_mut() {
            Some((last, last_start))
                if last_start.total_cmp(&start).is_eq()
                    && columns.start <= last.end + TOUCHING_DISTANCE =>
            {
                last.end = last.end.max(columns.end);
            }
            _ => pieces.push((columns, start)),
        }
    }
    pieces
}

/// Returns whether an area is as wide as the one above it, touches it and starts at the same time.
fn goes_on(above: &FadeArea, below: &FadeArea) -> bool {
    let is_same = |first: f64, second: f64| first.total_cmp(&second).is_eq();
    is_same(above.start, below.start)
        && is_same(above.frame.left, below.frame.left)
        && is_same(above.frame.right, below.frame.right)
        && (above.frame.top..=above.frame.bottom).contains(&below.frame.top)
}

/// Returns the offset in the source up to which a view shows a document when it first shows it.
///
/// Blocks that wait for their first layout count, because the document had them before the view showed
/// it. Text at the end that the parser holds back does not.
fn shown_end_at_first<T>(
    document: &DocumentLayout<T>,
    heights: &Range<f64>,
    texts: &mut dyn FadingTexts,
) -> u32 {
    let end = source_end(document);
    if document.text.is_complete
        || heights.end < document.height()
        || first_waiting_start(document, heights).is_some()
    {
        return end;
    }
    let mut shown = || {
        let last = document.fragment_above(None)?;
        let block = source_of(document, last.id.block).filter(|block| block.end == end)?;
        let text = FadingText::new(&last, texts.text(last.id)?)?;
        Some(text.end().unwrap_or(block.start))
    };
    shown().unwrap_or(end)
}

/// Returns where the first block in some heights starts whose latest text waits for its layout.
///
/// A code block that a view of the app shows can show its latest text before the blocks above it do.
fn first_waiting_start<T>(document: &DocumentLayout<T>, heights: &Range<f64>) -> Option<u32> {
    let mut blocks = document.blocks_in(heights.clone());
    let waiting = blocks.find(|block| {
        !block.shows_latest_text
            && block.top < heights.end
            && block.top + block.height > heights.start
    })?;
    source_of(document, waiting.id).map(|source| source.start)
}

/// Returns the offset in the source where the last block ends.
fn source_end<T>(document: &DocumentLayout<T>) -> u32 {
    let last = document.blocks.last();
    let source = last.and_then(|block| source_of(document, block.id));
    source.map_or(0, |source| source.end)
}

/// Returns the part of the source that a block covers.
fn source_of<T>(document: &DocumentLayout<T>, block: u64) -> Option<Range<u32>> {
    let elements = document.elements_of(block);
    let start = source_of_element(elements.first()?)?.start;
    let end = source_of_element(elements.last()?)?.end;
    Some(start..end.max(start))
}

fn source_of_element(element: &TextElement) -> Option<Range<u32>> {
    let root = element.records.first()?;
    Some(root.start..root.end.max(root.start))
}

fn is_row(element: &TextElement) -> bool {
    let root = element.records.first();
    root.is_some_and(|root| root.kind == RecordKind::Table)
}

fn is_white_space(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(char::is_whitespace)
}
