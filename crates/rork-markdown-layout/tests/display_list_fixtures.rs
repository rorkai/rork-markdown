//! Builds the display list cases in `fixtures/display-lists`, checks that the committed files
//! match them, and checks that every committed case reads into its transcript.
//!
//! `make fixtures` runs these tests with `RORK_MARKDOWN_WRITE_FIXTURES` set, which writes the
//! cases instead of comparing them.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use rork_markdown_layout::display_list::{
    FORMULA_PIECE_LENGTH, FormulaPiece, GLYPH_LENGTH, Glyph, HEADER_LENGTH, LINE_LENGTH, Line,
    LineGroup, LineGroupContents, RECTANGLE_LENGTH, RUN_LENGTH, Rectangle, RectangleKind, Run,
    STROKE_LENGTH, Stroke, VERTICAL_OFFSET_LENGTH, WritingDirection,
};

const WRITE_VARIABLE: &str = "RORK_MARKDOWN_WRITE_FIXTURES";

type Outcome<T> = Result<T, Box<dyn Error>>;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/display-lists")
}

struct Case {
    name: &'static str,
    groups: Vec<Vec<u8>>,
}

fn line(
    top: f32,
    height: f32,
    baseline: f32,
    edges: (f32, f32),
    text: (u32, u32),
    runs: (u32, u32),
) -> Line {
    Line {
        top,
        height,
        baseline,
        ink_top: top + 1.0,
        ink_bottom: top + height - 1.0,
        left: edges.0,
        right: edges.1,
        text_start: text.0,
        text_length: text.1 - text.0,
        first_run: runs.0,
        run_count: runs.1 - runs.0,
        first_formula_piece: 0,
        formula_piece_count: 0,
        direction: WritingDirection::LeftToRight,
    }
}

fn run(font: u16, text: (u16, u16), x: f32, advance: f32, glyphs: (u32, u32)) -> Run {
    Run {
        font,
        style: 0,
        bidi_level: 0,
        has_vertical_offsets: false,
        has_color_glyphs: false,
        text_start: u32::from(text.0),
        text_length: text.1 - text.0,
        x,
        advance,
        first_glyph: glyphs.0,
        glyph_count: glyphs.1 - glyphs.0,
        first_vertical_offset: 0,
    }
}

