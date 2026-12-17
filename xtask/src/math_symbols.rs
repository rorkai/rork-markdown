//! Lists where the math crate's `symbols.txt` differs from the W3C's `unicode.xml`, Unicode's
//! `MathClass-15.txt` and KaTeX's `symbols.ts`, as `make math-symbols` does.
//!
//! The command table is written from TeX's own definitions, and these three files are not
//! command dictionaries, so they differ from it in many places. The list is committed, so a
//! reviewer decides each difference once, and `make check-math-symbols` fails when the list no
//! longer matches the table and the pinned files.
//!
//! Each line holds the file, the command, what the table gives it and what the file gives it,
//! separated by tabs. For `unicode.xml` and KaTeX's character that is a code point, for
//! `MathClass-15.txt` and KaTeX's group it is a class, and `missing` stands for a command or a
//! character that the file does not list.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use regex::Regex;

use crate::math_tables::{Symbol, parse_symbols};
use crate::tables::{code_point, data_lines};

/// Returns the list of differences, one per line in order of the file and then of the table.
pub fn differences(
    symbols: &str,
    unicode_xml: &str,
    math_classes: &str,
    katex: &str,
) -> Result<String, String> {
    let symbols = parse_symbols(symbols)?;
    let names = unicode_names(unicode_xml)?;
    let classes = math_class_letters(math_classes)?;
    let katex = katex_symbols(katex)?;
    let mut list = String::new();
    for symbol in &symbols {
        let ours = code(symbol.character);
        match names.get(symbol.name) {
            None => line(&mut list, "unicode.xml", symbol, &ours, "missing"),
            Some(characters) if !characters.contains(&symbol.character) => {
                let theirs: Vec<String> = characters.iter().copied().map(code).collect();
                line(&mut list, "unicode.xml", symbol, &ours, &theirs.join(" "));
            }
            Some(_) => {}
        }
    }
    for symbol in &symbols {
        let ours = class_name(symbol.class);
        match letter(&classes, symbol.character) {
            None => line(&mut list, "MathClass-15.txt", symbol, ours, "missing"),
            Some(theirs) if letter_class(theirs) != symbol.class => {
                line(
                    &mut list,
                    "MathClass-15.txt",
                    symbol,
                    ours,
                    &theirs.to_string(),
                );
            }
            Some(_) => {}
        }
    }
    for symbol in &symbols {
        let Some((character, group)) = katex.get(symbol.name) else {
            line(
                &mut list,
                "symbols.ts",
                symbol,
                &code(symbol.character),
                "missing",
            );
            continue;
        };
        if *character != Some(symbol.character) {
            let theirs = character.map_or_else(|| "missing".to_owned(), code);
            line(
                &mut list,
                "symbols.ts",
                symbol,
                &code(symbol.character),
                &theirs,
            );
        }
        let ours = class_name(symbol.class);
        if group != ours {
            line(&mut list, "symbols.ts", symbol, ours, group);
        }
    }
    Ok(list)
}

/// Appends one difference to the list.
fn line(list: &mut String, file: &str, symbol: &Symbol<'_>, ours: &str, theirs: &str) {
    let _ = writeln!(list, "{file}\t\\{}\t{ours}\t{theirs}", symbol.name);
}

/// Returns a code point as `U+` and at least four hexadecimal digits.
fn code(character: char) -> String {
    format!("U+{:04X}", u32::from(character))
}

/// Returns the class as `symbols.txt` writes it, from the name of its variant.
fn class_name(variant: &str) -> &'static str {
    match variant {
        "Op" => "op",
        "Bin" => "bin",
        "Rel" => "rel",
        "Open" => "open",
        "Close" => "close",
        "Punct" => "punct",
        "Inner" => "inner",
        _ => "ord",
    }
}

/// Returns the variant of the class that a letter of `MathClass-15.txt` stands for in TeX.
fn letter_class(letter: char) -> &'static str {
    match letter {
        'B' | 'V' => "Bin",
        'R' => "Rel",
        'L' => "Op",
        'O' => "Open",
        'C' => "Close",
        'P' => "Punct",
        _ => "Ord",
    }
}

