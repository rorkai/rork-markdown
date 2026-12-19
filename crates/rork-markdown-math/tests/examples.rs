//! Checks the math crate against the examples in `examples.txt`.
//!
//! The file has the format of the `CommonMark` spec. The words after `example` on an example's
//! fence line choose how to read its TeX and what to compare. `display` reads it as a display
//! formula and `open` as a formula that is still streaming. `mathml`, `expression` and `spoken`
//! compare the MathML, the accessibility tree or the spoken form, and an example without one of
//! them compares the math list. A formula past a limit shows as `limit` and the limit's name.

use std::fmt::Write as _;
use std::fs;
use std::ops::Range;
use std::path::Path;

use rork_markdown_math::{
    Alignment, Atom, Dimension, Formula, Fraction, Item, ItemKind, Limits, MathExpression,
    MathList, Mode, Nucleus, Rule, Style, Symbol, Tag, Text, TextRun, Unit,
};

/// The fence line that opens and closes each example.
const FENCE: &str = "````````````````````````````````";

struct Example {
    line: usize,
    words: Vec<String>,
    tex: String,
    expected: String,
}

/// Reads the examples of a file in the format of the `CommonMark` spec.
fn examples(text: &str) -> Vec<Example> {
    let mut examples = Vec::new();
    let mut lines = text.lines().enumerate();
    while let Some((number, line)) = lines.next() {
        let Some(words) = line
            .strip_prefix(FENCE)
            .and_then(|rest| rest.strip_prefix(" example"))
        else {
            continue;
        };
        let mut tex = String::new();
        for (_, line) in lines.by_ref() {
            if line == "." {
                break;
            }
            tex.push_str(line);
            tex.push('\n');
        }
        tex.pop();
        let mut expected = String::new();
        for (_, line) in lines.by_ref() {
            if line == FENCE {
                break;
            }
            expected.push_str(line);
            expected.push('\n');
        }
        examples.push(Example {
            line: number + 1,
            words: words.split_whitespace().map(str::to_owned).collect(),
            tex,
            expected,
        });
    }
    examples
}

/// Returns what an example compares, from its TeX.
fn shown(example: &Example) -> String {
    let has = |word: &str| example.words.iter().any(|candidate| candidate == word);
    let mode = if has("display") {
        Mode::Display
    } else {
        Mode::Inline
    };
    let parsed = if has("open") {
        Formula::parse_open(&example.tex, mode)
    } else {
        Formula::parse(&example.tex, mode)
    };
    let formula = match parsed {
        Ok(formula) => formula,
        Err(error) => return format!("limit {:?}\n", error.limit()),
    };
    let mut out = String::new();
    if has("mathml") {
        match formula.to_mathml() {
            Ok(mathml) => out = mathml + "\n",
            Err(error) => out = format!("limit {:?}\n", error.limit()),
        }
    } else if has("expression") {
        expression(&mut out, &formula.expression(), 0);
    } else if has("spoken") {
        for token in formula.spoken_form() {
            let _ = writeln!(out, "{token:?}");
        }
    } else {
        let dump = Dump {
            source: formula.source(),
        };
        dump.list(&mut out, formula.list(), 0);
        if let Some(tag) = formula.tag() {
            dump.tag(&mut out, tag, 0);
        }
    }
    out
}

/// Writes one line of an outline, indented by `depth` and followed by the source range.
fn line(out: &mut String, depth: usize, text: &str, range: Option<&Range<usize>>) {
    let _ = write!(out, "{:width$}{text}", "", width = depth * 2);
    if let Some(range) = range {
        let _ = write!(out, " {}..{}", range.start, range.end);
    }
    out.push('\n');
}

/// Writes the math list of one formula as an indented outline.
struct Dump<'a> {
    source: &'a str,
}

