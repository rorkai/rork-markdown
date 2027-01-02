import Foundation
import SwiftUI
import Synchronization
import Testing
import UIKit

@testable import RorkMarkdown

/// Colors every `let` in red and records the code of each call.
private final class RecordingHighlighter: MarkdownCodeHighlighter {
    private let calls = Mutex<[MarkdownCode]>([])

    var receivedCode: [MarkdownCode] {
        calls.withLock { $0 }
    }

    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        calls.withLock { $0.append(code) }
        return code.text.ranges(of: "let").map {
            MarkdownCodeHighlight(range: $0, color: Color(uiColor: .systemRed))
        }
    }

    static func == (lhs: RecordingHighlighter, rhs: RecordingHighlighter) -> Bool {
        lhs === rhs
    }
}

/// A highlighter call with the time it took, or a wait of the document after a call.
private enum HighlightEvent {
    case call(text: String, duration: Duration)
    case pause(Duration)
}

/// Records highlighter calls and pauses in the order they happen.
private final class HighlightLog: Sendable {
    private let recorded = Mutex<[HighlightEvent]>([])

    var events: [HighlightEvent] {
        recorded.withLock { $0 }
    }

    func record(_ event: HighlightEvent) {
        recorded.withLock { $0.append(event) }
    }
}

/// Colors each `let` and logs each call with the time it took.
private struct LoggingHighlighter: MarkdownCodeHighlighter {
    let log: HighlightLog

    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        let clock = ContinuousClock()
        let start = clock.now
        let highlights = code.text.ranges(of: "let").map {
            MarkdownCodeHighlight(range: $0, color: Color(uiColor: .systemRed))
        }
        log.record(.call(text: code.text, duration: clock.now - start))
        return highlights
    }

    static func == (lhs: LoggingHighlighter, rhs: LoggingHighlighter) -> Bool {
        lhs.log === rhs.log
    }
}

@MainActor
@Test("A block waits as long as its last highlighter call took before it calls again")
func blockWaitsAfterEachCall() async throws {
    let log = HighlightLog()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        pause: { log.record(.pause($0)) }
    )
    document.layout.codeHighlighter = CodeHighlighter(LoggingHighlighter(log: log))
    document.update(text: "```swift\nlet a = 1\n", isComplete: false)
    document.update(text: "```swift\nlet a = 1\nlet b = 2\n", isComplete: false)
    await document.layout.waitForLayout()
    let events = log.events
    try #require(events.count == 4)
    guard case let .call(first, callDuration) = events[0], case let .pause(pause) = events[1],
        case let .call(second, _) = events[2], case .pause = events[3]
    else {
        Issue.record("Expected a call, a pause, a call and a pause, got \(events)")
        return
    }
    #expect(first == "let a = 1")
    #expect(second == "let a = 1\nlet b = 2")
    #expect(pause >= callDuration)
}

@MainActor
@Test("Lines that end during a highlighter call reach the highlighter in one later call")
func linesDuringACallWaitForOneLaterCall() async {
    let highlighter = RecordingHighlighter()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeHighlighter = CodeHighlighter(highlighter)
    document.update(text: "```swift\nlet a = 1\n", isComplete: false)
    document.update(text: "```swift\nlet a = 1\nlet b = 2\n", isComplete: false)
    document.update(text: "```swift\nlet a = 1\nlet b = 2\nlet c = 3\nlet d", isComplete: false)
    await document.layout.waitForLayout()
    #expect(
        highlighter.receivedCode == [
            MarkdownCode(text: "let a = 1", language: "swift"),
            MarkdownCode(text: "let a = 1\nlet b = 2\nlet c = 3", language: "swift"),
        ]
    )

    document.update(text: "```swift\nlet a = 1\nlet b = 2\nlet c = 3\nlet d", isComplete: true)
    await document.layout.waitForLayout()
    #expect(highlighter.receivedCode.count == 3)
    #expect(highlighter.receivedCode.last?.text == "let a = 1\nlet b = 2\nlet c = 3\nlet d")
}

@MainActor
@Test("A document that replaces a complete one colors its first line once the line ends")
func replacementDocumentColorsItsFirstLine() async {
    let highlighter = RecordingHighlighter()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeHighlighter = CodeHighlighter(highlighter)
    document.update(text: "Done.", isComplete: true)
    document.update(text: "```swift\nle", isComplete: false)
    await document.layout.waitForLayout()
    document.update(text: "```swift\nlet x = 1\n```", isComplete: true)
    await document.layout.waitForLayout()
    #expect(highlighter.receivedCode == [MarkdownCode(text: "let x = 1", language: "swift")])
}

