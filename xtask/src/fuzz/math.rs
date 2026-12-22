//! Reads random TeX with the math crate and checks that it never panics, as `make fuzz-math`
//! does.
//!
//! A case is one formula, inline or display, built from TeX's tokens, the crate's commands and
//! environments, malformed commands and other scripts' text. Some cases repeat a group, a row or a
//! column up to each limit and one past it. Some display cases are the rows of an `align` or a
//! `gather` with tags. The crate reads the whole formula closed and open, and reads open a growing
//! series of its prefixes, every prefix of a short formula. Each formula it reads is written as
//! MathML, as the accessibility tree and as the spoken form, and laid out by the layout crate's
//! math module. A case fails when any of that panics, when the formula read open and closed
//! disagree on whether it is within the limits, or when a layout holds a length that is not finite,
//! a source range outside the formula or rows that the layout of a paragraph would reject.
//!
//! A prefix may go past a limit that a longer prefix stays within, because a later character can
//! change what an earlier one means, as `\e` in a subscript reads as a command that `\end` is not.
//! The core therefore keeps a formula that went past a limit as its source for the rest of the
//! generation, and this fuzzer does not expect the crate to.

use std::fmt::Write as _;
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;

use rork_markdown_layout::math;
use rork_markdown_math::{Formula, LimitError, Mode};

use super::case;
use super::random::Random;
use crate::math_font::MathFontFile;

/// The tokens that a case is built from, apart from the repeated parts that reach a limit.
const TOKENS: &[&str] = &[
    "x",
    "y",
    "1",
    "23",
    "+",
    "-",
    "=",
    "(",
    ")",
    "[",
    "]",
    ",",
    ".",
    "'",
    "|",
    "<",
    ">",
    "!",
    "/",
    ":",
    ";",
    "*",
    " ",
    "{",
    "}",
    "^",
    "_",
    "&",
    "\\\\",
    "#",
    "%",
    "~",
    "$",
    "\\",
    "\\alpha",
    "\\sum",
    "\\int",
    "\\leq",
    "\\pm",
    "\\infty",
    "\\to",
    "\\cdots",
    "\\langle",
    "\\rangle",
    "\\{",
    "\\}",
    "\\|",
    "\\,",
    "\\;",
    "\\!",
    "\\quad",
    "\\frac",
    "\\dfrac",
    "\\binom",
    "\\sqrt",
    "\\sqrt[",
    "\\left(",
    "\\right)",
    "\\middle|",
    "\\left.",
    "\\right.",
    "\\big(",
    "\\Bigg]",
    "\\over",
    "\\choose",
    "\\atop",
    "\\text{",
    "\\textbf{",
    "\\mathbf{",
    "\\mathbb{",
    "\\boldsymbol",
    "\\operatorname{",
    "\\operatorname*{",
    "\\hat",
    "\\widehat",
    "\\overline",
    "\\underbrace",
    "\\overset",
    "\\stackrel",
    "\\xrightarrow[",
    "\\not",
    "\\limits",
    "\\nolimits",
    "\\displaystyle",
    "\\scriptstyle",
    "\\rm",
    "\\begin{matrix}",
    "\\end{matrix}",
    "\\begin{pmatrix}",
    "\\begin{array}{c|l}",
    "\\begin{array}{:c:l:}",
    "\\end{array}",
    "\\begin{aligned}",
    "\\end{aligned}",
    "\\begin{cases}",
    "\\end{cases}",
    "\\begin{align}",
    "\\end{align}",
    "\\begin{alignat}{2}",
    "\\end{alignat}",
    "\\substack{",
    "\\begin{subarray}{l}",
    "\\end{subarray}",
    "\\hline",
    "\\hdashline",
    "\\tag{",
    "\\tag*{",
    "\\notag",
    "\\label{",
    "\\boxed{",
    "\\pmod",
    "\\bmod",
    "\\phantom{",
    "\\hspace{",
    "\\mkern",
    "1em",
    "-3mu",
    "\\color{red}",
    "\\foo",
    "\\begin{",
    "\\end{",
    "\\begin{foo}",
    "\\sin",
    "\\lim",
    "\\cr",
    "≤",
    "α",
    "𝔸",
    "∑",
    "→",
    "—",
    "é",
    "中",
    "😀",
    "\u{200D}",
    "\u{301}",
];

