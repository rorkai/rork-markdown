import RorkMarkdown
import SwiftUI

/// Colours the keywords, strings, numbers and comments of a few languages.
///
/// The demo knows a handful of words for each language. That is enough to show colours arriving
/// line by line while a reply streams. A real app would use a full grammar for each language.
struct DemoCodeHighlighter: MarkdownCodeHighlighter {
    private static let keywords: [String: Set<String>] = [
        "swift": [
            "async", "await", "case", "else", "enum", "false", "for", "func", "guard", "if",
            "import", "in", "let", "nil", "private", "return", "static", "struct", "switch",
            "throws", "true", "try", "var",
        ],
        "python": [
            "and", "as", "class", "def", "elif", "else", "False", "for", "from", "if", "import",
            "in", "None", "not", "or", "return", "True", "while", "with",
        ],
        "sh": ["do", "done", "echo", "export", "fi", "for", "if", "in", "then"],
    ]

    /// The languages whose comments start with a number sign rather than two slashes.
    private static let hashCommentLanguages: Set<String> = ["python", "sh"]

    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        let language = code.language?.lowercased() ?? ""
        let keywords = Self.keywords[language] ?? []
        let tokens =
            Self.hashCommentLanguages.contains(language)
            ? #/
                (?<comment> \# [^\n]* )
                | (?<string> " (?: [^"\\\n] | \\. )* " )
                | (?<number> \b \d+ (?: \. \d+ )? \b )
                | (?<word> \b [A-Za-z_] \w* \b )
                /#
            : #/
                (?<comment> \/\/ [^\n]* )
                | (?<string> " (?: [^"\\\n] | \\. )* " )
                | (?<number> \b \d+ (?: \. \d+ )? \b )
                | (?<word> \b [A-Za-z_] \w* \b )
                /#
        var highlights: [MarkdownCodeHighlight] = []
        for match in code.text.matches(of: tokens) {
            let color: Color
            if match.output.comment != nil {
                color = Color(uiColor: .secondaryLabel)
            } else if match.output.string != nil {
                color = Color(uiColor: .systemRed)
            } else if match.output.number != nil {
                color = Color(uiColor: .systemIndigo)
            } else if let word = match.output.word, keywords.contains(String(word)) {
                color = Color(uiColor: .systemPink)
            } else {
                continue
            }
            highlights.append(MarkdownCodeHighlight(range: match.range, color: color))
        }
        return highlights
    }
}

/// Code blocks in a rounded box with room around the code.
struct BoxedCodeBlockStyle: MarkdownCodeBlockStyle {
    func makeBody(configuration: Configuration) -> MarkdownBlock {
        configuration.content
            .lineHeight(.exact(points: 19))
            .padding(12)
            .background(Color(uiColor: .secondarySystemBackground), cornerRadius: 12)
    }
}
