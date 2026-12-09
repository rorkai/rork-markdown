import Foundation
import RepositoryRules
import Testing

struct Sample: Sendable, CustomTestStringConvertible {
    var name: String
    var text: String
    var lines: [Int] = []

    var testDescription: String { name }
}

func markdownProblemLines(_ text: String, kind: ProseKind = .markdown) -> [Int] {
    let document = MarkdownText.document(parsing: text, allowsFrontMatter: true)
    return Prose.findings(
        in: MarkdownText.proseBlocks(in: document),
        kind: kind,
        path: "Sample.md"
    )
    .map(\.line)
}

struct TemporaryRepository: ~Copyable {
    let url: URL

    init() throws {
        url = FileManager.default.temporaryDirectory
            .appending(path: "repository-rules-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        try git("init", "--quiet", "--initial-branch=main")
    }

    deinit {
        try? FileManager.default.removeItem(at: url)
    }

    var repository: Repository {
        Repository(directory: url.path)
    }

    func write(_ text: String, to path: String) throws {
        let file = url.appending(path: path)
        try FileManager.default.createDirectory(
            at: file.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try Data(text.utf8).write(to: file)
    }

    func write(_ data: Data, to path: String) throws {
        try data.write(to: url.appending(path: path))
    }

    @discardableResult
    func git(_ arguments: String...) throws -> String {
        let process = Process()
        let output = Pipe()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments =
            [
                "git", "-c", "user.name=Test", "-c", "user.email=test@example.com",
                "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null",
            ] + arguments
        process.currentDirectoryURL = url
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            throw GitError(arguments: arguments, status: process.terminationStatus)
        }
        return String(decoding: data, as: UTF8.self)
    }
}

struct GitError: Error {
    var arguments: [String]
    var status: Int32
}
