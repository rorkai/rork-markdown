//! Writes the math crate's symbol tables from its `symbols.txt` and from a pinned copy of Unicode's
//! `MathClass-15.txt`, as `make math-tables` does.
//!
//! `symbols.txt` holds one command per line, with its name without the backslash, its code point
//! as `U+` and hexadecimal digits, its class and optional flags, separated by tabs. The flag
//! `canonical` marks the command whose class and limits a character typed directly takes, and it
//! is required exactly when commands that differ in either share a character. The flag `nolimits`
//! marks an op command that puts its scripts to the right in every style, as `\int` does.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::tables::{character_literal, code_point, data_lines};

/// The classes of the math crate, as `symbols.txt` names them.
const CLASSES: [(&str, &str); 8] = [
    ("ord", "Ord"),
    ("op", "Op"),
    ("bin", "Bin"),
    ("rel", "Rel"),
    ("open", "Open"),
    ("close", "Close"),
    ("punct", "Punct"),
    ("inner", "Inner"),
];

/// The widest list of fields that rustfmt keeps on one line in a tuple, which is its default
/// `fn_call_width`.
const TUPLE_WIDTH: usize = 60;

/// One line of `symbols.txt`.
pub(crate) struct Symbol<'a> {
    pub(crate) name: &'a str,
    pub(crate) character: char,
    pub(crate) class: &'static str,
    canonical: bool,
    no_limits: bool,
}

/// Returns the Rust module that holds the tables, or a message that names the line it could not
/// read or the rule that `symbols.txt` breaks.
pub fn module(symbols: &str, math_classes: &str) -> Result<String, String> {
    let symbols = parse_symbols(symbols)?;
    let characters = canonical_commands(&symbols)?;
    let ranges = math_class_ranges(math_classes)?;
    let mut module = String::from(
        "//! The tables behind `symbols`, which `make math-tables` writes from `symbols.txt` and the\n\
         //! pinned `MathClass-15.txt` that `NOTICE` names. Change those files or the generator in\n\
         //! `xtask/src/math_tables.rs` instead of this file.\n\n\
         use crate::{Class, Limits};\n",
    );
    let _ = write!(
        module,
        "\n/// Each command that stands for one character, without its backslash, with its character,\n\
         /// class and limits, in byte order of the names.\n\
         pub(super) static COMMANDS: [(&str, char, Class, Limits); {}] = [\n",
        symbols.len()
    );
    for symbol in &symbols {
        module.push_str(&tuple(&[
            format!("{:?}", symbol.name),
            character_literal(symbol.character),
            format!("Class::{}", symbol.class),
            limits(symbol.no_limits),
        ]));
    }
    module.push_str("];\n");
    let _ = write!(
        module,
        "\n/// The class and limits that a character typed directly takes from the command that names it\n\
         /// canonically, for each character that a command names, in order of the character.\n\
         pub(super) static CHARACTERS: [(char, Class, Limits); {}] = [\n",
        characters.len()
    );
    for (character, class, no_limits) in &characters {
        module.push_str(&tuple(&[
            character_literal(*character),
            format!("Class::{class}"),
            limits(*no_limits),
        ]));
    }
    module.push_str("];\n");
    let _ = write!(
        module,
        "\n/// The characters whose Unicode math class maps to a class other than ord, as inclusive\n\
         /// ranges in order with that class.\n\
         pub(super) static MATH_CLASSES: [(char, char, Class); {}] = [\n",
        ranges.len()
    );
    for (first, last, class) in &ranges {
        let _ = writeln!(
            module,
            "    ({}, {}, Class::{class}),",
            character_literal(*first),
            character_literal(*last)
        );
    }
    module.push_str("];\n");
    Ok(module)
}

/// Returns one row of a table, on one line when rustfmt would keep it there.
fn tuple(fields: &[String]) -> String {
    let row = fields.join(", ");
    if row.len() > TUPLE_WIDTH {
        format!("    (\n        {},\n    ),\n", fields.join(",\n        "))
    } else {
        format!("    ({row}),\n")
    }
}

