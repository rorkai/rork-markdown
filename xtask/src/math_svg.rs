//! Draws the math module's layout of formulas over where WebKit draws them, as an SVG image for
//! review.
//!
//! Each row shows a formula's source and its layout at the size that the browser measures, drawn at
//! 48 pixels to the em, so lengths in absolute units such as `1cm` keep their share of the em that
//! the browser gives them. The module's glyphs and rules are black, its box is gray with the
//! baseline through it, and a red bar marks the origin of each glyph that WebKit draws, from the
//! top to the bottom of the ink of the glyph's token, as the reference file that
//! `make math-references` writes records it. A red outline marks each rule that WebKit draws, and
//! an edge that the reference file leaves out takes the edge of the module's rule. The module's
//! dashes of a dashed rule count as one rule, as WebKit draws one border for it.

use std::fmt::Write as _;
use std::fs;

use read_fonts::model::glyph::outline::{DrawMemory, DrawOptions, SvgSink};
use read_fonts::types::GlyphId;
use rork_markdown_layout::math::{FormulaLayout, FormulaPiece, MathGlyph, MathRule};
use rork_markdown_math::{Formula, Mode};

use crate::math_font::{self, MathFontFile};

/// The size of an em in the image, in its pixels.
const EM: f32 = 48.0;

/// The point size at which `make math-references` measures each formula.
const REFERENCE_SIZE: f32 = 1000.0;

/// The width of the column that holds each formula's source.
const LABEL_WIDTH: f32 = 560.0;

/// The space above and below each row.
const PADDING: f32 = 12.0;

/// The length in ems of a dash of a dashed rule, arydshln's `\dashlinedash` of 4 points.
const DASH: f32 = 0.4;

/// The length in ems of the half dash at each end of a dashed rule.
const HALF_DASH: f32 = DASH / 2.0;

/// The thickness in ems of the rules of an `array`, LaTeX's `\arrayrulewidth` of 0.4 points.
const ARRAY_RULE: f32 = 0.04;

/// What WebKit draws for one formula, in ems.
#[derive(Default)]
struct Reference {
    /// The x of each glyph's origin.
    origins: Vec<f32>,
    /// The top and bottom of the ink of each glyph's token.
    inks: Vec<(f32, f32)>,
    /// The left, top, right and bottom edges of each rule, where the reference file gives them.
    rules: Vec<[Option<f32>; 4]>,
}

/// Writes the image for the formulas in the file `formulas` and the reference file `references`
/// to the file that `--output` names, and returns the exit status.
pub fn run(
    options: &std::collections::HashMap<String, String>,
    arguments: &[String],
) -> Result<u8, String> {
    let ([formulas, references], Some(output)) = (arguments, options.get("--output")) else {
        return Err(crate::USAGE.to_owned());
    };
    let font = math_font::read(options)?;
    let formulas = crate::read_text(formulas)?;
    let references = parse_references(&crate::read_text(references)?)?;
    let mut rows = String::new();
    let mut top = 0.0;
    let mut width = f64::from(LABEL_WIDTH);
    for line in formulas.lines().filter(|line| !line.is_empty()) {
        let formula = formula(line)?;
        let layout = font
            .layout(&formula, REFERENCE_SIZE)
            .map_err(|error| format!("{line} cannot be laid out: {error}"))?;
        let layout = scaled(with_tags_beside(layout), EM / REFERENCE_SIZE);
        let reference = references
            .iter()
            .find(|(source, _)| source == line)
            .map(|(_, reference)| reference);
        let (row, row_height, row_width) = row(&font, line, &layout, reference)?;
        writeln!(rows, "<g transform=\"translate(0 {top})\">{row}</g>")
            .map_err(|error| error.to_string())?;
        top += row_height;
        width = width.max(row_width);
    }
    let image = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{top}\" \
         viewBox=\"0 0 {width} {top}\"><rect width=\"100%\" height=\"100%\" fill=\"white\"/>\n\
         {rows}</svg>\n"
    );
    fs::write(output, image).map_err(|error| format!("{output} cannot be written: {error}"))?;
    Ok(0)
}

