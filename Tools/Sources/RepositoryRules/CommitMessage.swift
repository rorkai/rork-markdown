/// The rules for a commit message that Git passes to the `commit-msg` hook.
package enum CommitMessage {
    /// Returns the problems in a commit message, or an empty array.
    ///
    /// Lines that start with `#` are Git's own instructions and are skipped, and so is everything
    /// below the scissors line that `git commit --verbose` adds. Subjects that Git writes itself,
    /// such as those of merges, reverts and fixups, skip the Conventional Commits rule.
    ///
    /// - Parameters:
    ///   - message: The full text of the commit message file.
    ///   - path: The name to report findings under.
    /// - Returns: The findings in the order of the lines they are on.
    package static func findings(message: String, path: String) -> [Finding] {
        var lines: [(number: Int, text: String)] = []
        for (index, line) in message.split(separator: "\n", omittingEmptySubsequences: false)
            .enumerated()
        {
            if line.hasPrefix("# ------------------------ >8 ------------------------") {
                break
            }
            if !line.hasPrefix("#") {
                lines.append((index + 1, String(line)))
            }
        }
        while let last = lines.last, last.text.allSatisfy(\.isWhitespace) {
            lines.removeLast()
        }
        guard let subjectIndex = lines.firstIndex(where: { !$0.text.allSatisfy(\.isWhitespace) })
        else {
            return [Finding(path: path, line: 1, message: "The commit message is empty.")]
        }

        var findings: [Finding] = []
        let subject = lines[subjectIndex]
        if !gitWrittenPrefixes.contains(where: subject.text.hasPrefix) {
            for problem in ConventionalCommit.problems(inSubject: subject.text) {
                findings.append(Finding(path: path, line: subject.number, message: problem))
            }
        }
        let rest = lines[(subjectIndex + 1)...]
        if let second = rest.first, !second.text.allSatisfy(\.isWhitespace) {
            findings.append(
                Finding(
                    path: path,
                    line: second.number,
                    message: "Leave a blank line between the subject and the body."
                )
            )
        }
        var previousLineHasText = false
        for line in lines[subjectIndex...] {
            defer { previousLineHasText = !line.text.allSatisfy(\.isWhitespace) }
            var problems =
                PublicText.problems(in: line.text) + PublicText.authorshipProblems(in: line.text)
            let isCode = line.text.hasPrefix("    ") || line.text.hasPrefix("\t")
            if line.number != subject.number, !isCode {
                problems += Prose.problems(
                    in: line.text,
                    kind: .commitMessage,
                    startsParagraph: !previousLineHasText
                )
            }
            findings += problems.map { Finding(path: path, line: line.number, message: $0) }
        }
        return findings
    }

    private static let gitWrittenPrefixes = [
        "Merge ", "Revert \"", "Reapply \"", "fixup! ", "squash! ", "amend! ",
    ]
}
