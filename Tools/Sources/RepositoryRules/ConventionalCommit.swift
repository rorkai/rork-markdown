/// The Conventional Commits rules for commit subjects and pull request titles.
package enum ConventionalCommit {
    /// The types a subject may start with.
    package static let types = [
        "build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style",
        "test",
    ]

    /// The longest subject, in characters, that fits in `git log --oneline` and a GitHub title.
    package static let maximumLength = 72

    /// Returns a message for each rule the subject breaks, or an empty array.
    ///
    /// The summary after the type also follows the punctuation rules of ``Prose``.
    package static func problems(inSubject subject: String) -> [String] {
        var problems: [String] = []
        let typeList = types.joined(separator: ", ")
        if let match = subject.wholeMatch(of: pattern) {
            if !types.contains(String(match.type)) {
                problems.append("\"\(match.type)\" is not a commit type. Use one of \(typeList).")
            }
            if match.summary.hasSuffix(".") {
                problems.append("End the summary without a full stop.")
            }
            problems += Prose.punctuationProblems(in: String(match.summary))
        } else {
            problems.append(
                "Write the subject as a type, a colon, one space and a summary, as in \"fix: a link in "
                    + "a table cell opens on the first tap\". The types are \(typeList)."
            )
        }
        if subject.count > maximumLength {
            problems.append(
                "The subject is \(subject.count) characters. Keep it to \(maximumLength) so it fits in "
                    + "git log and in a pull request title."
            )
        }
        return problems
    }

    private static var pattern: Regex<(Substring, type: Substring, summary: Substring)> {
        #/(?<type>[a-z]+)(?:\([A-Za-z0-9._\/-]+\))?!?: (?<summary>\S.*)/#
    }
}
