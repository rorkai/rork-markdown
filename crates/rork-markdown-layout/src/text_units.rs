//! Finds the characters, the words and the paragraphs of a text, which a selection grows by and a
//! caret moves by.
//!
//! A character is a grapheme cluster. The rules of UAX #29 say where words start and end, and a word
//! here also has a letter or a digit. A formula is one character and one word, whatever stands
//! beside it, because the letters of its source are not what the reader sees. Six languages write
//! no spaces between words. For Thai, Lao, Khmer, Burmese, Chinese and Japanese, the platform's
//! [`BreakIterator`] finds the words with its dictionaries.

use std::fmt;
use std::ops::Range;

use icu_properties::CodePointMapData;
use icu_properties::props::Script;
use icu_segmenter::options::WordBreakInvariantOptions;
use icu_segmenter::{WordSegmenter, WordSegmenterBorrowed};

use crate::analysis::{self, BreakIterator};
use crate::block_text::{BlockText, CellText, Formula};
use crate::geometry::grapheme_cluster_ends;

/// ICU4X's word segmenter without its dictionaries, for the rules of Unicode 18.
const SEGMENTER: WordSegmenterBorrowed<'static> =
    WordSegmenter::new_neo_for_non_complex_scripts(WordBreakInvariantOptions::default());

/// The characters, the words and the paragraphs of the text of an element.
///
/// Offsets count UTF-16 code units from the start of the text. A call reads the paragraph
/// around its offset, and more of the text only until it finds a word.
///
/// # Examples
///
/// ```
/// use rork_markdown_layout::block_text::BlockText;
/// use rork_markdown_layout::text_units::TextUnits;
///
/// let mut block = BlockText::default();
/// block.text.extend("Hello, world".encode_utf16());
/// let units = TextUnits::new(&block, None);
/// assert_eq!(units.word_at(8), Some(7..12));
/// assert_eq!(units.word_end_after(5), Some(12));
/// assert_eq!(units.word_start_before(7), Some(0));
/// ```
#[derive(Clone, Copy)]
pub struct TextUnits<'a> {
    text: &'a [u16],
    formulas: &'a [Formula],
    cells: &'a [CellText],
    break_iterator: Option<&'a dyn BreakIterator>,
}

/// Prints none of the text, so that it never reaches a log.
impl fmt::Debug for TextUnits<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TextUnits")
            .field("length", &self.text.len())
            .field("formulas", &self.formulas.len())
            .finish_non_exhaustive()
    }
}

impl<'a> TextUnits<'a> {
    /// Takes the text whose units the other functions find.
    ///
    /// Without `break_iterator`, or with one that knows no words, a text in Thai, Lao, Khmer or
    /// Burmese is one word up to the next space, and each Chinese character is a word.
    #[must_use]
    pub fn new(block: &'a BlockText, break_iterator: Option<&'a dyn BreakIterator>) -> Self {
        Self {
            text: &block.text,
            formulas: &block.formulas,
            cells: &block.cells,
            break_iterator,
        }
    }

    /// Takes a text without formulas and cells, such as one that a screen reader speaks.
    #[must_use]
    pub fn of_text(text: &'a [u16], break_iterator: Option<&'a dyn BreakIterator>) -> Self {
        Self {
            text,
            formulas: &[],
            cells: &[],
            break_iterator,
        }
    }

    /// Returns the character that holds the code unit at `offset`, or `None` at the end of the text.
    #[must_use]
    pub fn character_with(&self, offset: u32) -> Option<Range<u32>> {
        let offset = index(offset);
        if offset >= self.text.len() {
            return None;
        }
        let stretch = self.between_formulas(offset);
        if stretch.is_formula {
            return Some(units(stretch.range));
        }
        let cluster = cluster_with(
            &self.text[stretch.range.clone()],
            offset - stretch.range.start,
        );
        Some(units(
            stretch.range.start + cluster.start..stretch.range.start + cluster.end,
        ))
    }

    /// Returns the paragraph around `offset` without the line feed that ends it, or the cell around
    /// it in a table row.
    ///
    /// The range is empty when the paragraph or the cell has no text. Only a line feed ends a
    /// paragraph, because the text of an element has no carriage return.
    #[must_use]
    pub fn paragraph_at(&self, offset: u32) -> Range<u32> {
        let offset = index(offset).min(self.text.len());
        let cell = self
            .cells
            .partition_point(|cell| index(cell.range.start) <= offset);
        let cell = cell.checked_sub(1).map(|cell| &self.cells[cell].range);
        let within = cell.map_or(0..self.text.len(), |cell| {
            index(cell.start)..index(cell.end)
        });
        let offset = offset.min(within.end);
        let ends_line = |&unit: &u16| unit == u16::from(b'\n');
        let start = self.text[within.start..offset].iter().rposition(ends_line);
        let end = self.text[offset..within.end].iter().position(ends_line);
        units(
            start.map_or(within.start, |at| within.start + at + 1)
                ..end.map_or(within.end, |at| offset + at),
        )
    }

