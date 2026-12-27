//! Compares two folders that the benchmark app's `document-geometry` scenario wrote.
//!
//! Each file lists where everything in one document lies, one item in each row, as in `line 3/12
//! end=20 x=0 y=20.25`. An item is found in the other file by its kind and place, so an item that
//! is gone or new does not move the rows after it out of step.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::io::{self, ErrorKind, Write as _};
use std::path::Path;

/// The words of an element's text that a difference shows.
const SHOWN_WORDS: usize = 5;

/// The most characters of those words, for text without spaces.
const SHOWN_CHARACTERS: usize = 40;

/// The values that are no distances, so a tolerance does not apply to them.
const EXACT_VALUES: [&str; 4] = ["end", "id", "slant", "units"];

/// Half of the last digit that a file writes, which is more than the error of a subtraction.
const HALF_DIGIT: f64 = 0.000_000_5;

/// Runs the command and returns its exit status, which is 1 when the folders differ.
pub fn run(options: &HashMap<String, String>, paths: &[String]) -> Result<u8, String> {
    let [before, after] = paths else {
        return Err("Name the folder from before the change and the one from after it.".to_owned());
    };
    let tolerance = match options.get("--tolerance") {
        Some(value) => value
            .parse()
            .ok()
            .filter(|tolerance: &f64| *tolerance >= 0.0)
            .ok_or_else(|| format!("{value} is not a distance in points."))?,
        None => 0.0,
    };
    let (before, after) = (Path::new(before), Path::new(after));
    let mut names = file_names(before)?;
    names.extend(file_names(after)?);
    if names.is_empty() {
        return Err("Neither folder holds a .txt file.".to_owned());
    }
    let mut counts = BTreeMap::new();
    let mut report = Vec::new();
    for name in &names {
        let (Some(old), Some(new)) = (text(before, name)?, text(after, name)?) else {
            report.push(format!("{name} is in only one of the folders."));
            continue;
        };
        let differences = differences(&old, &new, tolerance)
            .map_err(|row| format!("{name} has a row that this command cannot read: {row}"))?;
        for difference in differences {
            report.push(format!("{name} {difference}"));
            *counts.entry((name.as_str(), difference.kind)).or_insert(0) += 1;
        }
    }
    let files = names.len();
    if report.is_empty() {
        println!("No differences in {files} files.");
        return Ok(0);
    }
    let total = report.len();
    for ((name, kind), count) in counts {
        report.push(format!("{count:7} {kind} in {name}"));
    }
    report.push(format!("{total} differences in {files} files.\n"));
    match io::stdout().write_all(report.join("\n").as_bytes()) {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => Err(error.to_string()),
        _ => Ok(1),
    }
}

fn file_names(folder: &Path) -> Result<BTreeSet<String>, String> {
    let failure = |error| format!("{} cannot be read: {error}", folder.display());
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(folder).map_err(failure)? {
        let path = entry.map_err(failure)?.path();
        if path.extension().is_some_and(|extension| extension == "txt")
            && let Some(name) = path.file_stem()
        {
            names.insert(name.to_string_lossy().into_owned());
        }
    }
    Ok(names)
}

/// Returns the text of a file, or `None` if the folder does not hold it.
fn text(folder: &Path, name: &str) -> Result<Option<String>, String> {
    let path = folder.join(format!("{name}.txt"));
    if !path.exists() {
        return Ok(None);
    }
    fs::read_to_string(&path)
        .map(Some)
        .map_err(|error| format!("{} cannot be read: {error}", path.display()))
}

/// An item whose values differ, or that only one of the files has.
#[derive(Debug, PartialEq)]
struct Difference {
    kind: String,
    place: String,

    /// The first words of the element that the item belongs to, or nothing for an item of the
    /// document.
    words: String,

    /// The values that differ, each with its name.
    changes: String,
}

impl fmt::Display for Difference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} {}", self.kind, self.place)?;
        if !self.words.is_empty() {
            write!(formatter, " \"{}\"", self.words)?;
        }
        write!(formatter, ": {}", self.changes)
    }
}