/// Returns, for each command that `unicode.xml` names in a `latex`, `varlatex` or `mathlatex`
/// element of a single character, the characters it names.
fn unicode_names(text: &str) -> Result<BTreeMap<String, BTreeSet<char>>, String> {
    let character = Regex::new(r#"(?s)<character id="U([0-9A-F]+)"[^>]*>(.*?)</character>"#)
        .map_err(|error| error.to_string())?;
    let name =
        Regex::new(r"(?s)<(latex|varlatex|mathlatex)\b[^>]*>(.*?)</(?:latex|varlatex|mathlatex)>")
            .map_err(|error| error.to_string())?;
    let mut names: BTreeMap<String, BTreeSet<char>> = BTreeMap::new();
    for block in character.captures_iter(text) {
        let Some(code) = code_point(&block[1]).and_then(char::from_u32) else {
            continue;
        };
        for element in name.captures_iter(&block[2]) {
            let content = element[2]
                .trim()
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            if let Some(command) = command_name(&content) {
                names.entry(command.to_owned()).or_default().insert(code);
            }
        }
    }
    if names.is_empty() {
        return Err("unicode.xml names no characters with LaTeX commands.".to_owned());
    }
    Ok(names)
}

/// Returns the name of the command that makes up `text`, without its backslash.
fn command_name(text: &str) -> Option<&str> {
    let name = text.strip_prefix('\\')?;
    let mut characters = name.chars();
    let first = characters.next()?;
    let valid = if first.is_ascii_alphabetic() {
        name.bytes().all(|byte| byte.is_ascii_alphabetic())
    } else {
        characters.next().is_none() && first.is_ascii()
    };
    valid.then_some(name)
}

/// Returns the ranges of `MathClass-15.txt` with their letters, in order.
fn math_class_letters(text: &str) -> Result<Vec<(u32, u32, char)>, String> {
    let mut ranges = Vec::new();
    for (number, line) in data_lines(text) {
        let problem = || format!("MathClass-15.txt line {number} is not a range and a class.");
        let (range, class) = line.split_once(';').ok_or_else(problem)?;
        let (first, last) = range
            .trim()
            .split_once("..")
            .unwrap_or((range.trim(), range.trim()));
        let mut letters = class.trim().chars();
        let (Some(first), Some(last), Some(letter), None) = (
            code_point(first),
            code_point(last),
            letters.next(),
            letters.next(),
        ) else {
            return Err(problem());
        };
        ranges.push((first, last, letter));
    }
    ranges.sort_unstable();
    Ok(ranges)
}

/// Returns the letter of `MathClass-15.txt` for a character, if it lists one.
fn letter(ranges: &[(u32, u32, char)], character: char) -> Option<char> {
    let code = u32::from(character);
    let index = ranges.partition_point(|(first, _, _)| *first <= code);
    let (_, last, letter) = ranges.get(index.checked_sub(1)?)?;
    (code <= *last).then_some(*letter)
}

/// Returns, for each command that KaTeX's `symbols.ts` defines in math mode, the character and
/// the class of its last definition, which is the one KaTeX keeps.
fn katex_symbols(text: &str) -> Result<BTreeMap<String, (Option<char>, String)>, String> {
    let definition = Regex::new(
        r#"defineSymbol\(\s*math,\s*\w+,\s*(\w+),\s*("(?:[^"\\]|\\.)*"|null),\s*"((?:[^"\\]|\\.)*)""#,
    )
    .map_err(|error| error.to_string())?;
    let mut symbols = BTreeMap::new();
    for found in definition.captures_iter(text) {
        let name = unescaped(&found[3])?;
        let Some(command) = command_name(&name) else {
            continue;
        };
        let character = match &found[2] {
            "null" => None,
            literal => {
                let characters: Vec<char> =
                    unescaped(&literal[1..literal.len() - 1])?.chars().collect();
                match characters.as_slice() {
                    [character] => Some(*character),
                    _ => None,
                }
            }
        };
        let group = match &found[1] {
            "mathord" | "textord" => "ord",
            "op" => "op",
            "accent" => "accent",
            group => group,
        };
        symbols.insert(command.to_owned(), (character, group.to_owned()));
    }
    if symbols.is_empty() {
        return Err("symbols.ts defines no symbols in math mode.".to_owned());
    }
    Ok(symbols)
}

/// Returns the text of a JavaScript string literal without its quotes.
fn unescaped(literal: &str) -> Result<String, String> {
    let mut text = String::with_capacity(literal.len());
    let mut characters = literal.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            text.push(character);
            continue;
        }
        match characters.next() {
            Some('u') => {
                let digits: String = characters.by_ref().take(4).collect();
                let decoded = code_point(&digits)
                    .filter(|_| digits.len() == 4)
                    .and_then(char::from_u32)
                    .ok_or_else(|| format!("symbols.ts has the escape \\u{digits}."))?;
                text.push(decoded);
            }
            Some(escaped) => text.push(escaped),
            None => {
                return Err(format!(
                    "symbols.ts has a string that ends in a backslash: {literal}"
                ));
            }
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::differences;

    const SYMBOLS: &str = "times\tU+00D7\tbin\n";

    #[test]
    fn a_command_that_every_file_agrees_with_has_no_differences() {
        let unicode_xml = r#"<character id="U000D7"><latex>\times</latex></character>"#;
        let katex = r#"defineSymbol(math, main, bin, "×", "\\times", true);"#;
        assert_eq!(
            differences(SYMBOLS, unicode_xml, "00D7;B\n", katex),
            Ok(String::new())
        );
    }

    #[test]
    fn a_different_character_and_class_are_listed_for_each_file() {
        let unicode_xml = r#"<character id="U02A2F"><latex>\times</latex></character>"#;
        let katex = r#"defineSymbol(math, main, rel, "⨯", "\\times", true);"#;
        assert_eq!(
            differences(SYMBOLS, unicode_xml, "00D7;N\n", katex),
            Ok("unicode.xml\t\\times\tU+00D7\tU+2A2F\n\
                MathClass-15.txt\t\\times\tbin\tN\n\
                symbols.ts\t\\times\tU+00D7\tU+2A2F\n\
                symbols.ts\t\\times\tbin\trel\n"
                .to_owned())
        );
    }

    #[test]
    fn a_command_that_no_file_lists_is_missing_from_each() {
        let unicode_xml = r#"<character id="U02A2F"><latex>\cross</latex></character>"#;
        let katex = r#"defineSymbol(math, main, bin, "⨯", "\\cross", true);"#;
        assert_eq!(
            differences(SYMBOLS, unicode_xml, "2A2F;B\n", katex),
            Ok("unicode.xml\t\\times\tU+00D7\tmissing\n\
                MathClass-15.txt\t\\times\tbin\tmissing\n\
                symbols.ts\t\\times\tU+00D7\tmissing\n"
                .to_owned())
        );
    }
}
