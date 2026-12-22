//! Analyzes paragraphs and checks each result of the analysis.

use std::sync::Arc;
use std::time::Duration;

use rork_markdown_layout::analysis::{
    Analysis, Analyzer, BreakIterator, Error, LevelRun, ScriptRun, grapheme_cluster_ends,
};
use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::display_list::WritingDirection::{LeftToRight, RightToLeft};
use thread_time::thread_time;

mod thread_time;

fn analyzed(text: &str, direction: Option<WritingDirection>) -> Result<Analysis, Error> {
    let mut analysis = Analysis::new();
    Analyzer::new().analyze(text, direction, &mut analysis)?;
    Ok(analysis)
}

fn directions(analysis: &Analysis) -> Vec<(std::ops::Range<u32>, WritingDirection)> {
    analysis
        .paragraph_directions()
        .iter()
        .map(|paragraph| (paragraph.range.clone(), paragraph.direction))
        .collect()
}

fn level_at(analysis: &Analysis, offset: u32) -> Option<u8> {
    analysis
        .level_runs()
        .iter()
        .find(|run| run.range.contains(&offset))
        .map(|run| run.level)
}

fn offsets(text: &str) -> Result<Vec<(u32, bool)>, Error> {
    Ok(analyzed(text, None)?
        .break_opportunities()
        .iter()
        .map(|opportunity| (opportunity.offset, opportunity.mandatory))
        .collect())
}

#[test]
fn lines_break_after_spaces_hyphens_and_between_ideographs() {
    assert_eq!(
        offsets("Hello, world! foo-bar"),
        Ok(vec![(7, false), (14, false), (18, false)])
    );
    assert_eq!(offsets("今天去"), Ok(vec![(3, false), (6, false)]));
}

/// Returns `text` with a vertical bar at each place where a line can start.
fn with_bars(text: &str) -> Result<String, Error> {
    let mut marked = text.to_owned();
    for (offset, _) in offsets(text)?.into_iter().rev() {
        marked.insert(usize::try_from(offset).unwrap_or(usize::MAX), '|');
    }
    Ok(marked)
}

#[test]
fn a_line_breaks_outside_a_quotation_mark_between_east_asian_characters() {
    for expected in [
        "标|记|“引|号”|和|一|个",
        "标|记|‘引|号’|和|一|个",
        "标|记|«引|号»|和|一|个",
        "标|记|‹引|号›|和|一|个",
        "“引|号”|和|“引|号”",
        "𠀀|“𠀁|𠀂”|𠀃",
        "か|な|“カ|ナ”|か|な",
        "낱말|“낱말”|낱말 |낱말",
        "标|记：|“引|号。”|和，|“引|号”，|和",
        "标|记|“引|号|‘引|号’”和|一",
        "标|记“‘引|号’|引|号”|和|一",
        "标|记 |“引|号” |和",
        "标|记“word”和|一",
        "标|记“ไทย”和|一",
        "标|记|“引|号”ไทย",
        "“多|·|达” |·|和",
        "word“引|号”word",
        "第“12”章",
        "标|记\"引|号\"和|一",
        "It’s |the |“quoted” |word, |isn’t |it",
    ] {
        assert_eq!(
            with_bars(&expected.replace('|', "")).as_deref(),
            Ok(expected)
        );
    }
}

#[test]
fn a_line_breaks_by_the_rules_of_unicode_18_apart_from_a_middle_dot() {
    for expected in [
        "100 |km/|24h",
        "costs |.50",
        "בית-|ספר",
        "the |-v |flag",
        "24/7",
        "多|·|达",
        "a |· |b",
        "x·(y)",
        "x·\u{301}(y)",
        "α\u{387}(β)",
        "\u{AD}|a |\u{AD}|b",
        "a |\u{AD}\u{200E}|b",
        "ש\u{AD}|ל",
    ] {
        assert_eq!(
            with_bars(&expected.replace('|', "")).as_deref(),
            Ok(expected)
        );
    }
}

#[test]
fn two_hangul_characters_have_no_opportunity_between_them() {
    assert_eq!(offsets("안녕하세요 여러분"), Ok(vec![(16, false)]));
    assert_eq!(offsets("한\u{301}글 여러분"), Ok(vec![(9, false)]));
}

#[test]
fn words_of_dictionary_scripts_have_no_opportunities_inside_them() {
    assert_eq!(offsets("สวัสดีครับ ทุกคน"), Ok(vec![(31, false)]));
    assert_eq!(offsets("ກຣາມ ລາວ"), Ok(vec![(13, false)]));
    assert_eq!(offsets("กา\u{e5a}กา"), Ok(vec![(9, false)]));
}

