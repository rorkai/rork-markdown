import RepositoryRules
import SwiftRules
import Testing

@Suite("Public declarations need a doc comment")
struct PublicDocumentationTests {
    @Test("A requirement of a public protocol needs a doc comment")
    func protocolRequirement() {
        let source = """
            /// Reads a value from a source.
            public protocol Reader {
                func read() -> Int
            }
            """
        #expect(undocumentedLines(in: source) == [3])
    }

    @Test("A member of a public extension needs a doc comment")
    func publicExtensionMember() {
        let source = """
            /// A value in a box.
            public struct Box {}

            public extension Box {
                func implied() {}
            }
            """
        #expect(undocumentedLines(in: source) == [5])
    }

    @Test("Members that do not become public need no doc comment")
    func membersThatStayInternal() {
        let source = """
            protocol Writer {
                func write()
            }

            /// A value in a box.
            public struct Box {
                func measure() {}
            }

            extension Box {
                func internalHelper() {}
            }

            public extension Box {
                private func privateHelper() {}

                /// Returns the value the box holds.
                func documented() -> Int { 0 }
            }
            """
        #expect(undocumentedLines(in: source).isEmpty)
    }
}

private func undocumentedLines(in source: String) -> [Int] {
    SwiftSource.check(source, path: "Sample.swift").findings
        .filter { $0.message.hasPrefix("This declaration is public") }
        .map(\.line)
}
