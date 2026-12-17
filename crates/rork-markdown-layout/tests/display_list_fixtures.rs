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
    Glyph, HEADER_LENGTH, LINE_LENGTH, Line, LineGroup, LineGroupContents, RUN_LENGTH, Rectangle,
    RectangleKind, Run, WritingDirection,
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
    let rectangle =
        |kind: RectangleKind, color: u16, x: f32, y: f32, width: f32, height: f32| Rectangle {
            kind,
            color,
            x,
            y,
            width,
            height,
        };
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

fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn line_at(index: usize) -> usize {
    HEADER_LENGTH + index * LINE_LENGTH
}

fn run_at(contents: &LineGroupContents, index: usize) -> usize {
    line_at(contents.lines.len()) + index * RUN_LENGTH
}

fn newer_minor_version() -> Outcome<Vec<u8>> {
    let mut group = one_line().to_bytes()?;
    group.splice(HEADER_LENGTH..HEADER_LENGTH, [0xAB; 4]);
    group[6] = 1;
    put_u32(&mut group, 8, 52);
    let length = u32::try_from(group.len())?;
    put_u32(&mut group, 12, length);
    group[36] |= 1 << 5;
    group[52 + 45] = 7;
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
    Ok(vec![
        valid[..40].to_vec(),
        changed(&|group| group[0] = b'X'),
        changed(&|group| group[4] = 2),
        changed(&|group| put_u32(group, 8, 50)),
        changed(&|group| put_u32(group, 12, longer)),
        too_many_lines,
        changed(&|group| put_u32(group, line_at(0) + 8, f32::NAN.to_bits())),
        changed(&|group| put_u32(group, line_at(0) + 36, 1)),
        changed(&|group| put_u32(group, line_at(1) + 28, 0)),
        changed(&|group| put_u32(group, run_at(&styles, 0) + 24, 0)),
        wrong_offset,
        changed(&|group| group[run_at(&styles, 1) + 4] = 127),
        changed(&|group| group[glyphs_at + 2] = 5),
        changed(&|group| put_u32(group, 44, 30.0_f32.to_bits())),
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
        RectangleKind::Other(byte) => format!("unknown-{byte}"),
    }
}

fn describe(transcript: &mut String, group: &LineGroup<'_>) {
    let _ = write!(
        transcript,
        "group version=1.{} lines={} runs={} glyphs={} offsets={} rectangles={} top={} bottom={}",
        group.minor_version(),
        group.line_count(),
        group.run_count(),
        group.glyph_count(),
        group.vertical_offset_count(),
        group.rectangle_count(),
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
            let mut offsets = group.vertical_offsets_of(&run);
            for glyph in group.glyphs_of(&run) {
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
            "line-text",
            "run-glyphs",
            "run-offsets",
            "run-text",
            "cluster",
            "bounds",
        ]
    );
}
