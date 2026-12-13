import Foundation
import RorkMarkdown
import SwiftUI
import Synchronization
import Testing
import UIKit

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

/// A highlighter call with the time it took, or a wait of the reply after a call.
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
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        pause: { log.record(.pause($0)) }
    )
    document.layout.codeHighlighter = CodeHighlighter(LoggingHighlighter(log: log))
    document.update(text: "```swift\nlet a = 1\n", isComplete: false)
    document.update(text: "```swift\nlet a = 1\nlet b = 2\n", isComplete: false)
    await document.layout.laidOut()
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
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeHighlighter = CodeHighlighter(highlighter)
    document.update(text: "```swift\nlet a = 1\n", isComplete: false)
    document.update(text: "```swift\nlet a = 1\nlet b = 2\n", isComplete: false)
    document.update(text: "```swift\nlet a = 1\nlet b = 2\nlet c = 3\nlet d", isComplete: false)
    await document.layout.laidOut()
    #expect(
        highlighter.receivedCode == [
            MarkdownCode(text: "let a = 1", language: "swift"),
            MarkdownCode(text: "let a = 1\nlet b = 2\nlet c = 3", language: "swift"),
        ]
    )

    document.update(text: "```swift\nlet a = 1\nlet b = 2\nlet c = 3\nlet d", isComplete: true)
    await document.layout.laidOut()
    #expect(highlighter.receivedCode.count == 3)
    #expect(highlighter.receivedCode.last?.text == "let a = 1\nlet b = 2\nlet c = 3\nlet d")
}

@MainActor
@Test("A reply that replaces a complete one colors its first line once the line ends")
func replacementReplyColorsItsFirstLine() async {
    let highlighter = RecordingHighlighter()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeHighlighter = CodeHighlighter(highlighter)
    document.update(text: "Done.", isComplete: true)
    document.update(text: "```swift\nle", isComplete: false)
    await document.layout.laidOut()
    document.update(text: "```swift\nlet x = 1\n```", isComplete: true)
    await document.layout.laidOut()
    #expect(highlighter.receivedCode == [MarkdownCode(text: "let x = 1", language: "swift")])
}

@MainActor
@Test("A replacement that changes the text or language of highlighted lines colors them again")
func replacementOfHighlightedLinesColorsAgain() async {
    let highlighter = RecordingHighlighter()
    let jobs = HeldJobs()
    let reply = ReplyLayout(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    reply.codeHighlighter = CodeHighlighter(highlighter)
    var replacement = PatchChanges()
    replacement.isFullReplacement = true
    func show(_ language: String, _ line: String) {
        let document = TestDocument([.code(info: language, lines: [line])])
        reply.apply(
            replacement,
            blocks: document.blocks,
            source: document.source,
            plainTextFrom: nil,
            isComplete: true
        )
    }
    show("swift", "let a")
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    jobs.isHolding = false
    show("swift", "var b")
    await reply.laidOut()
    show("python", "var b")
    await reply.laidOut()
    #expect(
        highlighter.receivedCode == [
            MarkdownCode(text: "let a", language: "swift"),
            MarkdownCode(text: "var b", language: "swift"),
            MarkdownCode(text: "var b", language: "python"),
        ]
    )
}

@MainActor
@Test("A highlighter set together with a new reply receives only the new reply's code")
func newHighlighterWithNewReplyGetsOnlyItsCode() async {
    let highlighter = RecordingHighlighter()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.laidOut()
    document.layout.codeHighlighter = CodeHighlighter(highlighter)
    document.update(text: "```python\nb = 2\n```", isComplete: true)
    await document.layout.laidOut()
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

@Test("A highlight across the lines of two units colors the same characters in each unit")
func highlightAcrossUnitsColorsEachUnit() throws {
    let lines = (0..<40).map { "value\($0) = \($0)" }
    let document = TestDocument([.code(info: "swift", lines: lines)])
    let units = LayoutUnits(of: document.blocks[0], source: document.source)
    #expect(units.count == 2)
    #expect(units.codeLineCounts.all == 40)
    #expect(units.codeLineCounts.ended == 40)
    let codeLines = (0..<units.count).flatMap { units[$0].codeLines() }
    #expect(codeLines == lines)
    let text = codeLines.joined(separator: "\n")
    let start = try #require(text.range(of: "= 30"))
    let end = try #require(text.range(of: "value33"))
    let colors = CodeColors(
        [
            MarkdownCodeHighlight(
                range: start.lowerBound..<end.upperBound,
                color: Color(uiColor: .systemRed)
            )
        ],
        lines: codeLines,
        text: text
    )
    let texts = (0..<units.count).map { index in
        BlockText(
            block: units[index].block,
            source: units[index].source,
            style: TextSize.standard.style,
            width: LayoutSample.width,
            children: units[index].children,
            codeColors: colors,
            firstCodeLine: index * 32
        )
    }
    #expect(redText(of: texts[0]) == "= 30\nvalue31 = 31")
    #expect(redText(of: texts[1]) == "value32 = 32\nvalue33")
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

private func redText(of text: BlockText) -> String {
    let traits = UITraitCollection(userInterfaceStyle: .light)
    let red = UIColor.systemRed.resolvedColor(with: traits)
    let string = text.string
    var red16: [UInt16] = []
    string.enumerateAttribute(
        .foregroundColor,
        in: NSRange(location: 0, length: string.length)
    ) { value, range, _ in
        guard let color = value as? UIColor, color.resolvedColor(with: traits) == red else {
            return
        }
        red16.append(contentsOf: (string.string as NSString).substring(with: range).utf16)
    }
    return String(decoding: red16, as: UTF16.self)
}
