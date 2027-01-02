//! Finds the characters, the words and the paragraphs of texts, with the formulas, the cells and the
//! dictionaries that change where they end.

use std::ops::Range;

use rork_markdown_layout::analysis::{BreakIterator, grapheme_cluster_ends};
use rork_markdown_layout::block_text::{BlockText, CellText, Formula, FormulaKind};
use rork_markdown_layout::fragment::TextRun;
use rork_markdown_layout::table::{CellAlignment, MeasuredWords};
use rork_markdown_layout::text_units::TextUnits;

/// Returns a text in which each pair of `$` holds a formula between U+2066 and U+2069.
fn block(source: &str) -> BlockText {
    let mut block = BlockText::default();
    for (index, part) in source.split('$').enumerate() {
        let start = block.text.len();
        if index % 2 == 0 {
            block.text.extend(part.encode_utf16());
            continue;
        }
        block.text.push(0x2066);
        block.text.extend(part.encode_utf16());
        block.text.push(0x2069);
        block.formulas.push(Formula {
            range: offset(start)..offset(block.text.len()),
            identity: 0,
            fonts: None,
            source_font: 0,
            opening: vec![0x24],
            closing: vec![0x24],
            kind: FormulaKind::Inline,
            is_closed: true,
            shows_source: false,
        });
    }
    block
}

fn offset(offset: usize) -> u32 {
    u32::try_from(offset).unwrap_or(u32::MAX)
}

/// The words of a sample, in the place of a platform with dictionaries.
struct Dictionary(&'static [&'static str]);

impl BreakIterator for Dictionary {
    fn line_breaks(&self, _: &str, _: &mut Vec<usize>) {}

    fn word_breaks(&self, text: &str, breaks: &mut Vec<usize>) {
        let mut end = 0;
        while let Some(character) = text[end..].chars().next() {
            let word = self.0.iter().find(|word| text[end..].starts_with(**word));
            end += word.map_or(character.len_utf8(), |word| word.len());
            breaks.push(end);
        }
    }
}

/// Returns the words that moves from the start to the end of a text and back stop at.
fn moves(units: TextUnits<'_>, length: u32) -> (Vec<u32>, Vec<u32>) {
    let forward = std::iter::successors(units.word_end_after(0), |&end| units.word_end_after(end));
    let back = std::iter::successors(units.word_start_before(length), |&end| {
        units.word_start_before(end)
    });
    (forward.collect(), back.collect())
}

/// Returns the text of each word, from the start of a text to its end.
fn found(block: &BlockText, break_iterator: Option<&dyn BreakIterator>) -> Vec<String> {
    let units = TextUnits::new(block, break_iterator);
    let mut found: Vec<Range<u32>> = Vec::new();
    let mut last = None;
    for at in 0..offset(block.text.len()) {
        let word = units.word_at(at).filter(|word| word.contains(&at));
        if let Some(word) = word.filter(|word| last.as_ref() != Some(word)) {
            last = Some(word.clone());
            found.push(word);
        }
    }
    let (ends, starts) = moves(units, offset(block.text.len()));
    assert_eq!(ends, found.iter().map(|word| word.end).collect::<Vec<_>>());
    assert_eq!(
        starts,
        found
            .iter()
            .rev()
            .map(|word| word.start)
            .collect::<Vec<_>>()
    );
    found
        .into_iter()
        .map(|word| String::from_utf16_lossy(&block.text[word.start as usize..word.end as usize]))
        .collect()
}

#[test]
fn a_word_has_a_letter_or_a_digit() {
    for (text, words) in [
        (
            "Don't stop, it's 3.14 or 1,000!",
            vec!["Don't", "stop", "it's", "3.14", "or", "1,000"],
        ),
        (
            "foo_bar(a, --b)\n\n\tfn x",
            vec!["foo_bar", "a", "b", "fn", "x"],
        ),
        (
            "•\tOne 👍🏽 two\n1.\tعربي، كلمة",
            vec!["One", "two", "1", "عربي", "كلمة"],
        ),
        (
            "e\u{301}te\u{301} \u{fffc} 𝒳𝒴",
            vec!["e\u{301}te\u{301}", "𝒳𝒴"],
        ),
        ("— … \n", vec![]),
        ("", vec![]),
    ] {
        assert_eq!(found(&block(text), None), words, "{text}");
    }
}

