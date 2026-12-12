import Foundation
import RorkMarkdown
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

@Test(
    "Each applied patch of a fixture case reports the blocks it inserted, changed and removed",
    arguments: try PatchFixtures.caseNames()
)
func patchChangesMatchTheModel(caseName: String) throws {
    let directory = PatchFixtures.directory.appending(path: caseName, directoryHint: .isDirectory)
    let input = try Data(contentsOf: directory.appending(path: "input.txt"))
    var problems: [String] = []
    _ = try PatchTranscript.replay(
        String(decoding: input, as: UTF8.self),
        patch: { name in
            FileManager.default.contents(
                atPath: directory.appending(path: name).path(percentEncoded: false)
            )
            .map { Array($0) }
        },
        applied: { before, after, changes in
            problems += changeProblems(before: before, after: after, changes: changes)
        }
    )
    #expect(problems.isEmpty, "\(caseName): \(problems)")
}

/// Returns each way in which reported changes disagree with the blocks before and after a patch.
private func changeProblems(
    before: [PatchBlock],
    after: [PatchBlock],
    changes: PatchChanges
) -> [String] {
    guard !changes.isFullReplacement else {
        return []
    }
    var problems: [String] = []
    let previous = Dictionary(
        before.map { ($0.id, $0.records) },
        uniquingKeysWith: { first, _ in first }
    )
    let current = Dictionary(
        after.map { ($0.id, $0.records) },
        uniquingKeysWith: { first, _ in first }
    )
    let removed = Set(previous.keys).subtracting(current.keys)
    if removed != changes.removedBlocks {
        problems.append(
            "removed \(removed.sorted()) but reported \(changes.removedBlocks.sorted())"
        )
    }
    for (id, records) in current {
        guard let old = previous[id] else {
            if changes.changedBlocks[id] != 0 {
                problems.append(
                    "inserted block \(id) is reported from \(String(describing: changes.changedBlocks[id]))"
                )
            }
            continue
        }
        let unchangedCount = changes.changedBlocks[id] ?? max(old.count, records.count)
        for index in 0..<unchangedCount
        where
            !(old.indices.contains(index) && records.indices.contains(index)
            && sayTheSame(
                old[index],
                records[index],
                allowingRangeEnd: changes.changedBlocks[id] != nil
            ))
        {
            problems.append("block \(id) record \(index) changed before the reported index")
            break
        }
    }
    return problems
}

/// Whether two records say the same thing, apart from the range end and subtree size when a
/// Replace inside them may have changed those.
private func sayTheSame(_ first: PatchRecord, _ second: PatchRecord, allowingRangeEnd: Bool) -> Bool
{
    let sameContent =
        first.kind == second.kind && first.flags == second.flags && first.depth == second.depth
        && first.start == second.start && first.values == second.values
        && first.strings == second.strings
    return sameContent
        && (allowingRangeEnd || (first.end == second.end && first.size == second.size))
}
