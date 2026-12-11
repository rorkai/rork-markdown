use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::{prose, text};

/// The types a subject may start with.
pub const TYPES: [&str; 11] = [
    "build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style", "test",
];

/// The longest subject, in characters, that fits in `git log --oneline` and a GitHub title.
pub const MAXIMUM_LENGTH: usize = 72;

static SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
    text::pattern(
        r"^(?<type>[a-z]+)(?:\([A-Za-z0-9._/-]+\))?!?: (?<summary>\S[^\n\x0B\x0C\r\x{85}\x{2028}\x{2029}]*)$",
    )
});

/// Returns a message for each Conventional Commits rule the subject breaks, or an empty vector.
///
/// The summary after the type also follows the punctuation rules of the prose check. A subject
/// holds one line, so any Unicode line break fails it, and the space before the summary is a
/// character of its own, so a combining mark or a joiner after it fails it too.
pub fn problems(subject: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let type_list = TYPES.join(", ");
    let captures = SUBJECT.captures(subject).filter(|captures| {
        captures.name("summary").is_some_and(|summary| {
            subject
                .grapheme_indices(true)
                .any(|(index, _)| index == summary.start())
        })
    });
    if let Some(captures) = captures {
        let kind = &captures["type"];
        let summary = &captures["summary"];
        if !TYPES.contains(&kind) {
            problems.push(format!(
                "\"{kind}\" is not a commit type. Use one of {type_list}."
            ));
        }
        if text::ends_with_character(summary, ".") {
            problems.push("End the summary without a full stop.".to_owned());
        }
        problems.extend(
            prose::punctuation_problems(summary)
                .into_iter()
                .map(str::to_owned),
        );
    } else {
        problems.push(format!(
            "Write the subject as a type, a colon, one space and a summary, as in \"fix: a link in \
             a table cell opens on the first tap\". The types are {type_list}."
        ));
    }
    let length = text::character_count(subject);
    if length > MAXIMUM_LENGTH {
        problems.push(format!(
            "The subject is {length} characters. Keep it to {MAXIMUM_LENGTH} so it fits in git \
             log and in a pull request title."
        ));
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::problems;

    #[test]
    fn rejects_a_line_break_or_a_mark_joined_to_the_space_before_the_summary() {
        let subjects = [
            "fix: one\u{2028}two",
            "fix: one\u{2029}two",
            "fix: one\u{85}two",
            "fix: one\rtwo",
            "fix: one\u{B}two",
            "fix: one\u{C}two",
            "fix: \u{301}a heading",
            "fix: \u{200D}a heading",
        ];
        for subject in subjects {
            let problems = problems(subject);
            assert_eq!(problems.len(), 1, "{subject:?}");
            assert!(
                problems[0].starts_with("Write the subject as a type"),
                "{subject:?}"
            );
        }
        assert_eq!(
            problems("fix: a\u{200D}heading keeps its size\u{301}"),
            [] as [String; 0]
        );
    }
}