/// A platform that finds the breaks at the bars of one paragraph, and knows no other text.
struct MarkedBreaks(&'static str);

impl BreakIterator for MarkedBreaks {
    fn line_breaks(&self, text: &str, breaks: &mut Vec<usize>) {
        assert_eq!(text, self.0.replace('|', ""));
        let bars = self.0.match_indices('|').enumerate();
        breaks.extend(bars.map(|(earlier, (offset, _))| offset - earlier));
    }
}

/// Returns the analysis of the paragraph in `marked` with a platform that breaks it at its bars.
fn analyzed_with_breaks(marked: &'static str) -> Result<(String, Analysis), Error> {
    let text = marked.replace('|', "");
    let mut analyzer = Analyzer::new();
    analyzer.set_break_iterator(Some(Arc::new(MarkedBreaks(marked))));
    let mut analysis = Analysis::new();
    analyzer.analyze(&text, None, &mut analysis)?;
    Ok((text, analysis))
}

#[test]
fn the_platform_breaks_dictionary_scripts_and_quotation_marks_beside_them() {
    for (platform, expected) in [
        ("ไป|กิน|ข้าว |กับ|เพื่อน", "ไป|กิน|ข้าว |กับ|เพื่อน"),
        ("ไป|“กิน|ข้าว”|กับ|“abc”|นะ", "ไป|“กิน|ข้าว”|กับ|“abc”|นะ"),
        ("ไปab|cd|กิน", "ไปabcdกิน"),
        ("ไปab cdกิน", "ไปab |cdกิน"),
        ("ก|ำ|ลั|ง|ท|ำ", "กำ|ลั|ง|ทำ"),
    ] {
        let (mut text, analysis) = analyzed_with_breaks(platform).expect("the text is short");
        for opportunity in analysis.break_opportunities().iter().rev() {
            text.insert(
                usize::try_from(opportunity.offset).unwrap_or(usize::MAX),
                '|',
            );
        }
        assert_eq!(text, expected);
    }
}

#[test]
fn a_dictionary_word_takes_the_latin_letters_and_digits_beside_it() {
    for (platform, expected) in [
        ("ไป|กิน|ข้าว", "ไป|กิน|ข้าว"),
        ("กา5|กา", "กา5กา"),
        ("aกา|กา", "aกา|กา"),
        ("กา|中|กา", "กา|中|กา"),
        ("ก|ำ|ไป", "กำ|ไป"),
        ("a\u{200B}|กา", "a|\u{200B}|กา"),
    ] {
        let (text, analysis) = analyzed_with_breaks(platform).expect("the text is short");
        let mut words = String::new();
        for (offset, character) in text.char_indices() {
            if offset > 0 && analysis.is_word_boundary(u32::try_from(offset).unwrap_or(u32::MAX)) {
                words.push('|');
            }
            words.push(character);
        }
        assert_eq!(words, expected);
    }
}

#[test]
fn the_platform_reads_only_paragraphs_with_dictionary_scripts() {
    let mut analyzer = Analyzer::new();
    analyzer.set_break_iterator(Some(Arc::new(MarkedBreaks("ไป|กิน\n"))));
    let mut analysis = Analysis::new();
    let result = analyzer.analyze("“go”中\nไปกิน\nand eat", None, &mut analysis);
    assert_eq!(result, Ok(()));
    let offsets: Vec<u32> = analysis
        .break_opportunities()
        .iter()
        .map(|opportunity| opportunity.offset)
        .collect();
    assert_eq!(offsets, [12, 18, 28, 32]);
}

#[test]
fn line_separators_end_lines() {
    assert_eq!(
        offsets("a\nb\r\nc\rd\u{2028}e\n"),
        Ok(vec![(2, true), (5, true), (7, true), (11, true)])
    );
}

#[test]
fn level_runs_cover_the_text_in_logical_order() {
    let run = |range, level| LevelRun { range, level };
    let mixed = analyzed("abc عربي def", None).expect("the text is short");
    assert_eq!(directions(&mixed), [(0..16, LeftToRight)]);
    assert_eq!(
        mixed.level_runs(),
        [run(0..4, 0), run(4..12, 1), run(12..16, 0)]
    );

    let arabic = analyzed("عربي abc", None).expect("the text is short");
    assert_eq!(directions(&arabic), [(0..12, RightToLeft)]);
    assert_eq!(arabic.level_runs(), [run(0..9, 1), run(9..12, 2)]);

    let forced = analyzed("عربي abc", Some(LeftToRight)).expect("the text is short");
    assert_eq!(directions(&forced), [(0..12, LeftToRight)]);
    assert_eq!(forced.level_runs(), [run(0..8, 1), run(8..12, 0)]);
}

#[test]
fn a_new_paragraph_replaces_the_previous_analysis() {
    let mut analyzer = Analyzer::new();
    let mut analysis = Analysis::new();
    analyzer
        .analyze("عربي abc", None, &mut analysis)
        .expect("the text is short");
    analyzer
        .analyze("", None, &mut analysis)
        .expect("the text is short");
    assert_eq!(analysis, Analysis::new());
}

#[test]
fn a_line_can_break_inside_a_grapheme_cluster_only_between_a_space_and_a_mark() {
    assert_eq!(offsets("A \u{301}B"), Ok(vec![(2, false)]));
    assert_eq!(offsets("A\u{301} B"), Ok(vec![(4, false)]));
    assert_eq!(offsets("( \u{301}B"), Ok(vec![]));
}

#[test]
fn a_colon_and_a_change_between_hangul_and_another_script_end_a_word() {
    let boundaries = |text: &str| {
        analyzed(text, None).map(|analysis| {
            (0..=u32::try_from(text.len()).unwrap_or(u32::MAX))
                .filter(|&offset| analysis.is_word_boundary(offset))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(boundaries("key:value"), Ok(vec![0, 3, 4, 9]));
    assert_eq!(boundaries("key.value"), Ok(vec![0, 9]));
    assert_eq!(boundaries("USB포트"), Ok(vec![0, 3, 9]));
    assert_eq!(boundaries("포트1"), Ok(vec![0, 6, 7]));
    assert_eq!(boundaries("포트포트"), Ok(vec![0, 12]));
}

#[test]
fn level_runs_keep_grapheme_clusters_whole() {
    let number = analyzed("\u{600}1", None).expect("the text is short");
    assert_eq!(
        number.level_runs(),
        [LevelRun {
            range: 0..3,
            level: 2
        }]
    );
    let joined =
        analyzed("\u{202E}\u{200D}\u{9C1}\u{995}\u{202C}", None).expect("the text is short");
    assert_eq!(
        joined.level_runs(),
        [
            LevelRun {
                range: 0..3,
                level: 0
            },
            LevelRun {
                range: 3..15,
                level: 1
            }
        ]
    );
}

#[test]
fn characters_without_a_script_of_their_own_take_the_script_of_their_neighbors() {
    let scripts = |text: &str| {
        analyzed(text, None).map(|analysis| {
            analysis
                .script_runs()
                .iter()
                .map(|run| (run.range.clone(), run.script))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        scripts("12 ab \u{5D0}\u{5D1} 34"),
        Ok(vec![(0..6, *b"Latn"), (6..13, *b"Hebr")])
    );
    assert_eq!(scripts("a\u{93F}"), Ok(vec![(0..4, *b"Latn")]));
    assert_eq!(scripts("\u{25CC}\u{93F}"), Ok(vec![(0..6, *b"Deva")]));
    assert_eq!(
        scripts("ab \u{25CC}\u{93F}"),
        Ok(vec![(0..3, *b"Latn"), (3..9, *b"Deva")])
    );
    assert_eq!(
        analyzed("12", None).map(|analysis| analysis.script_runs().to_vec()),
        Ok(vec![ScriptRun {
            range: 0..2,
            script: *b"Zyyy"
        }])
    );
}

#[test]
fn grapheme_boundaries_lie_between_clusters_and_at_both_ends_of_the_text() {
    let analysis = analyzed("a\u{301}b", None).expect("the text is short");
    let boundaries: Vec<u32> = (0..=5)
        .filter(|&offset| analysis.is_grapheme_boundary(offset))
        .collect();
    assert_eq!(boundaries, [0, 3, 4]);
}

#[test]
fn grapheme_cluster_ends_are_the_boundaries_that_the_analysis_finds() {
    for text in [
        "a\u{301}b",
        "\u{1B13}\u{1B44}\u{1B31}\u{1B13}",
        "\u{11107}\u{11133}\u{11107}\u{1112C}",
        "\u{915}\u{94D}\u{937}\u{93F} \u{301}x",
        "\u{1F469}\u{200D}\u{1F4BB}\u{1F1FA}\u{1F1F8}\u{2764}\u{FE0F}",
        "\u{1100}\u{1161}\u{11A8}\u{AC00}",
        "a\r\nb\n\u{301}\u{2029}c\u{2028}\u{301}\r",
        "\u{202E}a\u{2068}b\u{2069}\u{202C}\t\u{17B6}",
        "\u{600}\u{FFFC}\u{301}\u{FFFC}",
    ] {
        let analysis = analyzed(text, None).expect("the text is short");
        let length = u32::try_from(text.len()).expect("the text is short");
        let boundaries: Vec<usize> = (1..=length)
            .filter(|&offset| analysis.is_grapheme_boundary(offset))
            .map(|offset| offset as usize)
            .collect();
        let ends: Vec<usize> = grapheme_cluster_ends(text).collect();
        assert_eq!(ends, boundaries, "{text:?}");
    }
    assert_eq!(grapheme_cluster_ends("").count(), 0);
}

#[test]
fn a_first_strong_isolate_takes_the_direction_of_its_own_first_strong_character() {
    let run = |range, level| LevelRun { range, level };
    let nested =
        analyzed("\u{2068}\u{2066}a\u{2069}\u{5d0}\u{2069}b", None).expect("the text is short");
    assert_eq!(
        nested.level_runs(),
        [
            run(0..3, 0),
            run(3..6, 1),
            run(6..7, 2),
            run(7..12, 1),
            run(12..16, 0)
        ]
    );

    let ended_by_separator = analyzed("\u{2068} 1\u{85}\u{5d0}", None).expect("the text is short");
    assert_eq!(
        ended_by_separator.level_runs(),
        [run(0..3, 1), run(3..5, 2), run(5..9, 1)]
    );

    let ended_by_pop =
        analyzed("\u{2068} \u{2069}\u{5d0}", Some(LeftToRight)).expect("the text is short");
    assert_eq!(
        ended_by_pop.level_runs(),
        [run(0..3, 0), run(3..4, 2), run(4..7, 0), run(7..9, 1)]
    );
}

#[test]
fn each_paragraph_takes_the_direction_of_its_own_first_strong_character() {
    let run = |range, level| LevelRun { range, level };
    let analysis = analyzed("a\u{2029}אב!\r\nb\nג", None).expect("the text is short");
    assert_eq!(
        directions(&analysis),
        [
            (0..4, LeftToRight),
            (4..11, RightToLeft),
            (11..13, LeftToRight),
            (13..15, RightToLeft)
        ]
    );
    assert_eq!(
        analysis.level_runs(),
        [run(0..4, 0), run(4..11, 1), run(11..13, 0), run(13..15, 1)]
    );
}

#[test]
fn overrides_holding_more_than_64_isolates_act_as_embeddings() {
    let overridden_b = |isolates: usize| {
        let text = format!("\u{202E}{}b\u{202C}", "\u{2066}a\u{2069}".repeat(isolates));
        let analysis = analyzed(&text, Some(LeftToRight)).expect("the text is short");
        let offset = u32::try_from(text.len() - 4).expect("the text is short");
        level_at(&analysis, offset)
    };
    assert_eq!(overridden_b(64), Some(1));
    assert_eq!(overridden_b(65), Some(2));
}

#[test]
fn isolates_inside_an_override_take_time_linear_in_their_number() {
    let text =
        |isolates: usize| format!("\u{202D}{}\u{202C}", "\u{2066}a\u{2069}".repeat(isolates));
    let analyze = |analyzer: &mut Analyzer, text: &str| -> Result<Duration, Error> {
        let mut analysis = Analysis::new();
        let start = thread_time();
        analyzer.analyze(text, None, &mut analysis)?;
        Ok(thread_time().saturating_sub(start))
    };
    let (small_text, large_text) = (text(3_000), text(30_000));
    let (mut small_analyzer, mut large_analyzer) = (Analyzer::new(), Analyzer::new());
    let (mut small, mut large) = (Duration::MAX, Duration::MAX);
    for _ in 0..3 {
        let small_time = analyze(&mut small_analyzer, &small_text).expect("the text is short");
        let large_time = analyze(&mut large_analyzer, &large_text).expect("the text is short");
        small = small.min(small_time);
        large = large.min(large_time);
    }
    assert!(
        large < small * 30,
        "3,000 isolates took {small:?} and 30,000 took {large:?}"
    );
}

#[test]
fn an_analyzer_prints_no_text_from_earlier_analyses() {
    let mut analyzer = Analyzer::new();
    let mut analysis = Analysis::new();
    analyzer
        .analyze("\u{2068}earlier text\u{2069}", None, &mut analysis)
        .expect("the text is short");
    analyzer
        .analyze("later", None, &mut analysis)
        .expect("the text is short");
    assert!(!format!("{analyzer:?}").contains("earlier"));
}

#[test]
fn each_paragraph_resolves_the_scripts_of_its_own_characters() {
    let scripts = |text: &str| {
        analyzed(text, None).map(|analysis| {
            analysis
                .script_runs()
                .iter()
                .map(|run| (run.range.clone(), run.script))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        scripts("$1\n\u{5D0}"),
        Ok(vec![(0..3, *b"Zyyy"), (3..5, *b"Hebr")])
    );
    assert_eq!(
        scripts("ab\n12"),
        Ok(vec![(0..3, *b"Latn"), (3..5, *b"Zyyy")])
    );
}