fn rectangle(
    kind: RectangleKind,
    color: u16,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Rectangle {
    Rectangle {
        kind,
        color,
        x,
        y,
        width,
        height,
    }
}

fn math_glyph(id: u16, x: f32) -> Glyph {
    Glyph { id, cluster: 0, x }
}

fn spaced_glyphs(first_id: u16, count: u16, advance: f32) -> Vec<Glyph> {
    (0..count)
        .map(|index| Glyph {
            id: first_id + index,
            cluster: index,
            x: f32::from(index) * advance,
        })
        .collect()
}

fn one_line() -> LineGroupContents {
    LineGroupContents {
        lines: vec![line(
            0.0,
            22.0,
            16.0 + 9.0 / 128.0,
            (0.0, 90.0),
            (0, 12),
            (0, 1),
        )],
        runs: vec![run(0, (0, 12), 0.0, 90.0, (0, 12))],
        glyphs: spaced_glyphs(40, 12, 7.5),
        ..LineGroupContents::default()
    }
}

fn lines_and_styles() -> LineGroupContents {
    let mut glyphs = spaced_glyphs(10, 5, 7.5);
    glyphs.extend(spaced_glyphs(60, 4, 8.25));
    glyphs.extend(spaced_glyphs(20, 7, 7.5));
    glyphs.extend(spaced_glyphs(30, 9, 7.5));
    LineGroupContents {
        lines: vec![
            line(0.0, 22.0, 17.0, (0.0, 123.0), (0, 16), (0, 3)),
            line(22.0, 22.0, 39.0, (0.0, 67.5), (16, 25), (3, 4)),
        ],
        runs: vec![
            run(0, (0, 5), 0.0, 37.5, (0, 5)),
            Run {
                style: 1,
                ..run(1, (5, 9), 37.5, 33.0, (5, 9))
            },
            run(0, (9, 16), 70.5, 52.5, (9, 16)),
            run(0, (16, 25), 0.0, 67.5, (16, 25)),
        ],
        glyphs,
        ..LineGroupContents::default()
    }
}

fn right_to_left() -> LineGroupContents {
    let reversed = |first_id: u16, count: u16, advance: f32| -> Vec<Glyph> {
        (0..count)
            .map(|index| Glyph {
                id: first_id + index,
                cluster: count - 1 - index,
                x: f32::from(index) * advance,
            })
            .collect()
    };
    let mut glyphs = reversed(200, 5, 8.0);
    glyphs.extend(spaced_glyphs(17, 3, 8.0));
    glyphs.extend(reversed(210, 5, 7.25));
    LineGroupContents {
        lines: vec![Line {
            direction: WritingDirection::RightToLeft,
            ..line(0.0, 22.0, 17.0, (199.75, 300.0), (0, 13), (0, 3))
        }],
        runs: vec![
            Run {
                bidi_level: 1,
                ..run(2, (8, 13), 199.75, 40.0, (0, 5))
            },
            Run {
                bidi_level: 2,
                ..run(0, (5, 8), 239.75, 24.0, (5, 8))
            },
            Run {
                bidi_level: 1,
                ..run(2, (0, 5), 263.75, 36.25, (8, 13))
            },
        ],
        glyphs,
        ..LineGroupContents::default()
    }
}

fn marks() -> LineGroupContents {
    let mark = |id: u16, cluster: u16, x: f32| Glyph { id, cluster, x };
    LineGroupContents {
        lines: vec![line(0.0, 22.0, 17.0, (0.0, 32.0), (0, 8), (0, 3))],
        runs: vec![
            Run {
                has_vertical_offsets: true,
                ..run(0, (0, 2), 0.0, 8.0, (0, 2))
            },
            Run {
                style: 1,
                ..run(1, (2, 5), 8.0, 16.0, (2, 5))
            },
            Run {
                has_vertical_offsets: true,
                first_vertical_offset: 2,
                ..run(0, (5, 8), 24.0, 8.0, (5, 8))
            },
        ],
        glyphs: vec![
            mark(72, 0, 0.0),
            mark(301, 0, 1.5),
            mark(3, 0, 0.0),
            mark(69, 1, 4.0),
            mark(3, 2, 12.0),
            mark(68, 0, 0.0),
            mark(305, 0, 1.25),
            mark(3, 2, 8.0),
        ],
        vertical_offsets: vec![0.0, -2.5, 0.0, -2.5, 0.0],
        ..LineGroupContents::default()
    }
}

fn color_glyphs() -> LineGroupContents {
    let mut glyphs = spaced_glyphs(43, 3, 7.5);
    glyphs.push(Glyph {
        id: 1288,
        cluster: 0,
        x: 0.0,
    });
    LineGroupContents {
        lines: vec![line(0.0, 22.0, 17.0, (0.0, 44.5), (0, 7), (0, 2))],
        runs: vec![
            run(0, (0, 3), 0.0, 22.5, (0, 3)),
            Run {
                has_color_glyphs: true,
                ..run(3, (3, 7), 22.5, 22.0, (3, 4))
            },
        ],
        glyphs,
        ..LineGroupContents::default()
    }
}

fn color_and_outline_glyphs() -> LineGroupContents {
    let glyph = |id: u16| Glyph {
        id,
        cluster: 0,
        x: 0.0,
    };
    LineGroupContents {
        lines: vec![line(0.0, 22.0, 17.0, (0.0, 44.0), (0, 6), (0, 2))],
        runs: vec![
            Run {
                has_color_glyphs: true,
                ..run(3, (0, 4), 0.0, 22.0, (0, 1))
            },
            run(3, (4, 6), 22.0, 22.0, (1, 2)),
        ],
        glyphs: vec![glyph(1405), glyph(1260)],
        ..LineGroupContents::default()
    }
}

fn decorations() -> LineGroupContents {
    LineGroupContents {
        rectangles: vec![
            rectangle(RectangleKind::Background, 4, 67.5, 2.0, 31.5, 18.0),
            rectangle(RectangleKind::Underline, 2, 0.0, 18.5, 30.0, 1.0),
            rectangle(RectangleKind::Strikethrough, 1, 37.5, 11.0, 22.5, 1.0),
            rectangle(RectangleKind::Rule, 5, -12.0, 0.0, 3.0, 22.0),
            rectangle(RectangleKind::Other(9), 1, 0.0, 0.0, 1.0, 1.0),
            rectangle(RectangleKind::Rule, 5, 0.0, 40.0, 123.0, 6.0),
        ],
        ..lines_and_styles()
    }
}

fn continued_line() -> Vec<LineGroupContents> {
    let first = LineGroupContents {
        continues_into_next: true,
        lines: vec![line(0.0, 22.0, 17.0, (0.0, 30.0), (0, 4), (0, 1))],
        runs: vec![run(0, (0, 4), 0.0, 30.0, (0, 4))],
        glyphs: spaced_glyphs(80, 4, 7.5),
        ..LineGroupContents::default()
    };
    let second = LineGroupContents {
        continues_from_previous: true,
        lines: vec![line(0.0, 22.0, 17.0, (30.0, 60.0), (4, 8), (0, 1))],
        runs: vec![run(0, (4, 8), 30.0, 30.0, (0, 4))],
        glyphs: spaced_glyphs(84, 4, 7.5),
        ..LineGroupContents::default()
    };
    vec![first, second]
}

fn highest_bidi_level() -> LineGroupContents {
    LineGroupContents {
        lines: vec![line(0.0, 22.0, 17.0, (0.0, 15.0), (0, 2), (0, 1))],
        runs: vec![Run {
            bidi_level: 126,
            ..run(0, (0, 2), 0.0, 15.0, (0, 2))
        }],
        glyphs: spaced_glyphs(40, 2, 7.5),
        ..LineGroupContents::default()
    }
}

fn empty_line() -> LineGroupContents {
    let mut glyphs = spaced_glyphs(90, 5, 7.5);
    glyphs.extend(spaced_glyphs(95, 1, 7.5));
    LineGroupContents {
        lines: vec![
            line(0.0, 20.0, 15.0, (0.0, 37.5), (0, 6), (0, 1)),
            Line {
                ink_top: 20.0,
                ink_bottom: 20.0,
                ..line(20.0, 20.0, 35.0, (0.0, 0.0), (6, 7), (1, 1))
            },
            line(40.0, 20.0, 55.0, (0.0, 7.5), (7, 8), (1, 2)),
        ],
        runs: vec![
            run(0, (0, 5), 0.0, 37.5, (0, 5)),
            run(0, (7, 8), 0.0, 7.5, (5, 6)),
        ],
        glyphs,
        ..LineGroupContents::default()
    }
}

fn task_boxes() -> LineGroupContents {
    let mut glyphs = spaced_glyphs(10, 4, 7.5);
    glyphs.extend(spaced_glyphs(20, 5, 7.5));
    LineGroupContents {
        lines: vec![
            line(0.0, 22.0, 17.0, (0.0, 30.0), (0, 4), (0, 1)),
            line(22.0, 22.0, 39.0, (0.0, 37.5), (4, 9), (1, 2)),
        ],
        runs: vec![
            run(0, (0, 4), 0.0, 30.0, (0, 4)),
            run(0, (4, 9), 0.0, 37.5, (4, 9)),
        ],
        glyphs,
        rectangles: vec![
            rectangle(RectangleKind::UncheckedTaskBox, 0, -22.0, 5.0, 14.0, 14.0),
            rectangle(RectangleKind::CheckedTaskBox, 0, -22.0, 27.0, 14.0, 14.0),
        ],
        ..LineGroupContents::default()
    }
}

/// The paragraph that `Let $\frac12+\cancel{x}$ be` renders, with U+2066 and U+2069 in place of
/// the dollar signs, whose formula breaks after the `+`.
///
/// The formula's numerator and denominator are runs that overlap, its fraction bar is a rule and
/// the line through its `x` is a stroke. The paragraph's source starts at offset 120 in the
/// reply, so the formula's `$` lies at 124.
fn formula_pieces() -> LineGroupContents {
    let mut glyphs = spaced_glyphs(40, 4, 7.5);
    glyphs.extend([
        math_glyph(20, 0.0),
        math_glyph(21, 0.0),
        math_glyph(22, 0.0),
        math_glyph(23, 0.0),
    ]);
    glyphs.extend(spaced_glyphs(50, 3, 7.5));
    let piece = |text: (u32, u32), edges: (f32, f32), height: f32, depth: f32| FormulaPiece {
        formula_id: 124,
        formula_text_start: 4,
        formula_text_length: 20,
        text_start: text.0,
        text_length: text.1 - text.0,
        left: edges.0,
        right: edges.1,
        height,
        depth,
        ..FormulaPiece::default()
    };
    LineGroupContents {
        lines: vec![
            Line {
                formula_piece_count: 1,
                ..line(0.0, 30.0, 20.0, (0.0, 49.0), (0, 13), (0, 4))
            },
            Line {
                first_formula_piece: 1,
                formula_piece_count: 1,
                ..line(30.0, 26.0, 48.0, (0.0, 32.5), (13, 27), (4, 6))
            },
        ],
        runs: vec![
            run(0, (0, 4), 0.0, 30.0, (0, 4)),
            Run {
                has_vertical_offsets: true,
                ..run(4, (10, 11), 32.0, 6.0, (4, 5))
            },
            Run {
                has_vertical_offsets: true,
                first_vertical_offset: 1,
                ..run(4, (11, 12), 32.0, 6.0, (5, 6))
            },
            run(4, (12, 13), 40.0, 9.0, (6, 7)),
            run(4, (21, 22), 1.5, 7.0, (7, 8)),
            run(0, (24, 27), 10.0, 22.5, (8, 11)),
        ],
        glyphs,
        vertical_offsets: vec![-6.0, 5.0],
        rectangles: vec![rectangle(RectangleKind::Rule, 0, 31.5, 16.5, 7.0, 0.5)],
        strokes: vec![Stroke {
            color: 0,
            start_x: 1.5,
            start_y: 51.5,
            end_x: 8.5,
            end_y: 41.0,
            thickness: 0.75,
        }],
        formula_pieces: vec![
            FormulaPiece {
                first_run: 1,
                run_count: 3,
                rectangle_count: 1,
                ..piece((4, 13), (30.0, 49.0), 12.0, 8.0)
            },
            FormulaPiece {
                first_run: 4,
                run_count: 1,
                first_rectangle: 1,
                stroke_count: 1,
                ..piece((13, 24), (0.0, 10.0), 9.0, 4.0)
            },
        ],
        ..LineGroupContents::default()
    }
}

/// The paragraph that `$\boxed{\quad}$` renders, whose one piece draws only the four rules of
/// its frame.
fn formula_without_glyphs() -> LineGroupContents {
    LineGroupContents {
        lines: vec![Line {
            ink_top: 3.0,
            ink_bottom: 19.0,
            formula_piece_count: 1,
            ..line(0.0, 22.0, 16.0, (0.0, 20.0), (0, 15), (0, 0))
        }],
        rectangles: vec![
            rectangle(RectangleKind::Rule, 0, 1.0, 3.0, 18.0, 0.5),
            rectangle(RectangleKind::Rule, 0, 1.0, 18.5, 18.0, 0.5),
            rectangle(RectangleKind::Rule, 0, 1.0, 3.0, 0.5, 16.0),
            rectangle(RectangleKind::Rule, 0, 18.5, 3.0, 0.5, 16.0),
        ],
        formula_pieces: vec![FormulaPiece {
            formula_id: 0,
            formula_text_length: 15,
            text_length: 15,
            right: 20.0,
            height: 13.0,
            depth: 3.0,
            rectangle_count: 4,
            ..FormulaPiece::default()
        }],
        ..LineGroupContents::default()
    }
}

/// A display formula 420 points wide on a line 300 points wide, which scrolls sideways.
fn scrolling_formula() -> LineGroupContents {
    LineGroupContents {
        lines: vec![Line {
            formula_piece_count: 1,
            ..line(0.0, 30.0, 20.0, (0.0, 300.0), (0, 56), (0, 1))
        }],
        runs: vec![run(4, (0, 56), 0.0, 420.0, (0, 56))],
        glyphs: spaced_glyphs(100, 56, 7.5),
        formula_pieces: vec![FormulaPiece {
            formula_id: 31,
            formula_text_length: 56,
            text_length: 56,
            right: 420.0,
            height: 12.0,
            depth: 6.0,
            run_count: 1,
            scrolls: true,
            ..FormulaPiece::default()
        }],
        ..LineGroupContents::default()
    }
}

/// A piece whose line continues into the next line group, so each group repeats its entry with the
/// runs that lie in that group.
fn continued_formula() -> Vec<LineGroupContents> {
    let piece = FormulaPiece {
        formula_id: 8,
        formula_text_length: 9,
        text_length: 9,
        right: 60.0,
        height: 10.0,
        depth: 4.0,
        run_count: 1,
        ..FormulaPiece::default()
    };
    let line = Line {
        formula_piece_count: 1,
        ..line(0.0, 22.0, 17.0, (0.0, 60.0), (0, 9), (0, 1))
    };
    let first = LineGroupContents {
        continues_into_next: true,
        lines: vec![line],
        runs: vec![run(4, (1, 5), 0.0, 30.0, (0, 4))],
        glyphs: spaced_glyphs(80, 4, 7.5),
        formula_pieces: vec![piece],
        ..LineGroupContents::default()
    };
    let second = LineGroupContents {
        continues_from_previous: true,
        continues_into_next: false,
        runs: vec![run(4, (5, 8), 30.0, 22.5, (0, 3))],
        glyphs: spaced_glyphs(84, 3, 7.5),
        ..first.clone()
    };
    vec![first, second]
}

fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn line_at(index: usize) -> usize {
    HEADER_LENGTH + index * LINE_LENGTH
}

fn run_at(contents: &LineGroupContents, index: usize) -> usize {
    line_at(contents.lines.len()) + index * RUN_LENGTH
}

/// A piece whose depth lies below the negative of its height, on a baseline so far down that
/// both edges of its box round to the same float.
fn inverted_box() -> Outcome<Vec<u8>> {
    let top = 16_777_216.0;
    let contents = LineGroupContents {
        lines: vec![Line {
            formula_piece_count: 1,
            ..line(top, 32.0, top + 16.0, (0.0, 20.0), (0, 3), (0, 0))
        }],
        formula_pieces: vec![FormulaPiece {
            formula_text_length: 3,
            text_length: 3,
            right: 20.0,
            height: 3.0,
            depth: 1.0,
            ..FormulaPiece::default()
        }],
        ..LineGroupContents::default()
    };
    let mut group = contents.to_bytes()?;
    put_u32(
        &mut group,
        formula_piece_at(&contents, 0) + 32,
        (-5.0_f32).to_bits(),
    );
    Ok(group)
}

fn formula_piece_at(contents: &LineGroupContents, index: usize) -> usize {
    run_at(contents, contents.runs.len())
        + contents.glyphs.len() * GLYPH_LENGTH
        + contents.vertical_offsets.len() * VERTICAL_OFFSET_LENGTH
        + contents.rectangles.len() * RECTANGLE_LENGTH
        + contents.strokes.len() * STROKE_LENGTH
        + index * FORMULA_PIECE_LENGTH
}

fn newer_minor_version() -> Outcome<Vec<u8>> {
    let mut group = one_line().to_bytes()?;
    group.splice(HEADER_LENGTH..HEADER_LENGTH, [0xAB; 4]);
    group[6] = 1;
    put_u32(&mut group, 8, 60);
    let length = u32::try_from(group.len())?;
    put_u32(&mut group, 12, length);
    group[44] |= 1 << 5;
    group[60 + 53] = 7;
    Ok(group)
}

fn rejections() -> Outcome<Vec<Vec<u8>>> {
    let styles = lines_and_styles();
    let valid = styles.to_bytes()?;
    let changed = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut group = valid.clone();
        change(&mut group);
        group
    };
    let marks = marks();
    let mut wrong_offset = marks.to_bytes()?;
    put_u32(&mut wrong_offset, run_at(&marks, 2) + 28, 1);
    let mut too_many_lines = LineGroupContents {
        lines: vec![line(0.0, 20.0, 15.0, (0.0, 0.0), (0, 0), (0, 0))],
        ..LineGroupContents::default()
    }
    .to_bytes()?;
    too_many_lines.extend(vec![0; 32 * LINE_LENGTH]);
    put_u32(&mut too_many_lines, 16, 33);
    let length = u32::try_from(too_many_lines.len())?;
    put_u32(&mut too_many_lines, 12, length);
    let longer = u32::try_from(valid.len() + 4)?;
    let glyphs_at = run_at(&styles, styles.runs.len());
    let formula = formula_pieces();
    let formula_valid = formula.to_bytes()?;
    let formula_changed = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut group = formula_valid.clone();
        change(&mut group);
        group
    };
    let first_piece_at = formula_piece_at(&formula, 0);
    let second_piece_at = formula_piece_at(&formula, 1);
    let stroke_at = first_piece_at - STROKE_LENGTH;
    Ok(vec![
        valid[..40].to_vec(),
        changed(&|group| group[0] = b'X'),
        changed(&|group| group[4] = 2),
        changed(&|group| put_u32(group, 8, 52)),
        changed(&|group| put_u32(group, 12, longer)),
        too_many_lines,
        changed(&|group| put_u32(group, line_at(0) + 8, f32::NAN.to_bits())),
        changed(&|group| put_u32(group, line_at(0) + 36, 1)),
        formula_changed(&|group| put_u32(group, line_at(0) + 48, 2)),
        changed(&|group| put_u32(group, line_at(1) + 28, 0)),
        changed(&|group| put_u32(group, run_at(&styles, 0) + 24, 0)),
        wrong_offset,
        changed(&|group| group[run_at(&styles, 1) + 4] = 127),
        changed(&|group| group[glyphs_at + 2] = 5),
        formula_changed(&|group| put_u32(group, second_piece_at + 36, 3)),
        formula_changed(&|group| put_u32(group, first_piece_at + 44, 1)),
        formula_changed(&|group| put_u32(group, first_piece_at + 12, 3)),
        changed(&|group| put_u32(group, 52, 30.0_f32.to_bits())),
        formula_changed(&|group| put_u32(group, first_piece_at + 28, 30.0_f32.to_bits())),
        formula_changed(&|group| put_u32(group, stroke_at + 16, 70.0_f32.to_bits())),
        inverted_box()?,
    ])
}

