//! Checks the geometry queries on display lists that the tests write by hand, so that each line,
//! run and glyph lies exactly where a test needs it.

use rork_markdown_layout::analysis::grapheme_cluster_ends;
use rork_markdown_layout::display_list::{
    Glyph, InlineBox, Line, LineGroup, LineGroupContents, Run, WritingDirection,
};
use rork_markdown_layout::geometry::{
    Affinity, Geometry, GraphemeEdges, LineGroups, Point, Position, Rect, SelectionRect,
};
use rork_markdown_layout::typesetter::ParagraphStyle;

/// Returns a style with a width of `width` points and no indents.
fn at_width(width: f64) -> ParagraphStyle<'static> {
    ParagraphStyle {
        width,
        ..ParagraphStyle::default()
    }
}

/// A glyph run of a test line, with its glyphs as clusters and x from the run's left edge.
struct TestRun {
    text: std::ops::Range<u32>,
    right_to_left: bool,
    x: f32,
    advance: f32,
    glyphs: Vec<(u16, f32)>,
}

/// A run whose glyphs each hold one UTF-16 code unit and are `advance` points wide, in visual
/// order.
fn run(text: std::ops::Range<u32>, right_to_left: bool, x: f32, advance: f32) -> TestRun {
    let count = text.end - text.start;
    let clusters: Vec<u16> = (0..count)
        .map(|index| u16::try_from(index).unwrap_or(u16::MAX))
        .collect();
    let visual: Vec<u16> = if right_to_left {
        clusters.into_iter().rev().collect()
    } else {
        clusters
    };
    let glyphs = visual
        .into_iter()
        .zip(0_u16..)
        .map(|(cluster, index)| (cluster, f32::from(index) * advance))
        .collect();
    TestRun {
        text,
        right_to_left,
        x,
        advance: f32::from(u16::try_from(count).unwrap_or(u16::MAX)) * advance,
        glyphs,
    }
}

/// A line of a test paragraph, 20 points high from `top`.
struct TestLine {
    text: std::ops::Range<u32>,
    top: f32,
    direction: WritingDirection,
    runs: Vec<TestRun>,
    inline_boxes: Vec<InlineBox>,
    hangs_from: Option<u32>,
}

impl TestLine {
    /// Marks the runs whose text starts at `offset` or later as hanging past the line's end.
    fn hanging_from(mut self, offset: u32) -> Self {
        self.hangs_from = Some(offset);
        self
    }
}

fn line(text: std::ops::Range<u32>, top: f32, runs: Vec<TestRun>) -> TestLine {
    TestLine {
        text,
        top,
        direction: WritingDirection::LeftToRight,
        runs,
        inline_boxes: Vec::new(),
        hangs_from: None,
    }
}

/// Writes lines into one line group's contents.
fn contents(lines: Vec<TestLine>) -> LineGroupContents {
    let mut contents = LineGroupContents::new();
    for test in lines {
        let first_run = u32::try_from(contents.runs.len()).unwrap_or(u32::MAX);
        let left = test.runs.first().map_or(0.0, |run| run.x);
        let right = test.runs.last().map_or(0.0, |run| run.x + run.advance);
        for test_run in &test.runs {
            let first_glyph = u32::try_from(contents.glyphs.len()).unwrap_or(u32::MAX);
            for &(cluster, x) in &test_run.glyphs {
                contents.glyphs.push(Glyph { id: 1, cluster, x });
            }
            contents.runs.push(Run {
                bidi_level: u8::from(test_run.right_to_left),
                text_start: test_run.text.start,
                text_length: u16::try_from(test_run.text.end - test_run.text.start)
                    .unwrap_or(u16::MAX),
                x: test_run.x,
                advance: test_run.advance,
                first_glyph,
                glyph_count: u32::try_from(test_run.glyphs.len()).unwrap_or(u32::MAX),
                hangs: test
                    .hangs_from
                    .is_some_and(|start| test_run.text.start >= start),
                ..Run::default()
            });
        }
        let first_inline_box = u32::try_from(contents.inline_boxes.len()).unwrap_or(0);
        let inline_box_count = u32::try_from(test.inline_boxes.len()).unwrap_or(0);
        contents.inline_boxes.extend(test.inline_boxes);
        contents.lines.push(Line {
            top: test.top,
            height: 20.0,
            baseline: test.top + 16.0,
            ink_top: test.top + 2.0,
            ink_bottom: test.top + 18.0,
            clear_ink_top: test.top + 2.0,
            clear_ink_bottom: test.top + 18.0,
            left,
            right,
            text_start: test.text.start,
            text_length: test.text.end - test.text.start,
            first_run,
            run_count: u32::try_from(test.runs.len()).unwrap_or(u32::MAX),
            first_inline_box,
            inline_box_count,
            direction: test.direction,
        });
    }
    contents
}

/// Returns the bytes of each line group.
fn bytes(groups: Vec<LineGroupContents>) -> Vec<Vec<u8>> {
    groups
        .into_iter()
        .map(|group| group.to_bytes().unwrap_or_default())
        .collect()
}

fn readers(bytes: &[Vec<u8>]) -> Vec<LineGroup<'_>> {
    bytes
        .iter()
        .filter_map(|bytes| LineGroup::new(bytes).ok())
        .collect()
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn downstream(offset: u32) -> Position {
    Position {
        offset,
        affinity: Affinity::Downstream,
    }
}

fn upstream(offset: u32) -> Position {
    Position {
        offset,
        affinity: Affinity::Upstream,
    }
}

fn caret_x<G: LineGroups + ?Sized>(
    geometry: &Geometry<'_, G>,
    position: Position,
) -> Option<(f32, f32)> {
    geometry.caret_rect(position).map(|rect| (rect.x, rect.y))
}

const EVERYWHERE: Rect = Rect {
    x: 0.0,
    y: -1.0e6,
    width: 1.0e6,
    height: 2.0e6,
};

