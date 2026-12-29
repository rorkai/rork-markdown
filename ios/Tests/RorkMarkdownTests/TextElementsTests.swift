import RorkMarkdown
import Testing

/// Returns the elements of a code block with some lines.
private func codeElements(lines: [String]) throws -> [TextElement] {
    let document = TestDocument([.code(info: "swift", lines: lines)])
    return try #require(document.parts.first).elements(from: 0)
}

@Test("The size of a code block reads each element once for all of its lines")
func codeSizeReadsEachElementOnce() throws {
    let lines = (0..<100).map { "let value\($0) = \($0)" }
    let elements = try codeElements(lines: lines)
    try #require(elements.count == 4)
    var reads = [Int](repeating: 0, count: elements.count)
    let code = try #require(
        TextElements(count: elements.count) { index in
            reads[index] += 1
            return elements[index]
        }
    )
    reads = [0, 0, 0, 0]
    let size = code.codeSize
    #expect(size.lineCount == lines.count)
    #expect(size.length == lines.joined(separator: "\n").utf16.count + 1)
    #expect(reads.allSatisfy { $0 <= 2 }, "\(reads)")
}

@Test("A code block whose elements the core stops giving ends at the last one that it gave")
func codeEndsWhereTheCoreStops() throws {
    let lines = (0..<100).map { "let value\($0) = \($0)" }
    let elements = try codeElements(lines: lines)
    var given = elements.count
    let code = try #require(
        TextElements(count: elements.count) { $0 < given ? elements[$0] : nil }
    )
    let whole = try #require(code.code(after: .start))
    #expect(whole.text.utf16.count == code.codeSize.length)

    given = 2
    let shown = (0..<2).flatMap { elements[$0].codeLines() }
    #expect(code.elements(from: 0).count == 2)
    #expect(code.codeLines(0..<lines.count) == shown)
    #expect(code.codeLineCounts.all == 0 && code.codeLineCounts.ended == 0)
    #expect(code.codeSize.length < whole.text.utf16.count)
    #expect(code.code(after: .start) == nil)
    #expect(code.code(after: whole.end) == nil)
    #expect(code[3] == nil)
    #expect(code.codeLanguage == "swift")

    given = 0
    #expect(TextElements(count: elements.count) { _ in nil } == nil)
}
