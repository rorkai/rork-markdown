/// The kind of text a prose check reads, which decides what counts as markup instead of prose.
package enum ProseKind: Sendable {
    /// A Markdown document.
    case markdown

    /// A pull request description, where a paragraph that opens with bold reads as a run-in label
    /// whatever follows the bold text.
    case pullRequest

    /// The repository's README, where a list item may open with a short bold phrase, as the items
    /// of a feature list on GitHub often do.
    case readme

    /// A DocC comment, where `- Returns:`, an aside such as `- Note:` and a parameter entry under
    /// `- Parameters:` are DocC fields.
    case documentation

    /// A commit message body, where the last paragraph can hold Git trailers such as
    /// `Signed-off-by:`.
    case commitMessage
}

/// The punctuation and shapes that make text read as notes instead of sentences.
///
/// The rules read the visible text of parsed Markdown, so code, link destinations, HTML and block
/// quotes never trigger them. Bare URLs and text in quotation marks are left out as well, because
/// their punctuation belongs to someone else. `Docs/Writing.md` explains the rules.
package enum Prose {
    /// Returns the findings for every prose rule that the blocks break.
    ///
    /// - Parameters:
    ///   - blocks: The prose blocks of one document, from ``MarkdownText/proseBlocks(in:)``.
    ///   - kind: The kind of text the document is.
    ///   - path: The path to report findings under.
    ///   - lineOffset: The number to add to each line, for a document that starts below line 1.
    /// - Returns: The findings in reading order.
    package static func findings(
        in blocks: [ProseBlock],
        kind: ProseKind,
        path: String,
        lineOffset: Int = 0
    ) -> [Finding] {
        var findings: [Finding] = []
        for block in blocks {
            guard let first = block.lines.first else {
                continue
            }
            func report(_ line: ProseLine, _ message: String) {
                findings.append(
                    Finding(path: path, line: line.number + lineOffset, message: message)
                )
            }
            if block.role == .paragraph {
                if opensWithLeadIn(block, kind: kind) {
                    report(first, boldLeadInMessage)
                } else if !block.opensWithBoldLabel, let label = label(in: first.text),
                    !isMarkup(label, in: block, kind: kind)
                {
                    report(first, labelMessage)
                }
            }
            for line in block.lines {
                for problem in punctuationProblems(in: line.text) {
                    report(line, problem)
                }
            }
        }
        return findings
    }

    /// Returns a message for each punctuation rule that one line of visible text breaks.
    package static func punctuationProblems(in line: String) -> [String] {
        let text = withoutQuotedMaterial(line)
        var problems: [String] = []
        if text.contains("—") || text.contains("―") {
            problems.append(emDashMessage)
        }
        if hasSpacedDash(text) {
            problems.append(spacedDashMessage)
        }
        if chainsClauses(text) {
            problems.append(semicolonMessage)
        }
        return problems
    }

    static let emDashMessage =
        "An em dash joins two thoughts into one sentence. Split them into two sentences or use a comma."

    static let spacedDashMessage =
        "A dash with spaces around it joins two thoughts into one sentence. Split them into two "
        + "sentences or use a comma. An en dash without spaces is fine between numbers, as in 1–16."

    static let semicolonMessage =
        "A semicolon chains two clauses. End the first sentence and start a new one."

    static let boldLeadInMessage =
        "A bold lead-in labels a point instead of stating it. Write the point as a plain sentence."

    static let labelMessage =
        "This line reads as \"label: explanation\". Write it as a sentence that states the point."

    private static let docCFields: Set<String> = [
        "attention", "author", "authors", "bug", "complexity", "copyright", "date", "experiment",
        "important", "invariant", "mutating variant", "non-mutating variant", "note", "parameters",
        "postcondition", "precondition", "remark", "remarks", "requires", "returns", "seealso",
        "since", "throws", "tip", "todo", "version", "warning",
    ]

    private static let trailerTokens: Set<String> = [
        "BREAKING CHANGE", "Cc", "Closes", "Fixes", "Link", "Refs", "Resolves",
    ]

    private static func opensWithLeadIn(_ block: ProseBlock, kind: ProseKind) -> Bool {
        switch kind {
        case .readme:
            return block.opensWithBoldLabel && !block.opensListItem
        case .pullRequest:
            return block.opensWithBold
        case .markdown, .documentation, .commitMessage:
            return block.opensWithBoldLabel
        }
    }

    private static func label(in line: String) -> String? {
        let text = withoutQuotedMaterial(line).drop(while: \.isWhitespace)
        guard let match = text.prefixMatch(of: /(?<label>[^:]{1,60}):[ \t]+\S/) else {
            return nil
        }
        let label = String(match.label)
        let words = label.split(whereSeparator: \.isWhitespace)
        guard !words.isEmpty, words.count <= 3, !label.contains(where: { ".!?".contains($0) })
        else {
            return nil
        }
        return label
    }

    private static func isMarkup(_ label: String, in block: ProseBlock, kind: ProseKind) -> Bool {
        switch kind {
        case .markdown, .pullRequest, .readme:
            return false
        case .documentation:
            guard block.opensListItem else {
                return false
            }
            let isParameterEntry = block.outerListItemText.map {
                $0.trimmingTrailingSpaces().lowercased() == "parameters:"
            }
            return docCFields.contains(label.lowercased())
                || label.wholeMatch(of: /Parameter \S+/.ignoresCase()) != nil
                || isParameterEntry == true
        case .commitMessage:
            let isTrailerToken =
                trailerTokens.contains(label)
                || label.wholeMatch(of: /[A-Za-z][A-Za-z0-9]*(?:-[A-Za-z0-9]+)+/) != nil
            return block.endsDocument && isTrailerToken
        }
    }

    private static func withoutQuotedMaterial(_ text: String) -> String {
        text
            .replacing(#/(?i)[a-z][a-z0-9+.-]*://\S+/#, with: " ")
            .replacing(/"[^"]*"/, with: "quote")
            .replacing(/“[^”]*”/, with: "quote")
            .replacing(/„[^“”]*[“”]/, with: "quote")
            .replacing(/«[^»]*»/, with: "quote")
    }

    private static func hasSpacedDash(_ text: String) -> Bool {
        if text.contains(" - ") || text.contains(" -- ") || text.contains(" – ") {
            return true
        }
        return text.replacing(/\d–\d/, with: "").contains("–")
    }

    private static func chainsClauses(_ text: String) -> Bool {
        var previous: Character?
        for character in text {
            if character == ";", let previous, endsEnglishClause(previous) {
                return true
            }
            if !character.isWhitespace {
                previous = character
            }
        }
        return false
    }

    private static func endsEnglishClause(_ character: Character) -> Bool {
        if character.isNumber || ")]}\"'’”%".contains(character) {
            return true
        }
        guard character.isLetter, let scalar = character.unicodeScalars.first else {
            return false
        }
        switch scalar.value {
        case 0x41...0x5A, 0x61...0x7A, 0xC0...0x24F, 0x1E00...0x1EFF:
            return true
        default:
            return false
        }
    }
}
