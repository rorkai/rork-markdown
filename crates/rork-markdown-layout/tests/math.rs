//! Compares the math module's layout of the formulas in `tests/math/formulas.txt` with where
//! WebKit draws the math crate's MathML of them in the same font, which `tests/math/webkit.txt`
//! records and `make math-references` measures.
//!
//! The comparison covers these measurements.
//!
//! - The width of each formula.
//! - The size of each glyph.
//! - The horizontal step from each glyph's origin to the next one's, which keeps one difference
//!   in a single entry rather than moving every glyph after it.
//! - The top and bottom of the ink of each token, the element of MathML that holds a glyph's
//!   character.
//!
//! Every difference beyond 0.002 em has to be a line of `tests/math/differences.txt`, which gives
//! its size and a [`Reason`] where TeX's rules, which the module follows, and MathML Core's as
//! WebKit applies them place the glyph differently.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use read_fonts::model;
use read_fonts::types::GlyphId;
use read_fonts::{FontRef, TableProvider as _};
use rork_markdown_layout::font::{Font, TableData};
use rork_markdown_layout::math::{Error, FormulaLayout, MathFont, MathGlyph, MathSize};
use rork_markdown_math::{Formula, Mode};

/// The point size of the layouts, whose em is 1,000 points.
const POINT_SIZE: f32 = 1000.0;

/// How far in ems a measurement may stray from WebKit's, or from a known difference.
const TOLERANCE: f64 = 0.002;

/// Why the module places a glyph where WebKit does not, as WebKit's build 2405 of Playwright
/// 1.66.0 and the MathML Core draft of 2026-11-30 showed on 2026-12-17.
#[derive(Clone, Copy, Debug)]
enum Reason {
    /// TeX adds a character's italic correction after it when the character has no subscript,
    /// which MathML Core never does, and moves a superscript right by the correction of its
    /// character, which WebKit does not do either.
    ItalicCorrection,
    /// `XeTeX` moves the subscript of an operator character left by the operator's italic
    /// correction in every style, and MathML Core only for a large operator in display style,
    /// where it also lets the operator's advance cover the subscript's space after it.
    LargeOperatorScripts,
    /// MathML Core shifts the scripts of a single character by the baseline drops too, which TeX
    /// applies only to a nucleus that is not a single character.
    CharacterDrops,
    /// TeX takes the baseline drops from the font at the size of the scripts, and WebKit at the
    /// size of the nucleus.
    DropSize,
    /// TeX centers an operator character on the math axis in every style, and MathML Core only a
    /// large operator in display style.
    OperatorAxis,
    /// The module shapes an operator name with the math font's `math` script, so the name takes
    /// none of the kerning that WebKit gives it as Latin text.
    OperatorKerning,
    /// The math crate writes a thin space in an operator name as a space character, which the
    /// font draws narrower than TeX's thin space.
    OperatorSpace,
}

impl Reason {
    /// Reads the name that `differences.txt` gives a reason.
    fn from_name(name: &str) -> Result<Self, String> {
        Ok(match name {
            "italic correction" => Self::ItalicCorrection,
            "large operator scripts" => Self::LargeOperatorScripts,
            "character drops" => Self::CharacterDrops,
            "drop size" => Self::DropSize,
            "operator axis" => Self::OperatorAxis,
            "operator kerning" => Self::OperatorKerning,
            "operator space" => Self::OperatorSpace,
            _ => return Err(format!("{name:?} names no reason")),
        })
    }
}

/// A difference from WebKit that `differences.txt` explains.
#[derive(Debug)]
struct Known {
    formula: String,
    what: String,
    difference: f64,
    reasons: Vec<Reason>,
}

/// The math font in two readings, the module's and one that gives each glyph's ink.
struct Fonts {
    math: MathFont,
    model: model::Font,
    units_per_em: f64,
}

/// A glyph that WebKit draws, with the x of its origin and its font size, both in ems.
#[derive(Debug)]
struct Glyph {
    x: f64,
    size: f64,
}

