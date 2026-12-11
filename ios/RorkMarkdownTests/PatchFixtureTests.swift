import Foundation
import Testing

/// The fixture cases of patch format 1.0, read from `fixtures/patches` at the repository root.
///
/// The tests find the repository from the path of this file when it was compiled, which an iOS
/// simulator can read.
enum PatchFixtures {
    static let directory = URL(filePath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appending(path: "fixtures/patches", directoryHint: .isDirectory)

    /// Returns the name of every case folder, which is every folder that holds an `input.txt`.
    ///
    /// - Throws: An error when the folder cannot be read or holds no case, so that a test over the
    ///   cases cannot pass by running none of them.
    static func caseNames() throws -> [String] {
        let names = try FileManager.default.contentsOfDirectory(
            atPath: directory.path(percentEncoded: false)
        )
        .filter { name in
            FileManager.default.fileExists(
                atPath: directory.appending(path: "\(name)/input.txt").path(percentEncoded: false)
            )
        }
        .sorted()
        guard !names.isEmpty else {
            throw PatchFixtureError(
                description:
                    "\(directory.path()) holds no folder with an input.txt, so there is no fixture case to run."
            )
        }
        return names
    }

    /// Returns the first line where a transcript differs from the expected one, or `nil` when the
    /// two are equal byte for byte.
    static func firstDifference(between transcript: String, and expected: [UInt8]) -> String? {
        let actual = Array(transcript.utf8)
        guard actual != expected else {
            return nil
        }
        let actualLines = actual.split(separator: 0x0A, omittingEmptySubsequences: false)
        let expectedLines = expected.split(separator: 0x0A, omittingEmptySubsequences: false)
        let shared = min(actualLines.count, expectedLines.count)
        let index =
            (0..<shared).first { !actualLines[$0].elementsEqual(expectedLines[$0]) } ?? shared
        func line(_ lines: [ArraySlice<UInt8>]) -> String {
            lines.indices.contains(index)
                ? String(decoding: lines[index], as: UTF8.self) : "nothing"
        }
        return
            "Line \(index + 1) of the transcript reads `\(line(actualLines))` where expected.txt "
            + "reads `\(line(expectedLines))`."
    }
}

@Test(
    "Replaying a patch fixture case writes the transcript in its expected.txt byte for byte",
    arguments: try PatchFixtures.caseNames()
)
func patchFixtureReplayMatchesTranscript(caseName: String) throws {
    let directory = PatchFixtures.directory.appending(path: caseName, directoryHint: .isDirectory)
    let input = try Data(contentsOf: directory.appending(path: "input.txt"))
    let expected = try Data(contentsOf: directory.appending(path: "expected.txt"))
    let transcript = try PatchTranscript.replay(String(decoding: input, as: UTF8.self)) { name in
        FileManager.default.contents(
            atPath: directory.appending(path: name).path(percentEncoded: false)
        )
        .map { Array($0) }
    }
    let difference = PatchFixtures.firstDifference(between: transcript, and: Array(expected))
    #expect(
        difference == nil,
        "The transcript of the case \(caseName) differs from its expected.txt."
    )
}