fn valid_cases() -> Vec<(&'static str, Vec<LineGroupContents>)> {
    vec![
        ("one-line", vec![one_line()]),
        ("lines-and-styles", vec![lines_and_styles()]),
        ("right-to-left", vec![right_to_left()]),
        ("vertical-offsets", vec![marks()]),
        ("color-glyphs", vec![color_glyphs()]),
        ("color-and-outline-glyphs", vec![color_and_outline_glyphs()]),
        ("decorations", vec![decorations()]),
        ("task-boxes", vec![task_boxes()]),
        ("formula-pieces", vec![formula_pieces()]),
        ("formula-without-glyphs", vec![formula_without_glyphs()]),
        ("scrolling-formula", vec![scrolling_formula()]),
        ("continued-formula", continued_formula()),
        ("continued-line", continued_line()),
        ("empty-line", vec![empty_line()]),
        ("highest-bidi-level", vec![highest_bidi_level()]),
    ]
}

fn cases() -> Outcome<Vec<Case>> {
    let mut cases = Vec::new();
    for (name, contents) in valid_cases() {
        let groups = contents
            .iter()
            .map(LineGroupContents::to_bytes)
            .collect::<Result<_, _>>()?;
        cases.push(Case { name, groups });
    }
    cases.push(Case {
        name: "newer-minor-version",
        groups: vec![newer_minor_version()?],
    });
    cases.push(Case {
        name: "rejected",
        groups: rejections()?,
    });
    Ok(cases)
}

