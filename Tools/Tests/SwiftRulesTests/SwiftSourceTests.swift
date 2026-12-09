import RepositoryRules
import SwiftRules
import Testing

@Suite("Comments and documentation in Swift")
struct SwiftSourceTests {
    static let rejected = [
        SwiftSample(
            name: "A comment in a body and a doc comment on a statement",
            source: """
                /// Renders a document.
                public func render(_ text: String?) -> String {
                    // Fall back to an empty string.
                    let value = text!
                    /// Trims the text.
                    return value
                }
                """,
            lines: [3, 5]
        ),
        SwiftSample(
            name: "Notes in a doc comment",
            source: """
                /// Renders a document — fast; streaming: supported.
                public func render() {}
                """,
            lines: [1, 1]
        ),
        SwiftSample(
            name: "A licence header, a directive look-alike and undocumented members",
            source: """
                // Copyright 2026 Example Authors
                // Permission is hereby granted, free of charge, to any person.

                /// Reads a value from a source.
                public protocol Reader {
                    func read() -> Int
                }

                /// A value in a box.
                public struct Box {}

                // swift-format-ignore-this-explanation
                public extension Box {
                    // TODO: revisit Copyright handling here
                    func implied() {}
                }
                """,
            lines: [1, 2, 6, 12, 14, 15]
        ),
        SwiftSample(
            name: "A block comment",
            source: """
                /* Copyright 2026 Example Authors */

                /// A value in a box.
                public struct Box {}
                """,
            lines: [1]
        ),
        SwiftSample(
            name: "An empty doc comment",
            source: """
                ///
                public struct Value {}
                """,
            lines: [2]
        ),
        SwiftSample(
            name: "A tools version outside the first line of a manifest",
            source: "struct Value {}  // swift-tools-version: 6.2\n",
            path: "Sources/Value.swift",
            lines: [1]
        ),
        SwiftSample(
            name: "A tools version below the first line of a manifest",
            source: "\n// swift-tools-version: 6.2\n",
            path: "Package.swift",
            lines: [2]
        ),
        SwiftSample(
            name: "A label in a doc comment that is not a DocC field",
            source: """
                /// Renders a document.
                ///
                /// - Speed: one pass
                public func render() {}
                """,
            lines: [3]
        ),
    ]

    static let accepted = [
        SwiftSample(
            name: "A documented function",
            source: """
                /// Returns the text to render, or an empty string when there is none.
                ///
                /// - Parameter text: The Markdown source, or `nil` before the first update arrives.
                /// - Returns: The text, never `nil`.
                public func render(_ text: String?) -> String {
                    text ?? ""
                }
                """
        ),
        SwiftSample(
            name: "Documented members and a swift-format directive",
            source: """
                /// Reads a value from a source.
                public protocol Reader {
                    /// Returns the next value, or zero when the source is empty.
                    func read() -> Int
                }

                /// A value in a box.
                public struct Box {
                    /// The value the box holds.
                    public var value: Int?
                }

                public extension Box {
                    /// Returns the value, or a fallback when the box is empty.
                    ///
                    /// - Parameters:
                    ///   - fallback: The value to return when the box is empty.
                    /// - Returns: The value the box holds, or the fallback.
                    /// - Note: The box never changes.
                    func unwrapped(or fallback: Int) -> Int {
                        // swift-format-ignore: NeverForceUnwrap,NeverUseForceTry
                        value == nil ? fallback : value!
                    }
                }
                """
        ),
        SwiftSample(
            name: "A tools version on the first line of a manifest",
            source: "// swift-tools-version: 6.2\n\nimport PackageDescription\n",
            path: "Tools/Package.swift"
        ),
    ]

    @Test("Rejects comments and missing documentation", arguments: rejected)
    func rejects(_ sample: SwiftSample) {
        #expect(
            SwiftSource.findings(in: sample.source, path: sample.path).map(\.line) == sample.lines
        )
    }

    @Test("Accepts documented code without comments", arguments: accepted)
    func accepts(_ sample: SwiftSample) {
        #expect(SwiftSource.findings(in: sample.source, path: sample.path).isEmpty)
    }
}

struct SwiftSample: Sendable, CustomTestStringConvertible {
    var name: String
    var source: String
    var path = "Sources/Sample.swift"
    var lines: [Int] = []

    var testDescription: String { name }
}