#[test]
fn an_offset_between_directions_has_a_caret_at_each_run() {
    let text = utf16("ab\u{5D0}\u{5D1}");
    let bytes = bytes(vec![contents(vec![line(
        0..4,
        0.0,
        vec![run(0..2, false, 0.0, 10.0), run(2..4, true, 20.0, 10.0)],
    )])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, upstream(2)), Some((20.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(2)), Some((40.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(3)), Some((30.0, 0.0)));
    assert_eq!(caret_x(&geometry, upstream(4)), Some((20.0, 0.0)));
    assert_eq!(
        geometry.closest_position(Point { x: 39.0, y: 5.0 }),
        Some(downstream(2))
    );
    assert_eq!(
        geometry.closest_position(Point { x: 21.0, y: 5.0 }),
        Some(upstream(2))
    );
    assert_eq!(
        geometry.closest_position(Point { x: 29.0, y: 5.0 }),
        Some(downstream(3))
    );
}

#[test]
fn the_offset_where_a_line_wraps_has_a_caret_on_each_line() {
    let text = utf16("ab cd");
    let bytes = bytes(vec![contents(vec![
        line(0..3, 0.0, vec![run(0..3, false, 0.0, 10.0)]),
        line(3..5, 24.0, vec![run(3..5, false, 0.0, 10.0)]),
    ])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));

    assert_eq!(caret_x(&geometry, upstream(3)), Some((30.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(3)), Some((0.0, 24.0)));
    assert_eq!(
        geometry.closest_position(Point { x: 90.0, y: 10.0 }),
        Some(upstream(3))
    );
    assert_eq!(
        geometry.closest_position(Point { x: 90.0, y: 30.0 }),
        Some(downstream(5))
    );
    assert_eq!(
        geometry.closest_position(Point { x: -5.0, y: 22.0 }),
        Some(downstream(0)),
        "the band of the first line reaches down to the second line's top"
    );
    let caret = geometry.caret_rect(downstream(1));
    assert_eq!(
        caret,
        Some(Rect {
            x: 10.0,
            y: 0.0,
            width: 0.0,
            height: 24.0
        })
    );
}

#[test]
fn the_offset_after_a_line_feed_has_its_caret_only_on_the_next_line() {
    let text = utf16("ab\n");
    let mut first = line(0..3, 0.0, vec![run(0..2, false, 0.0, 10.0)]);
    first.runs[0].text = 0..2;
    let bytes = bytes(vec![contents(vec![first, line(3..3, 20.0, Vec::new())])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));

    assert_eq!(caret_x(&geometry, downstream(2)), Some((20.0, 0.0)));
    assert_eq!(caret_x(&geometry, upstream(3)), Some((0.0, 20.0)));
    assert_eq!(caret_x(&geometry, downstream(3)), Some((0.0, 20.0)));
    assert_eq!(
        geometry.closest_position(Point { x: 90.0, y: 5.0 }),
        Some(downstream(2))
    );
    assert_eq!(
        geometry.closest_position(Point { x: 90.0, y: 25.0 }),
        Some(downstream(3))
    );
}

#[test]
fn a_ligature_divides_its_advance_evenly_among_its_grapheme_clusters() {
    let text = utf16("afi\u{644}\u{627}");
    let latin = TestRun {
        text: 0..3,
        right_to_left: false,
        x: 0.0,
        advance: 30.0,
        glyphs: vec![(0, 0.0), (1, 10.0)],
    };
    let arabic = TestRun {
        text: 3..5,
        right_to_left: true,
        x: 30.0,
        advance: 12.0,
        glyphs: vec![(0, 0.0)],
    };
    let bytes = bytes(vec![contents(vec![line(0..5, 0.0, vec![latin, arabic])])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, downstream(2)), Some((20.0, 0.0)));
    assert_eq!(caret_x(&geometry, upstream(3)), Some((30.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(3)), Some((42.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(4)), Some((36.0, 0.0)));
    assert_eq!(
        geometry.closest_position(Point { x: 37.0, y: 5.0 }),
        Some(downstream(4))
    );
}

#[test]
fn no_position_falls_inside_a_grapheme_cluster() {
    let text = utf16("e\u{301}x");
    let accented = TestRun {
        text: 0..3,
        right_to_left: false,
        x: 0.0,
        advance: 20.0,
        glyphs: vec![(0, 0.0), (1, 4.0), (2, 10.0)],
    };
    let bytes = bytes(vec![contents(vec![line(0..3, 0.0, vec![accented])])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    for x in [0.0_f32, 3.0, 4.0, 5.0, 9.0] {
        let position = geometry.closest_position(Point { x, y: 5.0 });
        assert!(
            position.is_some_and(|position| position.offset != 1),
            "{position:?} at {x}"
        );
    }
    assert_eq!(caret_x(&geometry, downstream(1)), Some((0.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(2)), Some((10.0, 0.0)));
}

#[test]
fn the_offsets_around_a_zero_width_space_share_a_caret_and_the_first_wins() {
    let text = utf16("a\u{200B}b");
    let glyphs = TestRun {
        text: 0..3,
        right_to_left: false,
        x: 0.0,
        advance: 20.0,
        glyphs: vec![(0, 0.0), (1, 10.0), (2, 10.0)],
    };
    let bytes = bytes(vec![contents(vec![line(0..3, 0.0, vec![glyphs])])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, downstream(1)), Some((10.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(2)), Some((10.0, 0.0)));
    assert_eq!(
        geometry.closest_position(Point { x: 10.5, y: 5.0 }),
        Some(downstream(1))
    );
}

#[test]
fn a_line_that_continues_into_the_next_line_group_is_one_line() {
    let text = utf16("abcd");
    let mut head = contents(vec![line(0..2, 0.0, vec![run(0..2, false, 0.0, 10.0)])]);
    head.continues_into_next = true;
    let mut tail = contents(vec![line(2..4, 0.0, vec![run(2..4, false, 20.0, 10.0)])]);
    tail.continues_from_previous = true;
    let bytes = bytes(vec![head, tail]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, downstream(3)), Some((30.0, 0.0)));
    assert_eq!(
        geometry.closest_position(Point { x: 31.0, y: 5.0 }),
        Some(downstream(3))
    );
    let mut rects = Vec::new();
    geometry.selection_rects(1..3, EVERYWHERE, &mut rects);
    assert_eq!(rects.len(), 1);
    assert_eq!((rects[0].rect.x, rects[0].rect.width), (10.0, 20.0));
}

#[test]
fn the_edges_of_a_line_come_in_the_order_of_the_text_across_directions_and_line_groups() {
    let text = utf16("a\u{5D0}\u{5D1}e\u{301}\nx");
    let mut head = contents(vec![line(0..1, 0.0, vec![run(0..1, false, 0.0, 10.0)])]);
    head.continues_into_next = true;
    let accented = TestRun {
        text: 3..5,
        right_to_left: false,
        x: 30.0,
        advance: 10.0,
        glyphs: vec![(0, 0.0), (1, 10.0)],
    };
    let mut tail = contents(vec![
        line(1..6, 0.0, vec![run(1..3, true, 10.0, 10.0), accented]),
        line(6..7, 20.0, vec![run(6..7, false, 0.0, 10.0)]),
    ]);
    tail.continues_from_previous = true;
    let bytes = bytes(vec![head, tail]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    let edges = |text, start, end, direction| GraphemeEdges {
        text,
        start,
        end,
        direction,
    };
    let first_line = vec![
        edges(0..1, 0.0, 10.0, WritingDirection::LeftToRight),
        edges(1..2, 30.0, 20.0, WritingDirection::RightToLeft),
        edges(2..3, 20.0, 10.0, WritingDirection::RightToLeft),
        edges(3..5, 30.0, 40.0, WritingDirection::LeftToRight),
        edges(5..6, 40.0, 40.0, WritingDirection::LeftToRight),
    ];
    let mut out = Vec::new();
    for (group, line, expected) in [
        (0, 0, first_line.clone()),
        (1, 0, first_line),
        (
            1,
            1,
            vec![edges(6..7, 0.0, 10.0, WritingDirection::LeftToRight)],
        ),
        (0, 1, Vec::new()),
        (2, 0, Vec::new()),
    ] {
        geometry.grapheme_edges(group, line, &mut out);
        assert_eq!(out, expected, "line {line} of line group {group}");
    }
}

#[test]
fn a_formula_has_caret_stops_only_at_its_ends() {
    let text = utf16("a$x+y$b");
    let mut formula_line = line(
        0..7,
        0.0,
        vec![
            run(0..1, false, 0.0, 10.0),
            run(1..6, false, 10.0, 6.0),
            run(6..7, false, 40.0, 10.0),
        ],
    );
    formula_line.inline_boxes.push(InlineBox {
        object_text_start: 1,
        object_text_length: 5,
        text_start: 1,
        text_length: 5,
        left: 10.0,
        right: 40.0,
        height: 12.0,
        first_run: 1,
        run_count: 1,
        ..InlineBox::default()
    });
    let bytes = bytes(vec![contents(vec![formula_line])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, upstream(6)), Some((40.0, 0.0)));
    for x in 12..38 {
        let position = geometry.closest_position(Point {
            x: f32::from(u8::try_from(x).unwrap_or(0)),
            y: 5.0,
        });
        assert!(
            position.is_some_and(|position| position.offset == 1 || position.offset == 6),
            "{position:?} at {x}"
        );
    }
}

#[test]
fn an_attachment_among_right_to_left_text_starts_at_its_right_edge() {
    let text = utf16("א\u{FFFC}\u{301}ב");
    let mut attachment_line = line(
        0..4,
        0.0,
        vec![run(3..4, true, 0.0, 10.0), run(0..1, true, 50.0, 10.0)],
    );
    attachment_line.direction = WritingDirection::RightToLeft;
    attachment_line.runs.insert(1, run(2..3, true, 10.0, 0.0));
    attachment_line.inline_boxes.push(InlineBox {
        object_text_start: 1,
        object_text_length: 1,
        text_start: 1,
        text_length: 1,
        left: 10.0,
        right: 50.0,
        height: 12.0,
        first_run: 2,
        bidi_level: 1,
        is_attachment: true,
        ..InlineBox::default()
    });
    let bytes = bytes(vec![contents(vec![attachment_line])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(60.0));

    assert_eq!(caret_x(&geometry, downstream(1)), Some((50.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(2)), Some((10.0, 0.0)));
    for (x, offset) in [(45.0, 1), (15.0, 2)] {
        let position = geometry.closest_position(Point { x, y: 5.0 });
        assert_eq!(position.map(|position| position.offset), Some(offset));
    }
    let mut selected = Vec::new();
    geometry.selection_rects(1..2, EVERYWHERE, &mut selected);
    assert_eq!(
        parts(&selected),
        [(10.0, 40.0, WritingDirection::RightToLeft, true, true)]
    );
}

#[test]
fn a_mark_after_an_object_replacement_character_is_selected_apart_from_it() {
    let text = utf16("\u{FFFC}\u{301}a");
    let characters = TestRun {
        text: 0..3,
        right_to_left: false,
        x: 0.0,
        advance: 24.0,
        glyphs: vec![(0, 0.0), (1, 10.0), (2, 14.0)],
    };
    let bytes = bytes(vec![contents(vec![line(0..3, 0.0, vec![characters])])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(60.0));

    for (range, x, width) in [(0..1, 0.0, 10.0), (1..2, 10.0, 4.0)] {
        let mut selected = Vec::new();
        geometry.selection_rects(range, EVERYWHERE, &mut selected);
        assert_eq!(
            parts(&selected),
            [(x, width, WritingDirection::LeftToRight, true, true)]
        );
    }
}

#[test]
fn a_selection_that_goes_past_a_line_runs_to_the_width() {
    let text = utf16("ab cd");
    let bytes = bytes(vec![contents(vec![
        line(0..3, 0.0, vec![run(0..3, false, 0.0, 10.0)]),
        line(3..5, 20.0, vec![run(3..5, false, 0.0, 10.0)]),
    ])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    geometry.selection_rects(1..4, EVERYWHERE, &mut rects);

    assert_eq!(
        rects,
        vec![
            SelectionRect {
                rect: Rect {
                    x: 10.0,
                    y: 0.0,
                    width: 90.0,
                    height: 20.0
                },
                direction: WritingDirection::LeftToRight,
                contains_start: true,
                contains_end: false,
            },
            SelectionRect {
                rect: Rect {
                    x: 0.0,
                    y: 20.0,
                    width: 10.0,
                    height: 20.0
                },
                direction: WritingDirection::LeftToRight,
                contains_start: false,
                contains_end: true,
            },
        ]
    );
    geometry.selection_rects(2..2, EVERYWHERE, &mut rects);
    assert_eq!(rects, Vec::new());
}

#[test]
fn a_selection_from_an_earlier_line_covers_the_indent_before_a_line() {
    let text = utf16("ab cd ef");
    let left_to_right = bytes(vec![contents(vec![
        line(0..3, 0.0, vec![run(0..3, false, 0.0, 6.0)]),
        line(3..6, 20.0, vec![run(3..6, false, 12.0, 6.0)]),
        line(6..8, 40.0, vec![run(6..8, false, 12.0, 6.0)]),
    ])]);
    let groups = readers(&left_to_right);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(38.0));
    let mut rects = Vec::new();
    geometry.selection_rects(1..7, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (6.0, 32.0, WritingDirection::LeftToRight, true, false),
            (0.0, 38.0, WritingDirection::LeftToRight, false, false),
            (0.0, 18.0, WritingDirection::LeftToRight, false, true),
        ]
    );
    geometry.selection_rects(3..7, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (12.0, 26.0, WritingDirection::LeftToRight, true, false),
            (0.0, 18.0, WritingDirection::LeftToRight, false, true),
        ]
    );
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());
    geometry.selection_rects(1..7, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (6.0, 12.0, WritingDirection::LeftToRight, true, false),
            (12.0, 18.0, WritingDirection::LeftToRight, false, false),
            (12.0, 6.0, WritingDirection::LeftToRight, false, true),
        ]
    );

    let text = utf16("\u{5D0}\u{5D1} \u{5D2}\u{5D3} \u{5D4}\u{5D5}");
    let right_to_left = bytes(vec![contents(vec![
        right_to_left_entry(0..3, 0.0, 70.0),
        right_to_left_entry(3..6, 20.0, 58.0),
        right_to_left_entry(6..8, 40.0, 68.0),
    ])]);
    let groups = readers(&right_to_left);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    geometry.selection_rects(1..7, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (0.0, 90.0, WritingDirection::RightToLeft, true, false),
            (0.0, 100.0, WritingDirection::RightToLeft, false, false),
            (78.0, 22.0, WritingDirection::RightToLeft, false, true),
        ]
    );
}

#[test]
fn a_selection_across_directions_has_a_rectangle_for_each() {
    let text = utf16("ab\u{5D0}\u{5D1}cd");
    let bytes = bytes(vec![contents(vec![line(
        0..6,
        0.0,
        vec![
            run(0..2, false, 0.0, 10.0),
            run(2..4, true, 20.0, 10.0),
            run(4..6, false, 40.0, 10.0),
        ],
    )])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());
    let mut rects = Vec::new();
    geometry.selection_rects(1..3, EVERYWHERE, &mut rects);

    let parts: Vec<(f32, f32, WritingDirection, bool, bool)> = rects
        .iter()
        .map(|part| {
            (
                part.rect.x,
                part.rect.width,
                part.direction,
                part.contains_start,
                part.contains_end,
            )
        })
        .collect();
    assert_eq!(
        parts,
        vec![
            (10.0, 10.0, WritingDirection::LeftToRight, true, false),
            (30.0, 10.0, WritingDirection::RightToLeft, false, true),
        ]
    );
}

#[test]
fn a_long_selection_gives_rectangles_only_near_the_visible_area_and_at_its_ends() {
    let mut lines = Vec::new();
    let mut groups = Vec::new();
    for index in 0..100_u32 {
        let start = index * 2;
        let top = f32::from(u16::try_from(index).unwrap_or(0)) * 20.0;
        lines.push(line(
            start..start + 2,
            top,
            vec![run(start..start + 2, false, 0.0, 10.0)],
        ));
        if lines.len() == 32 {
            groups.push(contents(std::mem::take(&mut lines)));
        }
    }
    groups.push(contents(lines));
    let text = utf16(&"ab".repeat(100));
    let bytes = bytes(groups);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    let visible = Rect {
        x: 0.0,
        y: 1_000.0,
        width: 100.0,
        height: 30.0,
    };
    geometry.selection_rects(1..199, visible, &mut rects);

    let tops: Vec<f32> = rects.iter().map(|part| part.rect.y).collect();
    assert_eq!(tops, vec![0.0, 980.0, 1_000.0, 1_020.0, 1_980.0]);
    assert!(rects[0].contains_start && rects[4].contains_end);
}

#[test]
fn a_line_rectangle_spans_the_range_on_its_line_and_covers_the_ink() {
    let text = utf16("ab cd");
    let bytes = bytes(vec![contents(vec![
        line(0..3, 0.0, vec![run(0..3, false, 0.0, 10.0)]),
        line(3..5, 20.0, vec![run(3..5, false, 0.0, 10.0)]),
    ])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    geometry.line_rects(1..4, EVERYWHERE, &mut rects);

    assert_eq!(
        rects,
        vec![
            Rect {
                x: 10.0,
                y: 0.0,
                width: 20.0,
                height: 20.0
            },
            Rect {
                x: 0.0,
                y: 20.0,
                width: 10.0,
                height: 20.0
            },
        ]
    );
}

#[test]
fn a_paragraph_without_lines_has_no_positions() {
    let groups: [LineGroup<'_>; 0] = [];
    let geometry = Geometry::from_display_list(groups.as_slice(), &[], &ParagraphStyle::default());
    assert_eq!(geometry.closest_position(Point::default()), None);
    assert_eq!(geometry.caret_rect(downstream(0)), None);
}

/// Returns the edges, direction and ends of each selection rectangle.
fn parts(rects: &[SelectionRect]) -> Vec<(f32, f32, WritingDirection, bool, bool)> {
    rects
        .iter()
        .map(|part| {
            (
                part.rect.x,
                part.rect.width,
                part.direction,
                part.contains_start,
                part.contains_end,
            )
        })
        .collect()
}

/// A right-to-left line whose runs each hold one entry of the line, in visual order.
fn right_to_left_entry(text: std::ops::Range<u32>, top: f32, x: f32) -> TestLine {
    let mut entry = line(text.clone(), top, vec![run(text, true, x, 10.0)]);
    entry.direction = WritingDirection::RightToLeft;
    entry
}

#[test]
fn a_right_to_left_line_across_line_groups_keeps_the_end_of_the_paragraph() {
    let text = utf16("\u{5D0}\u{5D1}\u{5D2}\u{5D3}");
    let mut head = contents(vec![right_to_left_entry(2..4, 0.0, 0.0)]);
    head.continues_into_next = true;
    let mut tail = contents(vec![right_to_left_entry(0..2, 0.0, 20.0)]);
    tail.continues_from_previous = true;
    let bytes = bytes(vec![head, tail]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));

    assert_eq!(caret_x(&geometry, downstream(4)), Some((0.0, 0.0)));
    let mut rects = Vec::new();
    geometry.selection_rects(0..4, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(0.0, 40.0, WritingDirection::RightToLeft, true, true)]
    );
}

#[test]
fn an_offset_finds_its_line_when_a_right_to_left_line_crosses_line_groups() {
    let text = utf16("ab\u{5D0}\u{5D1}\u{5D2}\u{5D3}\u{5D4}\u{5D5}cd");
    let mut first = contents(vec![
        line(0..2, 0.0, vec![run(0..2, false, 0.0, 10.0)]),
        right_to_left_entry(6..8, 20.0, 0.0),
    ]);
    first.continues_into_next = true;
    let mut middle = contents(vec![right_to_left_entry(4..6, 20.0, 20.0)]);
    middle.continues_from_previous = true;
    middle.continues_into_next = true;
    let mut last = contents(vec![
        right_to_left_entry(2..4, 20.0, 40.0),
        line(8..10, 40.0, vec![run(8..10, false, 0.0, 10.0)]),
    ]);
    last.continues_from_previous = true;
    let bytes = bytes(vec![first, middle, last]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));

    assert_eq!(caret_x(&geometry, downstream(7)), Some((10.0, 20.0)));
    assert_eq!(caret_x(&geometry, downstream(9)), Some((10.0, 40.0)));
}

#[test]
fn a_selection_past_a_line_end_leaves_out_text_it_does_not_hold() {
    let text = utf16("a\u{5D0}\u{5D1}\nb");
    let mut first = line(
        0..4,
        0.0,
        vec![run(0..1, false, 0.0, 10.0), run(1..3, true, 10.0, 10.0)],
    );
    first.text = 0..4;
    let bytes = bytes(vec![contents(vec![
        first,
        line(4..5, 20.0, vec![run(4..5, false, 0.0, 10.0)]),
    ])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    geometry.selection_rects(2..5, EVERYWHERE, &mut rects);

    assert_eq!(
        parts(&rects),
        vec![
            (10.0, 10.0, WritingDirection::RightToLeft, true, false),
            (30.0, 70.0, WritingDirection::LeftToRight, false, false),
            (0.0, 10.0, WritingDirection::LeftToRight, false, true),
        ]
    );
}

#[test]
fn a_selected_line_feed_runs_to_the_width() {
    let text = utf16("ab\ncd");
    let mut first = line(0..3, 0.0, vec![run(0..2, false, 0.0, 10.0)]);
    first.text = 0..3;
    let bytes = bytes(vec![contents(vec![
        first,
        line(3..5, 20.0, vec![run(3..5, false, 0.0, 10.0)]),
    ])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    geometry.selection_rects(2..3, EVERYWHERE, &mut rects);

    assert_eq!(
        parts(&rects),
        vec![(20.0, 80.0, WritingDirection::LeftToRight, true, true)]
    );
}

#[test]
fn whitespace_that_hangs_past_the_width_keeps_its_carets_at_the_width() {
    let text = utf16("ab cd");
    let mut groups = contents(vec![
        line(
            0..3,
            0.0,
            vec![run(0..2, false, 0.0, 10.0), run(2..3, false, 20.0, 10.0)],
        )
        .hanging_from(2),
        line(3..5, 20.0, vec![run(3..5, false, 0.0, 10.0)]),
    ]);
    groups.lines[0].right = 20.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(25.0));

    assert_eq!(caret_x(&geometry, upstream(3)), Some((25.0, 0.0)));
    let mut rects = Vec::new();
    geometry.selection_rects(1..4, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (10.0, 15.0, WritingDirection::LeftToRight, true, false),
            (0.0, 10.0, WritingDirection::LeftToRight, false, true),
        ]
    );
}

#[test]
fn whitespace_that_hangs_past_a_tail_indent_keeps_its_carets_at_the_end_of_the_box() {
    let text = utf16("abc   de");
    let mut groups = contents(vec![
        line(
            0..6,
            0.0,
            vec![run(0..3, false, 0.0, 10.0), run(3..6, false, 30.0, 10.0)],
        )
        .hanging_from(3),
        line(6..8, 20.0, vec![run(6..8, false, 0.0, 10.0)]),
    ]);
    groups.lines[0].right = 30.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    for (width, tail_indent, end) in [
        (100.0, -60.0, 40.0),
        (100.0, 35.0, 35.0),
        (f64::INFINITY, 35.0, 35.0),
        (100.0, -90.0, 30.0),
    ] {
        let style = ParagraphStyle {
            width,
            tail_indent,
            ..ParagraphStyle::default()
        };
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);

        assert_eq!(caret_x(&geometry, Position::default()), Some((0.0, 0.0)));
        assert_eq!(
            caret_x(
                &geometry,
                Position {
                    offset: 5,
                    ..Position::default()
                }
            ),
            Some((end, 0.0))
        );
        assert_eq!(caret_x(&geometry, upstream(6)), Some((end, 0.0)));
        let mut rects = Vec::new();
        geometry.selection_rects(1..6, EVERYWHERE, &mut rects);
        assert_eq!(
            parts(&rects),
            vec![(10.0, 50.0, WritingDirection::LeftToRight, true, true)]
        );
    }
}

#[test]
fn a_negative_advance_before_hanging_whitespace_leaves_its_carets_at_the_width() {
    let text = utf16("ab  ");
    let content = TestRun {
        text: 0..2,
        right_to_left: false,
        x: 0.0,
        advance: 12.0,
        glyphs: vec![(0, 0.0), (1, 30.0)],
    };
    let mut groups = contents(vec![
        line(0..4, 0.0, vec![content, run(2..4, false, 12.0, 5.0)]).hanging_from(2),
    ]);
    groups.lines[0].right = 12.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(20.0));

    assert_eq!(caret_x(&geometry, downstream(4)), Some((20.0, 0.0)));
}

#[test]
fn figure_spaces_that_a_line_counts_keep_their_carets_past_the_end_of_the_box() {
    let text = utf16("a\u{2007}\u{2007}b");
    for (glyphs, offset) in [
        (vec![(0, 0.0), (1, 5.0), (2, 3.0)], 1),
        (vec![(0, 0.0), (1, 3.0), (2, 5.0)], 2),
    ] {
        let first = TestRun {
            text: 0..3,
            right_to_left: false,
            x: 0.0,
            advance: 4.0,
            glyphs,
        };
        let mut groups = contents(vec![
            line(0..3, 0.0, vec![first]),
            line(3..4, 20.0, vec![run(3..4, false, 0.0, 5.0)]),
        ]);
        groups.lines[0].right = 4.0;
        let bytes = bytes(vec![groups]);
        let groups = readers(&bytes);
        let style = ParagraphStyle {
            width: 10.0,
            tail_indent: 4.0,
            ..ParagraphStyle::default()
        };
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);

        assert_eq!(caret_x(&geometry, downstream(offset)), Some((5.0, 0.0)));
    }
}

#[test]
fn spaces_whose_advances_cancel_out_still_hang_past_the_end_of_the_box() {
    let text = utf16("a  ");
    let spaces = TestRun {
        text: 1..3,
        right_to_left: false,
        x: 5.0,
        advance: 0.0,
        glyphs: vec![(0, 0.0), (1, 5.0)],
    };
    let mut groups = contents(vec![
        line(0..3, 0.0, vec![run(0..1, false, 0.0, 5.0), spaces]).hanging_from(1),
    ]);
    groups.lines[0].right = 5.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 8.0,
        tail_indent: 7.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);

    assert_eq!(caret_x(&geometry, downstream(2)), Some((7.0, 0.0)));
    let mut rects = Vec::new();
    geometry.selection_rects(1..2, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(5.0, 3.0, WritingDirection::LeftToRight, true, true)]
    );
}

#[test]
fn a_line_feed_after_a_glyph_that_reaches_back_keeps_its_caret_at_the_width() {
    let text = utf16("ab\nc");
    let glyphs = TestRun {
        text: 0..2,
        right_to_left: false,
        x: 0.0,
        advance: 5.0,
        glyphs: vec![(0, 0.0), (1, 10.0)],
    };
    let mut groups = contents(vec![
        line(0..3, 0.0, vec![glyphs]),
        line(3..4, 20.0, vec![run(3..4, false, 0.0, 5.0)]),
    ]);
    groups.lines[0].right = 5.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    for (tail_indent, caret) in [(0.0, 8.0), (7.0, 7.0)] {
        let style = ParagraphStyle {
            width: 8.0,
            tail_indent,
            ..ParagraphStyle::default()
        };
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);

        assert_eq!(caret_x(&geometry, downstream(2)), Some((caret, 0.0)));
    }
}

#[test]
fn a_zero_width_space_without_a_glyph_after_right_to_left_text_hangs() {
    let text = utf16("a\u{5D1}\u{200B}");
    let mut groups = contents(vec![line(
        0..3,
        0.0,
        vec![run(0..1, false, 0.0, 5.0), run(1..2, true, 9.0, 3.0)],
    )]);
    groups.lines[0].right = 5.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(8.0));

    assert_eq!(caret_x(&geometry, upstream(3)), Some((8.0, 0.0)));
}

#[test]
fn a_tab_that_ends_a_line_keeps_its_caret_in_the_box_and_its_selection_in_the_width() {
    let text = utf16("ab\t\ncd");
    for (stop, selected) in [(40.0, 40.0), (60.0, 50.0)] {
        let glyphs = TestRun {
            text: 0..3,
            right_to_left: false,
            x: 0.0,
            advance: stop,
            glyphs: vec![(0, 0.0), (1, 5.0), (2, 10.0)],
        };
        let mut groups = contents(vec![
            line(0..4, 0.0, vec![glyphs]),
            line(4..6, 20.0, vec![run(4..6, false, 0.0, 10.0)]),
        ]);
        groups.lines[0].right = 35.0;
        let bytes = bytes(vec![groups]);
        let groups = readers(&bytes);
        let style = ParagraphStyle {
            width: 50.0,
            tail_indent: -15.0,
            ..ParagraphStyle::default()
        };
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);

        assert_eq!(caret_x(&geometry, downstream(3)), Some((35.0, 0.0)));
        let mut rects = Vec::new();
        geometry.selection_rects(0..3, EVERYWHERE, &mut rects);
        assert_eq!(
            parts(&rects),
            vec![(0.0, selected, WritingDirection::LeftToRight, true, true)]
        );
        geometry.selection_rects(3..4, EVERYWHERE, &mut rects);
        assert_eq!(
            parts(&rects),
            vec![(35.0, 15.0, WritingDirection::LeftToRight, true, true)]
        );
    }
}

#[test]
fn a_line_feed_after_whitespace_past_the_box_is_selected_from_its_caret() {
    let text = utf16("ab\t \ncd");
    let tab = TestRun {
        text: 0..3,
        right_to_left: false,
        x: 0.0,
        advance: 55.0,
        glyphs: vec![(0, 0.0), (1, 5.0), (2, 10.0)],
    };
    let mut groups = contents(vec![
        line(0..5, 0.0, vec![tab, run(3..4, false, 55.0, 5.0)]).hanging_from(3),
        line(5..7, 20.0, vec![run(5..7, false, 0.0, 5.0)]),
    ]);
    groups.lines[0].right = 35.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 50.0,
        tail_indent: -15.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    let mut rects = Vec::new();
    geometry.selection_rects(3..5, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(35.0, 15.0, WritingDirection::LeftToRight, true, true)]
    );
}

#[test]
fn a_line_feed_after_a_negative_advance_is_selected_from_the_text_before_it() {
    let text = utf16("ab\ncd");
    for tail_indent in [0.0, -7.0] {
        let glyphs = TestRun {
            text: 0..2,
            right_to_left: false,
            x: 0.0,
            advance: 2.0,
            glyphs: vec![(0, 0.0), (1, 5.0)],
        };
        let bytes = bytes(vec![contents(vec![
            line(0..3, 0.0, vec![glyphs]),
            line(3..5, 20.0, vec![run(3..5, false, 0.0, 5.0)]),
        ])]);
        let groups = readers(&bytes);
        let style = ParagraphStyle {
            width: 10.0,
            tail_indent,
            ..ParagraphStyle::default()
        };
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
        let mut rects = Vec::new();
        geometry.selection_rects(1..3, EVERYWHERE, &mut rects);
        assert_eq!(
            parts(&rects),
            vec![
                (2.0, 3.0, WritingDirection::LeftToRight, true, false),
                (5.0, 5.0, WritingDirection::LeftToRight, false, true),
            ]
        );
        geometry.selection_rects(2..3, EVERYWHERE, &mut rects);
        assert_eq!(
            parts(&rects),
            vec![(5.0, 5.0, WritingDirection::LeftToRight, true, true)]
        );
    }
}

#[test]
fn a_line_feed_after_a_negative_advance_leaves_text_that_reaches_past_it_unselected() {
    let text = utf16("ab \nc");
    let glyphs = TestRun {
        text: 0..2,
        right_to_left: false,
        x: 0.0,
        advance: 3.0,
        glyphs: vec![(0, 0.0), (1, 15.0)],
    };
    let space = TestRun {
        text: 2..4,
        right_to_left: false,
        x: 3.0,
        advance: 5.0,
        glyphs: vec![(0, 0.0)],
    };
    let mut groups = contents(vec![
        line(0..4, 0.0, vec![glyphs, space]).hanging_from(2),
        line(4..5, 20.0, vec![run(4..5, false, 0.0, 5.0)]),
    ]);
    groups.lines[0].right = 3.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 50.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    let mut rects = Vec::new();
    geometry.selection_rects(3..4, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (8.0, 0.0, WritingDirection::LeftToRight, true, true),
            (15.0, 35.0, WritingDirection::LeftToRight, false, false),
        ]
    );
}

#[test]
fn a_selection_that_goes_on_covers_no_tab_that_it_leaves_out() {
    let text = utf16("a\t\u{A0} bbbb");
    let content = TestRun {
        text: 0..3,
        right_to_left: false,
        x: 0.0,
        advance: 8.0,
        glyphs: vec![(0, 0.0), (1, 5.0), (2, 15.0)],
    };
    let mut groups = contents(vec![
        line(0..4, 0.0, vec![content, run(3..4, false, 8.0, 5.0)]).hanging_from(3),
        line(4..8, 20.0, vec![run(4..8, false, 0.0, 5.0)]),
    ]);
    groups.lines[0].right = 8.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(19.0));
    let mut rects = Vec::new();
    geometry.selection_rects(3..5, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (8.0, 5.0, WritingDirection::LeftToRight, true, false),
            (15.0, 4.0, WritingDirection::LeftToRight, false, false),
            (0.0, 5.0, WritingDirection::LeftToRight, false, true),
        ]
    );
}