fn kind_name(kind: RectangleKind) -> String {
    match kind {
        RectangleKind::Background => "background".to_owned(),
        RectangleKind::Underline => "underline".to_owned(),
        RectangleKind::Strikethrough => "strikethrough".to_owned(),
        RectangleKind::Rule => "rule".to_owned(),
        RectangleKind::UncheckedTaskBox => "unchecked-task-box".to_owned(),
        RectangleKind::CheckedTaskBox => "checked-task-box".to_owned(),
        RectangleKind::Other(byte) => format!("unknown-{byte}"),
    }
}

fn describe(transcript: &mut String, group: &LineGroup<'_>) {
    let _ = write!(
        transcript,
        "group version=1.{} lines={} runs={} glyphs={} offsets={} rectangles={} strokes={} pieces={} top={} bottom={}",
        group.minor_version(),
        group.line_count(),
        group.run_count(),
        group.glyph_count(),
        group.vertical_offset_count(),
        group.rectangle_count(),
        group.stroke_count(),
        group.formula_piece_count(),
        group.top(),
        group.bottom(),
    );
    if group.continues_from_previous() {
        transcript.push_str(" continues-from-previous");
    }
    if group.continues_into_next() {
        transcript.push_str(" continues-into-next");
    }
    transcript.push('\n');
    for line in group.lines() {
        let direction = match line.direction {
            WritingDirection::LeftToRight => "ltr",
            WritingDirection::RightToLeft => "rtl",
        };
        let _ = writeln!(
            transcript,
            "line top={} height={} baseline={} ink={}..{} edges={}..{} text={}..{} direction={direction}",
            line.top,
            line.height,
            line.baseline,
            line.ink_top,
            line.ink_bottom,
            line.left,
            line.right,
            line.text_start,
            u64::from(line.text_start) + u64::from(line.text_length),
        );
        for run in group.runs_of(&line) {
            describe_run(transcript, group, &run);
        }
        for piece in group.formula_pieces_of(&line) {
            describe_piece(transcript, &piece);
        }
    }
    for rectangle in group.rectangles() {
        let _ = writeln!(
            transcript,
            "rectangle {} color={} x={} y={} width={} height={}",
            kind_name(rectangle.kind),
            rectangle.color,
            rectangle.x,
            rectangle.y,
            rectangle.width,
            rectangle.height,
        );
    }
    for stroke in group.strokes() {
        let _ = writeln!(
            transcript,
            "stroke color={} start={},{} end={},{} thickness={}",
            stroke.color,
            stroke.start_x,
            stroke.start_y,
            stroke.end_x,
            stroke.end_y,
            stroke.thickness,
        );
    }
}