    /// Returns the word that the character after `offset` belongs to, or else the word that ends at
    /// `offset`.
    ///
    /// The result is `None` between two characters that belong to no word, such as a comma and a
    /// space.
    #[must_use]
    pub fn word_at(&self, offset: u32) -> Option<Range<u32>> {
        let after = self.word_with(index(offset));
        let word = after.or_else(|| self.word_with(index(offset).checked_sub(1)?))?;
        Some(units(word))
    }

    /// Returns the end of the first word that ends after `offset`, or `None` when no word follows.
    #[must_use]
    pub fn word_end_after(&self, offset: u32) -> Option<u32> {
        let mut offset = index(offset);
        while offset < self.text.len() {
            let stretch = self.stretch(offset);
            let words = self.words_in(&stretch);
            if let Some(word) = words.into_iter().find(|word| word.end > offset) {
                return Some(unit(word.end));
            }
            offset = stretch.range.end;
        }
        None
    }

    /// Returns the start of the last word that starts before `offset`, or `None` when no word comes
    /// before it.
    #[must_use]
    pub fn word_start_before(&self, offset: u32) -> Option<u32> {
        let mut offset = index(offset).min(self.text.len());
        while offset > 0 {
            let stretch = self.stretch(offset - 1);
            let words = self.words_in(&stretch);
            if let Some(word) = words.into_iter().rfind(|word| word.start < offset) {
                return Some(unit(word.start));
            }
            offset = stretch.range.start;
        }
        None
    }

    /// Returns the word that holds the code unit at `offset`.
    fn word_with(&self, offset: usize) -> Option<Range<usize>> {
        if offset >= self.text.len() {
            return None;
        }
        let words = self.words_in(&self.stretch(offset));
        words.into_iter().find(|word| word.contains(&offset))
    }

    /// Returns the formula that holds the code unit at `offset`, which lies in the text, or the rest
    /// of its line between two formulas.
    fn stretch(&self, offset: usize) -> Stretch {
        let between = self.between_formulas(offset);
        if between.is_formula {
            return between;
        }
        let Range { start, end } = between.range;
        let ends_line = |&unit: &u16| unit == u16::from(b'\n');
        let line_start = self.text[start..offset].iter().rposition(ends_line);
        let line_end = self.text[offset..end].iter().position(ends_line);
        Stretch {
            range: line_start.map_or(start, |at| start + at + 1)
                ..line_end.map_or(end, |at| offset + at + 1),
            is_formula: false,
        }
    }

    /// Returns the formula that holds the code unit at `offset`, which lies in the text, or the text
    /// between the two formulas around it.
    fn between_formulas(&self, offset: usize) -> Stretch {
        let next = self
            .formulas
            .partition_point(|formula| index(formula.range.end) <= offset);
        let end = self.formulas.get(next).map(|formula| &formula.range);
        if let Some(formula) = end.filter(|range| index(range.start) <= offset) {
            return Stretch {
                range: index(formula.start)..index(formula.end),
                is_formula: true,
            };
        }
        let start = next
            .checked_sub(1)
            .map_or(0, |last| index(self.formulas[last].range.end).min(offset));
        let end = end.map_or(self.text.len(), |range| index(range.start));
        Stretch {
            range: start..end,
            is_formula: false,
        }
    }

    /// Returns the words in a stretch of the text, in order.
    fn words_in(&self, stretch: &Stretch) -> Vec<Range<usize>> {
        if stretch.is_formula {
            return vec![stretch.range.clone()];
        }
        let text = &self.text[stretch.range.clone()];
        let mut start = 0;
        self.ends_in(text)
            .into_iter()
            .map(|end| std::mem::replace(&mut start, end)..end)
            .filter(|segment| has_letter_or_digit(&text[segment.clone()]))
            .map(|word| stretch.range.start + word.start..stretch.range.start + word.end)
            .collect()
    }

    /// Returns the offsets in `text` where a word or the text between two words ends, in increasing
    /// order.
    fn ends_in(&self, text: &[u16]) -> Vec<usize> {
        let mut characters = char::decode_utf16(text.iter().copied()).flatten();
        if !characters.any(needs_dictionary) {
            return SEGMENTER.segment_utf16(text).skip(1).collect();
        }
        let string = String::from_utf16_lossy(text);
        let letters: String = string.chars().map(without_dictionary).collect();
        let letters: Vec<u16> = letters.encode_utf16().collect();
        let clusters = grapheme_cluster_ends(text);
        let ends = SEGMENTER.segment_utf16(&letters).skip(1);
        let ends = ends.filter(|end| clusters.binary_search(end).is_ok());
        let ends = ends.collect();
        let mut breaks = Vec::new();
        if let Some(break_iterator) = self.break_iterator {
            break_iterator.word_breaks(&string, &mut breaks);
        }
        if breaks.is_empty() {
            return ends;
        }
        merge(&string, &ends, &breaks, &clusters)
    }
}