impl Dump<'_> {
    fn list(&self, out: &mut String, list: &MathList, depth: usize) {
        for item in &list.items {
            self.item(out, item, depth);
        }
    }

    fn section(&self, out: &mut String, name: &str, list: &MathList, depth: usize) {
        line(out, depth, name, None);
        self.list(out, list, depth + 1);
    }

    fn item(&self, out: &mut String, item: &Item, depth: usize) {
        let range = Some(&item.range);
        match &item.kind {
            ItemKind::Atom(atom) => self.atom(out, atom, depth, &item.range),
            ItemKind::Style(style) => {
                line(out, depth, &format!("style {}", style_name(*style)), range);
            }
            ItemKind::Space(width) => {
                line(out, depth, &format!("space {}", dimension(*width)), range);
            }
            ItemKind::Middle(delimiter) => {
                line(
                    out,
                    depth,
                    &format!("middle {}", delimiter_name(*delimiter)),
                    range,
                );
            }
            ItemKind::Misplaced => line(
                out,
                depth,
                &format!(
                    "misplaced {:?}",
                    self.source.get(item.range.clone()).unwrap_or_default()
                ),
                range,
            ),
        }
    }

    fn atom(&self, out: &mut String, atom: &Atom, depth: usize, range: &Range<usize>) {
        let class = format!("{:?}", atom.class).to_lowercase();
        let limits = match atom.limits {
            Limits::Display => "",
            Limits::Limits => " limits",
            Limits::NoLimits => " nolimits",
        };
        let head = |nucleus: &str| format!("{class} {nucleus}{limits}");
        let inner = depth + 1;
        match &atom.nucleus {
            Nucleus::Symbol(symbol) => {
                let text = format!("{class} {}{limits}", symbol_name(*symbol));
                line(out, depth, &text, Some(range));
            }
            Nucleus::List(list)
            | Nucleus::Operator(list)
            | Nucleus::Overline(list)
            | Nucleus::Underline(list)
            | Nucleus::Boxed(list) => {
                let name = match &atom.nucleus {
                    Nucleus::Operator(_) => "operator",
                    Nucleus::Overline(_) => "overline",
                    Nucleus::Underline(_) => "underline",
                    Nucleus::Boxed(_) => "boxed",
                    _ => "list",
                };
                line(out, depth, &head(name), Some(range));
                self.list(out, list, inner);
            }
            Nucleus::Fraction(fraction) => {
                self.fraction(out, fraction, head("fraction"), depth, range);
            }
            Nucleus::Radical(radical) => {
                line(out, depth, &head("radical"), Some(range));
                if let Some(degree) = &radical.degree {
                    self.section(out, "degree", degree, inner);
                }
                self.section(out, "radicand", &radical.radicand, inner);
            }
            Nucleus::Accent(accent) => {
                let text = head(&format!(
                    "accent {} {:?}{}",
                    accent.character,
                    accent.position,
                    if accent.stretchy { " stretchy" } else { "" }
                ));
                line(out, depth, &text, Some(range));
                self.list(out, &accent.base, inner);
            }
            Nucleus::Delimited(delimited) => {
                let text = head(&format!(
                    "delimited {} {}",
                    delimiter_name(delimited.left),
                    delimiter_name(delimited.right)
                ));
                line(out, depth, &text, Some(range));
                self.list(out, &delimited.list, inner);
            }
            Nucleus::BigDelimiter(big) => {
                let text = head(&format!(
                    "big{} {}",
                    big.size,
                    delimiter_name(big.character)
                ));
                line(out, depth, &text, Some(range));
            }
            Nucleus::Text(text) => {
                line(out, depth, &head("text"), Some(range));
                self.text(out, text, inner);
            }
            Nucleus::Phantom(phantom) => {
                let text = head(&format!("phantom {:?}", phantom.dimensions));
                line(out, depth, &text, Some(range));
                self.list(out, &phantom.list, inner);
            }
            Nucleus::Alignment(alignment) => {
                let text = head(&format!(
                    "alignment {:?} {}",
                    alignment.kind,
                    style_name(alignment.style)
                ));
                self.alignment(out, alignment, text, depth, range);
            }
            Nucleus::Undefined(source) => {
                let text = head(&format!(
                    "undefined {:?}",
                    self.source.get(source.clone()).unwrap_or_default()
                ));
                line(out, depth, &text, Some(range));
            }
        }
        if let Some(superscript) = &atom.superscript {
            self.section(out, "superscript", superscript, inner);
        }
        if let Some(subscript) = &atom.subscript {
            self.section(out, "subscript", subscript, inner);
        }
    }

    fn fraction(
        &self,
        out: &mut String,
        fraction: &Fraction,
        text: String,
        depth: usize,
        range: &Range<usize>,
    ) {
        let mut text = text;
        let inner = depth + 1;
        if let Some(thickness) = fraction.thickness {
            let _ = write!(text, " thickness={}", dimension(thickness));
        }
        if fraction.left.is_some() || fraction.right.is_some() {
            let _ = write!(
                text,
                " {} {}",
                delimiter_name(fraction.left),
                delimiter_name(fraction.right)
            );
        }
        if let Some(style) = fraction.style {
            let _ = write!(text, " {}", style_name(style));
        }
        line(out, depth, &text, Some(range));
        self.section(out, "numerator", &fraction.numerator, inner);
        self.section(out, "denominator", &fraction.denominator, inner);
    }

    fn alignment(
        &self,
        out: &mut String,
        alignment: &Alignment,
        text: String,
        depth: usize,
        range: &Range<usize>,
    ) {
        let mut text = text;
        let inner = depth + 1;
        for column in &alignment.columns {
            let _ = write!(
                text,
                " {}{:?}",
                specifiers(&column.rules_before),
                column.alignment
            );
        }
        if !alignment.rules_after_columns.is_empty() {
            let _ = write!(text, " {}", specifiers(&alignment.rules_after_columns));
        }
        line(out, depth, &text, Some(range));
        for row in &alignment.rows {
            let mut text = "row".to_owned();
            if !row.rules_before.is_empty() {
                let _ = write!(text, " rules={:?}", row.rules_before);
            }
            if row.space_after.scaled != 0 {
                let _ = write!(text, " space={}", dimension(row.space_after));
            }
            line(out, inner, &text, None);
            for cell in &row.cells {
                self.section(out, "cell", cell, inner + 1);
            }
            if let Some(tag) = &row.tag {
                self.tag(out, tag, inner + 1);
            }
        }
        if !alignment.rules_after_rows.is_empty() {
            line(
                out,
                inner,
                &format!("rules={:?}", alignment.rules_after_rows),
                None,
            );
        }
    }

    fn text(&self, out: &mut String, text: &Text, depth: usize) {
        for run in &text.runs {
            match run {
                TextRun::Characters { text, variant } => {
                    line(
                        out,
                        depth,
                        &format!("characters {text:?} {variant:?}"),
                        None,
                    );
                }
                TextRun::Math(list) => self.section(out, "math", list, depth),
                TextRun::Undefined(range) => line(
                    out,
                    depth,
                    &format!(
                        "undefined {:?}",
                        self.source.get(range.clone()).unwrap_or_default()
                    ),
                    None,
                ),
            }
        }
    }

    fn tag(&self, out: &mut String, tag: &Tag, depth: usize) {
        let name = if tag.parenthesized { "tag" } else { "tag*" };
        line(out, depth, name, Some(&tag.range));
        self.text(out, &tag.text, depth + 1);
    }
}