#[test]
fn a_line_feed_after_text_past_the_width_is_selected_no_further_than_the_width() {
    let text = utf16("ab  \nc");
    let content = TestRun {
        text: 0..2,
        right_to_left: false,
        x: 0.0,
        advance: 2.0,
        glyphs: vec![(0, 0.0), (1, 5.0)],
    };
    let whitespace = TestRun {
        text: 2..5,
        right_to_left: false,
        x: 2.0,
        advance: 10.0,
        glyphs: vec![(0, 0.0), (1, 5.0), (2, 10.0)],
    };
    let mut groups = contents(vec![
        line(0..5, 0.0, vec![content, whitespace]).hanging_from(2),
        line(5..6, 20.0, vec![run(5..6, false, 0.0, 5.0)]),
    ]);
    groups.lines[0].right = 2.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(4.0));
    let mut rects = Vec::new();
    geometry.selection_rects(2..5, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(2.0, 2.0, WritingDirection::LeftToRight, true, true)]
    );
}

#[test]
fn a_selection_that_goes_on_runs_on_past_text_that_reordering_puts_after_the_last_character() {
    let text = utf16("a\u{5D0}\u{5D1}123");
    let groups = contents(vec![
        line(
            0..4,
            0.0,
            vec![
                run(0..1, false, 0.0, 5.0),
                run(3..4, false, 5.0, 5.0),
                run(1..3, true, 10.0, 5.0),
            ],
        ),
        line(4..6, 20.0, vec![run(4..6, false, 0.0, 5.0)]),
    ]);
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(21.0));
    let mut rects = Vec::new();
    geometry.selection_rects(0..6, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (0.0, 5.0, WritingDirection::LeftToRight, true, false),
            (5.0, 5.0, WritingDirection::LeftToRight, false, false),
            (10.0, 10.0, WritingDirection::RightToLeft, false, false),
            (20.0, 1.0, WritingDirection::LeftToRight, false, false),
            (0.0, 10.0, WritingDirection::LeftToRight, false, true),
        ]
    );
}

