use std::collections::HashSet;

use ra_ap_rustc_lexer::{DocStyle, FrontmatterAllowed, TokenKind, tokenize};
use unicode_segmentation::UnicodeSegmentation;

use crate::finding::Finding;
use crate::prose;

const COMMENT_MESSAGE: &str = "Delete this comment. A reason a caller needs goes in the item's rustdoc comment, and the history of a change goes in its commit message. docs/Writing.md says where each fact goes.";

const BLOCK_DOCUMENTATION_MESSAGE: &str = "Write rustdoc as /// lines before the item or //! lines at the top of its module, not as a block comment.";

const SAFETY_MESSAGE: &str = "A // SAFETY: comment stands on its own lines directly above the line that holds the unsafe code it justifies. Move it there, or delete it if that code holds nothing unsafe.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Line,
    OuterDocumentation,
    InnerDocumentation,
    Block,
    BlockDocumentation,
}

struct Comment {
    style: Style,
    line: usize,
    text: String,
    follows_code: bool,
}

/// Returns the problems in one Rust file, in the order of the lines they are on.
///
/// A `//` or `/* */` comment is rejected unless it is rustdoc written as `///` or `//!` lines, or
/// a `// SAFETY:` comment on its own lines directly above the line that holds the `unsafe` code it
/// justifies. Rustdoc follows the prose rules. The compiler's `missing_docs` lint already requires
/// rustdoc on every public item, so this check does not repeat it. `docs/Writing.md` explains the
/// policy.
pub fn findings(source: &str, path: &str) -> Vec<Finding> {
    let (comments, lines_with_unsafe) = scan(source);
    let mut findings = Vec::new();
    let mut position = 0;
    while let Some(comment) = comments.get(position) {
        match comment.style {
            Style::OuterDocumentation | Style::InnerDocumentation => {
                let end = documentation_run_end(&comments, position);
                findings.extend(documentation_findings(&comments[position..end], path));
                position = end;
            }
            Style::BlockDocumentation => {
                findings.push(Finding::new(
                    path,
                    comment.line,
                    BLOCK_DOCUMENTATION_MESSAGE,
                ));
                position += 1;
            }
            Style::Block => {
                findings.push(Finding::new(path, comment.line, COMMENT_MESSAGE));
                position += 1;
            }
            Style::Line if comment.text.starts_with("// SAFETY: ") && !comment.follows_code => {
                let end = safety_run_end(&comments, position);
                let last_line = comments[end - 1].line;
                if !lines_with_unsafe.contains(&(last_line + 1)) {
                    findings.push(Finding::new(path, comment.line, SAFETY_MESSAGE));
                }
                position = end;
            }
            Style::Line => {
                let message = if comment.text.starts_with("// SAFETY:") {
                    SAFETY_MESSAGE
                } else {
                    COMMENT_MESSAGE
                };
                findings.push(Finding::new(path, comment.line, message));
                position += 1;
            }
        }
    }
    findings.sort_by_key(|finding| finding.line);
    findings
}

fn scan(source: &str) -> (Vec<Comment>, HashSet<usize>) {
    let mut comments = Vec::new();
    let mut lines_with_code = HashSet::new();
    let mut lines_with_unsafe = HashSet::new();
    let mut offset = 0;
    let mut line = 1;
    for token in tokenize(source, FrontmatterAllowed::No) {
        let length = token.len as usize;
        let text = &source[offset..offset + length];
        let end_line = line + text.matches('\n').count();
        let style = match token.kind {
            TokenKind::Whitespace => None,
            TokenKind::LineComment { doc_style } => Some(match doc_style {
                Some(DocStyle::Inner) => Style::InnerDocumentation,
                Some(DocStyle::Outer) => Style::OuterDocumentation,
                None => Style::Line,
            }),
            TokenKind::BlockComment { doc_style, .. } => Some(if doc_style.is_some() {
                Style::BlockDocumentation
            } else {
                Style::Block
            }),
            kind => {
                lines_with_code.extend(line..=end_line);
                if matches!(kind, TokenKind::Ident) && text == "unsafe" {
                    lines_with_unsafe.insert(line);
                }
                None
            }
        };
        if let Some(style) = style {
            let text = if style == Style::Block || style == Style::BlockDocumentation {
                text
            } else {
                text.strip_suffix('\r').unwrap_or(text)
            };
            comments.push(Comment {
                style,
                line,
                text: text.to_owned(),
                follows_code: lines_with_code.contains(&line),
            });
        }
        offset += length;
        line = end_line;
    }
    (comments, lines_with_unsafe)
}

fn documentation_run_end(comments: &[Comment], start: usize) -> usize {
    let mut end = start + 1;
    while end < comments.len()
        && comments[end].style == comments[start].style
        && comments[end].line == comments[end - 1].line + 1
    {
        end += 1;
    }
    end
}

