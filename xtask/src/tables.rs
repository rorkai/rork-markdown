//! Writes the core's character tables from pinned copies of the Unicode Character Database and of
//! the HTML Standard's named character references, as `make tables` does.
//!
//! The output is a Rust module of sorted static arrays that the core's `characters` module
//! searches. Every character is written as a `\u{…}` escape, so the module stays ASCII and its
//! bytes depend only on the data.

use std::fmt::Write as _;

use regex::Regex;

/// Inclusive ranges of code points, in order.
type Ranges = Vec<(u32, u32)>;

/// The data files that the tables come from, already read into memory.
pub struct Sources<'a> {
    /// The text of `extracted/DerivedGeneralCategory.txt`.
    pub categories: &'a str,
    /// The text of `CaseFolding.txt`.
    pub case_folding: &'a str,
    /// The text of the HTML Standard's `entities.json`.
    pub entities: &'a str,
    /// The text of `auxiliary/GraphemeBreakProperty.txt`.
    pub grapheme_breaks: &'a str,
    /// The text of `EastAsianWidth.txt`.
    pub east_asian_widths: &'a str,
}

/// Returns the Rust module that holds the tables, or a message that names the line it could not
/// read.
pub fn module(sources: &Sources<'_>) -> Result<String, String> {
    let (punctuation, space_separators, word_parts) = categories(sources.categories)?;
    let case_folding = case_folding(sources.case_folding)?;
    let entities = entities(sources.entities)?;
    let prepend = prepend(sources.grapheme_breaks)?;
    let wide = wide(sources.east_asian_widths)?;
    let mut module = String::from(
        "//! The tables behind `characters`, which `make tables` writes from the pinned data that\n\
         //! `NOTICE` names. Change the generator in `xtask/src/tables.rs` instead of this file.\n",
    );
    write_ranges(
        &mut module,
        "PUNCTUATION",
        "The characters in the Unicode general categories P and S, as inclusive ranges in order.",
        &punctuation,
    );
    write_ranges(
        &mut module,
        "SPACE_SEPARATORS",
        "The characters in the Unicode general category Zs, as inclusive ranges in order.",
        &space_separators,
    );
    write_ranges(
        &mut module,
        "WORD_PARTS",
        "The characters in the Unicode general categories Lt, N, M and Cf, as inclusive ranges in \
         order.",
        &word_parts,
    );
    write_ranges(
        &mut module,
        "PREPEND",
        "The characters whose `Grapheme_Cluster_Break` is Prepend, as inclusive ranges in order.",
        &prepend,
    );
    write_ranges(
        &mut module,
        "WIDE",
        "The characters whose `East_Asian_Width` is Wide or Fullwidth, as inclusive ranges in order.",
        &wide,
    );
    let _ = write!(
        module,
        "\n/// The full case folding of each character that does not fold to itself, in order of the\n\
         /// character.\n\
         pub(super) static CASE_FOLDING: [(&str, &str); {}] = [\n",
        case_folding.len()
    );
    for (character, folding) in &case_folding {
        let _ = writeln!(
            module,
            "    ({}, {}),",
            string_literal(&character.to_string()),
            string_literal(folding)
        );
    }
    module.push_str("];\n");
    let _ = write!(
        module,
        "\n/// Each named character reference that ends in a semicolon, without its `&` and `;`, with the\n\
         /// text it stands for, in byte order of the names.\n\
         pub(super) static ENTITIES: [(&str, &str); {}] = [\n",
        entities.len()
    );
    for (name, text) in &entities {
        let _ = writeln!(module, "    (\"{name}\", {}),", string_literal(text));
    }
    module.push_str("];\n");
    Ok(module)
}

/// Returns the ranges of the categories P and S, the ranges of the category Zs, and the ranges of
/// the categories Lt, N, M and Cf.
fn categories(text: &str) -> Result<(Ranges, Ranges, Ranges), String> {
    let mut punctuation = Vec::new();
    let mut space_separators = Vec::new();
    let mut word_parts = Vec::new();
    for (number, line) in data_lines(text) {
        let problem =
            || format!("DerivedGeneralCategory.txt line {number} is not a range and a category.");
        let (range, category) = line.split_once(';').ok_or_else(problem)?;
        let (first, last) = range
            .trim()
            .split_once("..")
            .unwrap_or((range.trim(), range.trim()));
        let range = (
            code_point(first).ok_or_else(problem)?,
            code_point(last).ok_or_else(problem)?,
        );
        match category.trim() {
            "Zs" => space_separators.push(range),
            "Lt" | "Cf" => word_parts.push(range),
            category if category.starts_with(['P', 'S']) => punctuation.push(range),
            category if category.starts_with(['N', 'M']) => word_parts.push(range),
            _ => {}
        }
    }
    if punctuation.is_empty() || space_separators.is_empty() || word_parts.is_empty() {
        return Err(
            "DerivedGeneralCategory.txt lists no punctuation, no space separators or no marks."
                .to_owned(),
        );
    }
    Ok((
        merged(punctuation),
        merged(space_separators),
        merged(word_parts),
    ))
}