#[test]
fn the_frame_of_a_line_feed_after_whitespace_past_the_box_starts_where_its_glyphs_lie() {
    let text = utf16("ab   \ncd");
    let mut groups = contents(vec![
        line(
            0..6,
            0.0,
            vec![run(0..2, false, 0.0, 10.0), run(2..5, false, 20.0, 10.0)],
        )
        .hanging_from(2),
        line(6..8, 20.0, vec![run(6..8, false, 0.0, 10.0)]),
    ]);
    groups.lines[0].right = 20.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 50.0,
        tail_indent: -15.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    let mut rects = Vec::new();
    geometry.line_rects(4..6, EVERYWHERE, &mut rects);
    let spans: Vec<(f32, f32)> = rects.iter().map(|rect| (rect.x, rect.width)).collect();
    assert_eq!(spans, [(40.0, 10.0)]);
}

#[test]
fn a_tab_at_the_end_of_a_right_to_left_lines_content_keeps_its_edges() {
    let text = utf16("\u{5D0}\t");
    let mut test_line = line(0..2, 0.0, vec![run(0..2, true, -6.0, 6.0)]);
    test_line.direction = WritingDirection::RightToLeft;
    let mut groups = contents(vec![test_line]);
    groups.lines[0].left = 0.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(30.0));
    let mut rects = Vec::new();
    geometry.selection_rects(1..2, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(-6.0, 6.0, WritingDirection::RightToLeft, true, true)]
    );
    assert_eq!(caret_x(&geometry, downstream(2)), Some((-6.0, 0.0)));
}