/// The ink of a token, which holds the glyphs from `first` on, as its top and bottom in ems
/// below the formula's baseline.
#[derive(Debug)]
struct Token {
    first: usize,
    count: usize,
    top: f64,
    bottom: f64,
}

/// What WebKit draws for one formula.
#[derive(Debug, Default)]
struct Reference {
    formula: String,
    width: f64,
    glyphs: Vec<Glyph>,
    tokens: Vec<Token>,
}

/// Reads a file of this crate.
fn read(name: &str) -> Result<String, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    fs::read_to_string(path).map_err(|error| format!("{name}: {error}"))
}

/// Returns the path of STIX Two Math, which `make math-font` downloads.
fn font_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.build/math/stixfonts-v2.13b171/STIXTwoMath-Regular.otf")
}

/// Reads STIX Two Math.
fn fonts() -> Result<Fonts, String> {
    let path = font_path();
    let bytes = fs::read(&path).map_err(|error| {
        format!(
            "{} cannot be read, so run make math-font to download it: {error}",
            path.display()
        )
    })?;
    let font = FontRef::new(&bytes).map_err(|error| error.to_string())?;
    let tables: HashMap<[u8; 4], TableData> = font
        .table_directory()
        .table_records()
        .iter()
        .filter_map(|record| {
            let data = font.table_data(record.tag())?;
            Some((
                record.tag().to_be_bytes(),
                TableData::from_owner(data.as_bytes().to_vec()),
            ))
        })
        .collect();
    let units_per_em = f64::from(
        font.head()
            .map_err(|error| error.to_string())?
            .units_per_em(),
    );
    let font = Font::from_tables(move |tag| tables.get(&tag).cloned())
        .map_err(|error| error.to_string())?;
    Ok(Fonts {
        math: MathFont::try_from(font).map_err(|error| error.to_string())?,
        model: model::Font::new(bytes, 0).ok_or("STIX Two Math cannot be read")?,
        units_per_em,
    })
}

/// Splits a formula of a list into its mode and its TeX, which sit between `$` delimiters, or
/// `$$` for display.
fn split(line: &str) -> Result<(Mode, &str), String> {
    line.strip_prefix("$$")
        .and_then(|rest| rest.strip_suffix("$$"))
        .map(|tex| (Mode::Display, tex))
        .or_else(|| {
            line.strip_prefix('$')
                .and_then(|rest| rest.strip_suffix('$'))
                .map(|tex| (Mode::Inline, tex))
        })
        .ok_or_else(|| format!("{line:?} is not between dollar signs"))
}

/// Reads the numbers of a line of `webkit.txt`.
fn numbers<const N: usize>(line: &str, fields: &[&str]) -> Result<[f64; N], String> {
    let mut values = [0.0; N];
    if fields.len() != N {
        return Err(format!("{line:?} does not hold {N} numbers"));
    }
    for (value, field) in values.iter_mut().zip(fields) {
        *value = field
            .parse()
            .map_err(|_| format!("{line:?} holds {field:?}, which is not a number"))?;
    }
    Ok(values)
}

/// Reads `webkit.txt`, which starts with WebKit's user agent.
fn references() -> Result<Vec<Reference>, String> {
    let text = read("tests/math/webkit.txt")?;
    let mut references: Vec<Reference> = Vec::new();
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split(' ').collect();
        let [kind @ ("box" | "glyph" | "ink"), rest @ ..] = fields.as_slice() else {
            references.push(Reference {
                formula: line.to_owned(),
                ..Reference::default()
            });
            continue;
        };
        let reference = references
            .last_mut()
            .ok_or("webkit.txt measures before it names a formula")?;
        match (*kind, rest) {
            ("box", _) => {
                let [width, _, _] = numbers(line, rest)?;
                reference.width = width;
            }
            ("glyph", [_, rest @ ..]) => {
                let [x, size] = numbers(line, rest)?;
                reference.glyphs.push(Glyph { x, size });
            }
            _ => {
                let [top, bottom] = numbers(line, rest)?;
                let first = reference
                    .tokens
                    .last()
                    .map_or(0, |token| token.first + token.count);
                reference.tokens.push(Token {
                    first,
                    count: reference.glyphs.len() - first,
                    top,
                    bottom,
                });
            }
        }
    }
    Ok(references)
}