fn describe_run(transcript: &mut String, group: &LineGroup<'_>, run: &Run) {
    let _ = write!(
        transcript,
        "  run font={} style={} level={} text={}..{} x={} advance={}",
        run.font,
        run.style,
        run.bidi_level,
        run.text_start,
        u64::from(run.text_start) + u64::from(run.text_length),
        run.x,
        run.advance,
    );
    if run.has_color_glyphs {
        transcript.push_str(" color");
    }
    transcript.push('\n');
    let mut offsets = group.vertical_offsets_of(run);
    for glyph in group.glyphs_of(run) {
        let _ = write!(
            transcript,
            "    glyph {} cluster={} x={}",
            glyph.id, glyph.cluster, glyph.x
        );
        if let Some(offset) = offsets.next() {
            let _ = write!(transcript, " y={offset}");
        }
        transcript.push('\n');
    }
}

fn describe_piece(transcript: &mut String, piece: &FormulaPiece) {
    let _ = write!(
        transcript,
        "  piece formula={} formula-text={}..{} text={}..{} edges={}..{} height={} depth={} runs={}..{} rectangles={}..{} strokes={}..{}",
        piece.formula_id,
        piece.formula_text_start,
        u64::from(piece.formula_text_start) + u64::from(piece.formula_text_length),
        piece.text_start,
        u64::from(piece.text_start) + u64::from(piece.text_length),
        piece.left,
        piece.right,
        piece.height,
        piece.depth,
        piece.first_run,
        u64::from(piece.first_run) + u64::from(piece.run_count),
        piece.first_rectangle,
        u64::from(piece.first_rectangle) + u64::from(piece.rectangle_count),
        piece.first_stroke,
        u64::from(piece.first_stroke) + u64::from(piece.stroke_count),
    );
    if piece.scrolls {
        transcript.push_str(" scrolls");
    }
    transcript.push('\n');
}

