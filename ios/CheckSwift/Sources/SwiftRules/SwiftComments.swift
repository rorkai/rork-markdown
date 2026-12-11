import RepositoryRules
import SwiftSyntax

/// The comment rules for Swift source.
///
/// A `//` or `/* */` comment is rejected unless it is `// swift-tools-version:` on the first line
/// of a `Package.swift`, or a swift-format directive in one of its exact forms. A doc comment is
/// allowed only directly before a declaration at file or type scope, and the Rust prose check reads
/// its text. `docs/Writing.md` explains the policy.
enum SwiftComments {
    static let commentMessage =
        "Delete this comment. A reason a caller needs goes in the declaration's doc comment, and the "
        + "history of a change goes in its commit message. docs/Writing.md says where each fact goes."

    static let misplacedDocumentationMessage =
        "A doc comment documents a declaration at file or type scope. Move this fact into the "
        + "enclosing declaration's doc comment, a name or a test."

    /// Returns the comment problems in one parsed Swift file and the doc comments that the prose
    /// check reads.
    ///
    /// - Parameters:
    ///   - tree: The parsed file.
    ///   - converter: The converter that turns positions in the tree into line numbers.
    ///   - path: The path to report findings under.
    /// - Returns: The findings and the doc comments, each in the order of the lines they are on.
    static func check(
        _ tree: SourceFileSyntax,
        converter: SourceLocationConverter,
        path: String
    ) -> (findings: [Finding], docComments: [DocComment]) {
        var findings: [Finding] = []
        var docComments: [DocComment] = []
        for token in tree.tokens(viewMode: .sourceAccurate) {
            var documentation = DocumentationText()
            var position = token.position
            let canDocument = isDocumentable(token)
            for piece in token.leadingTrivia {
                let line = converter.location(for: position).line
                findings += problems(in: piece, at: line, path: path, canDocument: canDocument) {
                    documentation.append($0, at: line)
                }
                position = position.advanced(by: piece.sourceLength.utf8Length)
            }
            if let docComment = documentation.docComment {
                docComments.append(docComment)
            }
            position = token.endPositionBeforeTrailingTrivia
            for piece in token.trailingTrivia {
                let line = converter.location(for: position).line
                findings += problems(in: piece, at: line, path: path, canDocument: false) { _ in }
                position = position.advanced(by: piece.sourceLength.utf8Length)
            }
        }
        return (findings, docComments)
    }

    private static func problems(
        in piece: TriviaPiece,
        at line: Int,
        path: String,
        canDocument: Bool,
        document: (TriviaPiece) -> Void
    ) -> [Finding] {
        switch piece {
        case .lineComment(let text), .blockComment(let text):
            return isAllowed(text, onLine: line, path: path)
                ? [] : [Finding(path: path, line: line, message: commentMessage)]
        case .docLineComment, .docBlockComment:
            guard canDocument else {
                return [Finding(path: path, line: line, message: misplacedDocumentationMessage)]
            }
            document(piece)
            return []
        default:
            return []
        }
    }

    private static func isAllowed(_ comment: String, onLine line: Int, path: String) -> Bool {
        if line == 1, path == "Package.swift" || path.hasSuffix("/Package.swift"),
            comment.wholeMatch(of: #/\/\/ swift-tools-version: ?[0-9]+(?:\.[0-9]+){0,2}/#) != nil
        {
            return true
        }
        return comment.wholeMatch(
            of: #/\/\/ swift-format-ignore(?:-file)?(?:: *[A-Za-z]+(?:, *[A-Za-z]+)*)?/#
        ) != nil
    }

    private static func isDocumentable(_ token: TokenSyntax) -> Bool {
        var node = Syntax(token)
        var declaration: Syntax?
        while let parent = node.parent, parent.firstToken(viewMode: .sourceAccurate) == token {
            node = parent
            if node.is(DeclSyntax.self) {
                declaration = node
            }
        }
        guard var ancestor = declaration?.parent else {
            return false
        }
        while true {
            if ancestor.is(CodeBlockSyntax.self) || ancestor.is(ClosureExprSyntax.self)
                || ancestor.is(AccessorBlockSyntax.self)
            {
                return false
            }
            guard let parent = ancestor.parent else {
                return true
            }
            ancestor = parent
        }
    }
}

/// The Markdown of the doc comments before one declaration, with the source line of each line.
private struct DocumentationText {
    private var lines: [(number: Int, text: String)] = []

    mutating func append(_ piece: TriviaPiece, at line: Int) {
        switch piece {
        case .docLineComment(let text):
            lines.append((line, String(text.dropFirst(3))))
        case .docBlockComment(let text):
            let body = text.dropFirst(3).dropLast(2).split(
                separator: "\n",
                omittingEmptySubsequences: false
            )
            for (offset, text) in body.enumerated() {
                let trimmed = text.drop { $0 == " " || $0 == "\t" }
                lines.append(
                    (line + offset, String(trimmed.hasPrefix("*") ? trimmed.dropFirst() : trimmed))
                )
            }
        default:
            break
        }
    }

    var docComment: DocComment? {
        guard let first = lines.first?.number, let last = lines.last?.number else {
            return nil
        }
        var markdown = Array(repeating: "", count: last - first + 1)
        for line in lines {
            markdown[line.number - first] = line.text
        }
        return DocComment(line: first, markdown: markdown.joined(separator: "\n"))
    }
}