/// Reads `differences.txt`, whose lines hold a formula, what differs, by how many ems the
/// module's value is larger and the names of the reasons, separated by tabs.
fn known_differences() -> Result<Vec<Known>, String> {
    read("tests/math/differences.txt")?
        .lines()
        .map(|line| {
            let [formula, what, difference, reasons] = line.split('\t').collect::<Vec<_>>()[..]
            else {
                return Err(format!("{line:?} does not hold four fields"));
            };
            Ok(Known {
                formula: formula.to_owned(),
                what: what.to_owned(),
                difference: difference
                    .parse()
                    .map_err(|_| format!("{line:?} gives no number of ems"))?,
                reasons: reasons
                    .split(", ")
                    .map(Reason::from_name)
                    .collect::<Result<_, _>>()?,
            })
        })
        .collect()
}

/// Returns the font size of glyphs of `size` in ems.
fn scale(fonts: &Fonts, size: MathSize) -> f64 {
    f64::from(fonts.math.point_size(POINT_SIZE, size)) / f64::from(POINT_SIZE)
}

/// Returns the ink of glyphs as its top and bottom in ems, and again with the glyphs' baseline
/// added, as WebKit adds it to a token whose text it lays out as text rather than drawing the
/// glyph itself.
fn ink(fonts: &Fonts, glyphs: &[MathGlyph]) -> [(f64, f64); 2] {
    let em = f64::from(POINT_SIZE);
    let mut ink = (f64::INFINITY, f64::NEG_INFINITY);
    let mut with_baseline = ink;
    for glyph in glyphs {
        let y = f64::from(glyph.y) / em;
        with_baseline = (with_baseline.0.min(y), with_baseline.1.max(y));
        let Some(extents) = fonts.model.glyph_metrics().extents(GlyphId::from(glyph.id)) else {
            continue;
        };
        let factor = scale(fonts, glyph.size) / fonts.units_per_em;
        let top = y - f64::from(extents.y_bearing) * factor;
        let bottom = y + f64::from(extents.height - extents.y_bearing) * factor;
        ink = (ink.0.min(top), ink.1.max(bottom));
        with_baseline = (with_baseline.0.min(top), with_baseline.1.max(bottom));
    }
    [ink, with_baseline]
}

/// Returns what differs between the module's layout of a formula and WebKit's, each as what
/// differs and how many ems larger the module's value is.
fn differences(
    fonts: &Fonts,
    reference: &Reference,
    layout: &FormulaLayout,
) -> Result<Vec<(String, f64)>, String> {
    let em = f64::from(POINT_SIZE);
    if layout.glyphs.len() != reference.glyphs.len() {
        return Err(format!(
            "{} lays out {} glyphs, and WebKit draws {}",
            reference.formula,
            layout.glyphs.len(),
            reference.glyphs.len()
        ));
    }
    let mut found = Vec::new();
    let mut compare = |what: String, ours: f64, theirs: f64| {
        if (ours - theirs).abs() > TOLERANCE {
            found.push((what, ours - theirs));
        }
    };
    compare(
        "width".to_owned(),
        f64::from(layout.width) / em,
        reference.width,
    );
    let mut previous = (0.0, 0.0);
    for (index, (glyph, theirs)) in layout.glyphs.iter().zip(&reference.glyphs).enumerate() {
        let x = f64::from(glyph.x) / em;
        compare(
            format!("x of glyph {index}"),
            x - previous.0,
            theirs.x - previous.1,
        );
        compare(
            format!("size of glyph {index}"),
            scale(fonts, glyph.size),
            theirs.size,
        );
        previous = (x, theirs.x);
    }
    for token in &reference.tokens {
        let glyphs = layout
            .glyphs
            .get(token.first..token.first + token.count)
            .unwrap_or_default();
        let [ink, with_baseline] = ink(fonts, glyphs);
        let nearer = |ours: f64, other: f64, theirs: f64| {
            if (ours - theirs).abs() <= TOLERANCE {
                ours
            } else {
                other
            }
        };
        let top = nearer(ink.0, with_baseline.0, token.top) - token.top;
        let bottom = nearer(ink.1, with_baseline.1, token.bottom) - token.bottom;
        if top.abs() > TOLERANCE && (top - bottom).abs() <= TOLERANCE {
            compare(format!("y of glyph {}", token.first), top, 0.0);
        } else {
            compare(format!("top of glyph {}", token.first), top, 0.0);
            compare(format!("bottom of glyph {}", token.first), bottom, 0.0);
        }
    }
    Ok(found)
}

