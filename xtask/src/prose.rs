use std::sync::LazyLock;

use comrak::Arena;
use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::finding::Finding;
use crate::markdown::{self, Opening, ProseBlock, ProseLine, Role};
use crate::text;

/// The kind of text a prose check reads, which decides what counts as markup instead of prose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProseKind {
    /// A Markdown document.
    Markdown,

    /// A pull request description, where a paragraph that opens with bold reads as a run-in label
    /// whatever follows the bold text.
    PullRequest,

    /// The repository's README, where a list item may open with a short bold phrase, as the items
    /// of a feature list on GitHub often do.
    Readme,

    /// A `DocC` comment or rustdoc, where `- Returns:`, an aside such as `- Note:` and a parameter
    /// entry under `- Parameters:` are `DocC` fields.
    Documentation,

    /// A commit message body, where the last paragraph can hold Git trailers such as
    /// `Signed-off-by:`.
    CommitMessage,
}

/// An em dash joins two thoughts into one sentence.
pub const EM_DASH_MESSAGE: &str = "An em dash joins two thoughts into one sentence. Split them into two sentences or use a comma.";

/// A dash with spaces around it joins two thoughts into one sentence.
pub const SPACED_DASH_MESSAGE: &str = "A dash with spaces around it joins two thoughts into one sentence. Split them into two sentences or use a comma. An en dash without spaces is fine between numbers, as in 1–16.";

/// A semicolon chains two clauses.
pub const SEMICOLON_MESSAGE: &str =
    "A semicolon chains two clauses. End the first sentence and start a new one.";

/// A bold lead-in labels a point instead of stating it.
pub const BOLD_LEAD_IN_MESSAGE: &str =
    "A bold lead-in labels a point instead of stating it. Write the point as a plain sentence.";

/// A line reads as a label and its explanation.
pub const LABEL_MESSAGE: &str =
    "This line reads as \"label: explanation\". Write it as a sentence that states the point.";

const DOCC_FIELDS: [&str; 27] = [
    "attention",
    "author",
    "authors",
    "bug",
    "complexity",
    "copyright",
    "date",
    "experiment",
    "important",
    "invariant",
    "mutating variant",
    "non-mutating variant",
    "note",
    "parameters",
    "postcondition",
    "precondition",
    "remark",
    "remarks",
    "requires",
    "returns",
    "seealso",
    "since",
    "throws",
    "tip",
    "todo",
    "version",
    "warning",
];

const TRAILER_TOKENS: [&str; 7] = [
    "BREAKING CHANGE",
    "Cc",
    "Closes",
    "Fixes",
    "Link",
    "Refs",
    "Resolves",
];

