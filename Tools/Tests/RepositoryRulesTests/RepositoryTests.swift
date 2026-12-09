import Foundation
import RepositoryRules
import Testing

@Suite("Repository files")
struct RepositoryTests {
    @Test("The pre-commit hook reads the staged bytes, not the working copy")
    func stagedSnapshot() throws {
        let temporary = try TemporaryRepository()
        try temporary.write("The parser stops early; the rest is dropped.\n", to: "Notes.md")
        try temporary.git("add", ".")
        try temporary.write("The parser stops early. The rest is dropped.\n", to: "Notes.md")
        let snapshot = temporary.url.appending(path: ".snapshot").path + "/"
        try temporary.git("checkout-index", "--all", "--prefix=\(snapshot)")
        let staged = Repository(directory: temporary.url.path, root: snapshot)
        let working = temporary.repository
        let paths = try working.trackedFiles(matching: Repository.markdownPathspecs)
        #expect(staged.markdownFindings(in: paths).map(\.line) == [1])
        #expect(working.markdownFindings(in: paths).isEmpty)
    }

    @Test("Markdown under a Fixtures directory is test input, not prose")
    func fixtures() throws {
        let temporary = try TemporaryRepository()
        try temporary.write("Two clauses; one line.\n", to: "Tests/Fixtures/sample.md")
        try temporary.write("One clause.\n", to: "README.md")
        try temporary.git("add", ".")
        let paths = try temporary.repository.trackedFiles(matching: Repository.markdownPathspecs)
        #expect(paths == ["README.md"])
    }

    @Test("A Markdown file that cannot be read is a finding")
    func unreadableMarkdown() throws {
        let temporary = try TemporaryRepository()
        try temporary.write(try #require("One clause.".data(using: .utf16)), to: "UTF16.md")
        let findings = temporary.repository.markdownFindings(in: ["UTF16.md", "Missing.md"])
        #expect(findings.map(\.path) == ["UTF16.md", "Missing.md"])
    }
}
