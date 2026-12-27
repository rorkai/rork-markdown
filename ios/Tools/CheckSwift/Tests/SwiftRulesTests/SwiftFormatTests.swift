import Foundation
import Testing

@Suite(
    "The swift-format configuration",
    .enabled(if: FileManager.default.isExecutableFile(atPath: "/usr/bin/xcrun"))
)
struct SwiftFormatTests {
    @Test("Rejects a force unwrap")
    func rejectsForceUnwrap() throws {
        let source = """
            /// Returns the text to render.
            public func render(_ text: String?) -> String {
                text!
            }

            """
        let result = try lint(source)
        #expect(result.status != 0)
        #expect(result.output.contains("[NeverForceUnwrap]"))
    }

    @Test("Honors an ignore directive in the form the comment check allows")
    func honorsDirective() throws {
        let source = """
            /// Returns the text to render.
            public func render(_ text: String?) -> String {
                // swift-format-ignore: NeverForceUnwrap,NeverUseForceTry
                text!
            }

            """
        let result = try lint(source)
        #expect(result.status == 0, "\(result.output)")
    }

    private func lint(_ source: String) throws -> (status: Int32, output: String) {
        let configuration = URL(filePath: #filePath)
            .deletingLastPathComponent()
            .appending(path: "../../../../../.swift-format")
            .standardized
        let process = Process()
        let input = Pipe()
        let output = Pipe()
        process.executableURL = URL(filePath: "/usr/bin/xcrun")
        process.arguments = [
            "swift-format", "lint", "--strict", "--configuration", configuration.path,
            "--assume-filename", "Sources/Sample.swift", "-",
        ]
        process.standardInput = input
        process.standardOutput = output
        process.standardError = output
        try process.run()
        input.fileHandleForWriting.write(Data(source.utf8))
        try input.fileHandleForWriting.close()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return (process.terminationStatus, String(decoding: data, as: UTF8.self))
    }
}
