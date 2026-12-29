//! Builds the display list cases in `fixtures/display-lists`, checks that the committed files
//! match them, and checks that every committed case reads into its transcript.
//!
//! `make fixtures` runs these tests with `RORK_MARKDOWN_WRITE_FIXTURES` set, which writes the
//! cases instead of comparing them.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use rork_markdown_layout::display_list::{
    GLYPH_LENGTH, Glyph, HEADER_LENGTH, INLINE_BOX_LENGTH, InlineBox, LINE_LENGTH, Line, LineGroup,
    LineGroupContents, RECTANGLE_LENGTH, RUN_LENGTH, Rectangle, RectangleKind, Run, STROKE_LENGTH,
    Stroke, VERTICAL_OFFSET_LENGTH, WritingDirection,
};
use rork_markdown_layout::font::{Font, TableData};
use rork_markdown_layout::math::{self, FormulaLayout, GlyphFont, MathGlyph, MathRule};
use rork_markdown_layout::shape::FontInstance;
use rork_markdown_layout::typesetter::{
    DisplayFormula, InlineAttachment, InlineFormula, InlineObject, ParagraphStyle, StyleRun,
    Typesetter,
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
        clear_ink_top: top + 1.0,
        clear_ink_bottom: top + height - 1.0,
        left: edges.0,
        right: edges.1,
        text_start: text.0,
        text_length: text.1 - text.0,
        first_run: runs.0,
        run_count: runs.1 - runs.0,
        first_inline_box: 0,
        inline_box_count: 0,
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
        hangs: false,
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
                clear_ink_top: 20.0,
                clear_ink_bottom: 20.0,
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

fn ink_past_lines() -> LineGroupContents {
    let tall_line = |index: u16, clear_ink: (f32, f32)| {
        let top = f32::from(index) * 20.0;
        let start = u32::from(index) * 3;
        Line {
            ink_top: top - 0.25,
            ink_bottom: top + 20.25,
            clear_ink_top: top + clear_ink.0,
            clear_ink_bottom: top + clear_ink.1,
            ..line(
                top,
                20.0,
                top + 15.0,
                (0.0, 18.0),
                (start, start + 3),
                (u32::from(index), u32::from(index) + 1),
            )
        }
    };
    LineGroupContents {
        lines: vec![
            tall_line(0, (0.0, 20.0)),
            tall_line(1, (-0.25, 20.25)),
            tall_line(2, (4.0, 16.5)),
        ],
        runs: (0..3_u16)
            .map(|index| {
                let start = index * 3;
                run(
                    0,
                    (start, start + 2),
                    0.0,
                    18.0,
                    (u32::from(start) / 3 * 2, u32::from(start) / 3 * 2 + 2),
                )
            })
            .collect(),
        glyphs: [70, 73, 76]
            .into_iter()
            .flat_map(|first| spaced_glyphs(first, 2, 9.0))
            .collect(),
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
/// document, so the formula's `$` lies at 124.
fn formula_inline_boxes() -> LineGroupContents {
    let mut glyphs = spaced_glyphs(40, 4, 7.5);
    glyphs.extend([
        math_glyph(20, 0.0),
        math_glyph(21, 0.0),
        math_glyph(22, 0.0),
        math_glyph(23, 0.0),
    ]);
    glyphs.extend(spaced_glyphs(50, 3, 7.5));
    let inline_box = |text: (u32, u32), edges: (f32, f32), height: f32, depth: f32| InlineBox {
        object_id: 124,
        object_text_start: 4,
        object_text_length: 20,
        text_start: text.0,
        text_length: text.1 - text.0,
        left: edges.0,
        right: edges.1,
        height,
        depth,
        ..InlineBox::default()
    };
    LineGroupContents {
        lines: vec![
            Line {
                inline_box_count: 1,
                ..line(0.0, 30.0, 20.0, (0.0, 49.0), (0, 13), (0, 4))
            },
            Line {
                first_inline_box: 1,
                inline_box_count: 1,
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
        inline_boxes: vec![
            InlineBox {
                first_run: 1,
                run_count: 3,
                rectangle_count: 1,
                ..inline_box((4, 13), (30.0, 49.0), 12.0, 8.0)
            },
            InlineBox {
                first_run: 4,
                run_count: 1,
                first_rectangle: 1,
                stroke_count: 1,
                ..inline_box((13, 24), (0.0, 10.0), 9.0, 4.0)
            },
        ],
        ..LineGroupContents::default()
    }
}

/// The paragraph that `$\boxed{\quad}$` renders, whose one inline box draws only the four rules of
/// its frame.
fn formula_without_glyphs() -> LineGroupContents {
    LineGroupContents {
        lines: vec![Line {
            ink_top: 3.0,
            ink_bottom: 19.0,
            clear_ink_top: 3.0,
            clear_ink_bottom: 19.0,
            inline_box_count: 1,
            ..line(0.0, 22.0, 16.0, (0.0, 20.0), (0, 15), (0, 0))
        }],
        rectangles: vec![
            rectangle(RectangleKind::Rule, 0, 1.0, 3.0, 18.0, 0.5),
            rectangle(RectangleKind::Rule, 0, 1.0, 18.5, 18.0, 0.5),
            rectangle(RectangleKind::Rule, 0, 1.0, 3.0, 0.5, 16.0),
            rectangle(RectangleKind::Rule, 0, 18.5, 3.0, 0.5, 16.0),
        ],
        inline_boxes: vec![InlineBox {
            object_id: 0,
            object_text_length: 15,
            text_length: 15,
            right: 20.0,
            height: 13.0,
            depth: 3.0,
            rectangle_count: 4,
            ..InlineBox::default()
        }],
        ..LineGroupContents::default()
    }
}

/// A display formula 420 points wide on a line 300 points wide, which scrolls sideways.
fn scrolling_formula() -> LineGroupContents {
    LineGroupContents {
        lines: vec![Line {
            inline_box_count: 1,
            ..line(0.0, 30.0, 20.0, (0.0, 300.0), (0, 56), (0, 1))
        }],
        runs: vec![run(4, (0, 56), 0.0, 420.0, (0, 56))],
        glyphs: spaced_glyphs(100, 56, 7.5),
        inline_boxes: vec![InlineBox {
            object_id: 31,
            object_text_length: 56,
            text_length: 56,
            right: 420.0,
            height: 12.0,
            depth: 6.0,
            run_count: 1,
            scrolls: true,
            ..InlineBox::default()
        }],
        ..LineGroupContents::default()
    }
}

/// An inline box whose line continues into the next line group, so each group repeats its entry
/// with the runs that lie in that group.
fn continued_formula() -> Vec<LineGroupContents> {
    let inline_box = InlineBox {
        object_id: 8,
        object_text_length: 9,
        text_length: 9,
        right: 60.0,
        height: 10.0,
        depth: 4.0,
        run_count: 1,
        ..InlineBox::default()
    };
    let line = Line {
        inline_box_count: 1,
        ..line(0.0, 22.0, 17.0, (0.0, 60.0), (0, 9), (0, 1))
    };
    let first = LineGroupContents {
        continues_into_next: true,
        lines: vec![line],
        runs: vec![run(4, (1, 5), 0.0, 30.0, (0, 4))],
        glyphs: spaced_glyphs(80, 4, 7.5),
        inline_boxes: vec![inline_box],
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

/// Returns an instance at `point_size` of a font with only a character map, which maps no
/// character, so every glyph is the missing glyph and advances half an em.
fn half_em_font(point_size: f32) -> Outcome<FontInstance> {
    let cmap = TableData::from_owner(vec![0_u8, 0, 0, 0]);
    let font = Font::from_tables(move |tag| (&tag == b"cmap").then(|| cmap.clone()))?;
    Ok(FontInstance::with_point_size(font, point_size))
}

/// A glyph of a formula that advances half an em at 10 points, or at 7 points in a script.
fn symbol(id: u16, x: f32, y: f32, script: bool) -> MathGlyph {
    let point_size = if script { 7.0 } else { 10.0 };
    MathGlyph {
        id,
        font: GlyphFont::Math,
        point_size,
        x,
        y,
        advance: point_size / 2.0,
        error: false,
        source: 0..0,
    }
}

fn piece(
    source_start: usize,
    (glyphs, rules): (Range<usize>, Range<usize>),
    (left, right): (f32, f32),
    (height, depth): (f32, f32),
) -> math::FormulaPiece {
    math::FormulaPiece {
        source_start,
        glyphs,
        rules,
        left,
        right,
        height,
        depth,
    }
}

/// The layout of `x+y=z` in glyphs half an em wide at 10 points, which can break after `+` and
/// after `=`, with TeX's medium space around `+` and its thick space around `=`.
fn relation() -> FormulaLayout {
    FormulaLayout {
        width: 35.0,
        height: 7.0,
        depth: 2.0,
        glyphs: vec![
            symbol(20, 0.0, 0.0, false),
            symbol(21, 7.0, 0.0, false),
            symbol(22, 14.0, 0.0, false),
            symbol(23, 22.0, 0.0, false),
            symbol(24, 30.0, 0.0, false),
        ],
        rules: Vec::new(),
        pieces: vec![
            piece(0, (0..2, 0..0), (0.0, 12.0), (7.0, 2.0)),
            piece(2, (2..4, 0..0), (14.0, 27.0), (7.0, 2.0)),
            piece(4, (4..5, 0..0), (30.0, 35.0), (7.0, 2.0)),
        ],
        rows: Vec::new(),
        has_lower_row: false,
    }
}

/// The layout of `u+v`, which can break after `+`.
fn sum() -> FormulaLayout {
    FormulaLayout {
        width: 19.0,
        height: 7.0,
        depth: 2.0,
        glyphs: vec![
            symbol(30, 0.0, 0.0, false),
            symbol(21, 7.0, 0.0, false),
            symbol(31, 14.0, 0.0, false),
        ],
        rules: Vec::new(),
        pieces: vec![
            piece(0, (0..2, 0..0), (0.0, 12.0), (7.0, 2.0)),
            piece(2, (2..3, 0..0), (14.0, 19.0), (7.0, 2.0)),
        ],
        rows: Vec::new(),
        has_lower_row: false,
    }
}

/// The layout of a single letter, which has one inline box.
fn letter(id: u16) -> FormulaLayout {
    FormulaLayout {
        width: 5.0,
        height: 7.0,
        depth: 2.0,
        glyphs: vec![symbol(id, 0.0, 0.0, false)],
        rules: Vec::new(),
        pieces: vec![piece(0, (0..1, 0..0), (0.0, 5.0), (7.0, 2.0))],
        rows: Vec::new(),
        has_lower_row: false,
    }
}

/// Lays out `text` at `width` in the half-em font at 10 points, with one inline formula at each
/// U+2066 of the text, whose layouts `layouts` give in order, and returns its line groups.
///
/// The formulas' glyphs take the half-em font at 10 points, or at 7 points in a script, their style
/// is 1, their error style 2 and their rules' color 3. A formula's identity is the offset of its
/// U+2066 plus 120, as in a document whose paragraph starts at offset 120.
fn typeset(text: &str, width: f64, layouts: &[FormulaLayout]) -> Outcome<Vec<LineGroupContents>> {
    let glyph_fonts: Vec<Vec<u16>> = layouts.iter().map(glyph_fonts).collect();
    let mut formulas = Vec::new();
    let starts = text.match_indices('\u{2066}').map(|(start, _)| start);
    for ((start, layout), glyph_fonts) in starts.zip(layouts).zip(&glyph_fonts) {
        let end = text[start..].find('\u{2069}').map(|end| start + end + 3);
        formulas.push(InlineObject::Formula(InlineFormula {
            range: u32::try_from(start)?..u32::try_from(end.unwrap_or(text.len()))?,
            closed: end.is_some(),
            identity: u32::try_from(text[..start].encode_utf16().count() + 120)?,
            layout,
            glyph_fonts,
            style: 1,
            error_style: 2,
            rule_color: 3,
        }));
    }
    layout(text, width, &formulas)
}

/// Lays out `text` at `width` in the half-em font at 10 points, with an attachment 20 points wide,
/// 15 points high and 3 points deep at each U+FFFC of the text, and returns its line groups. The
/// identities of the attachments count up from 1.
fn with_attachments(text: &str, width: f64) -> Outcome<Vec<LineGroupContents>> {
    let attachments = text
        .match_indices('\u{FFFC}')
        .zip(1..)
        .map(|((offset, _), identity)| {
            Ok(InlineObject::Attachment(InlineAttachment {
                offset: u32::try_from(offset)?,
                identity,
                width: 20.0,
                height: 15.0,
                depth: 3.0,
            }))
        })
        .collect::<Outcome<Vec<_>>>()?;
    layout(text, width, &attachments)
}

/// Lays out `text` at `width` in the half-em font at 10 points with `objects`, and returns its line
/// groups.
fn layout(text: &str, width: f64, objects: &[InlineObject<'_>]) -> Outcome<Vec<LineGroupContents>> {
    let fonts = half_em_fonts()?;
    let runs = [StyleRun {
        range: 0..u32::try_from(text.len())?,
        font: 0,
        style: 0,
    }];
    let style = ParagraphStyle {
        width,
        ..ParagraphStyle::default()
    };
    let mut groups = Vec::new();
    Typesetter::new().layout(text, &runs, objects, &fonts, &style, &mut groups)?;
    Ok(groups)
}

/// The half-em font at 10 points for text, then for a formula's glyphs at 10 points, and then
/// for its glyphs at 7 points in a script.
fn half_em_fonts() -> Outcome<[FontInstance; 3]> {
    Ok([half_em_font(10.0)?, half_em_font(10.0)?, half_em_font(7.0)?])
}

/// The index in [`half_em_fonts`] of the font of each glyph of `layout`.
fn glyph_fonts(layout: &FormulaLayout) -> Vec<u16> {
    let font = |glyph: &MathGlyph| if glyph.point_size < 10.0 { 2 } else { 1 };
    layout.glyphs.iter().map(font).collect()
}

/// Lays out `text` at `width` in `direction` as a display formula, whose layout `layout` gives, and
/// returns its line groups. Its fonts, styles and rules' color are those of [`typeset`], and its
/// identity is 120, as in a document whose display formula starts at offset 120.
fn typeset_display(
    (text, closed): (&str, bool),
    (width, direction): (f64, Option<WritingDirection>),
    layout: &FormulaLayout,
) -> Outcome<Vec<LineGroupContents>> {
    let fonts = half_em_fonts()?;
    let glyph_fonts = glyph_fonts(layout);
    let formula = DisplayFormula {
        range: 0..u32::try_from(text.len())?,
        closed,
        identity: 120,
        layout,
        glyph_fonts: &glyph_fonts,
        style: 1,
        error_style: 2,
        rule_color: 3,
    };
    let runs = [StyleRun {
        range: 0..u32::try_from(text.len())?,
        font: 0,
        style: 0,
    }];
    let style = ParagraphStyle {
        width,
        direction,
        ..ParagraphStyle::default()
    };
    let mut groups = Vec::new();
    Typesetter::new().layout_display(text, &runs, &formula, &fonts, &style, &mut groups)?;
    Ok(groups)
}

/// `a $x+y$$\frac zz$ $$b $y^2$ $u+v` on one line, where two formulas touch and the third is empty,
/// so it lays out as its isolates and has no inline boxes. The fraction is taller and deeper than
/// the font, so the line grows to hold it. The fourth formula's inline box has a run for each size
/// of its glyphs, and the last formula is still open, so its last inline box ends at the end of the
/// text.
fn inline_formulas() -> Outcome<Vec<LineGroupContents>> {
    let fraction = FormulaLayout {
        width: 3.5,
        height: 13.0,
        depth: 8.0,
        glyphs: vec![symbol(25, 0.0, -6.0, true), symbol(25, 0.0, 6.0, true)],
        rules: vec![MathRule {
            x: 0.0,
            y: -3.25,
            width: 3.5,
            height: 0.5,
        }],
        pieces: vec![piece(0, (0..2, 0..1), (0.0, 3.5), (13.0, 8.0))],
        rows: Vec::new(),
        has_lower_row: false,
    };
    let square = FormulaLayout {
        width: 8.5,
        height: 7.0,
        depth: 2.0,
        glyphs: vec![symbol(22, 0.0, 0.0, false), symbol(26, 5.0, -3.5, true)],
        rules: Vec::new(),
        pieces: vec![piece(0, (0..2, 0..0), (0.0, 8.5), (7.0, 2.0))],
        rows: Vec::new(),
        has_lower_row: false,
    };
    typeset(
        concat!(
            "a \u{2066}x+y\u{2069}\u{2066}\\frac zz\u{2069} \u{2066}\u{2069}b ",
            "\u{2066}y^2\u{2069} \u{2066}u+v",
        ),
        f64::INFINITY,
        &[sum(), fraction, FormulaLayout::default(), square, sum()],
    )
}

/// `ab $x+y=z$ cd $u+v$` 30 points wide. The first formula is wider than a line, so it breaks
/// after `+`, and the line after the break leaves out the space before `y`. The second fits a line
/// of its own, so the line breaks before it rather than inside it.
fn wrapped_formula() -> Outcome<Vec<LineGroupContents>> {
    typeset(
        "ab \u{2066}x+y=z\u{2069} cd \u{2066}u+v\u{2069}",
        30.0,
        &[relation(), sum()],
    )
}

/// `אב $x+y=z$ גד $a$$b$` 30 points wide, a right-to-left paragraph whose formulas keep their
/// inline boxes left to right on each line. The two formulas that touch take their order from the
/// text around them, so the first lies right of the second.
fn right_to_left_formula() -> Outcome<Vec<LineGroupContents>> {
    typeset(
        "אב \u{2066}x+y=z\u{2069} גד \u{2066}a\u{2069}\u{2066}b\u{2069}",
        30.0,
        &[relation(), letter(50), letter(51)],
    )
}

/// `a $\boxed{\quad}$ b $u+v$`, whose first formula draws only the four rules of its frame, so its
/// inline box has no runs and its run index is that of the runs after it.
fn formula_of_rules() -> Outcome<Vec<LineGroupContents>> {
    let side = |x: f32, y: f32, width: f32, height: f32| MathRule {
        x,
        y,
        width,
        height,
    };
    let frame = FormulaLayout {
        width: 20.0,
        height: 13.0,
        depth: 3.0,
        glyphs: Vec::new(),
        rules: vec![
            side(1.0, -13.0, 18.0, 0.5),
            side(1.0, 2.5, 18.0, 0.5),
            side(1.0, -13.0, 0.5, 16.0),
            side(18.5, -13.0, 0.5, 16.0),
        ],
        pieces: vec![piece(0, (0..0, 0..4), (0.0, 20.0), (13.0, 3.0))],
        rows: Vec::new(),
        has_lower_row: false,
    };
    typeset(
        "a \u{2066}\\boxed{\\quad}\u{2069} b \u{2066}u+v\u{2069}",
        f64::INFINITY,
        &[frame, sum()],
    )
}

/// `a $X$, b` 30 points wide, whose formula is one inline box 50 points wide, so it takes a line of
/// its own and scrolls sideways there.
fn scrolled_formula_inline_box() -> Outcome<Vec<LineGroupContents>> {
    let glyphs = (0..10_u16)
        .map(|index| symbol(40 + index, f32::from(index) * 5.0, 0.0, false))
        .collect();
    let wide = FormulaLayout {
        width: 50.0,
        height: 7.0,
        depth: 2.0,
        glyphs,
        rules: Vec::new(),
        pieces: vec![piece(0, (0..10, 0..0), (0.0, 50.0), (7.0, 2.0))],
        rows: Vec::new(),
        has_lower_row: false,
    };
    typeset("a \u{2066}X\u{2069}, b", 30.0, &[wide])
}

/// The layout of `\frac ab` in display style, followed by `=` and `c` when `whole` is true, in
/// glyphs half an em wide at 10 points.
fn display_fraction(whole: bool) -> FormulaLayout {
    let mut glyphs = vec![
        symbol(60, 0.0, -8.0, false),
        symbol(61, 0.0, 8.0, false),
        symbol(23, 8.0, 0.0, false),
    ];
    let width = if whole {
        glyphs.push(symbol(62, 16.0, 0.0, false));
        21.0
    } else {
        13.0
    };
    let count = glyphs.len();
    FormulaLayout {
        width,
        height: 15.0,
        depth: 10.0,
        glyphs,
        rules: vec![MathRule {
            x: 0.0,
            y: -2.75,
            width: 5.0,
            height: 0.5,
        }],
        pieces: vec![piece(0, (0..count, 0..1), (0.0, width), (15.0, 10.0))],
        rows: Vec::new(),
        has_lower_row: false,
    }
}

/// `$$\frac ab` and `= c$$` on two lines of source, a closed display formula that lays out as one
/// inline box centered on a line 60 points wide, which grows to hold the fraction.
fn display_formula() -> Outcome<Vec<LineGroupContents>> {
    typeset_display(
        ("\\frac ab\n= c", true),
        (60.0, None),
        &display_fraction(true),
    )
}

/// The display formula of [`display_formula`] while its source has arrived only up to `=`, in a
/// right-to-left paragraph, so it starts at the right edge of the line until it closes.
fn open_display_formula() -> Outcome<Vec<LineGroupContents>> {
    typeset_display(
        ("\\frac ab\n=", false),
        (60.0, Some(WritingDirection::RightToLeft)),
        &display_fraction(false),
    )
}

/// Text with three attachments 40 points wide. The first line ends before the first attachment,
/// which does not fit, and each line that holds an attachment grows to its box.
fn attachments() -> Outcome<Vec<LineGroupContents>> {
    with_attachments("abc ef\u{FFFC} b\u{FFFC}\u{FFFC}", 40.0)
}

/// Two attachments side by side between two Hebrew words. The first one lies right of the second,
/// as the letters of the words do.
fn right_to_left_attachments() -> Outcome<Vec<LineGroupContents>> {
    with_attachments("אב \u{FFFC}\u{FFFC} גד", 100.0)
}

fn typeset_cases() -> Outcome<Vec<(&'static str, Vec<LineGroupContents>)>> {
    Ok(vec![
        ("inline-formulas", inline_formulas()?),
        ("wrapped-formula", wrapped_formula()?),
        ("right-to-left-formula", right_to_left_formula()?),
        ("formula-of-rules", formula_of_rules()?),
        ("scrolled-formula-piece", scrolled_formula_inline_box()?),
        ("display-formula", display_formula()?),
        ("open-display-formula", open_display_formula()?),
        ("attachments", attachments()?),
        ("right-to-left-attachments", right_to_left_attachments()?),
    ])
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

/// An inline box whose depth lies below the negative of its height, on a baseline so far down that
/// both edges of its box round to the same float.
fn inverted_box() -> Outcome<Vec<u8>> {
    let top = 16_777_216.0;
    let contents = LineGroupContents {
        lines: vec![Line {
            inline_box_count: 1,
            ..line(top, 32.0, top + 16.0, (0.0, 20.0), (0, 3), (0, 0))
        }],
        inline_boxes: vec![InlineBox {
            object_text_length: 3,
            text_length: 3,
            right: 20.0,
            height: 3.0,
            depth: 1.0,
            ..InlineBox::default()
        }],
        ..LineGroupContents::default()
    };
    let mut group = contents.to_bytes()?;
    put_u32(
        &mut group,
        formula_inline_box_at(&contents, 0) + 32,
        (-5.0_f32).to_bits(),
    );
    Ok(group)
}

fn formula_inline_box_at(contents: &LineGroupContents, index: usize) -> usize {
    run_at(contents, contents.runs.len())
        + contents.glyphs.len() * GLYPH_LENGTH
        + contents.vertical_offsets.len() * VERTICAL_OFFSET_LENGTH
        + contents.rectangles.len() * RECTANGLE_LENGTH
        + contents.strokes.len() * STROKE_LENGTH
        + index * INLINE_BOX_LENGTH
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
    let formula = formula_inline_boxes();
    let formula_valid = formula.to_bytes()?;
    let formula_changed = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut group = formula_valid.clone();
        change(&mut group);
        group
    };
    let first_inline_box_at = formula_inline_box_at(&formula, 0);
    let second_inline_box_at = formula_inline_box_at(&formula, 1);
    let stroke_at = first_inline_box_at - STROKE_LENGTH;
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
        formula_changed(&|group| put_u32(group, second_inline_box_at + 36, 3)),
        formula_changed(&|group| put_u32(group, first_inline_box_at + 44, 1)),
        formula_changed(&|group| put_u32(group, first_inline_box_at + 12, 3)),
        formula_changed(&|group| group[first_inline_box_at + 61] = 127),
        changed(&|group| put_u32(group, 52, 30.0_f32.to_bits())),
        formula_changed(&|group| put_u32(group, first_inline_box_at + 28, 30.0_f32.to_bits())),
        formula_changed(&|group| put_u32(group, stroke_at + 16, 70.0_f32.to_bits())),
        inverted_box()?,
        changed(&|group| put_u32(group, line_at(0) + 60, 90.0_f32.to_bits())),
        formula_changed(&|group| put_u32(group, line_at(0) + 60, 3.0_f32.to_bits())),
    ])
}

fn valid_cases() -> Vec<(&'static str, Vec<LineGroupContents>)> {
    vec![
        ("one-line", vec![one_line()]),
        ("ink-past-lines", vec![ink_past_lines()]),
        ("lines-and-styles", vec![lines_and_styles()]),
        ("right-to-left", vec![right_to_left()]),
        ("vertical-offsets", vec![marks()]),
        ("color-glyphs", vec![color_glyphs()]),
        ("color-and-outline-glyphs", vec![color_and_outline_glyphs()]),
        ("decorations", vec![decorations()]),
        ("task-boxes", vec![task_boxes()]),
        ("formula-pieces", vec![formula_inline_boxes()]),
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
    for (name, contents) in valid_cases().into_iter().chain(typeset_cases()?) {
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
        group.inline_box_count(),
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
        let _ = write!(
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
        if (line.clear_ink_top, line.clear_ink_bottom) != (line.ink_top, line.ink_bottom) {
            let _ = write!(
                transcript,
                " clear-ink={}..{}",
                line.clear_ink_top, line.clear_ink_bottom,
            );
        }
        transcript.push('\n');
        for run in group.runs_of(&line) {
            describe_run(transcript, group, &run);
        }
        for inline_box in group.inline_boxes_of(&line) {
            describe_inline_box(transcript, &inline_box);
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
    if run.hangs {
        transcript.push_str(" hangs");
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

fn describe_inline_box(transcript: &mut String, inline_box: &InlineBox) {
    let _ = write!(
        transcript,
        "  piece object={} object-text={}..{} text={}..{} level={} edges={}..{} height={} depth={} runs={}..{} rectangles={}..{} strokes={}..{}",
        inline_box.object_id,
        inline_box.object_text_start,
        u64::from(inline_box.object_text_start) + u64::from(inline_box.object_text_length),
        inline_box.text_start,
        u64::from(inline_box.text_start) + u64::from(inline_box.text_length),
        inline_box.bidi_level,
        inline_box.left,
        inline_box.right,
        inline_box.height,
        inline_box.depth,
        inline_box.first_run,
        u64::from(inline_box.first_run) + u64::from(inline_box.run_count),
        inline_box.first_rectangle,
        u64::from(inline_box.first_rectangle) + u64::from(inline_box.rectangle_count),
        inline_box.first_stroke,
        u64::from(inline_box.first_stroke) + u64::from(inline_box.stroke_count),
    );
    if inline_box.scrolls {
        transcript.push_str(" scrolls");
    }
    if inline_box.is_attachment {
        transcript.push_str(" attachment");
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
            "piece-text",
            "bounds",
            "bounds",
            "bounds",
            "bounds",
            "bounds",
            "bounds",
        ]
    );
}
