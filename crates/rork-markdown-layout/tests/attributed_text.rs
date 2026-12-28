//! Checks how the text of an element turns into the paragraphs and the runs that the typesetter and
//! the layout of a fragment take.

use std::borrow::Cow;
use std::ops::Range;

use rork_markdown_layout::attributed_text::{
    Paragraph, SplitGlyph, StyledParagraphs, TextFont, TextShape, Utf8Offsets, attribute_changes,
    divide, fonts, paragraphs, right_to_left, split_glyphs, text_runs, typesetter_text,
    word_around,
};
use rork_markdown_layout::display_list::{Glyph, LineGroupContents, Run, WritingDirection};
use rork_markdown_layout::fragment::{Shape, TextRun};
use rork_markdown_layout::typesetter::{ParagraphStyle, StyleRun, TabAlignment, TabStop};

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// Returns the ranges and the styles of the paragraphs of `text` when its first `end` code units
/// have `first` as their style and the others the default one.
fn cut(text: &str, end: u32, first: ParagraphStyle<'_>) -> Option<Vec<(Range<u32>, usize)>> {
    let text = units(text);
    let length = u32::try_from(text.len()).ok()?;
    let styles = [
        StyledParagraphs { end, style: first },
        StyledParagraphs {
            end: length,
            style: ParagraphStyle::default(),
        },
    ];
    let found = paragraphs(&text, &styles, &[])?;
    Some(
        found
            .into_iter()
            .map(|Paragraph { range, style }| (range, style))
            .collect(),
    )
}

const CODE: ParagraphStyle<'_> = ParagraphStyle {
    width: f64::INFINITY,
    direction: Some(WritingDirection::LeftToRight),
    first_line_head_indent: 0.0,
    head_indent: 0.0,
    tail_indent: 0.0,
    tab_stops: &[],
    default_tab_interval: 0.0,
    minimum_line_height: 0.0,
    line_spacing: 0.0,
    paragraph_spacing_before: 0.0,
    paragraph_spacing: 0.0,
    language: None,
    point_length: 1.0,
};

#[test]
fn a_paragraph_ends_after_its_separator_and_takes_the_style_of_its_first_character() {
    let natural = ParagraphStyle {
        direction: None,
        ..CODE
    };
    assert_eq!(
        cut("a\nb\u{2028}c\u{2029}d\n", 3, natural),
        Some(vec![(0..2, 0), (2..6, 0), (6..8, 1)])
    );
    assert_eq!(cut("", 0, natural), Some(vec![]));
    assert_eq!(cut("ab", 3, natural), None);
    assert_eq!(paragraphs(&units("ab"), &[], &[]), None);
}

#[test]
fn lines_of_one_style_share_a_paragraph_up_to_its_limit_and_past_it_only_when_empty() {
    assert_eq!(cut("a\nb\n\nc", 5, CODE), Some(vec![(0..5, 0), (5..6, 1)]));
    let spaced = ParagraphStyle {
        paragraph_spacing: 1.0,
        ..CODE
    };
    assert_eq!(cut("a\nb\n", 4, spaced), Some(vec![(0..2, 0), (2..4, 0)]));
    let styles = [StyledParagraphs {
        end: 11,
        style: CODE,
    }];
    let formula = std::slice::from_ref(&(4..5));
    let found = paragraphs(&units("a\nb\nx\n\nc\nd\n"), &styles, formula).unwrap();
    let ranges: Vec<_> = found.into_iter().map(|paragraph| paragraph.range).collect();
    assert_eq!(ranges, [0..4, 4..6, 6..7, 7..11]);
    let line = "x".repeat(2_047) + "\n";
    let text = line.repeat(2) + "\n\n" + &line;
    let end = 3 * 2_048 + 2;
    assert_eq!(
        cut(&text, end, CODE),
        Some(vec![(0..4_098, 0), (4_098..end, 0)])
    );
}

