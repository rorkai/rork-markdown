package import RepositoryRules
import SwiftParser
import SwiftSyntax

/// Checks Swift source against the comment and documentation rules of the repository.
package enum SwiftSource {
    /// Returns the problems in one Swift file, in the order of the lines they are on.
    ///
    /// - Parameters:
    ///   - source: The text of the file.
    ///   - path: The path to report findings under.
    /// - Returns: The findings, or an empty array when the file follows every rule.
    package static func findings(in source: String, path: String) -> [Finding] {
        let tree = Parser.parse(source: source)
        let converter = SourceLocationConverter(fileName: path, tree: tree)
        let documentation = PublicDocumentation.undocumentedDeclarations(in: tree).map {
            Finding(
                path: path,
                line: converter.location(for: $0.positionAfterSkippingLeadingTrivia).line,
                message: PublicDocumentation.message
            )
        }
        let comments = SwiftComments.findings(in: tree, converter: converter, path: path)
        return (comments + documentation).sorted { $0.line < $1.line }
    }
}
