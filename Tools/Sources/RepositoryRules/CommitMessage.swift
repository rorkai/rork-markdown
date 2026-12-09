/// The rules for a commit message that Git passes to the `commit-msg` hook.
package enum CommitMessage {
    /// Returns the problems in a commit message, or an empty array.
    ///
    /// Subjects that Git writes itself, such as those of merges, reverts and fixups, skip the
    /// Conventional Commits rule. The body is read as Markdown, so indented and fenced code is not
    /// prose.
    ///
    /// - Parameters:
    ///   - message: The text of the commit message, with any line endings.
    ///   - path: The name to report findings under.
    ///   - isEditorTemplate: Whether the text is the file Git passes to the `commit-msg` hook.
    ///     Everything below its scissors line is Git's, and Git removes its lines that start with
    ///     `#` when it opened an editor, so no rule reads either. A message read from `git log` is
    ///     checked whole, because all of it lands in `main`.
    /// - Returns: The findings in the order of the lines they are on.
    package static func findings(
        message: String,
        path: String,
        isEditorTemplate: Bool = false
    ) -> [Finding] {
        var lines: [String] = []
        for line in message.lines {
            if isEditorTemplate,
                line.hasPrefix("# ------------------------ >8 ------------------------")
            {
                break
            }
            lines.append(isEditorTemplate && line.hasPrefix("#") ? "" : line)
        }
        var findings: [Finding] = []
        func report(_ index: Int, _ problems: [String]) {
            findings += problems.map { Finding(path: path, line: index + 1, message: $0) }
        }
        guard let subjectIndex = lines.firstIndex(where: { !$0.allSatisfy(\.isWhitespace) }) else {
            return [Finding(path: path, line: 1, message: "The commit message is empty.")]
        }
        let subject = lines[subjectIndex]
        if !gitWrittenPrefixes.contains(where: subject.hasPrefix) {
            report(subjectIndex, ConventionalCommit.problems(inSubject: subject))
        }
        let bodyIndex = subjectIndex + 1
        if lines.indices.contains(bodyIndex), !lines[bodyIndex].allSatisfy(\.isWhitespace) {
            report(bodyIndex, ["Leave a blank line between the subject and the body."])
        }
        let body = MarkdownText.document(parsing: lines[bodyIndex...].joined(separator: "\n"))
        findings += Prose.findings(
            in: MarkdownText.proseBlocks(in: body),
            kind: .commitMessage,
            path: path,
            lineOffset: bodyIndex
        )
        return findings.sorted { $0.line < $1.line }
    }

    private static let gitWrittenPrefixes = [
        "Merge ", "Revert \"", "Reapply \"", "fixup! ", "squash! ", "amend! ",
    ]
}