#[test]
fn a_place_between_two_words_belongs_to_the_later_one_and_else_to_the_earlier_one() {
    let block = block("Let $x$be, $y$ no");
    let units = TextUnits::new(&block, None);
    for (offset, word) in [
        (0, Some(0..3)),
        (3, Some(0..3)),
        (4, Some(4..7)),
        (7, Some(7..9)),
        (9, Some(7..9)),
        (10, None),
        (11, Some(11..14)),
        (14, Some(11..14)),
        (17, Some(15..17)),
        (99, None),
    ] {
        assert_eq!(units.word_at(offset), word, "{offset}");
    }
}

#[test]
fn a_formula_is_one_word_whatever_stands_beside_it() {
    for (text, words) in [
        ("Let $a + b$ be", vec!["Let", "\u{2066}a + b\u{2069}", "be"]),
        ("Use ($+$) here", vec!["Use", "\u{2066}+\u{2069}", "here"]),
        ("Sign:$+$-sign", vec!["Sign", "\u{2066}+\u{2069}", "sign"]),
        (
            "$a$$b\nc$d",
            vec!["\u{2066}a\u{2069}", "\u{2066}b\nc\u{2069}", "d"],
        ),
    ] {
        assert_eq!(found(&block(text), None), words, "{text}");
    }
}

#[test]
fn a_dictionary_finds_the_words_of_scripts_without_spaces() {
    let dictionary = Dictionary(&["ภาษา", "ไทย", "东京", "タワー", "が\u{3099}", "Wi", "Fi"]);
    for (text, words, without) in [
        (
            "ภาษาไทย, ok",
            vec!["ภาษา", "ไทย", "ok"],
            vec!["ภาษาไทย", "ok"],
        ),
        (
            "东京タワー WiFi",
            vec!["东京", "タワー", "WiFi"],
            vec!["东", "京", "タワー", "WiFi"],
        ),
        (
            "$x$东京2",
            vec!["\u{2066}x\u{2069}", "东京", "2"],
            vec!["\u{2066}x\u{2069}", "东", "京", "2"],
        ),
        (
            "か\u{3099}东京",
            vec!["か\u{3099}", "东京"],
            vec!["か\u{3099}", "东", "京"],
        ),
    ] {
        assert_eq!(found(&block(text), Some(&dictionary)), words, "{text}");
        assert_eq!(found(&block(text), None), without, "{text}");
    }
}

#[test]
fn a_dictionary_cuts_no_character() {
    let dictionary = Dictionary(&["か", "\u{3099}东"]);
    let words = found(&block("か\u{3099}东京"), Some(&dictionary));
    assert_eq!(words, ["か\u{3099}东", "京"]);
}

/// The letter before the vowel sign is no letter of Thai, so the sign belongs to its character.
#[test]
fn a_word_without_a_dictionary_cuts_no_character() {
    for text in ["!\u{E33}", "a !\u{E33}\u{E01}"] {
        let block = block(text);
        let units = TextUnits::new(&block, None);
        let mut end = 0;
        while let Some(character) = units.character_with(end) {
            for place in character.start + 1..character.end {
                let word = units.word_at(place);
                let edges = word.map(|word| [word.start, word.end]);
                assert!(
                    !edges.into_iter().flatten().any(|edge| edge == place),
                    "{text}"
                );
            }
            end = character.end;
        }
    }
}

#[test]
fn a_character_is_a_grapheme_cluster_or_a_formula() {
    let block = block("e\u{301}\n👍🏽$a + b$\u{301}c");
    let units = TextUnits::new(&block, None);
    let mut characters = Vec::new();
    let mut next = 0;
    while let Some(character) = units.character_with(next) {
        assert_eq!(
            units.character_with(character.end - 1),
            Some(character.clone())
        );
        next = character.end;
        characters.push(character);
    }
    assert_eq!(characters, [0..2, 2..3, 3..7, 7..14, 14..15, 15..16]);
}