/// Reads a formula of the list, between `$` delimiters or `$$` for display.
fn formula(line: &str) -> Result<Formula, String> {
    let (mode, tex) = line
        .strip_prefix("$$")
        .and_then(|rest| rest.strip_suffix("$$"))
        .map(|tex| (Mode::Display, tex))
        .or_else(|| {
            line.strip_prefix('$')
                .and_then(|rest| rest.strip_suffix('$'))
                .map(|tex| (Mode::Inline, tex))
        })
        .ok_or_else(|| format!("{line:?} is not between dollar signs"))?;
    Formula::parse(tex, mode).map_err(|error| format!("{line} cannot be read: {error}"))
}

/// Reads the reference file that `make math-references` writes.
fn parse_references(text: &str) -> Result<Vec<(String, Reference)>, String> {
    let mut references: Vec<(String, Reference)> = Vec::new();
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split(' ').collect();
        let number = |index: usize| -> Result<f32, String> {
            fields
                .get(index)
                .and_then(|field| field.parse().ok())
                .ok_or_else(|| format!("{line:?} lacks a number"))
        };
        match fields.first().copied() {
            Some("box") => {}
            Some("glyph") => {
                let x = number(2)?;
                references
                    .last_mut()
                    .ok_or("The reference file starts without a formula.")?
                    .1
                    .origins
                    .push(x);
            }
            Some("rule") => {
                let mut edges = [None; 4];
                for (index, edge) in edges.iter_mut().enumerate() {
                    if fields.get(index + 1) != Some(&"-") {
                        *edge = Some(number(index + 1)?);
                    }
                }
                references
                    .last_mut()
                    .ok_or("The reference file starts without a formula.")?
                    .1
                    .rules
                    .push(edges);
            }
            Some("ink") => {
                let ink = (number(1)?, number(2)?);
                let reference = &mut references
                    .last_mut()
                    .ok_or("The reference file starts without a formula.")?
                    .1;
                let count = reference.origins.len() - reference.inks.len();
                reference.inks.extend(std::iter::repeat_n(ink, count));
            }
            _ => references.push((line.to_owned(), Reference::default())),
        }
    }
    Ok(references)
}

/// Returns `layout` with the tag of each row on the row's baseline, right of the formula by twice
/// the tag's separation, as a line of infinite width places it.
fn with_tags_beside(mut layout: FormulaLayout) -> FormulaLayout {
    for row in std::mem::take(&mut layout.rows) {
        let Some(tag) = row.tag else {
            continue;
        };
        let x = layout.width + 2.0 * tag.separation;
        for glyph in &mut layout.glyphs[tag.glyphs] {
            glyph.x += x;
            glyph.y += row.baseline;
        }
        for rule in &mut layout.rules[tag.rules] {
            rule.x += x;
            rule.y += row.baseline;
        }
    }
    layout
}

/// Returns `layout`, which has no rows, with its box, glyph positions, rules and pieces multiplied
/// by `factor`.
fn scaled(layout: FormulaLayout, factor: f32) -> FormulaLayout {
    FormulaLayout {
        width: layout.width * factor,
        height: layout.height * factor,
        depth: layout.depth * factor,
        glyphs: layout
            .glyphs
            .into_iter()
            .map(|glyph| MathGlyph {
                x: glyph.x * factor,
                y: glyph.y * factor,
                advance: glyph.advance * factor,
                ..glyph
            })
            .collect(),
        rules: layout
            .rules
            .into_iter()
            .map(|rule| MathRule {
                x: rule.x * factor,
                y: rule.y * factor,
                width: rule.width * factor,
                height: rule.height * factor,
            })
            .collect(),
        pieces: layout
            .pieces
            .into_iter()
            .map(|piece| FormulaPiece {
                left: piece.left * factor,
                right: piece.right * factor,
                height: piece.height * factor,
                depth: piece.depth * factor,
                ..piece
            })
            .collect(),
        rows: layout.rows,
        has_lower_row: layout.has_lower_row,
    }
}

