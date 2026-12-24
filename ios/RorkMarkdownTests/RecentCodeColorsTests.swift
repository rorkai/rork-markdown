import RorkMarkdown
import SwiftUI
import Synchronization
import Testing
import UIKit

/// The code that highlighters colored, in the order of their calls.
private final class HighlighterCalls: Sendable {
    private let recorded = Mutex<[MarkdownCode]>([])

    var code: [MarkdownCode] {
        recorded.withLock { $0 }
    }

    func record(_ code: MarkdownCode) {
        recorded.withLock { $0.append(code) }
    }
}

/// Gives each `let` one color and records the code of each call.
private struct KeywordHighlighter: MarkdownCodeHighlighter {
    let calls: HighlighterCalls
    var color = Color(uiColor: .systemRed)

    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        calls.record(code)
        return code.text.ranges(of: "let").map { MarkdownCodeHighlight(range: $0, color: color) }
    }

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.calls === rhs.calls && lhs.color == rhs.color
    }
}

/// Returns a reply that shares its code colors and has no text yet.
@MainActor
private func makeReply(
    sharing colors: RecentCodeColors,
    highlighter: KeywordHighlighter,
    engine: TextEngine = .core,
    schedule: @escaping ReplyLayout.JobScheduler = { start in Task { start() } }
) -> ReplyDocument {
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: engine.laysOutTextWithCore,
        schedule: schedule
    )
    document.layout.recentCodeColors = colors
    document.layout.codeHighlighter = CodeHighlighter(highlighter)
    return document
}

/// Returns whether the reply draws saturated red with what it can lay out on the main actor.
@MainActor
private func drawsRed(_ reply: ReplyLayout) -> Bool {
    reply.ensureLayout(in: 0..<400)
    let canvas = InkCanvas(width: reply.width, height: 400) { context in
        for unit in reply.units(in: CGRect(x: 0, y: 0, width: reply.width, height: 400)) {
            context.saveGState()
            context.translateBy(x: 0, y: unit.top)
            let layout = unit.layout
            layout.draw(lines: layout.lines.indices, in: context, for: .standard)
            context.restoreGState()
        }
    }
    let pixels = canvas.pixels
    for pixel in stride(from: 0, to: pixels.count, by: 4)
    where pixels[pixel] > 200 && max(pixels[pixel + 1], pixels[pixel + 2]) < 120 {
        return true
    }
    return false
}

@MainActor
@Test(
    "A new view of finished code has its colors in the first layout, without a highlighter call",
    arguments: TextEngine.allCases
)
func newViewHasRecentCodeColors(engine: TextEngine) async {
    let calls = HighlighterCalls()
    let colors = RecentCodeColors(byteLimit: 100_000)
    let text = "Code:\n\n```swift\nlet a = 1\nlet b = 2\n```\n\nDone."
    let highlighter = KeywordHighlighter(calls: calls)
    let first = makeReply(sharing: colors, highlighter: highlighter, engine: engine)
    first.update(text: text, isComplete: true)
    await first.layout.laidOut()
    #expect(calls.code == [MarkdownCode(text: "let a = 1\nlet b = 2", language: "swift")])

    let jobs = HeldJobs()
    let second = makeReply(
        sharing: colors,
        highlighter: highlighter,
        engine: engine,
        schedule: jobs.schedule
    )
    second.update(text: text, isComplete: true)
    #expect(drawsRed(second.layout))
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    jobs.isHolding = false
    await second.layout.laidOut()
    #expect(calls.code.count == 1)
}

@MainActor
@Test("Other text, another language or another highlighter never takes the recent colors")
func recentCodeColorsBelongToOneCode() async {
    let calls = HighlighterCalls()
    let colors = RecentCodeColors(byteLimit: 100_000)
    let red = KeywordHighlighter(calls: calls)
    let blue = KeywordHighlighter(calls: calls, color: Color(uiColor: .systemBlue))
    let replies: [(text: String, highlighter: KeywordHighlighter)] = [
        ("```swift\nlet a = 1\n```", red),
        ("```swift\nlet a = 2\n```", red),
        ("```js\nlet a = 1\n```", red),
        ("```\nlet a = 1\n```", red),
        ("```swift\nlet a = 1\n```", blue),
    ]
    for reply in replies {
        let document = makeReply(sharing: colors, highlighter: reply.highlighter)
        document.update(text: reply.text, isComplete: true)
        await document.layout.laidOut()
    }
    #expect(calls.code.count == replies.count)

    let other = makeReply(sharing: colors, highlighter: blue)
    other.update(text: replies[0].text, isComplete: true)
    #expect(!drawsRed(other.layout))
    other.layout.codeHighlighter = CodeHighlighter(red)
    await other.layout.laidOut()
    #expect(drawsRed(other.layout))
    #expect(calls.code.count == replies.count)
}