/// Returns the ranges of the characters whose `Grapheme_Cluster_Break` is Prepend.
fn prepend(text: &str) -> Result<Ranges, String> {
    let mut ranges = Vec::new();
    for (number, line) in data_lines(text) {
        let problem =
            || format!("GraphemeBreakProperty.txt line {number} is not a range and a value.");
        let (range, value) = line.split_once(';').ok_or_else(problem)?;
        if value.trim() != "Prepend" {
            continue;
        }
        let (first, last) = range
            .trim()
            .split_once("..")
            .unwrap_or((range.trim(), range.trim()));
        ranges.push((
            code_point(first).ok_or_else(problem)?,
            code_point(last).ok_or_else(problem)?,
        ));
    }
    if ranges.is_empty() {
        return Err("GraphemeBreakProperty.txt lists no Prepend characters.".to_owned());
    }
    Ok(merged(ranges))
}

/// Returns the ranges of the characters whose `East_Asian_Width` is Wide or Fullwidth.
fn wide(text: &str) -> Result<Ranges, String> {
    let mut ranges = Vec::new();
    for (number, line) in data_lines(text) {
        let problem = || format!("EastAsianWidth.txt line {number} is not a range and a width.");
        let (range, width) = line.split_once(';').ok_or_else(problem)?;
        if !matches!(width.trim(), "W" | "F") {
            continue;
        }
        let (first, last) = range
            .trim()
            .split_once("..")
            .unwrap_or((range.trim(), range.trim()));
        ranges.push((
            code_point(first).ok_or_else(problem)?,
            code_point(last).ok_or_else(problem)?,
        ));
    }
    if ranges.is_empty() {
        return Err("EastAsianWidth.txt lists no Wide or Fullwidth characters.".to_owned());
    }
    Ok(merged(ranges))
}

/// Returns the common and full case foldings, which the statuses C and F mark, in order.
fn case_folding(text: &str) -> Result<Vec<(char, String)>, String> {
    let mut foldings = Vec::new();
    for (number, line) in data_lines(text) {
        let problem =
            || format!("CaseFolding.txt line {number} is not a code, a status and a mapping.");
        let fields: Vec<&str> = line.split(';').map(str::trim).collect();
        let [code, status, mapping, ..] = fields.as_slice() else {
            return Err(problem());
        };
        if !matches!(*status, "C" | "F") {
            continue;
        }
        let character = code_point(code)
            .and_then(char::from_u32)
            .ok_or_else(problem)?;
        let folding = mapping
            .split_whitespace()
            .map(|code| code_point(code).and_then(char::from_u32))
            .collect::<Option<String>>()
            .ok_or_else(problem)?;
        foldings.push((character, folding));
    }
    if foldings.is_empty() {
        return Err("CaseFolding.txt lists no foldings with the status C or F.".to_owned());
    }
    foldings.sort_unstable();
    Ok(foldings)
}

/// Returns the named character references that end in a semicolon, in byte order of the names.
fn entities(text: &str) -> Result<Vec<(String, String)>, String> {
    let Ok(entry) = Regex::new(r#"^\s*"&([A-Za-z0-9]+)(;?)": \{ "codepoints": \[([0-9, ]+)\]"#)
    else {
        return Err("The pattern for an entry of entities.json does not compile.".to_owned());
    };
    let mut entities = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if !line.trim_start().starts_with("\"&") {
            continue;
        }
        let problem = || {
            format!(
                "entities.json line {} is not a name and its code points.",
                index + 1
            )
        };
        let captures = entry.captures(line).ok_or_else(problem)?;
        if captures[2].is_empty() {
            continue;
        }
        let characters = captures[3]
            .split(',')
            .map(|code| code.trim().parse().ok().and_then(char::from_u32))
            .collect::<Option<String>>()
            .ok_or_else(problem)?;
        entities.push((captures[1].to_owned(), characters));
    }
    if entities.is_empty() {
        return Err("entities.json holds no names that end in a semicolon.".to_owned());
    }
    entities.sort_unstable();
    Ok(entities)
}

/// Returns each line that holds data, numbered from 1, with its comment removed.
pub(crate) fn data_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().filter_map(|(index, line)| {
        let data = line.split_once('#').map_or(line, |(data, _)| data).trim();
        (!data.is_empty()).then_some((index + 1, data))
    })
}