fn safety_run_end(comments: &[Comment], start: usize) -> usize {
    let mut end = start + 1;
    while end < comments.len()
        && comments[end].style == Style::Line
        && !comments[end].follows_code
        && !comments[end].text.starts_with("// SAFETY:")
        && comments[end].line == comments[end - 1].line + 1
    {
        end += 1;
    }
    end
}

fn documentation_findings(run: &[Comment], path: &str) -> Vec<Finding> {
    let Some(first) = run.first() else {
        return Vec::new();
    };
    let markdown: Vec<String> = run
        .iter()
        .map(|comment| comment.text.graphemes(true).skip(3).collect())
        .collect();
    prose::documentation_findings(&markdown.join("\n"), path, first.line)
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::findings;
    use crate::test_support::Sample;

    const REJECTED: [Sample; 6] = [
        Sample {
            name: "A comment in a body and a comment after code",
            text: indoc! {"
                /// Returns the length of the text in bytes.
                pub fn length(text: &str) -> usize {
                    // Count the bytes.
                    text.len() // in bytes
                }
            "},
            lines: &[3, 4],
        },
        Sample {
            name: "Block comments, rustdoc in block form included",
            text: indoc! {"
                /* Copyright 2026 Example Authors */

                /** Returns zero. */
                pub fn zero() -> u8 {
                    0 /* none */
                }
            "},
            lines: &[1, 3, 5],
        },
        Sample {
            name: "A four-slash comment and a nested block comment",
            text: indoc! {"
                //// Not rustdoc.
                /* outer
                /* inner */
                // still inside the outer comment
                */
                fn plain() {}
                // after the block
            "},
            lines: &[1, 2, 7],
        },
        Sample {
            name: "SAFETY comments away from unsafe code",
            text: indoc! {"
                fn read(pointer: *const u8) -> u8 {
                    // SAFETY: The pointer is valid.

                    unsafe { *pointer }
                }

                fn plain() -> u8 {
                    // SAFETY: Nothing here is unsafe.
                    1
                }

                fn trailing(pointer: *const u8) -> u8 {
                    unsafe { *pointer } // SAFETY: The pointer is valid.
                }

                fn unlabeled(pointer: *const u8) -> u8 {
                    // SAFETY:The pointer is valid.
                    unsafe { *pointer }
                }
            "},
            lines: &[2, 8, 13, 17],
        },
        Sample {
            name: "Notes in rustdoc",
            text: indoc! {"
                //! Parsing: one pass

                /// Parses a document — fast; streaming: supported.
                pub fn parse() {}
            "},
            lines: &[1, 3, 3],
        },
        Sample {
            name: "A comment after literals that hold quote characters",
            text: indoc! {r#"
                fn text() -> &'static str {
                    let _quote = '"';
                    let _escaped = '\'';
                    "// text" // a comment
                }
            "#},
            lines: &[4],
        },
    ];

    const ACCEPTED: [Sample; 2] = [
        Sample {
            name: "Rustdoc and SAFETY comments above unsafe code",
            text: indoc! {"
                //! Reads bytes that a caller owns.

                /// Returns the first byte.
                ///
                /// # Safety
                ///
                /// `pointer` points to at least one readable byte.
                pub unsafe fn first(pointer: *const u8) -> u8 {
                    // SAFETY: The caller guarantees that `pointer` points to a readable byte, as the
                    // safety section of this function requires.
                    unsafe { *pointer }
                }

                /// Frees a value that `Box::into_raw` returned.
                ///
                /// # Safety
                ///
                /// `raw` came from `Box::into_raw` and nothing frees it again.
                pub unsafe fn free(raw: *mut u8) {
                    // SAFETY: The caller guarantees that `raw` came from `Box::into_raw`.
                    drop(unsafe { Box::from_raw(raw) });
                }
            "},
            lines: &[],
        },
        Sample {
            name: "Comment markers inside literals, lifetimes and raw identifiers",
            text: indoc! {r###"
                /// Returns text that looks like comments.
                pub fn markers<'a>(name: &'a str) -> &'a str {
                    let _ = ('"', b'/', '\u{1F600}', 'é');
                    let r#type = "an escaped \" quote // still text";
                    let _ = (r#"/* "raw" */"#, br"// raw bytes", c"/// C string", b"/* bytes */");
                    let _ = "a line
                // inside a string";
                    let _ = r##"a "# that does not end the string // text"##;
                    'outer: loop {
                        break 'outer;
                    }
                    let _ = r#type;
                    name
                }
            "###},
            lines: &[],
        },
    ];

    fn lines(source: &str) -> Vec<usize> {
        findings(source, "crates/example/src/lib.rs")
            .iter()
            .map(|finding| finding.line)
            .collect()
    }

    #[test]
    fn rejects_comments_that_are_not_rustdoc_or_safety_comments() {
        for sample in REJECTED {
            assert_eq!(lines(sample.text), sample.lines, "{}", sample.name);
        }
    }

    #[test]
    fn accepts_rustdoc_and_safety_comments_above_unsafe_code() {
        for sample in ACCEPTED {
            assert_eq!(lines(sample.text), sample.lines, "{}", sample.name);
        }
    }
}