fn symbol_name(symbol: Symbol) -> String {
    let mut text = symbol.character.to_string();
    if let Some(variant) = symbol.variant {
        let _ = write!(text, " {variant:?}");
    }
    if symbol.negated {
        text.push_str(" negated");
    }
    text
}

fn style_name(style: Style) -> String {
    format!("{style:?}").to_lowercase()
}

/// Returns the column specification characters of `rules`, `|` for a solid rule and `:` for a
/// dashed one.
fn specifiers(rules: &[Rule]) -> String {
    rules
        .iter()
        .map(|rule| match rule {
            Rule::Solid => '|',
            Rule::Dashed => ':',
        })
        .collect()
}

fn delimiter_name(delimiter: Option<char>) -> String {
    delimiter.map_or_else(|| ".".to_owned(), String::from)
}

fn dimension(dimension: Dimension) -> String {
    let unit = match dimension.unit {
        Unit::Em => "em",
        Unit::Ex => "ex",
        Unit::Mu => "mu",
        Unit::Pt => "pt",
        Unit::Pc => "pc",
        Unit::In => "in",
        Unit::Bp => "bp",
        Unit::Cm => "cm",
        Unit::Mm => "mm",
        Unit::Dd => "dd",
        Unit::Cc => "cc",
    };
    let value = f64::from(dimension.scaled) / 65_536.0;
    format!("{}{unit}", (value * 10_000.0).round() / 10_000.0)
}