@MainActor
@Test("A replacement that changes the text or language of highlighted lines colors them again")
func replacementOfHighlightedLinesColorsAgain() async {
    let highlighter = RecordingHighlighter()
    let jobs = HeldJobs()
    let layout = DocumentLayout(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    layout.codeHighlighter = CodeHighlighter(highlighter)
    let first = TestDocument([.code(info: "swift", lines: ["let a"])])
    let otherText = TestDocument([.code(info: "swift", lines: ["var b"])])
    let otherLanguage = TestDocument([.code(info: "python", lines: ["var b"])])
    layout.show(first, isComplete: true)
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    jobs.isHolding = false
    layout.update(from: first, to: otherText, isComplete: true)
    await layout.waitForLayout()
    layout.update(from: otherText, to: otherLanguage, isComplete: true)
    await layout.waitForLayout()
    #expect(
        highlighter.receivedCode == [
            MarkdownCode(text: "let a", language: "swift"),
            MarkdownCode(text: "var b", language: "swift"),
            MarkdownCode(text: "var b", language: "python"),
        ]
    )
}

@MainActor
@Test("A highlighter set together with a new document receives only the new document's code")
func newHighlighterWithNewDocumentGetsOnlyItsCode() async {
    let highlighter = RecordingHighlighter()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.waitForLayout()
    document.layout.codeHighlighter = CodeHighlighter(highlighter)
    document.update(text: "```python\nb = 2\n```", isComplete: true)
    await document.layout.waitForLayout()
    #expect(highlighter.receivedCode == [MarkdownCode(text: "b = 2", language: "python")])
}

@Test("Code that differs only in its Unicode normalization is other code")
func codeComparesUnicodeScalars() {
    let composed = MarkdownCode(text: "let caf\u{E9} = 1", language: "swift")
    let decomposed = MarkdownCode(text: "let cafe\u{301} = 1", language: "swift")
    #expect(composed != decomposed)
    #expect(Set([composed, decomposed]).count == 2)
    #expect(composed == MarkdownCode(text: "let caf\u{E9} = 1", language: "swift"))
}

/// Colors the code from one passage to the end of another one in red.
private struct PassageHighlighter: MarkdownCodeHighlighter {
    let start: String
    let end: String

    init(from start: String, through end: String) {
        self.start = start
        self.end = end
    }

    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        guard let start = code.text.range(of: start), let end = code.text.range(of: end) else {
            return []
        }
        let color = Color(uiColor: .systemRed)
        return [MarkdownCodeHighlight(range: start.lowerBound..<end.upperBound, color: color)]
    }
}

@MainActor
@Test("A highlight across the lines of two elements colors the same characters in each element")
func highlightAcrossElementsColorsEachElement() async throws {
    let lines = (0..<40).map { "value\($0) = \($0)" }
    let document = TestDocument([.code(info: "swift", lines: lines)])
    let elements = document.parts[0]
    #expect(elements.count == 2)
    #expect(elements.codeLineCounts?.all == 40)
    #expect(elements.codeLineCounts?.ended == 40)
    #expect((0..<elements.count).flatMap { elements[$0]?.codeLines() ?? [] } == lines)
    let layout = DocumentLayout(width: LayoutSample.width, style: TextSize.standard.style)
    layout.codeHighlighter = CodeHighlighter(PassageHighlighter(from: "= 30", through: "value33"))
    layout.show(document, isComplete: true)
    await layout.waitForLayout()
    let layouts = try layout.allFragments().map { try #require($0.layout as? CoreBlockLayout) }
    #expect(layouts.map { redText(of: $0) } == ["= 30value31 = 31", "value32 = 32value33"])
}

@Test("Overlapping highlights keep one run for each part of a line that a highlight shows in")
func overlappingHighlightsKeepVisibleRuns() {
    let lines = (0..<200).map { "line \($0)" }
    let text = lines.joined(separator: "\n")
    let palette: [Color] = [Color(uiColor: .systemRed), Color(uiColor: .systemBlue)]
    var highlights: [MarkdownCodeHighlight] = []
    var lineStart = text.startIndex
    for (index, line) in lines.enumerated() {
        highlights.append(
            MarkdownCodeHighlight(
                range: lineStart..<text.endIndex,
                color: palette[index % palette.count]
            )
        )
        lineStart = text.index(lineStart, offsetBy: line.count)
        if lineStart < text.endIndex {
            lineStart = text.index(after: lineStart)
        }
    }
    let colors = CodeColors(highlights, lines: lines, text: text)
    #expect(colors.lines.map(\.count) == Array(repeating: 1, count: lines.count))
    for (index, runs) in colors.lines.enumerated() {
        #expect(runs.first?.range == 0..<lines[index].utf16.count)
        #expect(runs.first?.color == palette[index % palette.count])
    }
}

/// Returns the characters whose glyphs draw in red, without the ends of lines.
private func redText(of layout: CoreBlockLayout) -> String {
    let characters = Array(layout.text.utf16)
    let frames = layout.frames(of: characters.indices.map { $0..<($0 + 1) })
    let offsets = layout.glyphRuns(lines: layout.lines.indices)
        .filter { $0.color == UIColor(Color(uiColor: .systemRed)) }
        .flatMap(\.positions)
        .compactMap { place in
            frames.firstIndex { rects in
                rects.contains { $0.contains(CGPoint(x: place.x + 1, y: place.y)) }
            }
        }
    return String(decoding: offsets.map { characters[$0] }, as: UTF16.self)
}
