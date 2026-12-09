/// The kind of text a prose check reads, which decides what counts as markup instead of prose.
package enum ProseKind: Sendable {
    /// A line of Markdown outside fenced code blocks and HTML comments.
    case markdown

    /// A line of a DocC comment. A single-word label such as `- Returns:` or a parameter entry is
    /// DocC markup there.
    case documentation

    /// A line of a commit message body. A single-word or hyphenated label such as
    /// `Signed-off-by:` is a Git trailer there.
    case commitMessage
}

/// The punctuation and line shapes that make text read as notes instead of sentences.
///
/// Each check reads one line after code spans, link targets, URLs, HTML tags and HTML entities
/// are taken out, so code and addresses never trigger it. `Docs/Writing.md` explains the rules.
package enum Prose {
    /// Returns a message for each prose rule that the line breaks, or an empty array.
    ///
    /// - Parameters:
    ///   - line: One line of text.
    ///   - kind: The kind of text the line belongs to.
    ///   - startsParagraph: Whether the line starts a paragraph. A wrapped line that continues a
    ///     sentence is not checked for a leading "label: explanation" shape.
    /// - Returns: The messages, in no particular order.
    package static func problems(
        in line: String,
        kind: ProseKind,
        startsParagraph: Bool = true
    ) -> [String] {
        let text = withoutMarkup(line)
        let leading = text.drop { $0 == " " || $0 == "\t" }
        if leading.hasPrefix("|") {
            return punctuationProblems(in: String(leading))
        }
        let (body, isListItem) = withoutBlockPrefix(String(leading))
        var problems = punctuationProblems(in: body)
        if hasSpacedDash(body) {
            problems.append(spacedDashMessage)
        }
        if body.hasPrefix("**") || body.hasPrefix("__") {
            problems.append(boldLeadInMessage)
        }
        if startsParagraph || isListItem, !leading.hasPrefix("#"), hasLabel(body, kind: kind) {
            problems.append(labelMessage)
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

    private static func punctuationProblems(in text: String) -> [String] {
        var problems: [String] = []
        if text.contains("—") || text.contains("―") {
            problems.append(emDashMessage)
        }
        if text.contains(";") {
            problems.append(semicolonMessage)
        }
        return problems
    }

    private static func withoutMarkup(_ line: String) -> String {
        line
            .replacing(/&#?[A-Za-z0-9]+;/, with: " ")
            .replacing(/``[^`]+``/, with: "code")
            .replacing(/`[^`]+`/, with: "code")
            .replacing(#/!\[[^\]]*\]\([^)]*\)/#, with: " ")
            .replacing(#/\]\([^)]*\)/#, with: "]")
            .replacing(#/<[a-z][a-z0-9+.-]*:[^>\s]*>/#, with: " ")
            .replacing(#/[a-z][a-z0-9+.-]*://\S+/#, with: " ")
            .replacing(#/</?[A-Za-z][^>]*>/#, with: " ")
    }

    private static func withoutBlockPrefix(_ line: String) -> (text: String, isListItem: Bool) {
        var text = line
        while let match = text.prefixMatch(of: /\s*>\s?/) {
            text = String(text[match.range.upperBound...])
        }
        guard let match = text.prefixMatch(of: /\s*(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?/) else {
            return (text, false)
        }
        return (String(text[match.range.upperBound...]), true)
    }

    private static func hasSpacedDash(_ text: String) -> Bool {
        if text.contains(" - ") || text.contains(" -- ") || text.contains(" – ") {
            return true
        }
        return text.replacing(/\d–\d/, with: "").contains("–")
    }

    private static func hasLabel(_ text: String, kind: ProseKind) -> Bool {
        let unquoted = text.replacing(/"[^"]*"/, with: "quote").replacing(/“[^”]*”/, with: "quote")
        guard let match = unquoted.prefixMatch(of: /(?<label>[^:]{1,60}): +\S/) else {
            return false
        }
        let label = match.label
        guard !label.contains(where: { ".!?".contains($0) }) else {
            return false
        }
        let words = label.split(whereSeparator: \.isWhitespace)
        guard !words.isEmpty, words.count <= 3 else {
            return false
        }
        switch kind {
        case .markdown:
            return true
        case .documentation:
            return words.count > 1 && label.wholeMatch(of: /Parameter \S+/) == nil
        case .commitMessage:
            return words.count > 1 && label != "BREAKING CHANGE"
        }
    }
}