@MainActor
@Test("Code that streams shares its colors only once it is finished", arguments: [false, true])
func streamedCodeSharesFinishedColors(endsWithTheReply: Bool) async {
    let calls = HighlighterCalls()
    let colors = RecentCodeColors(byteLimit: 100_000)
    let document = makeReply(sharing: colors, highlighter: KeywordHighlighter(calls: calls))
    var text = "```swift\n"
    for line in ["let a = 1\n", "let b = 2\n", "```\n"] {
        text += line
        document.update(text: text, isComplete: false)
        await document.layout.laidOut()
        #expect(colors.byteCount == 0)
    }
    if endsWithTheReply {
        document.update(text: text, isComplete: true)
    } else {
        document.update(text: text + "\nDone", isComplete: false)
    }
    await document.layout.laidOut()
    #expect(colors.byteCount > 0)
    #expect(calls.code.count == 2)
    let shared = colors.colors(
        from: CodeHighlighter(KeywordHighlighter(calls: calls)),
        size: CodeSize(lineCount: 2, length: 20)
    ) {
        MarkdownCode(text: "let a = 1\nlet b = 2", language: "swift")
    }
    #expect(shared?.lines.map(\.count) == [1, 1])
}

@MainActor
@Test("Recent colors stay below their limit in bytes and go away on a memory warning")
func recentCodeColorsStayBelowTheirLimit() {
    let highlighter = KeywordHighlighter(calls: HighlighterCalls())
    let limit = 4_000
    let center = NotificationCenter()
    let colors = RecentCodeColors(byteLimit: limit, notificationCenter: center)
    func code(_ index: Int, length: Int = 200) -> MarkdownCode {
        MarkdownCode(text: "let \(index)" + String(repeating: " ", count: length))
    }
    func size(_ code: MarkdownCode) -> CodeSize {
        CodeSize(lineCount: 1, length: code.text.utf16.count)
    }
    func keep(_ code: MarkdownCode) {
        let runs = CodeColors(
            highlighter.highlights(for: code),
            lines: [code.text],
            text: code.text
        )
        if let kept = RecentCodeColors.Code(code, colors: runs) {
            colors.keep(runs, of: kept, size: size(code), from: CodeHighlighter(highlighter))
        }
    }
    func isKept(_ code: MarkdownCode) -> Bool {
        colors.colors(from: CodeHighlighter(highlighter), size: size(code)) { code } != nil
    }
    keep(code(0))
    keep(code(0))
    let size = colors.byteCount
    #expect(size > 200)
    for index in 1..<100 {
        keep(code(index))
        #expect(colors.byteCount <= limit)
        #expect(isKept(code(0)))
    }
    #expect(colors.byteCount > limit / 2)
    #expect(isKept(code(99)))
    #expect(!isKept(code(1)))

    keep(code(100, length: limit))
    #expect(!isKept(code(100, length: limit)))
    #expect(isKept(code(0)))

    center.post(
        name: UIApplication.didReceiveMemoryWarningNotification,
        object: nil
    )
    #expect(colors.byteCount == 0)
    #expect(!isKept(code(0)))
}

@Test("Colors of code that takes long to compare are not kept", arguments: [0, 1])
func recentCodeColorsLeaveOutLongCode(excess: Int) {
    let length = RecentCodeColors.maximumCodeLength + excess
    let code = MarkdownCode(text: "let" + String(repeating: " ", count: length - 3))
    let runs = CodeColors(
        KeywordHighlighter(calls: HighlighterCalls()).highlights(for: code),
        lines: [code.text],
        text: code.text
    )
    #expect((RecentCodeColors.Code(code, colors: runs) == nil) == (excess > 0))
}

@MainActor
@Test("A lookup of recent colors reads no code for a block of another size")
func recentCodeColorsReadNoCodeOfAnotherSize() async {
    let highlighter = KeywordHighlighter(calls: HighlighterCalls())
    let colors = RecentCodeColors(byteLimit: 100_000)
    let document = makeReply(sharing: colors, highlighter: highlighter)
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.laidOut()

    var readCount = 0
    func find(lineCount: Int, length: Int) -> CodeColors? {
        colors.colors(
            from: CodeHighlighter(highlighter),
            size: CodeSize(lineCount: lineCount, length: length)
        ) {
            readCount += 1
            return MarkdownCode(text: "let a = 1", language: "swift")
        }
    }
    #expect(find(lineCount: 1, length: 11) == nil)
    #expect(find(lineCount: 2, length: 10) == nil)
    #expect(readCount == 0)
    #expect(find(lineCount: 1, length: 10) != nil)
}

@MainActor
@Test("Markdown views of the same text call an equal highlighter once")
func markdownViewsShareCodeColors() async throws {
    let calls = HighlighterCalls()
    for _ in 0..<2 {
        let view = Markdown("```swift\nlet shared = 1\n```")
            .markdownCodeHighlighter(KeywordHighlighter(calls: calls))
        let host = UIHostingController(rootView: view)
        let window = try makeWindow()
        window.rootViewController = host
        window.isHidden = false
        window.layoutIfNeeded()
        let surface = try #require(surfaces(in: host.view).first)
        await surface.reply?.laidOut()
        #expect(calls.code.count == 1)
    }
}
