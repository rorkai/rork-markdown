//! Text that keeps its meaning inside Markdown.

use std::borrow::Cow;

/// Puts `first` and a space before the first line and `others` and a space before each other one.
///
/// An empty line gets no space, so `first` stands alone on it. It gets `others` too, unless that is
/// only the indentation of the lines after a marker.
pub(super) fn indent(text: &str, first: &str, others: &str) -> String {
    let lines = text.split('\n').enumerate().map(|(position, line)| {
        let start = if position == 0 { first } else { others };
        if line.is_empty() {
            start.trim_start_matches(' ').to_owned()
        } else {
            format!("{start} {line}")
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Puts the marker of a list item before its text.
///
/// A first line of three or more equal `-` or `*` marks would be a thematic break and not a list. In
/// the `- - -` of empty items inside each other, the last bullet goes on the next line. In the
/// `- ---` of an item that starts with a break, the break gets other marks.
pub(super) fn list_item(text: &str, marker: &str) -> String {
    let indentation = " ".repeat(marker.len());
    let (first_line, others) = text.split_at(text.find('\n').unwrap_or(text.len()));
    if !is_thematic_break(&format!("{marker} {first_line}")) {
        return indent(text, marker, &indentation);
    }
    let text = if is_thematic_break(first_line) {
        format!("___{others}")
    } else {
        let (above, last) = first_line.split_at(first_line.rfind(marker).unwrap_or(0));
        let above_last = " ".repeat(above.len());
        format!("{}\n{above_last}{last}{others}", above.trim_end())
    };
    indent(&text, marker, &indentation)
}

/// Returns whether a line holds at least three equal marks and nothing else but white space.
fn is_thematic_break(line: &str) -> bool {
    let mut marks = line.chars().filter(|character| !character.is_whitespace());
    let first = marks.next();
    matches!(first, Some('-' | '*' | '_'))
        && marks.clone().all(|mark| Some(mark) == first)
        && marks.count() >= 2
}

/// Puts text between fences that none of its lines closes.
pub(super) fn fenced(text: &str, info: &str) -> String {
    let mark = if info.contains('`') { '~' } else { '`' };
    let fence = mark
        .to_string()
        .repeat((longest_run(mark, text) + 1).max(3));
    let end = if text.is_empty() { "" } else { "\n" };
    format!("{fence}{info}\n{text}{end}{fence}")
}

/// Puts a part of a line of code between delimiters that the code does not hold.
pub(super) fn code_span(text: &str) -> String {
    let mark = "`".repeat(longest_run('`', text) + 1);
    let starts_and_ends_with_space = text.starts_with(' ') && text.ends_with(' ');
    let needs_spaces = text.starts_with('`') || text.ends_with('`') || starts_and_ends_with_space;
    let space = if needs_spaces && text.contains(|character| character != ' ') {
        " "
    } else {
        ""
    };
    format!("{mark}{space}{text}{space}{mark}")
}

fn longest_run(mark: char, text: &str) -> usize {
    text.split(|character| character != mark)
        .map(|run| run.chars().count())
        .max()
        .unwrap_or(0)
}

/// Returns Markdown that shows text as it is inside a paragraph.
pub(super) fn escaped(text: &str) -> String {
    escaping("\\`*_[]<~&$", text)
}

/// Returns a paragraph that shows text as it is.
pub(super) fn escaped_lines(text: &str) -> String {
    let text = escaped(text);
    let lines = text.split('\n').enumerate().map(|(index, line)| {
        let line = line.trim();
        if index > 0 && is_table_delimiter(line) {
            return Cow::Owned(format!("\\{line}"));
        }
        escaping_block_start(line, index > 0 && line.starts_with('='))
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Returns whether a line makes a table of the line above it.
fn is_table_delimiter(line: &str) -> bool {
    line.contains('-') && line.contains(['|', ':']) && line.chars().all(|c| "|:- \t".contains(c))
}

/// Puts a backslash before each of some characters.
pub(super) fn escaping(characters: &str, text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if characters.contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// Changes a line of a paragraph that would start another block, so that it only shows its text.
///
/// The line has no white space at its start. `is_continuation` tells whether it follows another
/// line of the paragraph. A line that needs a backslash gets one, or one for each tilde of a fence,
/// because the others could strike the text through. The start of a display formula is an escaped
/// bracket already, so it becomes a character reference.
pub(super) fn escaping_block_start(line: &str, is_continuation: bool) -> Cow<'_, str> {
    let Some(first) = line.chars().next() else {
        return Cow::Borrowed(line);
    };
    if let Some(rest) = line.strip_prefix("\\[") {
        return Cow::Owned(format!("&#91;{rest}"));
    }
    let after = line.trim_start_matches(first);
    let run = (line.len() - after.len()) / first.len_utf8();
    let holds_one_mark = line
        .chars()
        .all(|character| character == first || character.is_whitespace());
    let starts_block = match first {
        '#' => run <= 6 && ends_marker(after),
        '>' => true,
        '~' => run >= 3,
        '`' => run >= 3 && !after.contains('`'),
        '+' => ends_marker(&line[1..]),
        '-' | '*' => ends_marker(&line[1..]) || holds_one_mark,
        '_' => holds_one_mark,
        '=' => is_continuation && holds_one_mark,
        '[' => !is_continuation && starts_definition(line),
        _ => false,
    };
    if starts_block && first == '~' {
        return Cow::Owned(format!("{}{after}", "\\~".repeat(run)));
    }
    if starts_block {
        return Cow::Owned(format!("\\{line}"));
    }
    let after = line.trim_start_matches(|character: char| character.is_ascii_digit());
    let (digits, rest) = line.split_at(line.len() - after.len());
    let is_marker = (1..=9).contains(&digits.len())
        && (!is_continuation || digits.parse() == Ok(1))
        && rest.starts_with(['.', ')'])
        && ends_marker(&rest[1..]);
    if is_marker {
        return Cow::Owned(format!("{digits}\\{rest}"));
    }
    Cow::Borrowed(line)
}

/// Returns whether the text after a mark lets the mark start a block.
fn ends_marker(after: &str) -> bool {
    after.chars().next().is_none_or(char::is_whitespace)
}

/// Returns whether a line starts with a label in brackets and a colon, as the definition of a link
/// does.
fn starts_definition(line: &str) -> bool {
    let mut characters = line.chars().skip(1);
    while let Some(character) = characters.next() {
        match character {
            '\\' => {
                characters.next();
            }
            '[' => return false,
            ']' => return characters.next() == Some(':'),
            _ => {}
        }
    }
    false
}