pub(crate) fn code_point(hex: &str) -> Option<u32> {
    u32::from_str_radix(hex.trim(), 16).ok()
}

/// Sorts ranges and joins the ones that touch or overlap.
fn merged(mut ranges: Ranges) -> Ranges {
    ranges.sort_unstable();
    let mut merged: Ranges = Vec::with_capacity(ranges.len());
    for (first, last) in ranges {
        match merged.last_mut() {
            Some(previous) if first <= previous.1.saturating_add(1) => {
                previous.1 = previous.1.max(last);
            }
            _ => merged.push((first, last)),
        }
    }
    merged
}

fn write_ranges(module: &mut String, name: &str, documentation: &str, ranges: &[(u32, u32)]) {
    let _ = write!(
        module,
        "\n/// {documentation}\npub(super) static {name}: [(char, char); {}] = [\n",
        ranges.len()
    );
    for (first, last) in ranges {
        let _ = writeln!(module, "    ('\\u{{{first:x}}}', '\\u{{{last:x}}}'),");
    }
    module.push_str("];\n");
}

pub(crate) fn character_literal(character: char) -> String {
    format!("'\\u{{{:x}}}'", u32::from(character))
}

fn string_literal(text: &str) -> String {
    let mut literal = String::from("\"");
    for character in text.chars() {
        let _ = write!(literal, "\\u{{{:x}}}", u32::from(character));
    }
    literal.push('"');
    literal
}

#[cfg(test)]
mod tests {
    use super::{Sources, case_folding, categories, entities, module};

    #[test]
    fn joins_touching_ranges_of_punctuation_and_keeps_space_separators_apart() {
        let text = "# A header\n\n0021..0023    ; Po # ! to #\n0024          ; Sc # $\n0030..0039    ; Nd # digits\n0020          ; Zs # SPACE\n00A0          ; Zs # NO-BREAK SPACE\n0300..036F    ; Mn # combining marks\n01C5          ; Lt # TITLECASE DZ\n200D          ; Cf # ZERO WIDTH JOINER\n";
        let (punctuation, space_separators, word_parts) = categories(text).unwrap();
        assert_eq!(punctuation, [(0x21, 0x24)]);
        assert_eq!(space_separators, [(0x20, 0x20), (0xA0, 0xA0)]);
        assert_eq!(
            word_parts,
            [
                (0x30, 0x39),
                (0x1C5, 0x1C5),
                (0x300, 0x36F),
                (0x200D, 0x200D)
            ]
        );
    }

    #[test]
    fn keeps_common_and_full_foldings_and_skips_simple_and_turkic_ones() {
        let text = "0041; C; 0061; # A\n00DF; F; 0073 0073; # SHARP S\n1E9E; F; 0073 0073; # CAPITAL SHARP S\n1E9E; S; 00DF; # CAPITAL SHARP S\n0049; T; 0131; # I\n";
        assert_eq!(
            case_folding(text).unwrap(),
            [
                ('A', "a".to_owned()),
                ('ß', "ss".to_owned()),
                ('ẞ', "ss".to_owned())
            ]
        );
    }

    #[test]
    fn keeps_names_that_end_in_a_semicolon_with_every_code_point() {
        let text = "{\n  \"&AMP\": { \"codepoints\": [38], \"characters\": \"\\u0026\" },\n  \"&AMP;\": { \"codepoints\": [38], \"characters\": \"\\u0026\" },\n  \"&ngE;\": { \"codepoints\": [8807, 824], \"characters\": \"\\u2267\\u0338\" }\n}\n";
        assert_eq!(
            entities(text).unwrap(),
            [
                ("AMP".to_owned(), "&".to_owned()),
                ("ngE".to_owned(), "\u{2267}\u{338}".to_owned())
            ]
        );
    }

    #[test]
    fn rejects_a_line_it_cannot_read() {
        let sources = Sources {
            categories: "0021..0023    ; Po\n0020 ; Zs\nnot a range\n",
            case_folding: "0041; C; 0061;\n",
            entities: "\"&amp;\": { \"codepoints\": [38] }\n",
            grapheme_breaks: "0600..0605    ; Prepend\n",
            east_asian_widths: "1100..115F     ; W\n",
        };
        assert_eq!(
            module(&sources).unwrap_err(),
            "DerivedGeneralCategory.txt line 3 is not a range and a category."
        );
        assert_eq!(
            entities("{\n  \"&amp;\": { \"codepoints\": [38] },\n  \"&a b;\": { \"codepoints\": [38] }\n}\n")
                .unwrap_err(),
            "entities.json line 3 is not a name and its code points."
        );
    }
}