/// The parts that a case repeats, with how many repeats reach the limit they test. A count of
/// zero repeats the part for no limit of its own.
const REPEATS: &[(&str, &str, &str, usize)] = &[
    ("", "{", "x", 32),
    ("", "x^{", "x", 32),
    ("", "\\sqrt{", "x", 32),
    ("", "\\left(", "x", 32),
    ("\\begin{matrix}", "x\\\\", "\\end{matrix}", 1023),
    ("\\begin{matrix}", "x&", "\\end{matrix}", 255),
    ("\\begin{array}{c}", "\\hline x\\\\", "\\end{array}", 1023),
    (
        "\\begin{array}{:c:}\\hdashline ",
        "x\\\\",
        "\\end{array}",
        1023,
    ),
    ("\\substack{", "x\\\\", "}", 1023),
    ("", "\\alpha", "", 0),
    ("", "😀", "", 0),
];

/// One case of the fuzzer.
pub struct MathCase {
    /// Whether the formula is a display.
    pub mode: Mode,
    /// The TeX of the formula.
    pub tex: String,
}

/// Returns a case from the generator for that case.
pub fn case(random: &mut Random) -> MathCase {
    let mode = if random.one_in(2) {
        Mode::Display
    } else {
        Mode::Inline
    };
    let mut tex = String::new();
    if random.one_in(4) {
        let (before, part, after, limit) = *random.pick(REPEATS);
        let count = if limit == 0 {
            random.between(1, 5000)
        } else {
            limit + random.between(0, 3) - 1
        };
        tex.push_str(before);
        tex.push_str(&part.repeat(count));
        tex.push_str(after);
    }
    let count = if random.one_in(10) {
        random.between(100, 3000)
    } else {
        random.between(1, 60)
    };
    for _ in 0..count {
        let at = if random.one_in(3) {
            random.below(tex.len() + 1)
        } else {
            tex.len()
        };
        let at = (0..=at)
            .rev()
            .find(|at| tex.is_char_boundary(*at))
            .unwrap_or(0);
        tex.insert_str(at, random.pick(TOKENS));
    }
    if mode == Mode::Display && random.one_in(4) {
        let environment = random.pick(&["align", "gather"]);
        tex =
            format!("\\begin{{{environment}}}{tex}\\tag{{1}}\\\\x\\tag{{2}}\\end{{{environment}}}");
    }
    MathCase { mode, tex }
}

/// Reads one case and returns the first problem, including a panic.
pub fn run(case: &MathCase, font: &MathFontFile, random: &mut Random) -> Result<(), String> {
    case::forget_panic();
    match panic::catch_unwind(AssertUnwindSafe(|| check(case, font, random))) {
        Ok(result) => result,
        Err(_) => Err(case::forget_panic().unwrap_or_else(|| "the math crate panics".to_owned())),
    }
}

/// Checks one case.
fn check(case: &MathCase, font: &MathFontFile, random: &mut Random) -> Result<(), String> {
    let MathCase { mode, tex } = case;
    let closed = read(Formula::parse(tex, *mode), font)?;
    let open = read(Formula::parse_open(tex, *mode), font)?;
    if closed.is_ok() != open.is_ok() {
        return Err(format!(
            "the formula read closed gives {closed:?} but read open gives {open:?}"
        ));
    }
    let boundaries: Vec<usize> = tex
        .char_indices()
        .map(|(at, _)| at)
        .skip(1)
        .chain([tex.len()])
        .collect();
    let ends: Vec<usize> = if boundaries.len() <= 300 {
        boundaries
    } else {
        let mut ends: Vec<usize> = (0..40).map(|_| *random.pick(&boundaries)).collect();
        ends.push(tex.len());
        ends.sort_unstable();
        ends.dedup();
        ends
    };
    for end in ends {
        let _ = read(Formula::parse_open(&tex[..end], *mode), font)?;
    }
    Ok(())
}

/// Writes everything that the crate writes for a formula that it read and lays it out, and
/// returns its limit error otherwise, or the problem that its layout shows.
fn read(
    formula: Result<Formula, LimitError>,
    font: &MathFontFile,
) -> Result<Result<(), LimitError>, String> {
    let formula = match formula {
        Ok(formula) => formula,
        Err(error) => return Ok(Err(error)),
    };
    let _ = formula.to_mathml();
    let _ = formula.expression();
    let _ = formula.spoken_form();
    check_layout(&formula, font)?;
    Ok(Ok(()))
}