#[test]
fn formulas_match_webkit_apart_from_known_differences() -> Result<(), String> {
    let fonts = fonts()?;
    let references = references()?;
    let known = known_differences()?;
    let list = read("tests/math/formulas.txt")?;
    let listed: Vec<&str> = list.lines().filter(|line| !line.is_empty()).collect();
    let measured: Vec<&str> = references
        .iter()
        .map(|reference| reference.formula.as_str())
        .collect();
    if listed != measured {
        return Err(
            "webkit.txt does not measure the formulas of formulas.txt. Run make math-references."
                .to_owned(),
        );
    }
    let mut report = String::new();
    let mut found = Vec::new();
    for reference in &references {
        let (mode, tex) = split(&reference.formula)?;
        let formula = Formula::parse(tex, mode).map_err(|error| error.to_string())?;
        let layout = fonts
            .math
            .lay_out(&formula, POINT_SIZE)
            .map_err(|error| format!("{}: {error}", reference.formula))?;
        for (what, difference) in differences(&fonts, reference, &layout)? {
            let entry = known
                .iter()
                .find(|entry| entry.formula == reference.formula && entry.what == what);
            let problem = match entry {
                Some(entry) if (difference - entry.difference).abs() <= TOLERANCE => None,
                Some(entry) => Some(format!(
                    "{}\t{what}\t{difference:+.4}, where {:?} explain {:+.4}",
                    reference.formula, entry.reasons, entry.difference
                )),
                None => Some(format!("{}\t{what}\t{difference:+.4}", reference.formula)),
            };
            if let Some(problem) = problem {
                writeln!(report, "{problem}").map_err(|error| error.to_string())?;
            }
            found.push((reference.formula.as_str(), what));
        }
    }
    for entry in &known {
        if !found
            .iter()
            .any(|(formula, what)| *formula == entry.formula && *what == entry.what)
        {
            writeln!(
                report,
                "{}\t{} no longer differs",
                entry.formula, entry.what
            )
            .map_err(|error| error.to_string())?;
        }
    }
    if report.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "These differences from WebKit are not the ones in differences.txt.\n{report}"
        ))
    }
}

#[test]
fn every_prefix_of_the_math_corpus_lays_out_or_is_unsupported() -> Result<(), String> {
    let fonts = fonts()?;
    for line in read("../rork-markdown-math/tests/corpus.txt")?
        .lines()
        .filter(|line| !line.is_empty())
    {
        let (mode, tex) = split(line)?;
        let ends = tex
            .char_indices()
            .map(|(at, _)| at)
            .skip(1)
            .chain([tex.len()]);
        for end in ends {
            let prefix = &tex[..end];
            let Ok(formula) = Formula::parse_open(prefix, mode) else {
                continue;
            };
            match fonts.math.lay_out(&formula, 16.0) {
                Ok(layout) => {
                    let finite = [layout.width, layout.height, layout.depth]
                        .into_iter()
                        .chain(layout.glyphs.iter().flat_map(|glyph| [glyph.x, glyph.y]))
                        .all(f32::is_finite);
                    if !finite {
                        return Err(format!(
                            "{prefix:?} lays out with a length that is not finite"
                        ));
                    }
                }
                Err(Error::Unsupported(range)) if range.end <= end => {}
                Err(error) => return Err(format!("{prefix:?} fails to lay out: {error}")),
            }
        }
    }
    Ok(())
}