fn transcript(groups: &[(String, Vec<u8>)]) -> String {
    let mut transcript = String::new();
    for (name, bytes) in groups {
        let _ = writeln!(transcript, "> {name}");
        match LineGroup::new(bytes) {
            Ok(group) => describe(&mut transcript, &group),
            Err(error) => {
                let _ = writeln!(transcript, "rejected {}", error.name());
            }
        }
    }
    transcript
}

fn named(groups: &[Vec<u8>]) -> Vec<(String, Vec<u8>)> {
    groups
        .iter()
        .enumerate()
        .map(|(index, bytes)| (format!("{}.bin", index + 1), bytes.clone()))
        .collect()
}

fn generated_files() -> Outcome<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    for case in cases()? {
        let groups = named(&case.groups);
        files.insert(
            format!("{}/expected.txt", case.name),
            transcript(&groups).into_bytes(),
        );
        for (name, bytes) in groups {
            files.insert(format!("{}/{name}", case.name), bytes);
        }
    }
    Ok(files)
}

fn committed_files(root: &Path) -> Outcome<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    for case in fs::read_dir(root)? {
        let case = case?.path();
        if is_hidden(&case) {
            continue;
        }
        for file in fs::read_dir(case)? {
            let file = file?.path();
            if is_hidden(&file) {
                continue;
            }
            let relative = file.strip_prefix(root)?;
            files.insert(
                relative.to_string_lossy().replace('\\', "/"),
                fs::read(&file)?,
            );
        }
    }
    Ok(files)
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