/// Writes an accessibility tree as an indented outline.
fn expression(out: &mut String, expression: &MathExpression, depth: usize) {
    let indent = depth * 2;
    let children = |out: &mut String, name: &str, items: &[&MathExpression]| {
        let _ = writeln!(out, "{:indent$}{name}", "");
        for item in items {
            self::expression(out, item, depth + 1);
        }
    };
    match expression {
        MathExpression::Number(text) => {
            let _ = writeln!(out, "{:indent$}number {text:?}", "");
        }
        MathExpression::Identifier(text) => {
            let _ = writeln!(out, "{:indent$}identifier {text:?}", "");
        }
        MathExpression::Operator(text) => {
            let _ = writeln!(out, "{:indent$}operator {text:?}", "");
        }
        MathExpression::Text(text) => {
            let _ = writeln!(out, "{:indent$}text {text:?}", "");
        }
        MathExpression::Row(items) => children(out, "row", &items.iter().collect::<Vec<_>>()),
        MathExpression::Fenced {
            expressions,
            open,
            close,
        } => children(
            out,
            &format!("fenced {open:?} {close:?}"),
            &expressions.iter().collect::<Vec<_>>(),
        ),
        MathExpression::Fraction {
            numerator,
            denominator,
        } => children(out, "fraction", &[numerator, denominator]),
        MathExpression::Root { radicand, index } => {
            let _ = writeln!(out, "{:indent$}root", "");
            let _ = writeln!(out, "{:width$}index", "", width = indent + 2);
            self::expression(out, index, depth + 2);
            let _ = writeln!(out, "{:width$}radicand", "", width = indent + 2);
            for item in radicand {
                self::expression(out, item, depth + 2);
            }
        }
        MathExpression::SubSuperscript {
            base,
            subscript,
            superscript,
        } => {
            let _ = writeln!(out, "{:indent$}subsuperscript", "");
            for (name, items) in [
                ("base", base),
                ("subscript", subscript),
                ("superscript", superscript),
            ] {
                let _ = writeln!(out, "{:width$}{name}", "", width = indent + 2);
                for item in items {
                    self::expression(out, item, depth + 2);
                }
            }
        }
        MathExpression::UnderOver { base, under, over } => {
            let _ = writeln!(out, "{:indent$}underover", "");
            for (name, item) in [("base", base), ("under", under), ("over", over)] {
                let _ = writeln!(out, "{:width$}{name}", "", width = indent + 2);
                self::expression(out, item, depth + 2);
            }
        }
        MathExpression::Table { rows } => {
            let _ = writeln!(out, "{:indent$}table", "");
            for row in rows {
                let _ = writeln!(out, "{:width$}row", "", width = indent + 2);
                for cell in row {
                    let _ = writeln!(out, "{:width$}cell", "", width = indent + 4);
                    for item in cell {
                        self::expression(out, item, depth + 3);
                    }
                }
            }
        }
    }
}

#[test]
fn formulas_match_the_examples() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/examples.txt");
    let text = fs::read_to_string(&path).expect("tests/examples.txt is readable");
    let examples = examples(&text);
    assert!(!examples.is_empty(), "tests/examples.txt holds no examples");
    let mut failures = String::new();
    for example in &examples {
        let shown = shown(example);
        if shown != example.expected {
            let _ = write!(
                failures,
                "\nexample at line {}:\n{}\n--- expected\n{}--- shown\n{}",
                example.line, example.tex, example.expected, shown
            );
        }
    }
    assert!(failures.is_empty(), "{failures}");
}