/// Returns the `Limits` variant that a command with or without the flag `nolimits` gets.
fn limits(no_limits: bool) -> String {
    format!("Limits::{}", if no_limits { "NoLimits" } else { "Display" })
}

/// Returns the lines of `symbols.txt` in byte order of the names, which the file must already
/// follow.
pub(crate) fn parse_symbols(text: &str) -> Result<Vec<Symbol<'_>>, String> {
    let mut symbols: Vec<Symbol<'_>> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let problem =
            || format!("symbols.txt line {number} is not a name, a code point, a class and flags.");
        let mut fields = line.split('\t');
        let (Some(name), Some(code), Some(class)) = (fields.next(), fields.next(), fields.next())
        else {
            return Err(problem());
        };
        let valid_name =
            name.len() == 1 && name.is_ascii() && !name.as_bytes()[0].is_ascii_alphanumeric()
                || !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphabetic());
        let character = code
            .strip_prefix("U+")
            .and_then(code_point)
            .and_then(char::from_u32);
        let class = CLASSES
            .iter()
            .find(|(written, _)| *written == class)
            .map(|(_, variant)| *variant);
        let (true, Some(character), Some(class)) = (valid_name, character, class) else {
            return Err(problem());
        };
        let mut symbol = Symbol {
            name,
            character,
            class,
            canonical: false,
            no_limits: false,
        };
        for flag in fields {
            match flag {
                "canonical" if !symbol.canonical => symbol.canonical = true,
                "nolimits" if !symbol.no_limits && class == "Op" => symbol.no_limits = true,
                _ => return Err(problem()),
            }
        }
        if let Some(previous) = symbols.last()
            && previous.name.as_bytes() >= name.as_bytes()
        {
            return Err(format!(
                "symbols.txt line {number} names \\{name}, which does not come after \\{} in byte order.",
                previous.name
            ));
        }
        symbols.push(symbol);
    }
    if symbols.is_empty() {
        return Err("symbols.txt lists no commands.".to_owned());
    }
    Ok(symbols)
}