#[test]
fn whitespace_that_right_to_left_text_follows_before_a_trailing_tab_keeps_its_carets() {
    let text = utf16("a\u{5D0} \t");
    let reordered = TestRun {
        text: 1..3,
        right_to_left: true,
        x: 5.0,
        advance: 7.0,
        glyphs: vec![(1, 0.0), (0, 2.0)],
    };
    let mut groups = contents(vec![line(
        0..4,
        0.0,
        vec![
            run(0..1, false, 0.0, 5.0),
            reordered,
            run(3..4, false, 12.0, 3.0),
        ],
    )]);
    groups.lines[0].right = 5.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 15.0,
        tail_indent: -10.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    assert_eq!(caret_x(&geometry, upstream(2)), Some((7.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(2)), Some((7.0, 0.0)));
}

#[test]
fn whitespace_that_reordering_puts_before_a_digit_keeps_its_carets_before_a_trailing_tab() {
    let text = utf16("a\u{200F}1  \u{200F}\t\na");
    let spaces = TestRun {
        text: 3..6,
        right_to_left: true,
        x: 5.0,
        advance: 1.0,
        glyphs: vec![(2, 0.0), (1, 0.0), (0, 5.0)],
    };
    let mark = TestRun {
        text: 1..2,
        right_to_left: true,
        x: 11.0,
        advance: 0.0,
        glyphs: vec![(0, 0.0)],
    };
    let mut groups = contents(vec![
        line(
            0..8,
            0.0,
            vec![
                run(0..1, false, 0.0, 5.0),
                spaces,
                run(2..3, false, 6.0, 5.0),
                mark,
                run(6..7, false, 11.0, 4.0),
            ],
        ),
        line(8..9, 20.0, vec![run(8..9, false, 0.0, 5.0)]),
    ]);
    groups.runs[2].bidi_level = 2;
    groups.lines[0].right = 7.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 20.0,
        tail_indent: -13.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    assert_eq!(caret_x(&geometry, upstream(4)), Some((10.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(4)), Some((10.0, 0.0)));
}

#[test]
fn whitespace_inside_a_left_to_right_isolate_before_a_trailing_tab_is_held_at_the_box() {
    let text = utf16("a\u{2066}b\u{A0}\t\u{2069}\na");
    let mut groups = contents(vec![
        line(
            0..7,
            0.0,
            vec![
                run(0..1, false, 0.0, 6.0),
                run(1..2, false, 6.0, 0.0),
                run(2..4, false, 6.0, 6.0),
                run(4..5, false, 18.0, 22.0),
                run(5..6, false, 40.0, 0.0),
            ],
        ),
        line(7..8, 20.0, vec![run(7..8, false, 0.0, 6.0)]),
    ]);
    groups.runs[2].bidi_level = 2;
    groups.lines[0].right = 15.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 50.0,
        tail_indent: -35.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    assert_eq!(caret_x(&geometry, upstream(4)), Some((15.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(4)), Some((15.0, 0.0)));
}

#[test]
fn a_tab_before_a_drawn_hyphen_keeps_its_carets() {
    let text = utf16("a\t \u{AD}b");
    for hyphen in [14.0, 20.0] {
        let hyphenated = TestRun {
            text: 0..4,
            right_to_left: false,
            x: 0.0,
            advance: 20.0,
            glyphs: vec![(0, 0.0), (1, 6.0), (2, 28.0), (3, hyphen)],
        };
        let mut groups = contents(vec![
            line(0..4, 0.0, vec![hyphenated]),
            line(4..5, 20.0, vec![run(4..5, false, 0.0, 6.0)]),
        ]);
        groups.lines[0].right = 20.0;
        let bytes = bytes(vec![groups]);
        let groups = readers(&bytes);
        let style = ParagraphStyle {
            width: 40.0,
            tail_indent: -25.0,
            ..ParagraphStyle::default()
        };
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
        assert_eq!(
            caret_x(&geometry, upstream(2)),
            Some((28.0, 0.0)),
            "{hyphen}"
        );
        assert_eq!(
            caret_x(&geometry, downstream(2)),
            Some((28.0, 0.0)),
            "{hyphen}"
        );
    }
}

#[test]
fn whitespace_after_the_content_is_held_when_a_later_mark_moves_before_the_content() {
    let text = utf16("a\u{202D}b \u{202C}\u{200F}\t\nc");
    let embedded = TestRun {
        text: 1..5,
        right_to_left: false,
        x: 6.0,
        advance: 12.0,
        glyphs: vec![(0, 0.0), (1, 0.0), (2, 6.0), (3, 12.0)],
    };
    let mut groups = contents(vec![
        line(
            0..8,
            0.0,
            vec![
                run(0..1, false, 0.0, 6.0),
                run(5..6, true, 6.0, 0.0),
                embedded,
                run(6..7, false, 18.0, 22.0),
            ],
        ),
        line(8..9, 20.0, vec![run(8..9, false, 0.0, 6.0)]),
    ]);
    groups.runs[2].bidi_level = 2;
    groups.lines[0].right = 15.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 60.0,
        tail_indent: -45.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    assert_eq!(caret_x(&geometry, upstream(4)), Some((15.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(4)), Some((15.0, 0.0)));
    let mut rects = Vec::new();
    geometry.selection_rects(7..8, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(15.0, 45.0, WritingDirection::LeftToRight, true, true)]
    );
}

#[test]
fn a_formula_without_width_before_a_trailing_tab_keeps_its_carets_at_the_box() {
    let text = utf16("a\u{2066}x\u{2069}\t\nb");
    for glyphs in [0, 1] {
        let mut runs = vec![run(0..1, false, 0.0, 35.0)];
        if glyphs == 1 {
            runs.push(run(1..4, false, 35.0, 0.0));
        }
        runs.push(run(4..5, false, 35.0, 5.0));
        let mut first = line(0..6, 0.0, runs);
        first.inline_boxes.push(InlineBox {
            object_text_start: 1,
            object_text_length: 3,
            text_start: 1,
            text_length: 3,
            left: 35.0,
            right: 35.0,
            height: 12.0,
            first_run: 1,
            run_count: glyphs,
            ..InlineBox::default()
        });
        let mut groups = contents(vec![
            first,
            line(6..7, 20.0, vec![run(6..7, false, 0.0, 6.0)]),
        ]);
        groups.lines[0].right = 35.0;
        let bytes = bytes(vec![groups]);
        let groups = readers(&bytes);
        let style = ParagraphStyle {
            width: 50.0,
            tail_indent: -15.0,
            ..ParagraphStyle::default()
        };
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
        assert_eq!(
            caret_x(&geometry, upstream(5)),
            Some((35.0, 0.0)),
            "{glyphs}"
        );
        assert_eq!(
            caret_x(&geometry, downstream(5)),
            Some((35.0, 0.0)),
            "{glyphs}"
        );
        let mut rects = Vec::new();
        geometry.selection_rects(5..6, EVERYWHERE, &mut rects);
        assert_eq!(
            parts(&rects),
            vec![(35.0, 15.0, WritingDirection::LeftToRight, true, true)],
            "{glyphs}"
        );
    }
}

#[test]
fn only_a_character_that_ends_a_paragraph_is_selected_from_its_caret() {
    let left_to_right = WritingDirection::LeftToRight;
    for (separator, expected) in [
        ("\n", vec![(35.0, 15.0, left_to_right, true, true)]),
        ("\u{2028}", vec![(40.0, 10.0, left_to_right, true, true)]),
    ] {
        let text = utf16(&format!("ab   {separator}cd"));
        let mut groups = contents(vec![
            line(
                0..6,
                0.0,
                vec![run(0..2, false, 0.0, 10.0), run(2..5, false, 20.0, 10.0)],
            )
            .hanging_from(2),
            line(6..8, 20.0, vec![run(6..8, false, 0.0, 10.0)]),
        ]);
        groups.lines[0].right = 20.0;
        let bytes = bytes(vec![groups]);
        let groups = readers(&bytes);
        let style = ParagraphStyle {
            width: 50.0,
            tail_indent: -15.0,
            ..ParagraphStyle::default()
        };
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
        let mut rects = Vec::new();
        geometry.selection_rects(4..6, EVERYWHERE, &mut rects);
        assert_eq!(parts(&rects), expected, "{separator:?}");
    }
}

#[test]
fn a_selection_that_goes_on_to_the_next_line_covers_the_end_whitespace_from_its_caret() {
    let left_to_right = WritingDirection::LeftToRight;
    let style = ParagraphStyle {
        width: 50.0,
        tail_indent: -15.0,
        ..ParagraphStyle::default()
    };
    for separator in ["", "\u{2028}"] {
        let text = utf16(&format!("ab   {separator}cd"));
        let end = 5 + u32::try_from(separator.encode_utf16().count()).unwrap_or(0);
        let mut groups = contents(vec![
            line(
                0..end,
                0.0,
                vec![run(0..2, false, 0.0, 10.0), run(2..5, false, 20.0, 10.0)],
            )
            .hanging_from(2),
            line(
                end..end + 2,
                20.0,
                vec![run(end..end + 2, false, 0.0, 10.0)],
            ),
        ]);
        groups.lines[0].right = 20.0;
        let bytes = bytes(vec![groups]);
        let groups = readers(&bytes);
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
        let mut rects = Vec::new();
        geometry.selection_rects(4..end + 1, EVERYWHERE, &mut rects);
        assert_eq!(
            parts(&rects),
            vec![
                (35.0, 15.0, left_to_right, true, false),
                (0.0, 10.0, left_to_right, false, true),
            ],
            "{separator:?}"
        );
    }
    let text = utf16("\t cd");
    let tab = TestRun {
        text: 0..1,
        right_to_left: false,
        x: 0.0,
        advance: 50.0,
        glyphs: vec![(0, 0.0)],
    };
    let mut groups = contents(vec![
        line(0..2, 0.0, vec![tab, run(1..2, false, 50.0, 6.0)]).hanging_from(1),
        line(2..4, 20.0, vec![run(2..4, false, 0.0, 6.0)]),
    ]);
    groups.lines[0].right = 35.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    let mut rects = Vec::new();
    geometry.selection_rects(1..3, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (35.0, 15.0, left_to_right, true, false),
            (0.0, 6.0, left_to_right, false, true),
        ]
    );
}

#[test]
fn text_in_the_other_direction_at_a_line_end_keeps_its_edges_when_the_selection_goes_on() {
    let text = utf16("a\u{5D0}b");
    let bytes = bytes(vec![contents(vec![
        line(
            0..2,
            0.0,
            vec![run(0..1, false, 0.0, 5.0), run(1..2, true, 5.0, 0.0)],
        ),
        line(2..3, 20.0, vec![run(2..3, false, 0.0, 5.0)]),
    ])]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 35.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    let mut rects = Vec::new();
    geometry.selection_rects(1..3, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (5.0, 0.0, WritingDirection::RightToLeft, true, false),
            (5.0, 30.0, WritingDirection::LeftToRight, false, false),
            (0.0, 5.0, WritingDirection::LeftToRight, false, true),
        ]
    );
}

#[test]
fn a_line_feed_selected_with_whitespace_that_reaches_back_runs_on_from_its_caret() {
    let text = utf16("a  \nb");
    let mut groups = contents(vec![
        line(
            0..4,
            0.0,
            vec![
                run(0..1, false, 0.0, 4.0),
                run(1..2, false, 6.0, 2.0),
                run(2..3, false, 1.0, 5.0),
            ],
        )
        .hanging_from(1),
        line(4..5, 20.0, vec![run(4..5, false, 0.0, 5.0)]),
    ]);
    groups.lines[0].right = 4.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 10.0,
        tail_indent: -4.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    let mut rects = Vec::new();
    geometry.selection_rects(3..4, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(6.0, 4.0, WritingDirection::LeftToRight, true, true)]
    );
    geometry.selection_rects(2..4, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(1.0, 9.0, WritingDirection::LeftToRight, true, true)]
    );
}

#[test]
fn a_line_feed_after_a_mark_between_tabs_keeps_the_rectangles_in_order() {
    let text = utf16("a\t\u{200F}\t\ncd");
    let first = TestRun {
        text: 0..2,
        right_to_left: false,
        x: 0.0,
        advance: 40.0,
        glyphs: vec![(0, 0.0), (1, 5.0)],
    };
    let mark = TestRun {
        text: 2..3,
        right_to_left: true,
        x: 40.0,
        advance: 0.0,
        glyphs: vec![(0, 0.0)],
    };
    let second = TestRun {
        text: 3..4,
        right_to_left: false,
        x: 40.0,
        advance: 8.0,
        glyphs: vec![(0, 0.0)],
    };
    let mut groups = contents(vec![
        line(0..5, 0.0, vec![first, mark, second]),
        line(5..7, 20.0, vec![run(5..7, false, 0.0, 5.0)]),
    ]);
    groups.lines[0].right = 35.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 50.0,
        tail_indent: -15.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    let mut rects = Vec::new();
    geometry.selection_rects(0..5, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (0.0, 35.0, WritingDirection::LeftToRight, true, false),
            (35.0, 15.0, WritingDirection::LeftToRight, false, true),
            (35.0, 0.0, WritingDirection::RightToLeft, false, false),
        ]
    );
}

