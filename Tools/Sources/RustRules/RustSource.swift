package import RepositoryRules

/// Checks Rust source against the comment and documentation rules of the repository.
///
/// A `//` or `/* */` comment is rejected unless it is rustdoc written as `///` or `//!` lines, or
/// a `// SAFETY:` comment on its own lines directly above the line that holds the `unsafe` code it
/// justifies. Rustdoc follows the prose rules. The compiler's `missing_docs` lint already requires
/// rustdoc on every public item, so this check does not repeat it. `Docs/Writing.md` explains the
/// policy.
package enum RustSource {
    static let commentMessage =
        "Delete this comment. A reason a caller needs goes in the item's rustdoc comment, and the "
        + "history of a change goes in its commit message. Docs/Writing.md says where each fact goes."

    static let blockDocumentationMessage =
        "Write rustdoc as /// lines before the item or //! lines at the top of its module, not as a "
        + "block comment."

    static let safetyMessage =
        "A // SAFETY: comment stands on its own lines directly above the line that holds the "
        + "unsafe code it justifies. Move it there, or delete it if that code holds nothing unsafe."

    /// Returns the problems in one Rust file, in the order of the lines they are on.
    ///
    /// - Parameters:
    ///   - source: The text of the file.
    ///   - path: The path to report findings under.
    /// - Returns: The findings, or an empty array when the file follows every rule.
    package static func findings(in source: String, path: String) -> [Finding] {
        let scan = RustScan(source)
        let comments = scan.comments
        var findings: [Finding] = []
        var position = comments.startIndex
        while position < comments.endIndex {
            let comment = comments[position]
            switch comment.style {
            case .outerDocumentation, .innerDocumentation:
                let run = documentationRun(in: comments, from: position)
                findings += documentationFindings(in: comments[run], path: path)
                position = run.upperBound
            case .blockDocumentation:
                findings.append(
                    Finding(path: path, line: comment.line, message: blockDocumentationMessage)
                )
                position += 1
            case .block:
                findings.append(Finding(path: path, line: comment.line, message: commentMessage))
                position += 1
            case .line where comment.text.hasPrefix("// SAFETY: ") && !comment.followsCode:
                let run = safetyRun(in: comments, from: position)
                let lastLine = comments[run.upperBound - 1].line
                if !scan.linesWithUnsafe.contains(lastLine + 1) {
                    findings.append(Finding(path: path, line: comment.line, message: safetyMessage))
                }
                position = run.upperBound
            case .line:
                let message = comment.text.hasPrefix("// SAFETY:") ? safetyMessage : commentMessage
                findings.append(Finding(path: path, line: comment.line, message: message))
                position += 1
            }
        }
        return findings.sorted { $0.line < $1.line }
    }

    private static func documentationRun(in comments: [RustComment], from start: Int) -> Range<Int>
    {
        var end = start + 1
        while end < comments.count, comments[end].style == comments[start].style,
            comments[end].line == comments[end - 1].line + 1
        {
            end += 1
        }
        return start..<end
    }

    private static func safetyRun(in comments: [RustComment], from start: Int) -> Range<Int> {
        var end = start + 1
        while end < comments.count, comments[end].style == .line, !comments[end].followsCode,
            !comments[end].text.hasPrefix("// SAFETY:"),
            comments[end].line == comments[end - 1].line + 1
        {
            end += 1
        }
        return start..<end
    }

    private static func documentationFindings(
        in run: ArraySlice<RustComment>,
        path: String
    ) -> [Finding] {
        guard let first = run.first?.line else {
            return []
        }
        let markdown = run.map { String($0.text.dropFirst(3)) }.joined(separator: "\n")
        return Prose.findings(
            in: MarkdownText.proseBlocks(in: MarkdownText.document(parsing: markdown)),
            kind: .documentation,
            path: path,
            lineOffset: first - 1
        )
    }
}