/// Lays out a formula and checks that every length is finite and every source range lies on
/// character boundaries of the formula's source. A formula whose layout passes the bound on
/// glyphs and rules passes the check, as a formula past a parser limit does.
fn check_layout(formula: &Formula, font: &MathFontFile) -> Result<(), String> {
    let source = formula.source();
    let within = |range: &std::ops::Range<usize>| {
        range.start <= range.end
            && source.is_char_boundary(range.start)
            && source.is_char_boundary(range.end)
    };
    let layout = match font.lay_out(formula, 16.0) {
        Ok(layout) => layout,
        Err(math::Error::Unsupported(range)) if within(&range) => return Ok(()),
        Err(math::Error::TooLarge) => return Ok(()),
        Err(error) => return Err(format!("the layout fails: {error}")),
    };
    let lengths = [layout.width, layout.height, layout.depth];
    if !lengths.iter().all(|length| length.is_finite()) {
        return Err(format!("the layout's box is {lengths:?}"));
    }
    for glyph in &layout.glyphs {
        if ![glyph.x, glyph.y, glyph.advance, glyph.point_size]
            .iter()
            .all(|length| length.is_finite())
            || !within(&glyph.source)
        {
            return Err(format!("the layout holds the glyph {glyph:?}"));
        }
    }
    check_rows(&layout)
}

/// Checks that the rows of a formula with a tag and then their tags hold its glyphs and rules in
/// order and that their lengths are as the layout of a paragraph takes them.
fn check_rows(layout: &math::FormulaLayout) -> Result<(), String> {
    let mut end = (0, 0);
    let tags = || layout.rows.iter().filter_map(|row| row.tag.as_ref());
    let parts = layout
        .rows
        .iter()
        .map(|row| (&row.glyphs, &row.rules))
        .chain(tags().map(|tag| (&tag.glyphs, &tag.rules)));
    for (glyphs, rules) in parts {
        if (glyphs.start, rules.start) != end
            || glyphs.start > glyphs.end
            || rules.start > rules.end
        {
            return Err(format!(
                "the rows do not follow each other: {:?}",
                layout.rows
            ));
        }
        end = (glyphs.end, rules.end);
    }
    let holds_all = layout.rows.last().is_none_or(|row| {
        let piece = &layout.pieces[0];
        (row.glyphs.end, row.rules.end) == (piece.glyphs.end, piece.rules.end)
            && end == (layout.glyphs.len(), layout.rules.len())
    });
    let lengths_are_valid = layout.rows.iter().all(|row| {
        row.left.is_finite()
            && row.right.is_finite()
            && row.baseline.is_finite()
            && row.left <= row.right
    }) && tags().all(|tag| {
        tag.width.is_finite()
            && tag.height.is_finite()
            && tag.depth.is_finite()
            && tag.depth >= -tag.height
            && tag.separation >= 0.0
            && (0.0..f32::INFINITY).contains(&tag.shifted_baseline)
            && (0.0..f32::INFINITY).contains(&tag.shift)
    });
    if !holds_all || !lengths_are_valid {
        return Err(format!("the layout holds the rows {:?}", layout.rows));
    }
    Ok(())
}

/// Prints a failing case and writes it to the directory that `--output` names.
pub fn report(
    seed: u64,
    number: u64,
    case: &MathCase,
    problem: &str,
    output: Option<&String>,
) -> Result<u8, String> {
    let mode = match case.mode {
        Mode::Inline => "inline",
        Mode::Display => "display",
    };
    let mut text = format!(
        "Case {number} of seed {seed} fails on the {mode} formula below, because {}\n",
        super::sentence(problem)
    );
    let _ = writeln!(text, "{:?}", case.tex);
    let _ = write!(
        text,
        "Run make fuzz-math FUZZ_ARGUMENTS=\"--seed {seed} --case {number}\" to run it again."
    );
    if let Some(directory) = output {
        let path = Path::new(directory).join(format!("math-seed-{seed}-case-{number}.txt"));
        fs::create_dir_all(directory)
            .and_then(|()| fs::write(&path, &text))
            .map_err(|error| format!("{} cannot be written: {error}", path.display()))?;
    }
    eprintln!("{text}");
    Ok(1)
}