#[test]
fn only_the_characters_that_the_typesetter_would_misread_are_replaced() {
    let replaced = |text: &str, formulas: &[Range<u32>], is_plain| {
        String::from_utf16_lossy(&typesetter_text(&units(text), formulas, is_plain))
    };
    let plain = units("a\u{2028}b\tc");
    assert!(matches!(
        typesetter_text(&plain, &[], false),
        Cow::Borrowed(_)
    ));
    assert_eq!(replaced("a\u{B}b", &[], false), "a b");
    assert_eq!(
        replaced(
            "\u{2028}x\u{2028}y\u{2028}",
            std::slice::from_ref(&(1..4)),
            false
        ),
        "\u{2028}x\ny\u{2028}"
    );
    let tabs = "\t".repeat(257);
    let limited = "\t".repeat(256) + " ";
    assert_eq!(
        replaced(&format!("{tabs}\n{tabs}"), &[], false),
        format!("{limited}\n{limited}")
    );
    assert_eq!(
        replaced("a\te\u{301}\u{1F600}\u{2028}é", &[], true),
        "a\t\u{65}\u{200D}?\u{200D}\n?"
    );
}

#[test]
fn utf8_offsets_follow_characters_of_every_length() {
    let text = units("aé漢\u{1F600}b");
    let mut offsets = Utf8Offsets::new(&text);
    assert_eq!(
        [0, 1, 2, 3, 5, 6, 9].map(|offset| offsets.at(offset)),
        [0, 1, 3, 6, 10, 11, 11]
    );
}

const RUN: TextRun = TextRun {
    end: 0,
    font: 0,
    color: 0,
    background: None,
    link: None,
    is_struck: false,
    is_underlined: false,
    is_formula: false,
    shape: None,
};

#[test]
fn a_replaced_font_joins_the_runs_of_its_font_and_changes_no_other_attribute() {
    let runs = [
        TextRun { end: 4, ..RUN },
        TextRun {
            end: 6,
            font: 1,
            ..RUN
        },
        TextRun {
            end: 9,
            color: 1,
            ..RUN
        },
    ];
    assert_eq!(attribute_changes(&runs), [6]);
    let ends = |replacements: &[(Range<u32>, u16)], part: Range<u32>| -> Vec<(u32, u16)> {
        fonts(&runs, replacements, &part)
            .iter()
            .map(|TextFont { end, font }| (*end, *font))
            .collect()
    };
    assert_eq!(ends(&[], 1..9), [(4, 0), (6, 1), (9, 0)]);
    assert_eq!(
        ends(&[(0..2, 5), (3..7, 1)], 1..8),
        [(2, 5), (3, 0), (7, 1), (8, 0)]
    );
}

#[test]
fn runs_divide_inside_and_between_them() {
    let run = |range: Range<u32>, font, style| StyleRun { range, font, style };
    let runs = [run(0..4, 0, 0), run(4..6, 1, 0)];
    assert_eq!(
        divide(&runs, &[2, 4]),
        [run(0..2, 0, 0), run(2..4, 0, 1), run(4..6, 1, 0)]
    );
    assert_eq!(divide(&runs, &[]), runs);
}

#[test]
fn a_change_of_attributes_finds_the_glyph_that_it_lies_inside() {
    let glyph = |cluster| Glyph {
        cluster,
        ..Glyph::default()
    };
    let group = LineGroupContents {
        runs: vec![Run {
            font: 3,
            text_start: 2,
            text_length: 6,
            glyph_count: 3,
            ..Run::default()
        }],
        glyphs: vec![glyph(5), glyph(2), glyph(0)],
        ..LineGroupContents::new()
    };
    let split = |change, range| SplitGlyph {
        change,
        range,
        font: 3,
    };
    assert_eq!(
        split_glyphs(&[group], 10, &[12, 13, 14, 16, 17, 18]),
        [split(13, 12..14), split(16, 14..17)]
    );
}