/// A platform that finds no words and that nothing asks about characters.
struct Unasked;

impl BreakIterator for Unasked {
    fn line_breaks(&self, _: &str, _: &mut Vec<usize>) {
        unreachable!("a character needs no line breaks");
    }

    fn word_breaks(&self, _: &str, _: &mut Vec<usize>) {
        unreachable!("a character needs no word breaks");
    }
}

/// Returns the characters of a text, found in one search from the start of the text and of each
/// part after a formula.
fn all_characters(block: &BlockText) -> Vec<Range<u32>> {
    let mut characters = Vec::new();
    let mut start = 0;
    let index = |offset: u32| usize::try_from(offset).unwrap_or(usize::MAX);
    let formulas = block.formulas.iter();
    let formulas = formulas.map(|formula| index(formula.range.start)..index(formula.range.end));
    let end = block.text.len()..block.text.len();
    for formula in formulas.chain([end]) {
        let text = String::from_utf16_lossy(&block.text[start..formula.start]);
        let mut last = 0;
        for end in grapheme_cluster_ends(&text) {
            let next = start + text[last..end].encode_utf16().count();
            characters.push(offset(start)..offset(next));
            (start, last) = (next, end);
        }
        if !formula.is_empty() {
            characters.push(offset(formula.start)..offset(formula.end));
        }
        start = formula.end;
    }
    characters
}

#[test]
fn a_character_is_the_same_in_a_search_from_the_start_of_the_text() {
    const PARTS: &str = concat!(
        "a|b| | |\n|\r|\r\n|é|©|$x$|$\u{301}$|\u{301}|\u{200D}|\u{FE0F}|\u{FFFC}|\u{AD}|",
        "\u{600}|\u{6DD}|\u{70F}|\u{D4E}|\u{110BD}|\u{11A3A}|س|\u{64B}|क|ष|\u{94D}|ि|ก|",
        "\u{E33}|中|が|か\u{3099}|가|\u{1100}|\u{1161}|🇩|👩|🏽|👩\u{200D}🚀",
    );
    let parts: Vec<&str> = PARTS.split('|').collect();
    let mut state = 7_u32;
    let mut random = move |below: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        usize::try_from(state >> 16).unwrap() % below
    };
    for _ in 0..4_000 {
        let most = 1 + random(parts.len());
        let first = random(parts.len());
        let source: String = (0..random(40))
            .map(|_| parts[(first + random(most)) % parts.len()])
            .collect();
        let block = block(&source);
        let characters = all_characters(&block);
        for units in [
            TextUnits::new(&block, None),
            TextUnits::new(&block, Some(&Unasked)),
        ] {
            for at in 0..=offset(block.text.len()) {
                let expected = characters.iter().find(|character| character.contains(&at));
                let found = units.character_with(at);
                assert_eq!(found.as_ref(), expected, "{at} in {source:?}");
            }
        }
    }
}

#[test]
fn a_paragraph_ends_before_its_line_feed_and_a_cell_at_its_tab() {
    let mut block = block("One $a$\n\nTwo");
    let units = TextUnits::new(&block, None);
    let found = [0, 6, 7, 8, 9, 12, 99].map(|offset| units.paragraph_at(offset));
    assert_eq!(found, [0..7, 0..7, 0..7, 8..8, 9..12, 9..12, 9..12]);

    block = BlockText::default();
    block.text.extend("a b\t\tc".encode_utf16());
    for range in [0..3, 4..4, 5..6] {
        block.cells.push(CellText {
            range,
            run: TextRun::default(),
            alignment: CellAlignment::Start,
            measured_words: MeasuredWords::First,
        });
    }
    let units = TextUnits::new(&block, None);
    let found = [0, 3, 4, 5, 6].map(|offset| units.paragraph_at(offset));
    assert_eq!(found, [0..3, 0..3, 4..4, 5..6, 5..6]);
}