#[test]
fn a_line_feed_under_a_head_indent_past_the_width_keeps_its_caret_at_the_width() {
    let text = utf16(" \ncd");
    let space = TestRun {
        text: 0..2,
        right_to_left: false,
        x: 50.0,
        advance: 5.0,
        glyphs: vec![(0, 0.0)],
    };
    let mut groups = contents(vec![
        line(0..2, 0.0, vec![space]).hanging_from(0),
        line(2..4, 20.0, vec![run(2..4, false, 50.0, 5.0)]),
    ]);
    groups.lines[0].left = 50.0;
    groups.lines[0].right = 50.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 50.0,
        first_line_head_indent: 60.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);
    assert_eq!(caret_x(&geometry, upstream(1)), Some((50.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(1)), Some((50.0, 0.0)));
}

#[test]
fn a_figure_space_that_hangs_past_the_width_keeps_its_caret_at_the_width() {
    let text = utf16("ab\u{2007}");
    for (right, hangs_from, caret) in [(20.0, Some(2), 25.0), (30.0, None, 30.0)] {
        let mut first = line(
            0..3,
            0.0,
            vec![run(0..2, false, 0.0, 10.0), run(2..3, false, 20.0, 10.0)],
        );
        first.hangs_from = hangs_from;
        let mut groups = contents(vec![first]);
        groups.lines[0].right = right;
        let bytes = bytes(vec![groups]);
        let groups = readers(&bytes);
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(25.0));

        assert_eq!(caret_x(&geometry, upstream(3)), Some((caret, 0.0)));
    }
}

#[test]
fn a_range_whose_ends_lie_inside_one_grapheme_cluster_is_empty() {
    let text = utf16("e\u{301}x");
    let bytes = bytes(vec![contents(vec![line(
        0..3,
        0.0,
        vec![run(0..3, false, 0.0, 10.0)],
    )])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    geometry.selection_rects(0..1, EVERYWHERE, &mut rects);
    assert_eq!(rects, Vec::new());
    let mut line_rects = Vec::new();
    geometry.line_rects(0..1, EVERYWHERE, &mut line_rects);
    assert_eq!(line_rects, Vec::new());
}

#[test]
fn a_selection_starts_at_the_grapheme_cluster_that_holds_its_first_offset() {
    for text in [
        "ab\r\n",
        "let e\u{301}\u{301} = 1\u{FE0F}\u{20E3} + 2",
        "a \u{301}b \u{200D}c",
        "one 👩\u{200D}👩\u{200D}👧 two 🇩🇪🇫🇷🇪 three",
        "क्षि and कि 한국어 中文 x",
        "\u{600}12 \u{FFFC}\u{301} end",
    ] {
        let units = utf16(text);
        let length = u32::try_from(units.len()).unwrap_or(u32::MAX);
        let mut starts = vec![0];
        starts.extend(
            grapheme_cluster_ends(text)
                .filter_map(|end| u32::try_from(utf16(&text[..end]).len()).ok()),
        );
        let bytes = bytes(vec![contents(vec![line(
            0..length,
            0.0,
            vec![run(0..length, false, 0.0, 10.0)],
        )])]);
        let groups = readers(&bytes);
        let geometry =
            Geometry::from_display_list(groups.as_slice(), &units, &ParagraphStyle::default());

        let mut edges = Vec::new();
        geometry.grapheme_edges(0, 0, &mut edges);
        let found: Vec<u32> = edges.iter().map(|edge| edge.text.start).collect();
        assert_eq!(found, starts[..starts.len() - 1], "{text:?}");
        let mut rects = Vec::new();
        for offset in 0..length {
            let cluster = starts.partition_point(|&start| start <= offset) - 1;
            geometry.selection_rects(offset..length, EVERYWHERE, &mut rects);
            assert_eq!(
                rects.first().map(|part| part.rect.x),
                edges.get(cluster).map(|edge| edge.start),
                "{offset} in {text:?}"
            );
        }
    }
}

#[test]
fn a_hidden_character_in_a_glyph_cluster_takes_no_width() {
    let text = utf16("a\u{200B}b");
    let glyphs = TestRun {
        text: 0..3,
        right_to_left: false,
        x: 0.0,
        advance: 20.0,
        glyphs: vec![(0, 0.0), (2, 10.0)],
    };
    let bytes = bytes(vec![contents(vec![line(0..3, 0.0, vec![glyphs])])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, downstream(1)), Some((10.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(2)), Some((10.0, 0.0)));
}

#[test]
fn a_glyph_with_a_negative_advance_keeps_the_edges_it_has() {
    let text = utf16("a bc");
    let glyphs = TestRun {
        text: 0..4,
        right_to_left: false,
        x: 0.0,
        advance: 3.0,
        glyphs: vec![(0, 0.0), (1, 5.0), (2, 6.0), (3, 2.0)],
    };
    let bytes = bytes(vec![contents(vec![line(0..4, 0.0, vec![glyphs])])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, downstream(2)), Some((6.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(3)), Some((2.0, 0.0)));
    assert_eq!(caret_x(&geometry, upstream(4)), Some((3.0, 0.0)));
    let mut rects = Vec::new();
    geometry.selection_rects(2..3, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(2.0, 4.0, WritingDirection::LeftToRight, true, true)]
    );
    geometry.selection_rects(2..4, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (2.0, 4.0, WritingDirection::LeftToRight, true, false),
            (2.0, 1.0, WritingDirection::LeftToRight, false, true),
        ]
    );
    let narrow = Geometry::from_display_list(groups.as_slice(), &text, &at_width(5.0));
    assert_eq!(caret_x(&narrow, upstream(2)), Some((6.0, 0.0)));
}

#[test]
fn the_indent_before_text_that_a_negative_advance_reverses_takes_its_own_rectangle() {
    let text = utf16("x\nabxx");
    let reversed = TestRun {
        text: 2..6,
        right_to_left: false,
        x: 12.0,
        advance: 14.0,
        glyphs: vec![(0, 0.0), (1, -4.0), (2, 2.0), (3, 8.0)],
    };
    let bytes = bytes(vec![contents(vec![
        line(0..2, 0.0, vec![run(0..1, false, 0.0, 10.0)]),
        line(2..6, 20.0, vec![reversed]),
    ])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    geometry.selection_rects(0..3, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (0.0, 100.0, WritingDirection::LeftToRight, true, false),
            (0.0, 8.0, WritingDirection::LeftToRight, false, false),
            (8.0, 4.0, WritingDirection::LeftToRight, false, true),
        ]
    );
}

#[test]
fn a_run_boundary_keeps_a_cluster_edge_that_a_negative_advance_moves_left() {
    let text = utf16("ae\u{301}");
    let accented = TestRun {
        text: 1..3,
        right_to_left: false,
        x: 5.0,
        advance: 3.0,
        glyphs: vec![(0, 0.0), (0, -2.0)],
    };
    let runs = vec![run(0..1, false, 0.0, 5.0), accented];
    let bytes = bytes(vec![contents(vec![line(0..3, 0.0, runs)])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, downstream(1)), Some((3.0, 0.0)));
}

#[test]
fn a_grapheme_whose_end_edge_comes_before_its_start_edge_gets_a_rectangle_of_its_own() {
    let text = utf16("abc");
    let glyphs = TestRun {
        text: 0..3,
        right_to_left: false,
        x: 0.0,
        advance: 6.0,
        glyphs: vec![(0, 0.0), (1, 5.0), (2, 3.0)],
    };
    let bytes = bytes(vec![contents(vec![line(0..3, 0.0, vec![glyphs])])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    let mut rects = Vec::new();
    geometry.selection_rects(0..2, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (0.0, 5.0, WritingDirection::LeftToRight, true, false),
            (3.0, 2.0, WritingDirection::LeftToRight, false, true),
        ]
    );
    geometry.selection_rects(1..3, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (3.0, 2.0, WritingDirection::LeftToRight, true, false),
            (3.0, 3.0, WritingDirection::LeftToRight, false, true),
        ]
    );
}

#[test]
fn the_space_between_line_groups_belongs_to_the_line_above_it() {
    let text = utf16("abcd");
    let bytes = bytes(vec![
        contents(vec![line(0..2, 0.0, vec![run(0..2, false, 0.0, 10.0)])]),
        contents(vec![line(2..4, 40.0, vec![run(2..4, false, 0.0, 10.0)])]),
    ]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    let visible = Rect {
        x: 0.0,
        y: 25.0,
        width: 100.0,
        height: 10.0,
    };
    geometry.line_rects(0..4, visible, &mut rects);

    assert_eq!(
        rects,
        vec![Rect {
            x: 0.0,
            y: 0.0,
            width: 20.0,
            height: 40.0
        }]
    );
}

/// Line groups that also give the pen positions of their glyphs.
struct WithPenPositions<'a> {
    groups: &'a [LineGroup<'a>],
    pen_positions: Vec<Vec<f32>>,
}

impl LineGroups for WithPenPositions<'_> {
    fn count(&self) -> usize {
        self.groups.len()
    }

    fn extent(&self, index: usize) -> Option<rork_markdown_layout::geometry::LineGroupExtent> {
        self.groups.extent(index)
    }

    fn group(&self, index: usize) -> Option<LineGroup<'_>> {
        self.groups.get(index).copied()
    }

    fn pen_positions(&self, index: usize) -> &[f32] {
        self.pen_positions.get(index).map_or(&[], Vec::as_slice)
    }
}

#[test]
fn a_mark_whose_offset_reaches_past_its_base_moves_no_edge() {
    let text = utf16("\u{5DC}\u{5B9}\u{5D5}");
    let glyphs = TestRun {
        text: 0..3,
        right_to_left: true,
        x: 0.0,
        advance: 20.0,
        glyphs: vec![(2, 0.0), (0, -2.0), (0, 10.0)],
    };
    let mut hebrew = line(0..3, 0.0, vec![glyphs]);
    hebrew.direction = WritingDirection::RightToLeft;
    let bytes = bytes(vec![contents(vec![hebrew])]);
    let readers = readers(&bytes);
    let groups = WithPenPositions {
        groups: &readers,
        pen_positions: vec![vec![0.0, 10.0, 10.0]],
    };
    let geometry = Geometry::from_display_list(&groups, &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, downstream(2)), Some((10.0, 0.0)));
    let mut rects = Vec::new();
    geometry.selection_rects(2..3, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(0.0, 10.0, WritingDirection::RightToLeft, true, true)]
    );
}