/// One row, with its values in the order of the file.
struct Row<'a> {
    kind: &'a str,
    place: &'a str,
    values: Vec<(&'a str, &'a str)>,
}

impl<'a> Row<'a> {
    fn read(row: &'a str) -> Option<Self> {
        let (kind, rest) = row.split_once(' ')?;
        let (place, mut rest) = rest.split_once(' ').unwrap_or((rest, ""));
        let mut values = Vec::new();
        while !rest.is_empty() {
            let (name, value) = rest.split_once('=')?;
            let end = value_end(value)?;
            values.push((name, &value[..end]));
            rest = value[end..].trim_start_matches(' ');
        }
        Some(Self {
            kind,
            place,
            values,
        })
    }

    fn value(&self, name: &str) -> Option<&'a str> {
        self.values
            .iter()
            .find_map(|(other, value)| (*other == name).then_some(*value))
    }
}

/// Returns where a value ends that starts a text, which is at a space outside quotation marks.
fn value_end(text: &str) -> Option<usize> {
    if !text.starts_with('"') {
        return Some(text.find(' ').unwrap_or(text.len()));
    }
    let mut is_escaped = false;
    for (index, byte) in text.bytes().enumerate().skip(1) {
        match byte {
            _ if is_escaped => is_escaped = false,
            b'\\' => is_escaped = true,
            b'"' => return Some(index + 1),
            _ => {}
        }
    }
    None
}

/// The kind and the place of an item, and its count where several items share both.
type Key<'a> = (&'a str, &'a str, usize);

/// The rows of a file.
struct Items<'a> {
    /// The keys in the order of the file.
    order: Vec<Key<'a>>,

    rows: HashMap<Key<'a>, Row<'a>>,
}

impl<'a> Items<'a> {
    /// Reads the text of a file, or returns the first row that has another form.
    fn read(text: &'a str) -> Result<Self, String> {
        let mut order = Vec::new();
        let mut rows = HashMap::new();
        let mut counts = HashMap::new();
        for line in text.lines() {
            let row = Row::read(line).ok_or_else(|| line.to_owned())?;
            let count = counts.entry((row.kind, row.place)).or_insert(0);
            let key = (row.kind, row.place, *count);
            *count += 1;
            order.push(key);
            rows.insert(key, row);
        }
        Ok(Self { order, rows })
    }
}

/// Returns the items that differ by more than a tolerance in points, in the order of the first
/// file and then of the second one.
fn differences(before: &str, after: &str, tolerance: f64) -> Result<Vec<Difference>, String> {
    let old = Items::read(before)?;
    let new = Items::read(after)?;
    let words = |(kind, place, _): Key| {
        if matches!(kind, "reply" | "step") {
            return String::new();
        }
        let unit = ("unit", place.split('/').next().unwrap_or(place), 0);
        let text = old.rows.get(&unit).or(new.rows.get(&unit));
        first_words(text.and_then(|row| row.value("text")).unwrap_or_default())
    };
    let mut found = Vec::new();
    let mut add = |key: Key, changes: String| {
        found.push(Difference {
            kind: key.0.to_owned(),
            place: key.1.to_owned(),
            words: words(key),
            changes,
        });
    };
    for key in old.order {
        let Some(new_row) = new.rows.get(&key) else {
            add(key, "only before".to_owned());
            continue;
        };
        let changes = changes(&old.rows[&key], new_row, tolerance);
        if !changes.is_empty() {
            add(key, changes.join(", "));
        }
    }
    for key in new.order {
        if !old.rows.contains_key(&key) {
            add(key, "only after".to_owned());
        }
    }
    Ok(found)
}

fn changes(old: &Row, new: &Row, tolerance: f64) -> Vec<String> {
    let mut changes = Vec::new();
    for (name, value) in &old.values {
        let other = new.value(name).unwrap_or("nothing");
        let tolerance = if EXACT_VALUES.contains(name) {
            0.0
        } else {
            tolerance
        };
        if !is_same(value, other, tolerance) {
            changes.push(format!("{name} {value} -> {other}"));
        }
    }
    for (name, value) in &new.values {
        if old.value(name).is_none() {
            changes.push(format!("{name} nothing -> {value}"));
        }
    }
    changes
}