fn write_files(root: &Path, files: &BTreeMap<String, Vec<u8>>) -> Outcome<()> {
    if root.exists() {
        fs::remove_dir_all(root)?;
    }
    for (path, bytes) in files {
        let path = root.join(path);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&path, bytes)?;
    }
    Ok(())
}

#[test]
fn the_committed_fixtures_match_the_cases() {
    let root = folder();
    let generated = generated_files().expect("every case builds its line groups");
    if std::env::var_os(WRITE_VARIABLE).is_some() {
        write_files(&root, &generated).expect("fixtures/display-lists can be written");
        return;
    }
    let committed = committed_files(&root).expect("fixtures/display-lists is readable");
    assert_eq!(
        committed.keys().collect::<Vec<_>>(),
        generated.keys().collect::<Vec<_>>(),
        "fixtures/display-lists holds other files than the cases. Run make fixtures."
    );
    for (path, bytes) in &generated {
        assert!(
            committed.get(path) == Some(bytes),
            "{path} differs from its case. Run make fixtures."
        );
    }
}

#[test]
fn every_valid_case_reads_back_as_it_was_written() {
    for (name, groups) in valid_cases() {
        for contents in groups {
            let bytes = contents
                .to_bytes()
                .expect("the case's line group can be written");
            let read = LineGroup::new(&bytes).expect("a written line group reads back");
            assert_eq!(read.to_contents(), contents, "{name}");
        }
    }
}