#[test]
fn a_glyph_that_an_offset_moves_back_keeps_the_width_its_pen_gives_it() {
    let text = utf16("\u{6587}\u{3002}\u{300C}\u{672C}");
    let glyphs = TestRun {
        text: 0..4,
        right_to_left: false,
        x: 0.0,
        advance: 51.0,
        glyphs: vec![(0, 0.0), (1, 17.0), (2, 17.0), (3, 34.0)],
    };
    let bytes = bytes(vec![contents(vec![line(0..4, 0.0, vec![glyphs])])]);
    let readers = readers(&bytes);
    let groups = WithPenPositions {
        groups: &readers,
        pen_positions: vec![vec![0.0, 17.0, 25.5, 34.0]],
    };
    let geometry = Geometry::from_display_list(&groups, &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, downstream(2)), Some((25.5, 0.0)));
    let mut rects = Vec::new();
    geometry.selection_rects(1..2, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(17.0, 8.5, WritingDirection::LeftToRight, true, true)]
    );
}

#[test]
fn a_right_to_left_cluster_of_several_advancing_glyphs_keeps_its_whole_advance() {
    let text = utf16("\u{1F600}\u{200D}\u{1F431}\u{1F601}");
    let glyphs = TestRun {
        text: 0..7,
        right_to_left: true,
        x: 0.0,
        advance: 51.0,
        glyphs: vec![(5, 0.0), (0, 17.0), (0, 34.0)],
    };
    let mut emoji = line(0..7, 0.0, vec![glyphs]);
    emoji.direction = WritingDirection::RightToLeft;
    let bytes = bytes(vec![contents(vec![emoji])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, downstream(5)), Some((17.0, 0.0)));
    let mut rects = Vec::new();
    geometry.selection_rects(0..5, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(17.0, 34.0, WritingDirection::RightToLeft, true, true)]
    );
}

#[test]
fn a_mark_with_a_negative_advance_leaves_its_cluster_edge_at_the_base_letter() {
    let text = utf16("\u{5E9}\u{5B8}\u{5DC}");
    let glyphs = TestRun {
        text: 0..3,
        right_to_left: true,
        x: 0.0,
        advance: 20.0,
        glyphs: vec![(2, 0.0), (0, 10.0), (0, 8.0)],
    };
    let mut word = line(0..3, 0.0, vec![glyphs]);
    word.direction = WritingDirection::RightToLeft;
    let bytes = bytes(vec![contents(vec![word])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(caret_x(&geometry, downstream(2)), Some((8.0, 0.0)));
    let mut rects = Vec::new();
    geometry.selection_rects(2..3, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![(0.0, 8.0, WritingDirection::RightToLeft, true, true)]
    );
}

/// Line groups that count how often a query reads one and looks up where one lies.
struct Counting<'a> {
    groups: &'a [LineGroup<'a>],
    reads: std::cell::Cell<usize>,
    lookups: std::cell::Cell<usize>,
}

impl LineGroups for Counting<'_> {
    fn count(&self) -> usize {
        self.groups.len()
    }

    fn extent(&self, index: usize) -> Option<rork_markdown_layout::geometry::LineGroupExtent> {
        self.lookups.set(self.lookups.get() + 1);
        self.groups.extent(index)
    }

    fn group(&self, index: usize) -> Option<LineGroup<'_>> {
        self.reads.set(self.reads.get() + 1);
        self.groups.get(index).copied()
    }
}

/// Returns how many line groups a selection of a whole line reads when the line continues across
/// `count` line groups.
fn reads_to_select_a_line_across(count: u32) -> usize {
    let groups: Vec<LineGroupContents> = (0..count)
        .map(|index| {
            let start = index * 2;
            let x = f32::from(u16::try_from(index).unwrap_or(0)) * 20.0;
            let mut group = contents(vec![line(
                start..start + 2,
                0.0,
                vec![run(start..start + 2, false, x, 10.0)],
            )]);
            group.continues_from_previous = index > 0;
            group.continues_into_next = index + 1 < count;
            group
        })
        .collect();
    let text = utf16(&"ab".repeat(count as usize));
    let bytes = bytes(groups);
    let readers = readers(&bytes);
    let counting = Counting {
        groups: &readers,
        reads: std::cell::Cell::new(0),
        lookups: std::cell::Cell::new(0),
    };
    let geometry = Geometry::from_display_list(&counting, &text, &ParagraphStyle::default());
    let mut rects = Vec::new();
    geometry.selection_rects(0..count * 2, EVERYWHERE, &mut rects);
    assert_eq!(rects.len(), 1);
    counting.reads.get()
}

#[test]
fn a_selection_reads_each_line_group_of_a_continued_line_a_bounded_number_of_times() {
    let short = reads_to_select_a_line_across(32);
    let long = reads_to_select_a_line_across(64);
    assert!(
        long * 2 <= short * 5,
        "{short} reads for 32 line groups, {long} for 64"
    );
}

#[test]
fn a_line_feed_in_the_cluster_of_a_space_leaves_the_space_its_width() {
    let text = utf16("ab \ncd");
    let glyphs = TestRun {
        text: 0..4,
        right_to_left: false,
        x: 0.0,
        advance: 30.0,
        glyphs: vec![(0, 0.0), (1, 10.0), (2, 20.0)],
    };
    let bytes = bytes(vec![contents(vec![
        line(0..4, 0.0, vec![glyphs]),
        line(4..6, 20.0, vec![run(4..6, false, 0.0, 10.0)]),
    ])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));

    assert_eq!(caret_x(&geometry, downstream(3)), Some((30.0, 0.0)));
}

#[test]
fn a_line_feed_after_right_to_left_text_lies_at_the_line_end() {
    let text = utf16("a\u{5D0}\u{5D1}\nb");
    let mut first = line(
        0..4,
        0.0,
        vec![run(0..1, false, 0.0, 10.0), run(1..3, true, 10.0, 10.0)],
    );
    first.text = 0..4;
    let bytes = bytes(vec![contents(vec![
        first,
        line(4..5, 20.0, vec![run(4..5, false, 0.0, 10.0)]),
    ])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));

    assert_eq!(caret_x(&geometry, upstream(3)), Some((10.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(3)), Some((30.0, 0.0)));
    let mut rects = Vec::new();
    geometry.selection_rects(1..5, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (10.0, 20.0, WritingDirection::RightToLeft, true, false),
            (30.0, 70.0, WritingDirection::LeftToRight, false, false),
            (0.0, 10.0, WritingDirection::LeftToRight, false, true),
        ]
    );
}

#[test]
fn an_invisible_character_that_hangs_with_whitespace_keeps_its_caret_at_the_width() {
    let text = utf16("ab \u{200B}cd");
    let hanging = TestRun {
        text: 2..4,
        right_to_left: false,
        x: 20.0,
        advance: 10.0,
        glyphs: vec![(0, 0.0), (1, 10.0)],
    };
    let mut groups = contents(vec![
        line(0..4, 0.0, vec![run(0..2, false, 0.0, 10.0), hanging]).hanging_from(2),
        line(4..6, 20.0, vec![run(4..6, false, 0.0, 10.0)]),
    ]);
    groups.lines[0].right = 20.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(25.0));

    assert_eq!(caret_x(&geometry, upstream(3)), Some((25.0, 0.0)));
    assert_eq!(caret_x(&geometry, downstream(3)), Some((25.0, 0.0)));
}

#[test]
fn a_formula_that_wraps_has_caret_stops_only_at_its_outer_edges() {
    let text = utf16("a$x+y$b");
    let inline_box = |text: std::ops::Range<u32>, left: f32, first_run: u32| InlineBox {
        object_text_start: 1,
        object_text_length: 5,
        text_start: text.start,
        text_length: text.end - text.start,
        left,
        right: left + 20.0,
        height: 12.0,
        first_run,
        run_count: 1,
        ..InlineBox::default()
    };
    let mut first = line(
        0..3,
        0.0,
        vec![run(0..1, false, 0.0, 10.0), run(1..3, false, 10.0, 10.0)],
    );
    first.inline_boxes.push(inline_box(1..3, 10.0, 1));
    let mut second = line(
        3..7,
        20.0,
        vec![run(3..6, false, 0.0, 10.0), run(6..7, false, 30.0, 10.0)],
    );
    second.inline_boxes.push(inline_box(3..6, 0.0, 2));
    second.inline_boxes[0].right = 30.0;
    let bytes = bytes(vec![contents(vec![first, second])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));

    assert_eq!(caret_x(&geometry, downstream(3)), Some((10.0, 0.0)));
    assert_eq!(
        geometry.closest_position(Point { x: 29.0, y: 5.0 }),
        Some(downstream(1))
    );
    assert_eq!(
        geometry.closest_position(Point { x: 1.0, y: 25.0 }),
        Some(downstream(6))
    );
    let mut rects = Vec::new();
    geometry.selection_rects(1..3, EVERYWHERE, &mut rects);
    assert_eq!(
        parts(&rects),
        vec![
            (10.0, 90.0, WritingDirection::LeftToRight, true, false),
            (0.0, 30.0, WritingDirection::LeftToRight, false, true),
        ]
    );
}

#[test]
fn a_line_that_goes_on_with_a_formula_takes_the_box_of_a_later_line() {
    let text = utf16("ax\ny    ");
    let inline_box = |text: std::ops::Range<u32>, left: f32, first_run: u32| InlineBox {
        object_text_start: 1,
        object_text_length: 3,
        text_start: text.start,
        text_length: text.end - text.start,
        left,
        right: left + 10.0,
        height: 12.0,
        first_run,
        run_count: 1,
        ..InlineBox::default()
    };
    let mut first = line(
        0..3,
        0.0,
        vec![run(0..1, false, 0.0, 10.0), run(1..3, false, 10.0, 5.0)],
    );
    first.inline_boxes.push(inline_box(1..3, 10.0, 1));
    let mut second = line(
        3..8,
        20.0,
        vec![run(3..4, false, 18.0, 10.0), run(4..8, false, 28.0, 5.0)],
    )
    .hanging_from(4);
    second.inline_boxes.push(inline_box(3..4, 18.0, 2));
    let mut groups = contents(vec![first, second]);
    groups.lines[1].right = 28.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let style = ParagraphStyle {
        width: 40.0,
        head_indent: 18.0,
        tail_indent: 15.0,
        ..ParagraphStyle::default()
    };
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);

    assert_eq!(caret_x(&geometry, downstream(8)), Some((40.0, 20.0)));
}

#[test]
fn whitespace_after_a_formula_that_scrolls_keeps_its_carets_past_the_formula() {
    let text = utf16("xyz ");
    let mut first = line(
        0..4,
        0.0,
        vec![
            run(0..3, false, 0.0, 40.0 / 3.0),
            run(3..4, false, 40.0, 5.0),
        ],
    )
    .hanging_from(3);
    first.inline_boxes.push(InlineBox {
        object_text_start: 0,
        object_text_length: 3,
        text_start: 0,
        text_length: 3,
        left: 0.0,
        right: 40.0,
        height: 12.0,
        first_run: 0,
        run_count: 1,
        scrolls: true,
        ..InlineBox::default()
    });
    let mut groups = contents(vec![first]);
    groups.lines[0].right = 30.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    for (width, selected) in [(70.0, 5.0), (35.0, 0.0)] {
        let style = ParagraphStyle {
            width,
            tail_indent: 30.0,
            ..ParagraphStyle::default()
        };
        let geometry = Geometry::from_display_list(groups.as_slice(), &text, &style);

        assert_eq!(caret_x(&geometry, downstream(3)), Some((40.0, 0.0)));
        assert_eq!(caret_x(&geometry, downstream(4)), Some((40.0, 0.0)));
        assert_eq!(
            geometry.closest_position(Point { x: 16.0, y: 5.0 }),
            Some(downstream(0))
        );
        let mut rects = Vec::new();
        geometry.selection_rects(3..4, EVERYWHERE, &mut rects);
        assert_eq!(
            parts(&rects),
            vec![(40.0, selected, WritingDirection::LeftToRight, true, true)]
        );
    }
}

