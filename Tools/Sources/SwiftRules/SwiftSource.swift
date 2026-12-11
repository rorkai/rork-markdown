package import RepositoryRules
import SwiftParser
import SwiftSyntax

/// Checks Swift source against the comment and documentation rules of the repository.
package enum SwiftSource {
    /// Returns the problems in one Swift file and the doc comments that the prose check reads.
    ///
    /// The prose rules live in the Rust `xtask` crate, so this check hands each doc comment's
    /// Markdown to `cargo xtask doc-comments` instead of judging its wording.
    ///
    /// - Parameters:
    ///   - source: The text of the file.
    ///   - path: The path to report findings under.
    /// - Returns: The findings in the order of the lines they are on, empty when the file follows
    ///   every rule, and the doc comments in the order they appear.
    package static func check(
        _ source: String,
        path: String
    ) -> (findings: [Finding], docComments: [DocComment]) {
        let tree = Parser.parse(source: source)
        let converter = SourceLocationConverter(fileName: path, tree: tree)
        let documentation = PublicDocumentation.undocumentedDeclarations(in: tree).map {
            Finding(
                path: path,
                line: converter.location(for: $0.positionAfterSkippingLeadingTrivia).line,
                message: PublicDocumentation.message
            )
        }
        let comments = SwiftComments.check(tree, converter: converter, path: path)
        let findings = (comments.findings + documentation).sorted { $0.line < $1.line }
        return (findings, comments.docComments)
    }
}

/// The Markdown of the doc comments before one declaration.
package struct DocComment: Equatable, Sendable {
    /// The source line of the first line of the Markdown, counted from 1.
    package var line: Int

    /// The text of the comment lines without their `///`, `/**`, `*/` and leading `*` markers, with
    /// one line for each source line from the first to the last.
    package var markdown: String

    /// Creates a doc comment from its first source line and its Markdown.
    package init(line: Int, markdown: String) {
        self.line = line
        self.markdown = markdown
    }
}