fn is_same(old: &str, new: &str, tolerance: f64) -> bool {
    old == new
        || match (old.parse::<f64>(), new.parse::<f64>()) {
            (Ok(old), Ok(new)) => (old - new).abs() <= tolerance + HALF_DIGIT,
            _ => false,
        }
}

/// Returns the start of a quoted text without its quotation marks.
fn first_words(quoted: &str) -> String {
    let text = quoted.trim_matches('"');
    let words: Vec<&str> = text.split(' ').take(SHOWN_WORDS).collect();
    let shown: String = words.join(" ").chars().take(SHOWN_CHARACTERS).collect();
    shown.trim_end_matches('\\').to_owned()
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::differences;

    const BEFORE: &str = indoc! {r#"
        reply 0 height=60.5
        unit 0 above=0 height=20 text="A first line"
        line 0/0 end=12 x=0 height=20
        unit 1 above=8 height=32.5 text="say \"x = 1\" and go on after that"
        line 1/0 end=20 x=0 height=16.25
        line 1/20 end=30 x=0 height=16.25
    "#};

    fn shown(before: &str, after: &str, tolerance: f64) -> Vec<String> {
        differences(before, after, tolerance)
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn equal_files_have_no_differences() {
        assert_eq!(shown(BEFORE, BEFORE, 0.0), [""; 0]);
    }

    #[test]
    fn a_number_differs_only_past_the_tolerance() {
        let after = BEFORE.replace("end=30 x=0", "end=30 x=0.01");
        assert_eq!(shown(BEFORE, &after, 0.01), [""; 0]);
        assert_eq!(
            shown(BEFORE, &after, 0.0),
            [r#"line 1/20 "say \"x = 1\" and": x 0 -> 0.01"#]
        );
    }

    #[test]
    fn a_number_that_differs_by_the_tolerance_is_the_same() {
        assert_eq!(shown("line 0/0 x=1", "line 0/0 x=1.01", 0.01), [""; 0]);
    }

    #[test]
    fn a_value_that_is_no_distance_differs_whatever_the_tolerance() {
        assert_eq!(
            shown(
                "glyph 0/0/0 id=42 slant=0.2 x=1",
                "glyph 0/0/0 id=43 slant=0.3 x=2",
                5.0
            ),
            ["glyph 0/0/0: id 42 -> 43, slant 0.2 -> 0.3"]
        );
    }

    #[test]
    fn items_pair_by_their_place_and_not_by_their_row() {
        let after = BEFORE.replace(
            "line 0/0 end=12",
            "line 0/0 end=7 x=0 height=20\nline 0/7 end=12",
        );
        assert_eq!(
            shown(BEFORE, &after, 0.0),
            [
                r#"line 0/0 "A first line": end 12 -> 7"#,
                r#"line 0/7 "A first line": only after"#,
            ]
        );
    }

    #[test]
    fn items_that_share_a_place_pair_in_order() {
        let before = "link 0/0 x=1\nlink 0/0 x=2\n";
        let after = "link 0/0 x=1\nlink 0/0 x=3\nlink 0/0 x=4\n";
        assert_eq!(
            shown(before, after, 0.0),
            ["link 0/0: x 2 -> 3", "link 0/0: only after"]
        );
    }

    #[test]
    fn a_text_differs_whatever_the_tolerance() {
        let after = BEFORE.replace("A first line", "A first word");
        assert_eq!(
            shown(BEFORE, &after, 100.0),
            [r#"unit 0 "A first line": text "A first line" -> "A first word""#]
        );
    }

    #[test]
    fn a_row_of_another_form_is_an_error() {
        assert_eq!(
            differences("line 0/0 x", BEFORE, 0.0),
            Err("line 0/0 x".to_owned())
        );
        assert!(differences("unit 0 text=\"open", BEFORE, 0.0).is_err());
    }
}
