use std::sync::LazyLock;

use comrak::Arena;
use comrak::nodes::NodeValue;
use regex::Regex;

use crate::finding::Finding;
use crate::markdown::{self, Node};
use crate::prose::{self, ProseKind};
use crate::{conventional_commit, text};

/// The section headings every description has, in this order.
pub const REQUIRED_SECTIONS: [&str; 3] = ["Problem", "Solution", "Verification"];

/// The section heading a description may add after the required ones.
pub const OPTIONAL_SECTION: &str = "Notes";

/// The most words a description may have, not counting code blocks, pictures, table markup and
/// link targets.
pub const MAXIMUM_WORDS: usize = 200;

/// The most lines that all code blocks of a description may hold together.
pub const MAXIMUM_CODE_LINES: usize = 20;

/// The most words the summary above the first heading may have.
pub const MAXIMUM_SUMMARY_WORDS: usize = 40;

/// The most sentences the summary above the first heading may have.
pub const MAXIMUM_SUMMARY_SENTENCES: usize = 2;

/// The most list items one section may hold.
pub const MAXIMUM_LIST_ITEMS: usize = 3;

static SENTENCE_END: LazyLock<Regex> =
    LazyLock::new(|| text::pattern(r#"[.!?]["”’)]*\s+[\p{Lu}0-9]"#));
static HTML_COMMENT: LazyLock<Regex> = LazyLock::new(|| text::pattern(r"(?s)<!--.*?-->"));

/// Returns the problems in a pull request title and description, title first.
///
/// The rules read the description as GitHub renders it, and `CONTRIBUTING.md` describes the shape
/// they check.
pub fn findings(title: &str, body: &str) -> Vec<Finding> {
    let mut findings: Vec<Finding> = conventional_commit::problems(title)
        .into_iter()
        .map(|message| Finding::new("title", 1, message))
        .collect();
    let arena = Arena::new();
    findings.extend(body_findings(markdown::parse(&arena, body, false)));
    findings
}

fn body_findings(document: Node<'_>) -> Vec<Finding> {
    let blocks: Vec<Node<'_>> = document.children().collect();
    let headings: Vec<usize> = (0..blocks.len())
        .filter(|&index| is_heading(blocks[index]))
        .collect();
    let mut problems = Vec::new();
    let heading_problem = heading_problem(&blocks, &headings);
    let has_sections = heading_problem.is_none();
    problems.extend(heading_problem);
    let summary: Vec<Node<'_>> = blocks[..headings.first().copied().unwrap_or(blocks.len())]
        .iter()
        .copied()
        .filter(|block| is_visible(block))
        .collect();
    if let Some(problem) = summary_problem(&summary) {
        problems.push((
            summary.first().map_or(1, |block| markdown::line(block)),
            problem,
        ));
    }
    if has_sections {
        problems.extend(section_problems(&blocks, &headings));
    }
    problems.extend(size_problems(document));
    problems.extend(folded_sections(document).into_iter().map(|line| {
        (
            line,
            "Folded text hides what the reader decides by. Keep that in the description and leave \
             the rest to the commits."
                .to_owned(),
        )
    }));
    let mut findings: Vec<Finding> = problems
        .into_iter()
        .map(|(line, message)| Finding::new("body", line, message))
        .collect();
    findings.extend(prose::findings(
        &markdown::prose_blocks(document),
        ProseKind::PullRequest,
        "body",
        0,
    ));
    findings.sort_by_key(|finding| finding.line);
    findings
}

fn heading_problem(blocks: &[Node<'_>], headings: &[usize]) -> Option<(usize, String)> {
    let actual: Vec<String> = headings
        .iter()
        .map(|&index| heading_text(blocks[index]))
        .collect();
    let required: Vec<String> = REQUIRED_SECTIONS
        .iter()
        .map(|title| format!("## {title}"))
        .collect();
    let optional = format!("## {OPTIONAL_SECTION}");
    let with_optional: Vec<String> = required.iter().cloned().chain([optional.clone()]).collect();
    if actual == required || actual == with_optional {
        return None;
    }
    let found = if actual.is_empty() {
        "none".to_owned()
    } else {
        actual.join(", ")
    };
    Some((
        headings
            .first()
            .map_or(1, |&index| markdown::line(blocks[index])),
        format!(
            "Use exactly the headings {}, in that order, and add {optional} after them only when \
             there is something to note. The description has {found}.",
            required.join(", ")
        ),
    ))
}

fn section_problems(blocks: &[Node<'_>], headings: &[usize]) -> Vec<(usize, String)> {
    let mut problems = Vec::new();
    for (position, &index) in headings.iter().enumerate() {
        let end = headings.get(position + 1).copied().unwrap_or(blocks.len());
        let section = &blocks[index + 1..end];
        let line = markdown::line(blocks[index]);
        let title = markdown::plain_text(blocks[index]);
        if !section.iter().any(|block| is_visible(block)) {
            let request = if title == OPTIONAL_SECTION {
                "Leave the heading out when there is nothing to note."
            } else {
                "Write at least one sentence."
            };
            problems.push((
                line,
                format!("The {title} section has nothing a reader can see. {request}"),
            ));
        }
        let items: usize = section.iter().map(|block| list_item_count(block)).sum();
        if items > MAXIMUM_LIST_ITEMS {
            problems.push((
                line,
                format!(
                    "The {title} section has {items} list items. Keep a list to \
                     {MAXIMUM_LIST_ITEMS} parallel items and write the rest as sentences."
                ),
            ));
        }
    }
    problems
}

fn size_problems(document: Node<'_>) -> Vec<(usize, String)> {
    let mut problems = Vec::new();
    let words = markdown::word_count(document);
    if words > MAXIMUM_WORDS {
        problems.push((
            1,
            format!(
                "The description is {words} words, not counting code blocks. Keep it to \
                 {MAXIMUM_WORDS} and leave out what the reader would not miss."
            ),
        ));
    }
    let code = code_blocks(document);
    let code_lines: usize = code
        .iter()
        .map(|(_, literal)| text::lines(text::trimming_trailing_whitespace(literal)).len())
        .sum();
    if code_lines > MAXIMUM_CODE_LINES
        && let Some((line, _)) = code.first()
    {
        problems.push((
            *line,
            format!(
                "The code blocks hold {code_lines} lines. Keep them to {MAXIMUM_CODE_LINES} in \
                 total, and quote only the lines of output that prove the point."
            ),
        ));
    }
    problems
}

fn summary_problem(summary: &[Node<'_>]) -> Option<String> {
    let request = format!(
        "Open with a summary of one or two plain sentences and at most {MAXIMUM_SUMMARY_WORDS} \
         words that says what this pull request does, with the number that measures it when \
         there is one. Leave out headings, labels and bold."
    );
    let [paragraph] = summary else {
        return Some(request);
    };
    if !markdown::is_paragraph(paragraph) {
        return Some(request);
    }
    if contains_bold(paragraph) {
        return Some(format!("The summary has bold text. {request}"));
    }
    let words = markdown::word_count(paragraph);
    let text: Vec<String> = markdown::visible_lines(paragraph)
        .into_iter()
        .map(|line| line.text)
        .collect();
    let sentences = SENTENCE_END.find_iter(&text.join(" ")).count() + 1;
    if words > MAXIMUM_SUMMARY_WORDS || sentences > MAXIMUM_SUMMARY_SENTENCES {
        return Some(format!(
            "The summary has {sentences} sentences and {words} words. {request}"
        ));
    }
    None
}

fn is_heading(node: Node<'_>) -> bool {
    matches!(node.data.borrow().value, NodeValue::Heading(_))
}

fn heading_text(heading: Node<'_>) -> String {
    let level = match &heading.data.borrow().value {
        NodeValue::Heading(heading) => usize::from(heading.level),
        _ => 0,
    };
    format!("{} {}", "#".repeat(level), markdown::plain_text(heading))
}

fn contains_bold(node: Node<'_>) -> bool {
    markdown::is_strong(node) || node.children().any(contains_bold)
}

fn list_item_count(node: Node<'_>) -> usize {
    let own = usize::from(matches!(
        node.data.borrow().value,
        NodeValue::Item(_) | NodeValue::TaskItem(_)
    ));
    own + node.children().map(list_item_count).sum::<usize>()
}

fn is_visible(block: Node<'_>) -> bool {
    match &block.data.borrow().value {
        NodeValue::CodeBlock(code) => !text::is_blank(&code.literal),
        NodeValue::HtmlBlock(html) => !text::is_blank(&HTML_COMMENT.replace_all(&html.literal, "")),
        NodeValue::ThematicBreak(_) => false,
        _ => has_visible_inline(block),
    }
}

fn has_visible_inline(node: Node<'_>) -> bool {
    match &node.data.borrow().value {
        NodeValue::Text(text) => !text::is_blank(text),
        NodeValue::Code(_) | NodeValue::Image(_) => true,
        NodeValue::CodeBlock(code) => !text::is_blank(&code.literal),
        NodeValue::HtmlInline(html) => !html.starts_with("<!--"),
        _ => node.children().any(has_visible_inline),
    }
}

fn code_blocks(node: Node<'_>) -> Vec<(usize, String)> {
    if let NodeValue::CodeBlock(code) = &node.data.borrow().value {
        return vec![(markdown::line(node), code.literal.clone())];
    }
    node.children().flat_map(code_blocks).collect()
}

fn folded_sections(node: Node<'_>) -> Vec<usize> {
    match &node.data.borrow().value {
        NodeValue::HtmlBlock(html) if html.literal.to_lowercase().contains("<details") => {
            vec![markdown::line(node)]
        }
        NodeValue::HtmlInline(html) if html.to_lowercase().starts_with("<details") => {
            vec![markdown::line(node)]
        }
        _ => node.children().flat_map(folded_sections).collect(),
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::findings;
    use crate::test_support::NO_LINES;

    const GOOD_BODY: &str = indoc! {"
        One sentence says what this pull request does, measured as 1 of 1.

        ## Problem

        A problem.

        ## Solution

        A solution.

        ## Verification

        | Run | Result |
        | --- | --- |
        | Samples | Pass |"};

    const TITLE: &str = "fix: a heading keeps its size";

    fn lines(title: &str, body: &str) -> Vec<usize> {
        findings(title, body)
            .iter()
            .map(|finding| finding.line)
            .collect()
    }

    fn with_solution(solution: &str) -> String {
        GOOD_BODY.replace("A solution.", solution)
    }

    fn sentences(count: usize) -> String {
        ["The renderer keeps every word."].repeat(count).join(" ")
    }

    #[test]
    fn accepts_a_title_and_description_in_the_required_shape() {
        assert_eq!(lines("fix: render 🤖 in a heading", GOOD_BODY), NO_LINES);
    }

    #[test]
    fn accepts_a_two_sentence_summary_and_a_notes_section() {
        let body = GOOD_BODY.replace("measured as 1 of 1.", "measured as 1 of 1. It is small.")
            + "\n\n## Notes\n\n- A follow-up.\n- A known limit.";
        assert_eq!(lines(TITLE, &body), NO_LINES);
    }

    #[test]
    fn reads_a_description_with_windows_line_endings() {
        assert_eq!(lines(TITLE, &GOOD_BODY.replace('\n', "\r\n")), NO_LINES);
    }

    #[test]
    fn rejects_a_title_without_a_type_and_other_headings() {
        let body = indoc! {"
            Adds rendering.

            ## Summary

            This adds rendering."};
        let findings = findings("Added rendering.", body);
        let paths: Vec<&str> = findings
            .iter()
            .map(|finding| finding.path.as_str())
            .collect();
        let lines: Vec<usize> = findings.iter().map(|finding| finding.line).collect();
        assert_eq!(paths, ["title", "body"]);
        assert_eq!(lines, [1, 3]);
    }

    #[test]
    fn rejects_the_earlier_change_testing_and_known_issues_headings() {
        let body = indoc! {"
            One sentence says what this pull request does.

            ## Problem

            A problem.

            ## Change

            A change.

            ## Testing

            A run.

            ## Known issues

            None."};
        assert_eq!(lines(TITLE, body), [3]);
    }

    #[test]
    fn rejects_sections_that_hold_nothing_a_reader_can_see() {
        let body = indoc! {"
            The change is done. It is measured below. Then it shipped.

            ## Problem

            <!-- What went wrong or was missing, and for whom? -->

            ```
            ```

            ## Solution

            ```
            ```

            ## Verification

            <details><summary>Logs</summary>

            Everything passed.

            </details>

            ## Notes

            <!-- None. -->"};
        assert_eq!(lines(TITLE, body), [1, 3, 10, 17, 23]);
    }

    #[test]
    fn rejects_bold_in_the_summary_and_bold_run_in_labels() {
        let body = GOOD_BODY
            .replace("measured as 1 of 1.", "measured as **1 of 1**.")
            .replace("A solution.", "**With a cache** the run is faster.");
        assert_eq!(lines(TITLE, &body), [1, 9]);
    }

    #[test]
    fn caps_a_sections_list_at_three_items() {
        let list = (1..=4)
            .map(|item| format!("- Item {item}."))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(lines(TITLE, &with_solution(&list)), [7]);
    }

    #[test]
    fn counts_prose_and_leaves_code_blocks_out_of_the_word_limit() {
        let code = ["let value = 1"; 20].join("\n");
        let with_code = with_solution(&format!("{}\n\n```\n{code}\n```", sentences(30)));
        assert_eq!(lines(TITLE, &with_code), NO_LINES);
        let findings = findings(TITLE, &with_solution(&sentences(37)));
        let lines: Vec<usize> = findings.iter().map(|finding| finding.line).collect();
        assert_eq!(lines, [1]);
        assert!(findings[0].message.starts_with("The description is"));
    }

    #[test]
    fn caps_the_lines_that_code_blocks_hold() {
        let code = ["ok"; 21].join("\n");
        let body = with_solution(&format!("A solution.\n\n```\n{code}\n```"));
        assert_eq!(lines(TITLE, &body), [11]);
    }

    #[test]
    fn caps_code_blocks_inside_lists_and_block_quotes_as_well() {
        let code = ["ok"; 11].join("\n");
        let listed = format!(
            "- A solution.\n\n  ```\n  {}\n  ```",
            code.replace('\n', "\n  ")
        );
        let quoted = format!("> ```\n> {}\n> ```", code.replace('\n', "\n> "));
        assert_eq!(
            lines(TITLE, &with_solution(&format!("{listed}\n\n{quoted}"))),
            [11]
        );
    }
}
