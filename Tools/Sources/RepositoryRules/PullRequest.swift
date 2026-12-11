import Markdown

/// The rules for a pull request title and description.
///
/// `CONTRIBUTING.md` describes the shape these rules check.
package enum PullRequest {
    /// The section headings every description has, in this order.
    package static let requiredSections = ["Problem", "Solution", "Verification"]

    /// The section heading a description may add after the required ones.
    package static let optionalSection = "Notes"

    /// The most words a description may have, not counting code blocks, pictures, table markup and
    /// link targets.
    package static let maximumWords = 200

    /// The most lines that all code blocks of a description may hold together.
    package static let maximumCodeLines = 20

    /// The most words the summary above the first heading may have.
    package static let maximumSummaryWords = 40

    /// The most sentences the summary above the first heading may have.
    package static let maximumSummarySentences = 2

    /// The most list items one section may hold.
    package static let maximumListItems = 3

    /// Returns the problems in a pull request title and description, or an empty array.
    ///
    /// The rules read the description as GitHub renders it.
    ///
    /// - Parameters:
    ///   - title: The pull request title.
    ///   - body: The pull request description, with any line endings.
    /// - Returns: The findings, title first.
    package static func findings(title: String, body: String) -> [Finding] {
        ConventionalCommit.problems(inSubject: title).map {
            Finding(path: "title", line: 1, message: $0)
        }
            + bodyFindings(MarkdownText.document(parsing: body))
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
        let required = requiredSections.map { "## \($0)" }
        let optional = "## \(optionalSection)"
        let hasSections = actual == required || actual == required + [optional]
        if !hasSections {
            report(
                headings.first.map(line) ?? 1,
                "Use exactly the headings \(required.joined(separator: ", ")), in that order, and "
                    + "add \(optional) after them only when there is something to note. The "
                    + "description has \(actual.isEmpty ? "none" : actual.joined(separator: ", "))."
            )
        }

        let summary = blocks[..<(headingIndices.first ?? blocks.endIndex)].filter(isVisible)
        if let problem = summaryProblem(summary) {
            report(summary.first.map(line) ?? 1, problem)
        }

        if hasSections {
            for (position, index) in headingIndices.enumerated() {
                let end =
                    position + 1 < headingIndices.count
                    ? headingIndices[position + 1] : blocks.endIndex
                let section = blocks[(index + 1)..<end]
                let title = headings[position].plainText
                if !section.contains(where: isVisible) {
                    report(
                        line(of: blocks[index]),
                        title == optionalSection
                            ? "The \(title) section has nothing a reader can see. Leave the "
                                + "heading out when there is nothing to note."
                            : "The \(title) section has nothing a reader can see. Write at least "
                                + "one sentence."
                    )
                }
                let items = section.reduce(0) { $0 + listItemCount(in: $1) }
                if items > maximumListItems {
                    report(
                        line(of: blocks[index]),
                        "The \(title) section has \(items) list items. Keep a list to "
                            + "\(maximumListItems) parallel items and write the rest as sentences."
                    )
                }
            }
        }

        let words = MarkdownText.wordCount(of: document)
        if words > maximumWords {
            report(
                1,
                "The description is \(words) words, not counting code blocks. Keep it to "
                    + "\(maximumWords) and leave out what the reader would not miss."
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
        findings += Prose.findings(in: prose, kind: .pullRequest, path: "body")
        return findings.sorted { $0.line < $1.line }
    }

    private static func summaryProblem(_ summary: [any Markup]) -> String? {
        let request =
            "Open with a summary of one or two plain sentences and at most "
            + "\(maximumSummaryWords) words that says what this pull request does, with the number "
            + "that measures it when there is one. Leave out headings, labels and bold."
        guard summary.count == 1, let paragraph = summary.first as? Paragraph else {
            return request
        }
        if containsBold(paragraph) {
            return "The summary has bold text. " + request
        }
        let words = MarkdownText.wordCount(of: paragraph)
        let text = MarkdownText.visibleLines(of: paragraph).map(\.text).joined(separator: " ")
        let sentences = text.matches(of: #/[.!?]["”’)]*\s+[\p{Lu}0-9]/#).count + 1
        if words > maximumSummaryWords || sentences > maximumSummarySentences {
            return "The summary has \(sentences) sentences and \(words) words. " + request
        }
        return nil
    }

    private static func containsBold(_ markup: any Markup) -> Bool {
        markup is Strong || markup.children.contains(where: containsBold)
    }

    private static func listItemCount(in markup: any Markup) -> Int {
        (markup is ListItem ? 1 : 0) + markup.children.reduce(0) { $0 + listItemCount(in: $1) }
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
}