#[test]
fn the_word_around_a_glyph_ends_at_a_space_a_line_or_sixteen_letters() {
    assert_eq!(word_around(&units("a bcd\ne"), &(3..4)), 2..5);
    let long = units(&"x".repeat(60));
    assert_eq!(word_around(&long, &(30..32)), 14..48);
    let pairs = units(&"\u{1F600}".repeat(30));
    assert_eq!(word_around(&pairs, &(30..32)), 14..48);
    let odd_pairs = units(&("\u{1F600}".repeat(15) + "xy" + &"\u{1F600}".repeat(15)));
    assert_eq!(word_around(&odd_pairs, &(31..32)), 16..48);
    assert_eq!(word_around(&odd_pairs, &(30..31)), 14..46);
}

#[test]
fn a_mirrored_style_keeps_the_padding_on_its_side() {
    let stops = [TabStop {
        location: 40.0,
        alignment: TabAlignment::Left,
    }];
    let style = ParagraphStyle {
        direction: None,
        first_line_head_indent: 14.0,
        head_indent: 30.0,
        tail_indent: -6.0,
        tab_stops: &stops,
        ..CODE
    };
    let mut mirrored_stops = Vec::new();
    let mirrored = right_to_left(&style, (10.0, 4.0), &mut mirrored_stops);
    assert_eq!(mirrored.direction, Some(WritingDirection::RightToLeft));
    let indents = [
        mirrored.first_line_head_indent,
        mirrored.head_indent,
        mirrored.tail_indent,
        mirrored.tab_stops[0].location,
    ];
    assert_eq!(indents, [8.0, 24.0, -12.0, 38.0]);
}

#[test]
fn a_link_that_ends_inside_a_glyph_covers_the_rest_of_it_up_to_the_next_link() {
    let link = |end, link| TextRun { end, link, ..RUN };
    let split_glyphs = [SplitGlyph {
        change: 4,
        range: 3..7,
        font: 0,
    }];
    let covered = |runs: &[TextRun]| -> Vec<(u32, Option<u32>)> {
        let end = runs.last().map_or(0, |run| run.end);
        let (found, _) = text_runs(runs, &[TextFont { end, font: 0 }], &[], &[], &split_glyphs);
        found.iter().map(|run| (run.end, run.link)).collect()
    };
    assert_eq!(
        covered(&[link(1, None), link(4, Some(2)), link(9, None)]),
        [(1, None), (4, Some(2)), (7, Some(2)), (9, None)]
    );
    assert_eq!(
        covered(&[link(4, Some(2)), link(6, Some(3)), link(9, None)]),
        [(4, Some(2)), (6, Some(3)), (9, None)]
    );
}

#[test]
fn runs_end_at_fonts_formulas_and_shapes_and_a_run_under_two_shapes_keeps_clear_of_both() {
    let shape = |range, ascent, height, is_aligned| TextShape {
        range,
        shape: Shape {
            ascent,
            height,
            is_aligned,
        },
    };
    let (found, shape_runs) = text_runs(
        &[TextRun { end: 9, ..RUN }],
        &[TextFont { end: 5, font: 1 }, TextFont { end: 9, font: 2 }],
        std::slice::from_ref(&(3..6)),
        &[
            shape(0..1, 5.0, 4.0, false),
            shape(0..1, 8.0, 2.0, true),
            shape(4..8, 1.0, 1.0, false),
        ],
        &[],
    );
    let places: Vec<_> = found
        .iter()
        .map(|run| (run.end, run.font, run.is_formula, run.shape.is_some()))
        .collect();
    assert_eq!(
        places,
        [
            (1, 1, false, true),
            (3, 1, false, false),
            (4, 1, true, false),
            (5, 1, true, true),
            (6, 2, true, true),
            (8, 2, false, true),
            (9, 2, false, false),
        ]
    );
    assert_eq!(shape_runs, [0..1, 0..1, 3..6]);
    assert_eq!(
        found[0].shape,
        Some(Shape {
            ascent: 8.0,
            height: 7.0,
            is_aligned: true
        })
    );
}