/// Draws one row, and returns it with its height and width.
///
/// The row makes room for the box, for the ink of the module's glyphs and rules where it reaches
/// past the box, and for the glyphs and rules that WebKit draws.
fn row(
    font: &MathFontFile,
    line: &str,
    layout: &FormulaLayout,
    reference: Option<&Reference>,
) -> Result<(String, f64, f64), String> {
    let mut above = f64::from(layout.height);
    let mut below = f64::from(layout.depth);
    for glyph in &layout.glyphs {
        let face = font.face(glyph);
        if let Some(extents) = face.model.glyph_metrics().extents(GlyphId::from(glyph.id)) {
            let scale = glyph_scale(font, glyph);
            above = above.max(f64::from(extents.y_bearing) * scale - f64::from(glyph.y));
            below = below
                .max(f64::from(glyph.y) + f64::from(extents.height - extents.y_bearing) * scale);
        }
    }
    for rule in &layout.rules {
        above = above.max(f64::from(-rule.y));
        below = below.max(f64::from(rule.y + rule.height.max(0.0)));
    }
    for ink in reference.iter().flat_map(|reference| &reference.inks) {
        above = above.max(f64::from(-ink.0 * EM));
        below = below.max(f64::from(ink.1 * EM));
    }
    for (edges, ours) in reference
        .iter()
        .flat_map(|reference| reference.rules.iter().zip(joined(layout)))
    {
        above = above.max(f64::from(-edges[1].unwrap_or(ours[1]) * EM));
        below = below.max(f64::from(edges[3].unwrap_or(ours[3]) * EM));
    }
    let baseline = f64::from(PADDING) + above;
    let mut row = String::new();
    let label = line
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    write!(
        row,
        "<text x=\"8\" y=\"{baseline}\" font-family=\"monospace\" font-size=\"16\">{label}</text>"
    )
    .map_err(|error| error.to_string())?;
    write!(
        row,
            "<rect x=\"{LABEL_WIDTH}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#eeeeee\"/>\
             <line x1=\"{LABEL_WIDTH}\" x2=\"{}\" y1=\"{baseline}\" y2=\"{baseline}\" stroke=\"#999999\" stroke-width=\"0.5\"/>",
            baseline - f64::from(layout.height),
            layout.width.max(0.0),
            layout.height + layout.depth,
            LABEL_WIDTH + layout.width.max(0.0),
    )
    .map_err(|error| error.to_string())?;
    let mut width = f64::from(LABEL_WIDTH + layout.width);
    for glyph in &layout.glyphs {
        let mut sink = SvgSink::with_precision(1);
        let face = font.face(glyph);
        let Some(outline) = face.model.outline_glyphs().get(GlyphId::from(glyph.id)) else {
            continue;
        };
        outline
            .draw(&DrawOptions::new(), DrawMemory::default(), &mut sink)
            .map_err(|error| format!("glyph {} cannot be drawn: {error}", glyph.id))?;
        let scale = glyph_scale(font, glyph);
        let color = if glyph.error { "#c00000" } else { "black" };
        write!(
        row,
                "<path transform=\"translate({} {}) scale({scale} {})\" fill=\"{color}\" d=\"{sink}\"/>",
                LABEL_WIDTH + glyph.x,
                baseline + f64::from(glyph.y),
                -scale,
        )
        .map_err(|error| error.to_string())?;
        if let Some(extents) = face.model.glyph_metrics().extents(GlyphId::from(glyph.id)) {
            let right = f64::from(extents.x_bearing + extents.width) * scale;
            width = width.max(f64::from(LABEL_WIDTH + glyph.x) + right);
        }
    }
    for rule in &layout.rules {
        width = width.max(f64::from(LABEL_WIDTH + rule.x + rule.width.max(0.0)));
        write!(
            row,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"black\"/>",
            LABEL_WIDTH + rule.x,
            baseline + f64::from(rule.y),
            rule.width.max(0.0),
            rule.height.max(0.0),
        )
        .map_err(|error| error.to_string())?;
    }
    if let Some(reference) = reference {
        width = width.max(draw_reference(&mut row, reference, layout, baseline)?);
    }
    Ok((
        row,
        baseline + below + f64::from(PADDING),
        width + f64::from(PADDING),
    ))
}

