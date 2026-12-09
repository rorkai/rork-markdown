import Markdown

/// The rules for a pull request title and description.
///
/// `CONTRIBUTING.md` describes the shape these rules check.
package enum PullRequest {
    /// The section headings a description has, in this order.
    package static let sectionTitles = ["Problem", "Change", "Testing", "Known issues"]

    /// The most words a description may have, code blocks included, not counting pictures and link
    /// targets.
    package static let maximumWords = 250

    /// The most lines that all code blocks of a description may hold together.
    package static let maximumCodeLines = 20

    /// The most words the opening sentence may have.
    package static let maximumOpeningWords = 40

    /// Returns the problems in a pull request title and description, or an empty array.
    ///
    /// The public-text rules read the title and description exactly as GitHub stores them, HTML
    /// comments and generated sections included, because all of it is published. The other rules
    /// read the description as GitHub renders it.
    ///
    /// - Parameters:
    ///   - title: The pull request title.
    ///   - body: The pull request description, with any line endings.
    ///   - publicOnly: Whether to apply only the public-text rules, as for a pull request a bot
    ///     opened.
    /// - Returns: The findings, title first.
    package static func findings(title: String, body: String, publicOnly: Bool = false)
        -> [Finding]
    {
        var findings = PublicText.problems(in: title).map {
            Finding(path: "title", line: 1, message: $0)
        }
        for (index, line) in body.lines.enumerated() {
            findings += PublicText.problems(in: line).map {
                Finding(path: "body", line: index + 1, message: $0)
            }
        }
        guard !publicOnly else {
            return findings
        }
        let titleProblems =
            ConventionalCommit.problems(inSubject: title) + PublicText.authorshipProblems(in: title)
        findings += titleProblems.map { Finding(path: "title", line: 1, message: $0) }
        return findings
            + bodyFindings(MarkdownText.document(parsing: withoutGeneratedSummary(body)))
    }

    private static func bodyFindings(_ document: Document) -> [Finding] {
        var findings: [Finding] = []
        func report(_ line: Int, _ message: String) {
            findings.append(Finding(path: "body", line: line, message: message))
        }
        let blocks = Array(document.children)
        let headingIndices = blocks.indices.filter { blocks[$0] is Heading }
        let headings = headingIndices.compactMap { blocks[$0] as? Heading }
        let actual = headings.map { String(repeating: "#", count: $0.level) + " " + $0.plainText }
        let expected = sectionTitles.map { "## \($0)" }
        if actual != expected {
            report(
                headings.first.map(line) ?? 1,
                "Use exactly the headings \(expected.joined(separator: ", ")), in that order. "
                    + "The description has \(actual.isEmpty ? "none" : actual.joined(separator: ", "))."
            )
        }

        let opening = blocks[..<(headingIndices.first ?? blocks.endIndex)].filter(isVisible)
        if let problem = openingProblem(opening) {
            report(opening.first.map(line) ?? 1, problem)
        }

        if actual == expected {
            for (position, index) in headingIndices.enumerated() {
                let end =
                    position + 1 < headingIndices.count
                    ? headingIndices[position + 1] : blocks.endIndex
                if !blocks[(index + 1)..<end].contains(where: isVisible) {
                    report(
                        line(of: blocks[index]),
                        "The \(sectionTitles[position]) section has nothing a reader can see. Write "
                            + "\"None.\" if there is nothing to say."
                    )
                }
            }
        }

        let words = MarkdownText.wordCount(of: document)
        if words > maximumWords {
            report(
                1,
                "The description is \(words) words. Keep it to \(maximumWords), code blocks included, and "
                    + "leave out what the reader would not miss."
            )
        }

        let code = codeBlocks(in: document)
        let codeLines = code.reduce(0) { $0 + $1.code.trimmingTrailingSpaces().lines.count }
        if codeLines > maximumCodeLines, let first = code.first {
            report(
                line(of: first),
                "The code blocks hold \(codeLines) lines. Keep them to \(maximumCodeLines) in total, "
                    + "and quote only the lines of output that prove the point."
            )
        }

        for html in foldedSections(in: document) {
            report(
                line(of: html),
                "Folded text hides what the reader decides by. Keep that in the description and leave "
                    + "the rest to the commits."
            )
        }

        let prose = MarkdownText.proseBlocks(in: document)
        findings += Prose.findings(in: prose, kind: .markdown, path: "body")
        for line in prose.flatMap(\.lines) {
            for problem in PublicText.authorshipProblems(in: line.text) {
                report(line.number, problem)
            }
        }
        return findings.sorted { $0.line < $1.line }
    }

    private static func openingProblem(_ opening: [any Markup]) -> String? {
        let request =
            "Open with one sentence of at most \(maximumOpeningWords) words that says what is "
            + "different after this pull request, with the number that measures it when there is one."
        guard opening.count == 1, let paragraph = opening.first as? Paragraph else {
            return request
        }
        let words = MarkdownText.wordCount(of: paragraph)
        let text = MarkdownText.visibleLines(of: paragraph).map(\.text).joined(separator: " ")
        let sentences = text.matches(of: #/[.!?]["”’)]*\s+[\p{Lu}0-9]/#).count + 1
        if words > maximumOpeningWords || sentences > 1 {
            return "The opening has \(sentences) sentences and \(words) words. " + request
        }
        return nil
    }

    private static func isVisible(_ block: any Markup) -> Bool {
        switch block {
        case let code as CodeBlock:
            return !code.code.allSatisfy(\.isWhitespace)
        case let html as HTMLBlock:
            return !html.rawHTML.replacing(#/<!--[\s\S]*?-->/#, with: "").allSatisfy(\.isWhitespace)
        case is ThematicBreak:
            return false
        default:
            return hasVisibleInline(block)
        }
    }

    private static func hasVisibleInline(_ markup: any Markup) -> Bool {
        switch markup {
        case let text as Text:
            return !text.string.allSatisfy(\.isWhitespace)
        case is InlineCode, is Image, is SymbolLink:
            return true
        case let code as CodeBlock:
            return !code.code.allSatisfy(\.isWhitespace)
        case let html as InlineHTML:
            return !html.rawHTML.hasPrefix("<!--")
        default:
            return markup.children.contains(where: hasVisibleInline)
        }
    }

    private static func codeBlocks(in markup: any Markup) -> [CodeBlock] {
        if let code = markup as? CodeBlock {
            return [code]
        }
        return markup.children.flatMap(codeBlocks)
    }

    private static func foldedSections(in markup: any Markup) -> [any Markup] {
        switch markup {
        case let html as HTMLBlock where html.rawHTML.lowercased().contains("<details"):
            return [html]
        case let html as InlineHTML where html.rawHTML.lowercased().hasPrefix("<details"):
            return [html]
        default:
            return markup.children.flatMap(foldedSections)
        }
    }

    private static func line(of markup: any Markup) -> Int {
        markup.range?.lowerBound.line ?? 1
    }

    private static func withoutGeneratedSummary(_ body: String) -> String {
        body.withUnixLineEndings.replacing(
            #/<!-- This is an auto-generated comment: release notes by coderabbit\.ai -->[\s\S]*?<!-- end of auto-generated comment: release notes by coderabbit\.ai -->/#
        ) { match in
            String(repeating: "\n", count: match.output.filter { $0 == "\n" }.count)
        }
    }
}
