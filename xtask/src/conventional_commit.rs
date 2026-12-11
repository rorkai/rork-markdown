use std::sync::LazyLock;

use regex::Regex;

use crate::{prose, text};

/// The types a subject may start with.
pub const TYPES: [&str; 11] = [
    "build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style", "test",
];

/// The longest subject, in characters, that fits in `git log --oneline` and a GitHub title.
pub const MAXIMUM_LENGTH: usize = 72;

static SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
    text::pattern(r"^(?<type>[a-z]+)(?:\([A-Za-z0-9._/-]+\))?!?: (?<summary>\S.*)$")
});

/// Returns a message for each Conventional Commits rule the subject breaks, or an empty vector.
///
/// The summary after the type also follows the punctuation rules of the prose check.
pub fn problems(subject: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let type_list = TYPES.join(", ");
    if let Some(captures) = SUBJECT.captures(subject) {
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
