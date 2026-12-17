//! Checks the math crate against the formulas in `corpus.txt`, which use every command that the
//! crate reads.
//!
//! Each line of the corpus holds one formula between `$` delimiters, or between `$$` delimiters
//! for a display formula.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use rork_markdown_math::{
    Class, Formula, ItemKind, MathList, Mode, Nucleus, Style, Tag, Text, TextRun,
};

/// Reads a file of the crate.
fn read(name: &str) -> Result<String, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    fs::read_to_string(path).map_err(|error| format!("{name}: {error}"))
}

/// Returns the formulas of the corpus with their modes.
fn corpus() -> Result<Vec<(Mode, String)>, String> {
    read("tests/corpus.txt")?
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            if let Some(tex) = line
                .strip_prefix("$$")
                .and_then(|rest| rest.strip_suffix("$$"))
            {
                Ok((Mode::Display, tex.to_owned()))
            } else {
                line.strip_prefix('$')
                    .and_then(|rest| rest.strip_suffix('$'))
                    .map(|tex| (Mode::Inline, tex.to_owned()))
                    .ok_or_else(|| format!("{line:?} is not between dollar signs"))
            }
        })
        .collect()
}

/// Returns the rows of `symbols.txt` as names, characters and classes.
fn symbols() -> Result<Vec<(String, char, Class)>, String> {
    read("symbols.txt")?
        .lines()
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [name, code, class, ..] = fields.as_slice() else {
                return Err(format!("{line:?} has too few fields"));
            };
            let character = u32::from_str_radix(code.trim_start_matches("U+"), 16)
                .ok()
                .and_then(char::from_u32)
                .ok_or_else(|| format!("{line:?} has no character"))?;
            let class = match *class {
                "ord" => Class::Ord,
                "op" => Class::Op,
                "bin" => Class::Bin,
                "rel" => Class::Rel,
                "open" => Class::Open,
                "close" => Class::Close,
                "punct" => Class::Punct,
                "inner" => Class::Inner,
                other => return Err(format!("{line:?} has the unknown class {other}")),
            };
            Ok(((*name).to_owned(), character, class))
        })
        .collect()
}

/// Returns the names of the commands that `symbols.txt` marks canonical.
fn canonical_names() -> Result<Vec<String>, String> {
    Ok(read("symbols.txt")?
        .lines()
        .filter(|line| line.split('\t').any(|field| field == "canonical"))
        .filter_map(|line| line.split('\t').next())
        .map(str::to_owned)
        .collect())
}

/// Collects the source of every undefined command and misplaced token of a list.
fn errors(list: &MathList, source: &str, found: &mut Vec<String>) {
    for item in &list.items {
        let atom = match &item.kind {
            ItemKind::Atom(atom) => atom,
            ItemKind::Misplaced => {
                found.push(source[item.range.clone()].to_owned());
                continue;
            }
            _ => continue,
        };
        for script in [&atom.superscript, &atom.subscript].into_iter().flatten() {
            errors(script, source, found);
        }
        match &atom.nucleus {
            Nucleus::Undefined(range) => found.push(source[range.clone()].to_owned()),
            Nucleus::List(list)
            | Nucleus::Operator(list)
            | Nucleus::Overline(list)
            | Nucleus::Underline(list)
            | Nucleus::Boxed(list) => errors(list, source, found),
            Nucleus::Fraction(fraction) => {
                errors(&fraction.numerator, source, found);
                errors(&fraction.denominator, source, found);
            }
            Nucleus::Radical(radical) => {
                if let Some(degree) = &radical.degree {
                    errors(degree, source, found);
                }
                errors(&radical.radicand, source, found);
            }
            Nucleus::Accent(accent) => errors(&accent.base, source, found),
            Nucleus::Delimited(delimited) => errors(&delimited.list, source, found),
            Nucleus::Phantom(phantom) => errors(&phantom.list, source, found),
            Nucleus::Text(text) => text_errors(text, source, found),
            Nucleus::Alignment(alignment) => {
                for row in &alignment.rows {
                    for cell in &row.cells {
                        errors(cell, source, found);
                    }
                    if let Some(tag) = &row.tag {
                        tag_errors(tag, source, found);
                    }
                }
            }
            Nucleus::Symbol(_) | Nucleus::BigDelimiter(_) => {}
        }
    }
}

fn text_errors(text: &Text, source: &str, found: &mut Vec<String>) {
    for run in &text.runs {
        match run {
            TextRun::Math(list) => errors(list, source, found),
            TextRun::Undefined(range) => found.push(source[range.clone()].to_owned()),
            TextRun::Characters { .. } => {}
        }
    }
}

fn tag_errors(tag: &Tag, source: &str, found: &mut Vec<String>) {
    text_errors(&tag.text, source, found);
}

#[test]
fn every_formula_reads_without_an_error() {
    for (mode, tex) in corpus().unwrap() {
        let formula = Formula::parse(&tex, mode).unwrap_or_else(|error| panic!("{tex}: {error}"));
        let mut found = Vec::new();
        errors(formula.list(), &tex, &mut found);
        if let Some(tag) = formula.tag() {
            tag_errors(tag, &tex, &mut found);
        }
        assert!(found.is_empty(), "{tex} has errors at {found:?}");
        let mathml = formula
            .to_mathml()
            .unwrap_or_else(|error| panic!("{tex}: {error}"));
        assert!(
            mathml
                .split("<mo")
                .skip(1)
                .all(|rest| !rest.starts_with([' ', '>']) || rest.starts_with(" form=")),
            "{tex} has an mo without a form in {mathml}"
        );
    }
}

