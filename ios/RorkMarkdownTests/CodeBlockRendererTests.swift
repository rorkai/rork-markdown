import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// Counts the views that a test's renderers make and keeps the code a live view reads.
@MainActor
private final class RendererProbe {
    var closedViews = 0
    var streamingCode: MarkdownStreamingCode?
}

/// Draws closed code blocks as plain text and counts its calls.
private struct CountingRenderer: MarkdownCodeBlockRenderer {
    let probe: RendererProbe

    func makeBody(code: MarkdownCode) -> some View {
        probe.closedViews += 1
        return Text(code.text)
    }

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.probe === rhs.probe
    }
}

/// Lists the lines of streaming code blocks and keeps the code it reads.
private struct LineRenderer: MarkdownStreamingCodeBlockRenderer {
    let probe: RendererProbe

    func makeBody(code: MarkdownStreamingCode) -> some View {
        probe.streamingCode = code
        return VStack(alignment: .leading, spacing: 0) {
            ForEach(code.lines) { line in
                Text(line.text)
            }
        }
    }

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.probe === rhs.probe
    }
}

/// Holds the work that a reply schedules for the next frame until a test runs it.
@MainActor
private final class Frames {
    private var waiting: [@MainActor () -> Void] = []

    var scheduled: Int {
        waiting.count
    }

    func schedule(_ work: @escaping @MainActor () -> Void) {
        waiting.append(work)
    }

    func run() {
        let work = waiting
        waiting = []
        for step in work {
            step()
        }
    }
}

@MainActor
private func wholeReply(of document: ReplyDocument) -> CGRect {
    CGRect(x: 0, y: 0, width: document.layout.width, height: document.layout.height)
}

@MainActor
@Test("A closed code block calls its renderer once while the reply grows after it")
func closedBlockCallsRendererOnce() async {
    let probe = RendererProbe()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    let code = "```swift\nlet a = 1\nlet b = 2\n```\n\n"
    document.update(text: code + "More", isComplete: false)
    await document.layout.laidOut()
    document.update(text: code + "More text after the block", isComplete: false)
    await document.layout.laidOut()
    document.update(text: code + "More text after the block.", isComplete: true)
    await document.layout.laidOut()

    #expect(probe.closedViews == 1)
    #expect(document.layout.customBlocks(in: wholeReply(of: document)).count == 1)
}

@MainActor
@Test("A code block at the end of a streaming reply closes once a later block starts or it ends")
func lastCodeBlockClosesLater() async {
    let probe = RendererProbe()
    let streamed = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    streamed.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    let code = "Intro\n\n```swift\nlet a = 1\n```"
    streamed.update(text: code, isComplete: false)
    await streamed.layout.laidOut()

    #expect(probe.closedViews == 0)
    #expect(streamed.layout.customBlocks(in: wholeReply(of: streamed)).isEmpty)

    streamed.update(text: code + "\n\nNext", isComplete: false)
    await streamed.layout.laidOut()

    #expect(probe.closedViews == 1)

    let complete = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    complete.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    complete.update(text: code, isComplete: false)
    await complete.layout.laidOut()
    complete.update(text: code, isComplete: true)
    await complete.layout.laidOut()

    #expect(probe.closedViews == 2)
}

@MainActor
@Test("Streamed lines reach a live view in one change per frame")
func liveLinesChangeOncePerFrame() async throws {
    let frames = Frames()
    let probe = RendererProbe()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1", isComplete: false)
    await document.layout.laidOut()
    frames.run()
    let block = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)
    guard case .swiftUI(let view) = block.content else {
        Issue.record("A live SwiftUI renderer gave content of another kind.")
        return
    }
    let host = UIHostingController(rootView: view)
    _ = host.sizeThatFits(in: CGSize(width: LayoutSample.width, height: 10_000))
    let code = try #require(probe.streamingCode)
    func lines() -> [[Unicode.Scalar]] {
        code.lines.map { Array(String($0.text.characters).unicodeScalars) }
    }

    document.update(text: "```swift\nlet a = 1\nlet b = 2", isComplete: false)
    await document.layout.laidOut()
    document.update(text: "```swift\nlet a = 1\nlet b = 2\nlet c = 3", isComplete: false)
    await document.layout.laidOut()

    #expect(frames.scheduled == 1)
    #expect(lines() == [Array("let a = 1".unicodeScalars)])

    frames.run()

    #expect(lines() == ["let a = 1", "let b = 2", "let c = 3"].map { Array($0.unicodeScalars) })
    #expect(code.lines.map(\.id) == [0, 1, 2])
}

@MainActor
@Test("A renderer's view keeps the height measured at each width")
func customHeightPerWidth() async throws {
    let probe = RendererProbe()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1\n```\n\nNext", isComplete: true)
    await document.layout.laidOut()
    let layout = document.layout
    var block = try #require(layout.customBlocks(in: wholeReply(of: document)).first)

    #expect(block.needsHeight)

    layout.setHeight(120, ofCustomBlock: block.id)
    layout.setWidth(LayoutSample.width / 2)
    block = try #require(layout.customBlocks(in: wholeReply(of: document)).first)

    #expect(block.needsHeight)

    layout.setHeight(240, ofCustomBlock: block.id)
    layout.setWidth(LayoutSample.width)
    block = try #require(layout.customBlocks(in: wholeReply(of: document)).first)

    #expect(!block.needsHeight)
    #expect(block.frame.height == 120)
}

@MainActor
@Test("VoiceOver reads a block that a renderer draws between the text around it")
func customBlockKeepsReadingOrder() async throws {
    let probe = RendererProbe()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "Before\n\n```swift\nlet a = 1\n```\n\nAfter", isComplete: true)
    await document.layout.laidOut()
    let block = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)
    document.layout.setHeight(80, ofCustomBlock: block.id)
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.reply = document.layout

    let labels = (surface.accessibilityElements ?? []).map {
        ($0 as? UIAccessibilityElement)?.accessibilityLabel ?? "?"
    }

    #expect(labels == ["Before", "let a = 1", "After"])
}
