use comrak::Arena;

use crate::finding::Finding;
use crate::prose::{self, ProseKind};
use crate::{conventional_commit, markdown, text};

const GIT_WRITTEN_PREFIXES: [&str; 6] = [
    "Merge ",
    "Revert \"",
    "Reapply \"",
    "fixup! ",
    "squash! ",
    "amend! ",
];

const SCISSORS: &str = "# ------------------------ >8 ------------------------";

/// Returns the problems in a commit message, in the order of the lines they are on.
///
/// Subjects that Git writes itself, such as those of merges, reverts and fixups, skip the
/// Conventional Commits rule. The body is read as Markdown, so indented and fenced code is not
/// prose.
///
/// `is_editor_template` says whether the text is the file Git passes to the `commit-msg` hook.
/// Everything below its scissors line is Git's, and Git removes its lines that start with `#` when
/// it opened an editor, so no rule reads either. A message read from `git log` is checked whole,
/// because all of it lands in `main`.
pub fn findings(message: &str, path: &str, is_editor_template: bool) -> Vec<Finding> {
    let mut lines = Vec::new();
    for line in text::lines(message) {
        if is_editor_template && line.starts_with(SCISSORS) {
            break;
        }
        if is_editor_template && line.starts_with('#') {
            lines.push(String::new());
        } else {
            lines.push(line);
        }
    }
    let Some(subject_index) = lines.iter().position(|line| !text::is_blank(line)) else {
        return vec![Finding::new(path, 1, "The commit message is empty.")];
    };
    let mut findings = Vec::new();
    let subject = &lines[subject_index];
    if !GIT_WRITTEN_PREFIXES
        .iter()
        .any(|prefix| subject.starts_with(prefix))
    {
        findings.extend(
            conventional_commit::problems(subject)
                .into_iter()
                .map(|message| Finding::new(path, subject_index + 1, message)),
        );
    }
    let body_index = subject_index + 1;
    if lines
        .get(body_index)
        .is_some_and(|line| !text::is_blank(line))
    {
        findings.push(Finding::new(
            path,
            body_index + 1,
            "Leave a blank line between the subject and the body.",
        ));
    }
    let body = lines.get(body_index..).unwrap_or_default().join("\n");
    let arena = Arena::new();
    let document = markdown::parse(&arena, &body, false);
    findings.extend(prose::findings(
        &markdown::prose_blocks(document),
        ProseKind::CommitMessage,
        path,
        body_index,
    ));
    findings.sort_by_key(|finding| finding.line);
    findings
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::findings;
    use crate::test_support::{NO_LINES, Sample, TemporaryRepository};

    const REJECTED: [Sample; 4] = [
        Sample {
            name: "A subject without a type and a semicolon in the body",
            text: indoc! {"
                Added rendering.

                This adds rendering; it is fast.
            "},
            lines: &[1, 3],
        },
        Sample {
            name: "A semicolon in the subject and a label in the body",
            text: indoc! {"
                fix: preserve spaces; skip wrapping

                The default wrapped lines at the view width.

                Reason: we changed the default.
            "},
            lines: &[1, 5],
        },
        Sample {
            name: "A body that starts on the second line",
            text: indoc! {"
                fix: a heading keeps its size
                The size came from the wrong style.
            "},
            lines: &[2],
        },
        Sample {
            name: "A trailer token before the last paragraph",
            text: indoc! {"
                fix: a heading keeps its size

                Signed-off-by: Example Author <author@example.com>

                The size came from the wrong style.
            "},
            lines: &[3],
        },
    ];

    const ACCEPTED: [Sample; 4] = [
        Sample {
            name: "A subject and a body in sentences",
            text: indoc! {"
                feat: a heading renders at its Dynamic Type size

                Headings used a fixed point size, so they did not grow with the text
                size setting. They now use the text style of their level.
            "},
            lines: &[],
        },
        Sample {
            name: "Code in a fence and a trailer",
            text: indoc! {r#"
                fix: a table cell keeps its link on the first tap

                The example below used to fail the prose check.

                ```swift
                let a = "a;b"
                ```

                Signed-off-by: Example Author <author@example.com>
            "#},
            lines: &[],
        },
        Sample {
            name: "A scope with capital letters",
            text: "fix(iOS): a heading keeps its size\n",
            lines: &[],
        },
        Sample {
            name: "A merge subject that Git wrote",
            text: "Merge branch 'main' into feature\n",
            lines: &[],
        },
    ];

    fn lines(message: &str, is_editor_template: bool) -> Vec<usize> {
        findings(message, "commit message", is_editor_template)
            .iter()
            .map(|finding| finding.line)
            .collect()
    }

    #[test]
    fn rejects_a_message_that_breaks_a_rule() {
        for sample in REJECTED {
            assert_eq!(lines(sample.text, false), sample.lines, "{}", sample.name);
        }
    }

    #[test]
    fn accepts_a_message_that_follows_the_rules() {
        for sample in ACCEPTED {
            assert_eq!(lines(sample.text, false), sample.lines, "{}", sample.name);
        }
    }

    #[test]
    fn the_hook_ignores_the_lines_git_removes_from_the_editor_template() {
        let message = indoc! {"
            fix: a heading keeps its size

            # Please enter the commit message; lines starting with '#' are ignored.
            # ------------------------ >8 ------------------------
            Status: everything below the scissors line is dropped; Git never stores it."};
        assert_eq!(lines(message, true), NO_LINES);
        assert_ne!(lines(message, false), NO_LINES);
    }

    #[test]
    fn a_merge_commit_in_the_range_is_checked() {
        let temporary = TemporaryRepository::new();
        temporary.write("A\n", "a.txt");
        temporary.git(&["add", "."]);
        temporary.git(&["commit", "--quiet", "-m", "feat: a"]);
        temporary.git(&["switch", "--quiet", "-c", "feature"]);
        temporary.write("B\n", "b.txt");
        temporary.git(&["add", "."]);
        temporary.git(&["commit", "--quiet", "-m", "feat: b"]);
        temporary.git(&["switch", "--quiet", "main"]);
        temporary.write("C\n", "c.txt");
        temporary.git(&["add", "."]);
        temporary.git(&["commit", "--quiet", "-m", "feat: c"]);
        temporary.git(&["switch", "--quiet", "feature"]);
        temporary.git(&[
            "merge",
            "--quiet",
            "--no-ff",
            "main",
            "-m",
            "Merge branch 'main' into feature",
            "-m",
            "The merge keeps both files; neither changes.",
        ]);
        let commits = temporary
            .repository()
            .commits(&["main~1..feature".to_owned()])
            .unwrap();
        let lines: Vec<usize> = commits
            .iter()
            .flat_map(|(id, message)| findings(message, &format!("commit {id}"), false))
            .map(|finding| finding.line)
            .collect();
        assert_eq!(commits.len(), 3);
        assert_eq!(lines, [3]);
    }
}