/// Returns the one symbol atom that `tex` makes alone, with its character and class.
fn symbol_atom(tex: &str) -> Result<(char, Class), String> {
    let formula = Formula::parse(tex, Mode::Inline).map_err(|error| format!("{tex}: {error}"))?;
    match formula.list().items.as_slice() {
        [item] => match &item.kind {
            ItemKind::Atom(atom) => match &atom.nucleus {
                Nucleus::Symbol(symbol) => Ok((symbol.character, atom.class)),
                _ => Err(format!("{tex} does not make a symbol")),
            },
            _ => Err(format!("{tex} does not make an atom")),
        },
        _ => Err(format!("{tex} does not make one item")),
    }
}

/// Returns a width in mu as the writer writes it in em.
fn em(mu: u8) -> String {
    if mu == 0 {
        "0".to_owned()
    } else {
        let value = (f64::from(mu) / 18.0 * 10_000.0).round() / 10_000.0;
        format!("{value}em")
    }
}

#[test]
fn every_command_of_the_table_is_in_the_corpus_and_makes_its_atom() {
    let corpus: String = corpus()
        .unwrap()
        .into_iter()
        .map(|(_, tex)| tex + "\n")
        .collect();
    for (name, character, class) in symbols().unwrap() {
        let command = format!("\\{name}");
        let used = corpus.match_indices(&command).any(|(at, _)| {
            let next = corpus[at + command.len()..].chars().next();
            !name.chars().all(char::is_alphabetic) || !next.is_some_and(char::is_alphabetic)
        });
        assert!(used, "the corpus does not use {command}");
        let alone = if class == Class::Bin {
            Class::Ord
        } else {
            class
        };
        assert_eq!(
            symbol_atom(&command).unwrap(),
            (character, alone),
            "{command} makes the wrong atom"
        );
    }
}

/// Each command written between two letters gets the space that TeX's table gives its class, in
/// the `lspace` and `rspace` of its `mo`.
#[test]
fn every_operator_of_the_table_gets_the_space_of_its_class() {
    for (name, _, class) in symbols().unwrap() {
        let tex = format!("x \\{name} y");
        let mathml = Formula::parse(&tex, Mode::Inline)
            .unwrap()
            .to_mathml()
            .unwrap();
        let Some(start) = mathml.find("<mo ") else {
            continue;
        };
        let element = &mathml[start..start + mathml[start..].find('>').unwrap()];
        let before = em(Class::Ord.spacing(class, Style::Text).mu());
        let after = em(class.spacing(Class::Ord, Style::Text).mu());
        let expected = format!("lspace=\"{before}\" rspace=\"{after}\"");
        assert!(
            element.contains(&expected),
            "{tex} writes {element}, not {expected}"
        );
    }
}

/// A character typed directly makes the atom of the command that names it canonically. ASCII
/// characters take plain TeX's math codes instead, which the examples check.
#[test]
fn every_character_of_the_table_typed_directly_makes_the_atom_of_its_command() {
    let mut classes: BTreeMap<char, Vec<(String, Class)>> = BTreeMap::new();
    let symbols = symbols().unwrap();
    for (name, character, class) in &symbols {
        classes
            .entry(*character)
            .or_default()
            .push((name.clone(), *class));
    }
    let canonical = canonical_names().unwrap();
    for (character, commands) in classes {
        if character.is_ascii() {
            continue;
        }
        let class = match commands.as_slice() {
            [(_, class)] => *class,
            _ => commands
                .iter()
                .find(|(name, _)| canonical.contains(name))
                .map_or(commands[0].1, |(_, class)| *class),
        };
        let alone = if class == Class::Bin {
            Class::Ord
        } else {
            class
        };
        let typed = character.to_string();
        assert_eq!(
            symbol_atom(&typed).unwrap(),
            (character, alone),
            "{typed} typed directly makes the wrong atom"
        );
    }
}

/// Every prefix of a formula reads while open without a panic, and the whole formula read while
/// open has the math list of the closed formula, apart from the class of a trailing bin atom.
#[test]
fn every_prefix_reads_and_the_whole_formula_reads_the_same_open() {
    for (mode, tex) in corpus().unwrap() {
        for (end, _) in tex.char_indices().skip(1).chain([(tex.len(), ' ')]) {
            let prefix = &tex[..end];
            let formula = Formula::parse_open(prefix, mode)
                .unwrap_or_else(|error| panic!("{prefix}: {error}"));
            formula
                .to_mathml()
                .unwrap_or_else(|error| panic!("{prefix}: {error}"));
            let _ = formula.expression();
            let _ = formula.spoken_form();
        }
        let open = Formula::parse_open(&tex, mode).unwrap();
        let closed = Formula::parse(&tex, mode).unwrap();
        let mut list = open.list().clone();
        if let Some(ItemKind::Atom(atom)) = list.items.last_mut().map(|item| &mut item.kind)
            && atom.class == Class::Bin
        {
            atom.class = Class::Ord;
        }
        assert_eq!(&list, closed.list(), "{tex} reads differently while open");
        assert_eq!(open.tag(), closed.tag(), "{tex} has another tag while open");
    }
}