/// Returns the class and whether it has the flag `nolimits` that each character named by a
/// command takes when it is typed directly, in order of the character.
fn canonical_commands(symbols: &[Symbol<'_>]) -> Result<Vec<(char, &'static str, bool)>, String> {
    let mut by_character: BTreeMap<char, Vec<&Symbol<'_>>> = BTreeMap::new();
    for symbol in symbols {
        by_character
            .entry(symbol.character)
            .or_default()
            .push(symbol);
    }
    let mut commands = Vec::with_capacity(by_character.len());
    for (character, sharing) in by_character {
        let agree = sharing.iter().all(|symbol| {
            symbol.class == sharing[0].class && symbol.no_limits == sharing[0].no_limits
        });
        let canonical: Vec<&&Symbol<'_>> =
            sharing.iter().filter(|symbol| symbol.canonical).collect();
        let symbol = match (agree, canonical.as_slice()) {
            (true, []) => sharing[0],
            (false, [symbol]) => symbol,
            (true, [symbol, ..]) => {
                return Err(format!(
                    "symbols.txt marks \\{} canonical, but every command for U+{:04X} has the same class and limits.",
                    symbol.name,
                    u32::from(character)
                ));
            }
            (false, _) => {
                return Err(format!(
                    "symbols.txt gives U+{:04X} commands of different classes or limits but does not mark exactly one of them canonical.",
                    u32::from(character)
                ));
            }
        };
        commands.push((character, symbol.class, symbol.no_limits));
    }
    Ok(commands)
}

/// Returns the ranges of `MathClass-15.txt` whose class maps to a class other than ord, merged
/// where they touch and share a class.
fn math_class_ranges(text: &str) -> Result<Vec<(char, char, &'static str)>, String> {
    let mut ranges: Vec<(u32, u32, &'static str)> = Vec::new();
    for (number, line) in data_lines(text) {
        let problem = || format!("MathClass-15.txt line {number} is not a range and a class.");
        let (range, class) = line.split_once(';').ok_or_else(problem)?;
        let (first, last) = range
            .trim()
            .split_once("..")
            .unwrap_or((range.trim(), range.trim()));
        let (first, last) = (
            code_point(first).ok_or_else(problem)?,
            code_point(last).ok_or_else(problem)?,
        );
        let class = match class.trim() {
            "B" | "V" => "Bin",
            "R" => "Rel",
            "O" => "Open",
            "C" => "Close",
            "P" => "Punct",
            "L" => "Op",
            "N" | "A" | "D" | "F" | "G" | "S" | "U" | "X" => continue,
            _ => return Err(problem()),
        };
        ranges.push((first, last, class));
    }
    if ranges.is_empty() {
        return Err("MathClass-15.txt lists no binary operators, relations or fences.".to_owned());
    }
    ranges.sort_unstable();
    let mut merged: Vec<(u32, u32, &'static str)> = Vec::with_capacity(ranges.len());
    for (first, last, class) in ranges {
        match merged.last_mut() {
            Some(previous) if previous.2 == class && first <= previous.1.saturating_add(1) => {
                previous.1 = previous.1.max(last);
            }
            Some(previous) if first <= previous.1 => {
                return Err(format!("MathClass-15.txt gives U+{first:04X} two classes."));
            }
            _ => merged.push((first, last, class)),
        }
    }
    merged
        .into_iter()
        .map(|(first, last, class)| {
            char::from_u32(first)
                .zip(char::from_u32(last))
                .map(|(first, last)| (first, last, class))
                .ok_or_else(|| {
                    format!("MathClass-15.txt lists a surrogate in U+{first:04X}..U+{last:04X}.")
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::module;

    const MATH_CLASSES: &str = "002B;V\n003D;R\n0041..005A;A\n";

    #[test]
    fn a_shared_character_takes_the_class_of_its_canonical_command() {
        let symbols = "mid\tU+2223\trel\tcanonical\nvert\tU+2223\tord\n";
        let written = module(symbols, MATH_CLASSES);
        assert!(
            written
                .as_deref()
                .is_ok_and(|module| module.contains("('\\u{2223}', Class::Rel, Limits::Display),")),
            "{written:?}"
        );
    }

    #[test]
    fn a_shared_operator_takes_the_limits_of_its_canonical_command() {
        let symbols = "int\tU+222B\top\tnolimits\tcanonical\nintop\tU+222B\top\n";
        let written = module(symbols, MATH_CLASSES);
        assert!(
            written
                .as_deref()
                .is_ok_and(|module| module.contains("('\\u{222b}', Class::Op, Limits::NoLimits),")),
            "{written:?}"
        );
    }

    #[test]
    fn a_shared_operator_whose_limits_differ_without_a_canonical_command_is_rejected() {
        let symbols = "int\tU+222B\top\tnolimits\nintop\tU+222B\top\n";
        assert!(module(symbols, MATH_CLASSES).is_err());
    }

    #[test]
    fn a_shared_character_without_one_canonical_command_is_rejected() {
        let symbols = "mid\tU+2223\trel\nvert\tU+2223\tord\n";
        assert!(module(symbols, MATH_CLASSES).is_err());
    }

    #[test]
    fn names_out_of_byte_order_are_rejected() {
        let symbols = "beta\tU+03B2\tord\nalpha\tU+03B1\tord\n";
        assert!(module(symbols, MATH_CLASSES).is_err());
    }

    #[test]
    fn nolimits_on_a_command_that_is_not_an_operator_is_rejected() {
        assert!(module("alpha\tU+03B1\tord\tnolimits\n", MATH_CLASSES).is_err());
    }
}
