import RepositoryRules
import SwiftParser
import SwiftSyntax

/// The comment rules for Swift source.
///
/// A `//` or `/* */` comment is rejected unless it is a tool directive or a licence notice. A doc
/// comment is allowed only directly before a declaration at file or type scope, and its text must
/// follow the prose rules. `Docs/Writing.md` explains the policy.
enum SwiftComments {
    static let commentMessage =
        "Delete this comment. A reason a caller needs goes in the declaration's doc comment, and the "
        + "history of a change goes in its commit message. Docs/Writing.md says where each fact goes."

    static let misplacedDocumentationMessage =
        "A doc comment documents a declaration at file or type scope. Move this fact into the "
        + "enclosing declaration's doc comment, a name or a test."

    /// Returns the comment problems in one Swift file.
    ///
    /// - Parameters:
    ///   - source: The text of the file.
    ///   - path: The path to report findings under.
    /// - Returns: The findings in the order of the lines they are on.
    static func findings(in source: String, path: String) -> [Finding] {
        let tree = Parser.parse(source: source)
        let converter = SourceLocationConverter(fileName: path, tree: tree)
        var findings: [Finding] = []
        func line(at position: AbsolutePosition) -> Int {
            converter.location(for: position).line
        }

        for token in tree.tokens(viewMode: .sourceAccurate) {
            let documentsDeclaration = isDocumentable(token)
            var position = token.position
            var state = DocumentationState()
            for piece in token.leadingTrivia {
                findings += problems(
                    in: piece,
                    at: line(at: position),
                    path: path,
                    canDocument: documentsDeclaration,
                    state: &state
                )
                position = position.advanced(by: piece.sourceLength.utf8Length)
            }
            position = token.endPositionBeforeTrailingTrivia
            for piece in token.trailingTrivia {
                findings += problems(
                    in: piece,
                    at: line(at: position),
                    path: path,
                    canDocument: false,
                    state: &state
                )
                position = position.advanced(by: piece.sourceLength.utf8Length)
            }
        }
        return findings
    }

    private static func problems(
        in piece: TriviaPiece,
        at line: Int,
        path: String,
        canDocument: Bool,
        state: inout DocumentationState
    ) -> [Finding] {
        switch piece {
        case .lineComment(let text), .blockComment(let text):
            return isAllowed(text) ? [] : [Finding(path: path, line: line, message: commentMessage)]
        case .docLineComment(let text):
            guard canDocument else {
                return [Finding(path: path, line: line, message: misplacedDocumentationMessage)]
            }
            return proseFindings(
                in: [String(text.dropFirst(3))],
                firstLine: line,
                path: path,
                state: &state
            )
        case .docBlockComment(let text):
            guard canDocument else {
                return [Finding(path: path, line: line, message: misplacedDocumentationMessage)]
            }
            let lines = text.dropFirst(3).dropLast(2).split(
                separator: "\n",
                omittingEmptySubsequences: false
            )
            .map { String($0.drop { $0 == " " || $0 == "\t" || $0 == "*" }) }
            return proseFindings(in: lines, firstLine: line, path: path, state: &state)
        default:
            return []
        }
    }

    private static func proseFindings(
        in lines: [String],
        firstLine: Int,
        path: String,
        state: inout DocumentationState
    ) -> [Finding] {
        var findings: [Finding] = []
        for (offset, line) in lines.enumerated() {
            let trimmed = line.drop { $0 == " " }
            let startsParagraph = !state.previousLineHasText
            state.previousLineHasText = !trimmed.isEmpty
            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                state.inFence.toggle()
                continue
            }
            guard !state.inFence else {
                continue
            }
            let problems = Prose.problems(
                in: line,
                kind: .documentation,
                startsParagraph: startsParagraph
            )
            for problem in problems {
                findings.append(Finding(path: path, line: firstLine + offset, message: problem))
            }
        }
        return findings
    }

    private static func isAllowed(_ comment: String) -> Bool {
        comment.hasPrefix("// swift-tools-version:")
            || comment.hasPrefix("// swift-format-ignore")
            || comment.contains("Copyright")
            || comment.contains("SPDX-License-Identifier")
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

/// What the prose check remembers between the lines of one doc comment.
struct DocumentationState {
    /// Whether the previous line opened a fenced code block that has not closed yet.
    var inFence = false

    /// Whether the previous line had text, so that the current line continues its paragraph.
    var previousLineHasText = false
}
