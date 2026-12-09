/// One line of a Markdown document and what it holds.
package struct MarkdownLine: Sendable {
    /// What a line of Markdown holds, which decides the checks that apply to it.
    package enum Kind: Sendable {
        /// Text that people read, including headings, list items and table rows.
        case prose

        /// A line inside a fenced code block, or the fence itself.
        case code

        /// YAML front matter, an HTML comment, or a blank line.
        case ignored
    }

    /// The line number, counted from 1.
    package var number: Int

    /// The line with any inline HTML comment removed.
    package var text: String

    package var kind: Kind

    /// Whether the line is prose that follows a line that is not, so that it starts a paragraph.
    package var startsParagraph = false
}

/// Splits Markdown into lines and marks which of them are prose.
package enum Markdown {
    /// Returns every line of the document with what it holds.
    ///
    /// Lines end at `\n`, and a `\r` before it is dropped.
    package static func lines(of document: String) -> [MarkdownLine] {
        let rawLines = document.split(separator: "\n", omittingEmptySubsequences: false)
            .map { $0.hasSuffix("\r") ? String($0.dropLast()) : String($0) }
        var result: [MarkdownLine] = []
        var fence: String?
        var inFrontMatter = rawLines.first == "---"
        var inComment = false
        for (index, rawLine) in rawLines.enumerated() {
            let number = index + 1
            if inFrontMatter {
                result.append(MarkdownLine(number: number, text: rawLine, kind: .ignored))
                if index > 0, rawLine == "---" {
                    inFrontMatter = false
                }
                continue
            }
            let trimmed = String(rawLine.drop { $0 == " " || $0 == "\t" })
            if let marker = fence {
                result.append(MarkdownLine(number: number, text: rawLine, kind: .code))
                if trimmed.hasPrefix(marker) {
                    fence = nil
                }
                continue
            }
            if !inComment, let marker = fenceMarker(trimmed) {
                fence = marker
                result.append(MarkdownLine(number: number, text: rawLine, kind: .code))
                continue
            }
            var text = rawLine
            if inComment {
                guard let end = text.firstRange(of: "-->") else {
                    result.append(MarkdownLine(number: number, text: rawLine, kind: .ignored))
                    continue
                }
                text = String(text[end.upperBound...])
                inComment = false
            }
            text = text.replacing(/<!--.*?-->/, with: "")
            if let start = text.firstRange(of: "<!--") {
                text = String(text[..<start.lowerBound])
                inComment = true
            }
            let isBlank = text.allSatisfy { $0 == " " || $0 == "\t" }
            var line = MarkdownLine(number: number, text: text, kind: isBlank ? .ignored : .prose)
            line.startsParagraph = !isBlank && result.last?.kind != .prose
            result.append(line)
        }
        return result
    }

    /// Returns the number of words in the line, not counting pictures, link targets and HTML tags.
    package static func wordCount(of line: String) -> Int {
        line
            .replacing(#/!\[[^\]]*\]\([^)]*\)/#, with: " ")
            .replacing(#/\]\([^)]*\)/#, with: "]")
            .replacing(#/</?[A-Za-z][^>]*>/#, with: " ")
            .split(whereSeparator: \.isWhitespace)
            .filter { word in word.contains { $0.isLetter || $0.isNumber } }
            .count
    }

    private static func fenceMarker(_ trimmedLine: String) -> String? {
        if trimmedLine.hasPrefix("```") {
            return "```"
        }
        if trimmedLine.hasPrefix("~~~") {
            return "~~~"
        }
        return nil
    }
}