static URL: LazyLock<Regex> = LazyLock::new(|| text::pattern(r"(?i)[a-z][a-z0-9+.\-]*://\S+"));
static STRAIGHT_QUOTE: LazyLock<Regex> = LazyLock::new(|| text::pattern(r#""[^"]*""#));
static CURLY_QUOTE: LazyLock<Regex> = LazyLock::new(|| text::pattern("“[^”]*”"));
static LOW_QUOTE: LazyLock<Regex> = LazyLock::new(|| text::pattern("„[^“”]*[“”]"));
static GUILLEMETS: LazyLock<Regex> = LazyLock::new(|| text::pattern("«[^»]*»"));
static PARAMETER_FIELD: LazyLock<Regex> = LazyLock::new(|| text::pattern(r"(?i)^Parameter \S+$"));
static TRAILER_LABEL: LazyLock<Regex> =
    LazyLock::new(|| text::pattern("^[A-Za-z][A-Za-z0-9]*(?:-[A-Za-z0-9]+)+$"));

/// Returns the findings for every prose rule that the blocks break, in reading order.
///
/// The rules read the visible text of parsed Markdown, so code, link destinations, HTML and block
/// quotes never trigger them. Bare URLs and text in quotation marks are left out as well, because
/// their punctuation belongs to someone else. `docs/Writing.md` explains the rules. `line_offset`
/// is added to each line, for a document that starts below line 1.
pub fn findings(
    blocks: &[ProseBlock],
    kind: ProseKind,
    path: &str,
    line_offset: usize,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    for block in blocks {
        let Some(first) = block.lines.first() else {
            continue;
        };
        let mut report = |line: &ProseLine, message: &str| {
            findings.push(Finding::new(path, line.number + line_offset, message));
        };
        if block.role == Role::Paragraph {
            if opens_with_lead_in(block, kind) {
                report(first, BOLD_LEAD_IN_MESSAGE);
            } else if block.opening != Opening::BoldLabel
                && let Some(label) = label(&first.text)
                && !is_markup(&label, block, kind)
            {
                report(first, LABEL_MESSAGE);
            }
        }
        for line in &block.lines {
            for problem in punctuation_problems(&line.text) {
                report(line, problem);
            }
        }
    }
    findings
}

/// Returns the prose findings in the Markdown of one doc comment, reported against the source
/// lines it came from.
///
/// `first_line` is the source line of the comment's first line, counted from 1.
pub fn documentation_findings(markdown: &str, path: &str, first_line: usize) -> Vec<Finding> {
    let arena = Arena::new();
    let document = markdown::parse(&arena, markdown, false);
    findings(
        &markdown::prose_blocks(document),
        ProseKind::Documentation,
        path,
        first_line.saturating_sub(1),
    )
}

/// Returns a message for each punctuation rule that one line of visible text breaks.
pub fn punctuation_problems(line: &str) -> Vec<&'static str> {
    let text = without_quoted_material(line);
    let mut problems = Vec::new();
    if text::contains_characters(&text, "—") || text::contains_characters(&text, "―") {
        problems.push(EM_DASH_MESSAGE);
    }
    if has_spaced_dash(&text) {
        problems.push(SPACED_DASH_MESSAGE);
    }
    if chains_clauses(&text) {
        problems.push(SEMICOLON_MESSAGE);
    }
    problems
}

fn opens_with_lead_in(block: &ProseBlock, kind: ProseKind) -> bool {
    match kind {
        ProseKind::Readme => block.opening == Opening::BoldLabel && !block.opens_list_item,
        ProseKind::PullRequest => block.opening != Opening::Plain,
        ProseKind::Markdown | ProseKind::Documentation | ProseKind::CommitMessage => {
            block.opening == Opening::BoldLabel
        }
    }
}

fn label(line: &str) -> Option<String> {
    let text = without_quoted_material(line);
    let characters: Vec<&str> = text
        .graphemes(true)
        .skip_while(|character| text::is_whitespace(character))
        .collect();
    let colon = characters.iter().position(|&character| character == ":")?;
    if colon == 0 || colon > 60 {
        return None;
    }
    let after = &characters[colon + 1..];
    let spaces = after
        .iter()
        .take_while(|&&character| character == " " || character == "\t")
        .count();
    if spaces == 0
        || after
            .get(spaces)
            .is_none_or(|&next| text::is_whitespace(next))
    {
        return None;
    }
    let label: String = characters[..colon].concat();
    let words = text::word_count_by_whitespace(&label);
    let has_sentence_end = characters[..colon]
        .iter()
        .any(|&character| matches!(character, "." | "!" | "?"));
    (words > 0 && words <= 3 && !has_sentence_end).then_some(label)
}

fn is_markup(label: &str, block: &ProseBlock, kind: ProseKind) -> bool {
    match kind {
        ProseKind::Markdown | ProseKind::PullRequest | ProseKind::Readme => false,
        ProseKind::Documentation => {
            if !block.opens_list_item {
                return false;
            }
            let is_parameter_entry = block.outer_list_item_text.as_deref().is_some_and(|text| {
                text::trimming_trailing_whitespace(text).to_lowercase() == "parameters:"
            });
            DOCC_FIELDS.contains(&label.to_lowercase().as_str())
                || PARAMETER_FIELD.is_match(label)
                || is_parameter_entry
        }
        ProseKind::CommitMessage => {
            let is_trailer_token = TRAILER_TOKENS.contains(&label) || TRAILER_LABEL.is_match(label);
            block.ends_document && is_trailer_token
        }
    }
}

fn without_quoted_material(text: &str) -> String {
    let text = URL.replace_all(text, " ");
    let text = STRAIGHT_QUOTE.replace_all(&text, "quote");
    let text = CURLY_QUOTE.replace_all(&text, "quote");
    let text = LOW_QUOTE.replace_all(&text, "quote");
    GUILLEMETS.replace_all(&text, "quote").into_owned()
}

fn has_spaced_dash(text: &str) -> bool {
    if [" - ", " -- ", " – "]
        .iter()
        .any(|dash| text::contains_characters(text, dash))
    {
        return true;
    }
    let characters: Vec<&str> = text.graphemes(true).collect();
    let mut index = 0;
    while let Some(&character) = characters.get(index) {
        let is_number_range = text::is_number(character)
            && characters.get(index + 1) == Some(&"–")
            && characters
                .get(index + 2)
                .is_some_and(|next| text::is_number(next));
        if is_number_range {
            index += 3;
        } else if character == "–" {
            return true;
        } else {
            index += 1;
        }
    }
    false
}

fn chains_clauses(text: &str) -> bool {
    let mut previous: Option<&str> = None;
    for character in text.graphemes(true) {
        if character == ";" && previous.is_some_and(ends_english_clause) {
            return true;
        }
        if !text::is_whitespace(character) {
            previous = Some(character);
        }
    }
    false
}

fn ends_english_clause(character: &str) -> bool {
    let Some(scalar) = character.chars().next() else {
        return false;
    };
    if text::is_number(character) || ")]}\"'’”%".contains(character) {
        return true;
    }
    scalar.is_alphabetic()
        && matches!(
            u32::from(scalar),
            0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF
        )
}

#[cfg(test)]
mod tests {
    use comrak::Arena;
    use indoc::indoc;

    use super::{ProseKind, documentation_findings, findings};
    use crate::markdown;
    use crate::test_support::Sample;

    const REJECTED: [Sample; 5] = [
        Sample {
            name: "Notes in place of sentences",
            text: indoc! {"
                # Sample

                The parser stops early; the rest is dropped.

                - **Fast:** renders in one pass
                - Streaming: append-only

                It is fast — really fast.
            "},
            lines: &[3, 5, 6, 8],
        },
        Sample {
            name: "Problems after a code span that looks like an HTML comment",
            text: indoc! {"
                # Samples that hide real problems

                Writing the code span `<!--` used to hide what followed.

                This line chains two clauses; the checker must see it.

                ## Status

                Status: incomplete

                Result:\tincomplete
            "},
            lines: &[5, 9, 11],
        },
        Sample {
            name: "A thematic break that never closes is not front matter",
            text: indoc! {"
                ---
                This looks like front matter but never closes.

                It is fast — really fast.
            "},
            lines: &[4],
        },
        Sample {
            name: "Prose below closed front matter",
            text: indoc! {"
                ---
                title: Sample
                ---

                The parser stops early; the rest is dropped.
            "},
            lines: &[5],
        },
        Sample {
            name: "Spaced dashes and an en dash between words",
            text: indoc! {"
                The parser stops - the rest is dropped.

                The parser stops -- the rest is dropped.

                The parser stops – the rest is dropped.

                Pages A–Z render.
            "},
            lines: &[1, 3, 5, 7],
        },
    ];

    const ACCEPTED: [Sample; 3] = [
        Sample {
            name: "Plain sentences",
            text: indoc! {"
                # Sample

                The parser stops at the first invalid byte. The text after it is dropped.

                - Rendering takes one pass.
                - A streamed update only appends text.
            "},
            lines: &[],
        },
        Sample {
            name: "Code, links, quotations and other languages",
            text: indoc! {r#"
                # Samples that read as prose

                An indented example stays code.

                    let value = "a; b"

                > ```swift
                > let text = "a;b"
                > ```

                ````md
                ```swift
                let inner = "x; y"
                ```
                ````

                A span like ``a`b; c`` stays code, and so does a span that `wraps
                lines; here` across lines.

                Read the [grammar](https://example.org/foo(bar);v) and the [local guide][local].

                [local]: ./docs/guide.md

                When a spec says “a; b”, preserve the delimiter.

                > Label: value

                The Greek question Πώς είσαι; ends with a semicolon.

                | Language | Question |
                | --- | --- |
                | Greek | Πώς είσαι; |

                **A useful term** occurs in this sentence.

                Sizes 1–16 render, and https://example.org/a;b stays a link.
            "#},
            lines: &[],
        },
        Sample {
            name: "Ranges of any numerals and dashes with a mark joined to them",
            text: "Pages ①–③, Ⅰ–Ⅳ, ²–³, ½–¾, 一–三 and 1\u{301}–2 render.\n\n\
                   The mark x \u{2013}\u{301} y and x \u{2014}\u{301} y joins no clauses.\n",
            lines: &[],
        },
    ];

    const DOCUMENTATION: [Sample; 3] = [
        Sample {
            name: "Notes in a doc comment",
            text: " Renders a document — fast; streaming: supported.",
            lines: &[1, 1],
        },
        Sample {
            name: "A label in a doc comment that is not a DocC field",
            text: " Renders a document.\n\n - Speed: one pass",
            lines: &[3],
        },
        Sample {
            name: "DocC fields in a doc comment",
            text: indoc! {"
                 Returns the value, or a fallback when the box is empty.

                 - Parameters:
                   - fallback: The value to return when the box is empty.
                 - Returns: The value the box holds, or the fallback.
                 - Note: The box never changes."},
            lines: &[],
        },
    ];

    fn markdown_problem_lines(text: &str, kind: ProseKind) -> Vec<usize> {
        let arena = Arena::new();
        let document = markdown::parse(&arena, text, true);
        findings(&markdown::prose_blocks(document), kind, "Sample.md", 0)
            .iter()
            .map(|finding| finding.line)
            .collect()
    }

    #[test]
    fn rejects_prose_that_reads_as_notes() {
        for sample in REJECTED {
            let lines = markdown_problem_lines(sample.text, ProseKind::Markdown);
            assert_eq!(lines, sample.lines, "{}", sample.name);
        }
    }

    #[test]
    fn accepts_plain_prose() {
        for sample in ACCEPTED {
            let lines = markdown_problem_lines(sample.text, ProseKind::Markdown);
            assert_eq!(lines, sample.lines, "{}", sample.name);
        }
    }

    #[test]
    fn the_readme_may_open_a_list_item_with_a_bold_phrase_and_nothing_else_may() {
        let text = indoc! {"
            - **Streaming first.** An update changes only the blocks it touches.
            - **Streaming:** An update changes only the blocks it touches.

            **Streaming first.** An update changes only the blocks it touches.
        "};
        assert_eq!(markdown_problem_lines(text, ProseKind::Readme), [4]);
        assert_eq!(markdown_problem_lines(text, ProseKind::Markdown), [1, 2, 4]);
    }

    #[test]
    fn a_markdown_file_with_windows_line_endings_reports_the_same_lines() {
        let text = "# Sample\r\n\r\nThe parser stops early; the rest is dropped.\r\n";
        assert_eq!(markdown_problem_lines(text, ProseKind::Markdown), [3]);
    }

    #[test]
    fn doc_comments_follow_the_prose_rules_and_keep_their_source_lines() {
        for sample in DOCUMENTATION {
            let lines: Vec<usize> = documentation_findings(sample.text, "Sample.swift", 1)
                .iter()
                .map(|finding| finding.line)
                .collect();
            assert_eq!(lines, sample.lines, "{}", sample.name);
        }
        let below: Vec<usize> = documentation_findings(DOCUMENTATION[1].text, "Sample.swift", 10)
            .iter()
            .map(|finding| finding.line)
            .collect();
        assert_eq!(below, [12]);
    }
}