/// Returns the grapheme cluster that holds the code unit at `offset`, which lies in the text.
///
/// The search reads the text between the two closest places that divide clusters whatever stands
/// around them. Those are a word or a few letters apart in most text, so the length of a paragraph
/// does not matter. Text without such a place, such as a long row of flags, is read as a whole.
fn cluster_with(text: &[u16], offset: usize) -> Range<usize> {
    let start = (1..=offset).rev().find(|&at| always_ends_at(text, at));
    let end = (offset + 1..text.len()).find(|&at| always_ends_at(text, at));
    let (start, end) = (start.unwrap_or(0), end.unwrap_or(text.len()));
    let ends = grapheme_cluster_ends(&text[start..end]);
    let next = ends.partition_point(|end| start + end <= offset);
    let first = next.checked_sub(1).map_or(0, |last| ends[last]);
    let last = ends.get(next).copied().unwrap_or(end - start);
    start + first..start + last
}

/// Returns whether a grapheme cluster ends at an offset inside a text whatever the rest of the text
/// holds.
///
/// The result is `false` where only a search through the text before the offset can tell.
fn always_ends_at(text: &[u16], offset: usize) -> bool {
    let before = char::decode_utf16(text[offset.saturating_sub(2)..offset].iter().copied());
    let after = char::from_u32(u32::from(text[offset]));
    match (before.last(), after) {
        (Some(Ok('\n')), _) => true,
        (Some(Ok(before)), Some(after)) => analysis::always_divides(before, after),
        _ => false,
    }
}

/// Returns where the words of `text` end, which `breaks` tells between two characters that take a
/// dictionary and `ends` tells elsewhere.
///
/// `breaks` holds byte offsets, and `ends`, `clusters` and the result count UTF-16 code units. A
/// break inside a grapheme cluster, whose ends are `clusters`, does not count.
fn merge(text: &str, ends: &[usize], breaks: &[usize], clusters: &[usize]) -> Vec<usize> {
    let mut merged = Vec::new();
    let mut offset = 0;
    let mut follows_dictionary = false;
    for (byte, character) in text.char_indices() {
        let is_in_dictionary = needs_dictionary(character);
        let is_end = if follows_dictionary && is_in_dictionary {
            breaks.binary_search(&byte).is_ok() && clusters.binary_search(&offset).is_ok()
        } else {
            ends.binary_search(&offset).is_ok()
        };
        if is_end {
            merged.push(offset);
        }
        follows_dictionary = is_in_dictionary || follows_dictionary && analysis::is_mark(character);
        offset += character.len_utf16();
    }
    merged.push(offset);
    merged
}

/// A part of the text whose words do not depend on the text around it.
struct Stretch {
    range: Range<usize>,
    is_formula: bool,
}

/// Returns whether the words that `character` stands in take a dictionary.
fn needs_dictionary(character: char) -> bool {
    analysis::is_complex_context(character)
        || matches!(character, '\u{30FC}' | '\u{FF70}')
        || character >= '\u{2E80}'
            && matches!(
                CodePointMapData::<Script>::new().get(character),
                Script::Han | Script::Hiragana | Script::Katakana
            )
}

/// Returns a letter or a mark as long as `character` when it has the class SA of UAX #14, and else
/// the character itself.
///
/// The segmenter without its dictionaries cuts text of that class after each character, while ICU
/// reads it like any other letters.
fn without_dictionary(character: char) -> char {
    if !analysis::is_complex_context(character) {
        return character;
    }
    match (analysis::is_mark(character), character.len_utf16()) {
        (false, 1) => 'a',
        (false, _) => '\u{10400}',
        (true, 1) => '\u{300}',
        (true, _) => '\u{1D165}',
    }
}

/// Returns whether a text has a letter or a digit, which a word needs.
fn has_letter_or_digit(text: &[u16]) -> bool {
    char::decode_utf16(text.iter().copied())
        .flatten()
        .any(char::is_alphanumeric)
}

fn index(offset: u32) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

fn unit(offset: usize) -> u32 {
    u32::try_from(offset).unwrap_or(u32::MAX)
}

fn units(range: Range<usize>) -> Range<u32> {
    unit(range.start)..unit(range.end)
}
