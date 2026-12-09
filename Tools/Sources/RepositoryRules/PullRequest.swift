/// The rules for a pull request title and description.
///
/// `CONTRIBUTING.md` describes the shape these rules check.
package enum PullRequest {
    /// The section headings a description has, in this order.
    package static let sectionTitles = ["Problem", "Change", "Testing", "Known issues"]

    /// The most words a description may have, not counting code blocks, pictures and link targets.
    package static let maximumWords = 250

    /// The most words the opening sentence may have.
    package static let maximumOpeningWords = 40

    /// Returns the problems in a pull request title and description, or an empty array.
    package static func findings(title: String, body: String) -> [Finding] {
        titleFindings(title) + bodyFindings(body)
    }

    private static func titleFindings(_ title: String) -> [Finding] {
        let problems =
            ConventionalCommit.problems(inSubject: title)
            + PublicText.problems(in: title)
            + PublicText.authorshipProblems(in: title)
        return problems.map { Finding(path: "title", line: 1, message: $0) }
    }

    private static func bodyFindings(_ body: String) -> [Finding] {
        let lines = Markdown.lines(of: withoutGeneratedSummary(body))
        var findings: [Finding] = []
        func report(_ line: Int, _ message: String) {
            findings.append(Finding(path: "body", line: line, message: message))
        }

        let headings = lines.filter { $0.kind == .prose && $0.text.hasPrefix("#") }
        let expected = sectionTitles.map { "## \($0)" }
        let actual = headings.map { $0.text.trimmingTrailingSpaces() }
        if actual != expected {
            report(
                headings.first?.number ?? 1,
                "Use exactly the headings \(expected.joined(separator: ", ")), in that order. "
                    + "The description has \(actual.isEmpty ? "none" : actual.joined(separator: ", "))."
            )
        }

        let firstHeading = headings.first?.number ?? Int.max
        let opening = lines.filter { $0.number < firstHeading && $0.kind != .ignored }
        let openingWords = opening.reduce(0) { $0 + Markdown.wordCount(of: $1.text) }
        if openingWords == 0 {
            report(
                1,
                "Open with one sentence that says what is different after this pull request, with the "
                    + "number that measures it when there is one."
            )
        } else if openingWords > maximumOpeningWords {
            report(
                1,
                "The opening is \(openingWords) words. Keep it to one sentence of at most "
                    + "\(maximumOpeningWords) words with the outcome and its number."
            )
        }

        for (index, heading) in headings.enumerated() where actual == expected {
            let end = index + 1 < headings.count ? headings[index + 1].number : Int.max
            let hasContent = lines.contains {
                $0.number > heading.number && $0.number < end && $0.kind != .ignored
            }
            if !hasContent {
                report(
                    heading.number,
                    "The \(sectionTitles[index]) section is empty. Write \"None.\" if there is nothing to say."
                )
            }
        }

        let words = lines.filter { $0.kind == .prose }.reduce(0) {
            $0 + Markdown.wordCount(of: $1.text)
        }
        if words > maximumWords {
            report(
                1,
                "The description is \(words) words. Keep it to \(maximumWords), not counting code blocks "
                    + "and pictures, and leave out what the reader would not miss."
            )
        }

        for line in lines {
            for problem in PublicText.problems(in: line.text) {
                report(line.number, problem)
            }
            guard line.kind == .prose else {
                continue
            }
            let trimmed = line.text.drop { $0 == " " }
            if trimmed.hasPrefix("|") {
                report(
                    line.number,
                    "A table makes the description harder to scan. Say what was run and what it showed in "
                        + "a sentence, and put command output in a code block."
                )
            }
            if trimmed.lowercased().hasPrefix("<details") {
                report(
                    line.number,
                    "Folded text hides what the reader decides by. Keep that in the description and leave "
                        + "the rest to the commits."
                )
            }
            for problem in Prose.problems(
                in: line.text,
                kind: .markdown,
                startsParagraph: line.startsParagraph
            )
                + PublicText.authorshipProblems(in: line.text)
            {
                report(line.number, problem)
            }
        }
        return findings
    }

    private static func withoutGeneratedSummary(_ body: String) -> String {
        body.replacing(
            #/<!-- This is an auto-generated comment: release notes by coderabbit\.ai -->[\s\S]*?<!-- end of auto-generated comment: release notes by coderabbit\.ai -->/#
        ) { match in
            String(repeating: "\n", count: match.output.filter { $0 == "\n" }.count)
        }
    }
}

extension String {
    func trimmingTrailingSpaces() -> String {
        var text = self
        while text.last == " " || text.last == "\t" {
            text.removeLast()
        }
        return text
    }
}
