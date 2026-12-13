import Foundation
import RorkMarkdown
import SwiftUI
import Synchronization
import Testing
import UIKit

/// Colours every `let` in red and records the code of each call.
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
@Test("A reply that replaces a complete one colours its first line once the line ends")
func replacementReplyColoursItsFirstLine() async {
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

@Test("A highlight across the lines of two units colours the same characters in each unit")
func highlightAcrossUnitsColoursEachUnit() throws {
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