/// Returns how many pixels of the image one unit of its font takes at the size of `glyph`.
fn glyph_scale(font: &MathFontFile, glyph: &MathGlyph) -> f64 {
    f64::from(glyph.point_size * EM / REFERENCE_SIZE) / font.face(glyph).units_per_em
}

/// Returns the left, top, right and bottom in ems of the module's rules, with the dashes of each
/// dashed rule joined into one rule, as the math test of the layout crate joins them.
///
/// The module draws a dashed rule as half a dash, its whole dashes and half a dash on one line, all
/// as thick as the rules of an `array`, so each run of pieces in that pattern is one rule.
fn joined(layout: &FormulaLayout) -> Vec<[f32; 4]> {
    let rules: Vec<[f32; 4]> = layout
        .rules
        .iter()
        .map(|rule| {
            [
                rule.x / EM,
                rule.y / EM,
                (rule.x + rule.width) / EM,
                (rule.y + rule.height) / EM,
            ]
        })
        .collect();
    let is = |rule: &[f32; 4], length: f32| {
        let (width, height) = (rule[2] - rule[0], rule[3] - rule[1]);
        (width.max(height) - length).abs() < 0.001 && (width.min(height) - ARRAY_RULE).abs() < 0.001
    };
    let close = |ours: f32, theirs: f32| (ours - theirs).abs() < 0.001;
    let on_line = |first: &[f32; 4], next: &[f32; 4]| {
        if first[2] - first[0] >= first[3] - first[1] {
            close(next[1], first[1]) && close(next[3], first[3])
        } else {
            close(next[0], first[0]) && close(next[2], first[2])
        }
    };
    let mut joined = Vec::with_capacity(rules.len());
    let mut index = 0;
    while let Some(first) = rules.get(index) {
        let mut end = index;
        if is(first, HALF_DASH) {
            let mut next = index + 1;
            while rules
                .get(next)
                .is_some_and(|rule| on_line(first, rule) && is(rule, DASH))
            {
                next += 1;
            }
            if rules
                .get(next)
                .is_some_and(|rule| on_line(first, rule) && is(rule, HALF_DASH))
            {
                end = next;
            }
        }
        let union =
            rules
                .get(index + 1..=end)
                .unwrap_or_default()
                .iter()
                .fold(*first, |union, piece| {
                    [
                        union[0].min(piece[0]),
                        union[1].min(piece[1]),
                        union[2].max(piece[2]),
                        union[3].max(piece[3]),
                    ]
                });
        joined.push(union);
        index = end + 1;
    }
    joined
}

/// Draws where the reference places the rules and glyphs of a row in red, and returns the
/// rightmost x that it draws at.
fn draw_reference(
    row: &mut String,
    reference: &Reference,
    layout: &FormulaLayout,
    baseline: f64,
) -> Result<f64, String> {
    let mut width = 0.0_f64;
    for (edges, ours) in reference.rules.iter().zip(joined(layout)) {
        let [left, top, right, bottom] =
            [0, 1, 2, 3].map(|index| edges[index].unwrap_or(ours[index]) * EM);
        width = width.max(f64::from(LABEL_WIDTH + left.max(right)));
        write!(
            row,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#ff0000\" stroke-width=\"0.75\"/>",
            LABEL_WIDTH + left,
            baseline + f64::from(top),
            (right - left).max(0.0),
            (bottom - top).max(0.0),
        )
        .map_err(|error| error.to_string())?;
    }
    for (x, ink) in reference.origins.iter().zip(&reference.inks) {
        let x = LABEL_WIDTH + x * EM;
        width = width.max(f64::from(x));
        write!(
            row,
            "<rect x=\"{}\" y=\"{}\" width=\"1.5\" height=\"{}\" fill=\"#ff0000\" fill-opacity=\"0.6\"/>",
            x - 0.75,
            baseline + f64::from(ink.0 * EM),
            (ink.1 - ink.0) * EM,
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(width)
}