#[test]
fn the_writer_gives_every_task_box_the_color_role_zero() {
    let mut contents = task_boxes();
    contents.rectangles[0].color = 21;
    contents.rectangles[1].color = 47;
    contents.rectangles.push(rectangle(
        RectangleKind::Other(6),
        9,
        -22.0,
        27.0,
        14.0,
        14.0,
    ));
    let bytes = contents.to_bytes().expect("the task boxes can be written");
    let group = LineGroup::new(&bytes).expect("a written line group reads back");
    let colors: Vec<u16> = group
        .rectangles()
        .map(|rectangle| rectangle.color)
        .collect();
    assert_eq!(colors, [0, 0, 0]);
}

#[test]
fn every_rejected_line_group_fails_the_check_it_was_built_for() {
    let names: Vec<String> = rejections()
        .expect("every rejected line group can be built")
        .iter()
        .map(|bytes| match LineGroup::new(bytes) {
            Ok(_) => "accepted".to_owned(),
            Err(error) => error.name().to_owned(),
        })
        .collect();
    assert_eq!(
        names,
        [
            "short",
            "magic",
            "version",
            "header-length",
            "length",
            "limit",
            "float",
            "line-runs",
            "line-pieces",
            "line-text",
            "run-glyphs",
            "run-offsets",
            "run-text",
            "cluster",
            "piece-runs",
            "piece-decorations",
            "piece-text",
            "bounds",
            "bounds",
            "bounds",
            "bounds",
        ]
    );
}