#[test]
fn a_point_far_past_a_line_finds_the_caret_nearest_it() {
    let text = utf16("ab");
    let bytes = bytes(vec![contents(vec![line(
        0..2,
        0.0,
        vec![run(0..2, false, 0.0, 10.0)],
    )])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    for x in [1.0e9, f32::INFINITY] {
        assert_eq!(
            geometry.closest_position(Point { x, y: 5.0 }),
            Some(downstream(2))
        );
    }
}

#[test]
fn a_line_whose_band_misses_the_visible_area_gives_no_rectangle_even_with_tall_ink() {
    let text = utf16("abcd");
    let mut groups = contents(vec![
        line(0..2, 0.0, vec![run(0..2, false, 0.0, 10.0)]),
        line(2..4, 20.0, vec![run(2..4, false, 0.0, 10.0)]),
    ]);
    groups.lines[0].ink_bottom = 23.0;
    let bytes = bytes(vec![groups]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    let visible = Rect {
        x: 0.0,
        y: 21.0,
        width: 100.0,
        height: 1.0,
    };
    geometry.line_rects(0..4, visible, &mut rects);

    assert_eq!(
        rects,
        vec![Rect {
            x: 0.0,
            y: 20.0,
            width: 20.0,
            height: 20.0
        }]
    );
}

#[test]
fn selection_rectangles_hold_only_text_that_follows_on_in_the_text() {
    let text = utf16("\u{5D0}a\u{200F}b");
    let mut mixed = line(
        0..4,
        0.0,
        vec![
            run(3..4, false, 85.0, 5.0),
            run(2..3, true, 90.0, 0.0),
            run(1..2, false, 90.0, 5.0),
            run(0..1, true, 95.0, 5.0),
        ],
    );
    mixed.direction = WritingDirection::RightToLeft;
    let bytes = bytes(vec![contents(vec![mixed])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    geometry.selection_rects(0..4, EVERYWHERE, &mut rects);

    assert_eq!(
        parts(&rects),
        vec![
            (85.0, 5.0, WritingDirection::LeftToRight, false, true),
            (90.0, 5.0, WritingDirection::LeftToRight, false, false),
            (90.0, 0.0, WritingDirection::RightToLeft, false, false),
            (95.0, 5.0, WritingDirection::RightToLeft, true, false),
        ]
    );
}

#[test]
fn a_point_over_a_formula_finds_the_nearer_of_its_outer_edges() {
    let text = utf16("a$x+y$");
    let mut formula_line = line(
        0..6,
        0.0,
        vec![run(1..6, false, 0.0, 4.0), run(0..1, false, 20.0, 10.0)],
    );
    formula_line.direction = WritingDirection::RightToLeft;
    formula_line.inline_boxes.push(InlineBox {
        object_text_start: 1,
        object_text_length: 5,
        text_start: 1,
        text_length: 5,
        left: 0.0,
        right: 20.0,
        height: 12.0,
        first_run: 0,
        run_count: 1,
        ..InlineBox::default()
    });
    let bytes = bytes(vec![contents(vec![formula_line])]);
    let groups = readers(&bytes);
    let geometry =
        Geometry::from_display_list(groups.as_slice(), &text, &ParagraphStyle::default());

    assert_eq!(
        geometry.closest_position(Point { x: 15.0, y: 5.0 }),
        Some(downstream(6))
    );
    assert_eq!(
        geometry.closest_position(Point { x: 4.0, y: 5.0 }),
        Some(downstream(1))
    );
}

#[test]
fn a_formula_whose_source_starts_with_a_line_feed_keeps_its_box() {
    let text = utf16("a\nx");
    let mut formula_line = line(
        0..3,
        0.0,
        vec![run(0..1, false, 0.0, 10.0), run(1..3, false, 10.0, 10.0)],
    );
    formula_line.inline_boxes.push(InlineBox {
        object_text_start: 1,
        object_text_length: 2,
        text_start: 1,
        text_length: 2,
        left: 10.0,
        right: 30.0,
        height: 12.0,
        first_run: 1,
        run_count: 1,
        ..InlineBox::default()
    });
    let bytes = bytes(vec![contents(vec![formula_line])]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(100.0));
    let mut rects = Vec::new();
    geometry.selection_rects(1..3, EVERYWHERE, &mut rects);

    assert_eq!(
        parts(&rects),
        vec![(10.0, 20.0, WritingDirection::LeftToRight, true, true)]
    );
}

#[test]
fn a_selection_looks_up_where_few_line_groups_lie() {
    let groups: Vec<LineGroupContents> = (0..256_u32)
        .map(|index| {
            let start = index * 2;
            let top = f32::from(u16::try_from(index).unwrap_or(0)) * 20.0;
            contents(vec![line(
                start..start + 2,
                top,
                vec![run(start..start + 2, false, 0.0, 10.0)],
            )])
        })
        .collect();
    let text = utf16(&"ab".repeat(256));
    let bytes = bytes(groups);
    let readers = readers(&bytes);
    let counting = Counting {
        groups: &readers,
        reads: std::cell::Cell::new(0),
        lookups: std::cell::Cell::new(0),
    };
    let geometry = Geometry::from_display_list(&counting, &text, &at_width(100.0));
    let visible = Rect {
        x: 0.0,
        y: 2_005.0,
        width: 100.0,
        height: 5.0,
    };
    let mut rects = Vec::new();
    geometry.selection_rects(0..512, visible, &mut rects);

    assert_eq!(rects.len(), 3);
    assert!(
        counting.lookups.get() < 100,
        "{} lookups",
        counting.lookups.get()
    );
}

/// Returns the left edges and widths of the rectangles on a line of the text "cd " between two
/// others, for a selection from the line above it to the one below, at a width in points.
///
/// If the line has several runs, the last one holds the space, which the content edges leave out.
fn rectangles_on_a_line_between(middle: TestLine, width: f64) -> Vec<(f32, f32)> {
    let text = utf16("ab cd ef");
    let letters = match middle.runs.as_slice() {
        [run] | [.., run, _] => run.x + run.advance,
        [] => 0.0,
    };
    let attachments = middle
        .inline_boxes
        .iter()
        .map(|attachment| attachment.right);
    let right = attachments.fold(letters, f32::max);
    let mut lines = contents(vec![
        line(0..3, 0.0, vec![run(0..3, false, 0.0, 6.0)]),
        middle,
        line(6..8, 40.0, vec![run(6..8, false, 0.0, 6.0)]),
    ]);
    lines.lines[1].right = right;
    let bytes = bytes(vec![lines]);
    let groups = readers(&bytes);
    let geometry = Geometry::from_display_list(groups.as_slice(), &text, &at_width(width));
    let mut rects = Vec::new();
    geometry.selection_rects(1..7, EVERYWHERE, &mut rects);
    rects[1..rects.len() - 1]
        .iter()
        .map(|rect| (rect.rect.x, rect.rect.width))
        .collect()
}

#[test]
fn a_line_inside_a_selection_has_one_rectangle_unless_its_glyphs_split_it() {
    let rectangles_at_38 = |middle| rectangles_on_a_line_between(middle, 38.0);
    let one_run = |x| line(3..6, 20.0, vec![run(3..6, false, x, 6.0)]);
    assert_eq!(rectangles_at_38(one_run(0.0)), [(0.0, 38.0)]);
    assert_eq!(rectangles_at_38(one_run(10.0)), [(0.0, 38.0)]);
    assert_eq!(rectangles_at_38(one_run(-4.0)), [(-4.0, 42.0)]);
    assert_eq!(rectangles_at_38(one_run(30.0)), [(0.0, 48.0)]);
    let indented = rectangles_on_a_line_between(one_run(64.2), 320.333_34);
    assert_eq!(indented, [(0.0, 320.333_34)]);
    let right_to_left = TestLine {
        direction: WritingDirection::RightToLeft,
        ..one_run(0.0)
    };
    assert_eq!(rectangles_at_38(right_to_left), [(0.0, 18.0), (18.0, 20.0)]);

    let two_runs = |last| line(3..6, 20.0, vec![run(3..5, false, 0.0, 6.0), last]);
    for (last, expected) in [
        (run(5..6, false, 12.0, 6.0), vec![(0.0, 38.0)]),
        (
            run(5..6, true, 12.0, 6.0),
            vec![(0.0, 12.0), (12.0, 6.0), (18.0, 20.0)],
        ),
        (run(5..6, false, 20.0, 6.0), vec![(0.0, 12.0), (20.0, 18.0)]),
        (run(5..6, false, 12.0, -6.0), vec![(0.0, 12.0), (6.0, 32.0)]),
    ] {
        assert_eq!(rectangles_at_38(two_runs(last)), expected);
    }

    let past_the_width = || {
        let letters = run(3..5, false, 26.0, 6.0);
        line(3..6, 20.0, vec![letters, run(5..6, false, 38.0, 6.0)])
    };
    assert_eq!(rectangles_at_38(past_the_width()), [(0.0, 44.0)]);
    assert_eq!(
        rectangles_at_38(past_the_width().hanging_from(5)),
        [(0.0, 38.0)]
    );

    let mut with_attachment = line(3..6, 20.0, vec![run(3..5, false, 0.0, 6.0)]);
    with_attachment.inline_boxes.push(InlineBox {
        object_text_start: 5,
        object_text_length: 1,
        text_start: 5,
        text_length: 1,
        left: 12.0,
        right: 18.0,
        height: 12.0,
        first_run: 2,
        bidi_level: 1,
        is_attachment: true,
        ..InlineBox::default()
    });
    assert_eq!(
        rectangles_at_38(with_attachment),
        [(0.0, 12.0), (12.0, 6.0), (18.0, 20.0)]
    );

    let one_glyph_moved = |glyphs: [f32; 3]| {
        let mut moved = run(3..6, false, 0.0, 6.0);
        moved.glyphs = (0..).zip(glyphs).collect();
        line(3..6, 20.0, vec![moved])
    };
    assert_eq!(
        rectangles_at_38(one_glyph_moved([0.0, 12.0, 6.0])),
        [(0.0, 12.0), (6.0, 6.0), (6.0, 32.0)]
    );
    assert_eq!(
        rectangles_at_38(one_glyph_moved([0.0, 6.0, 24.0])),
        [(0.0, 24.0), (18.0, 20.0)]
    );
    assert_eq!(
        rectangles_at_38(one_glyph_moved([-3.0, 6.0, 12.0])),
        [(-3.0, 41.0)]
    );

    let mut out_of_order = run(3..6, false, 0.0, 6.0);
    out_of_order.glyphs = vec![(1, 0.0), (0, 6.0), (2, 12.0)];
    assert_eq!(
        rectangles_at_38(line(3..6, 20.0, vec![out_of_order])),
        [(0.0, 6.0), (6.0, 6.0), (12.0, 26.0)]
    );
}
