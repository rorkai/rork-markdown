import RorkMarkdown
import SwiftUI
import Synchronization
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
@Test("A code block at the end of a streaming reply closes when one update adds several blocks")
func lastCodeBlockClosesOnLongAppend() async {
    let probe = RendererProbe()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    let code = "Intro\n\n```swift\nlet a = 1\n```\n\n"
    document.update(text: code, isComplete: false)
    await document.layout.laidOut()
    document.update(text: code + "Hello\n\nWorld", isComplete: false)
    await document.layout.laidOut()

    #expect(probe.closedViews == 1)
}

@MainActor
@Test("A live view that measured zero points is measured again when its code grows")
func zeroHeightLiveViewMeasuresAgain() async throws {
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
    document.layout.setHeight(0, ofCustomBlock: block.id)

    document.update(text: "```swift\nlet a = 1\nlet b = 2", isComplete: false)
    await document.layout.laidOut()
    frames.run()
    let grown = document.layout.customBlocks(in: wholeReply(of: document))

    #expect(document.layout.height > 0)
    #expect(grown.map(\.id) == [block.id])
    #expect(grown.first?.needsHeight == true)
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
@Test("A closed view that measured zero points is measured again at a new width")
func zeroHeightClosedViewMeasuresAtNewWidth() async throws {
    let probe = RendererProbe()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    let layout = document.layout
    layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await layout.laidOut()
    let block = try #require(layout.customBlocks(in: wholeReply(of: document)).first)
    layout.setHeight(0, ofCustomBlock: block.id)

    #expect(layout.height == 0)

    layout.setWidth(LayoutSample.width / 2)
    await layout.laidOut()
    let resized = layout.customBlocks(in: wholeReply(of: document))

    #expect(layout.height > 0)
    #expect(resized.map(\.id) == [block.id])
    #expect(resized.first?.needsHeight == true)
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

/// Colors the first four Unicode scalars of a block's code.
private struct PrefixHighlighter: MarkdownCodeHighlighter {
    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        let scalars = code.text.unicodeScalars
        guard scalars.count >= 4 else {
            return []
        }
        let end = scalars.index(scalars.startIndex, offsetBy: 4)
        return [MarkdownCodeHighlight(range: code.text.startIndex..<end, color: .red)]
    }
}

@MainActor
@Test("A live line gives a character the color of the run that covers its first part")
func liveLineColorsWholeCharacters() async throws {
    let frames = Frames()
    let probe = RendererProbe()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeHighlighter = CodeHighlighter(PrefixHighlighter())
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    document.update(text: "```swift\ncafe\u{301}\n```", isComplete: true)
    await document.layout.laidOut()
    frames.run()
    await document.layout.laidOut()
    frames.run()
    let block = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)
    guard case .swiftUI(let view) = block.content else {
        Issue.record("A live SwiftUI renderer gave content of another kind.")
        return
    }
    let host = UIHostingController(rootView: view)
    _ = host.sizeThatFits(in: CGSize(width: LayoutSample.width, height: 10_000))
    let line = try #require(probe.streamingCode?.lines.first?.text)

    #expect(line.runs.map(\.swiftUI.foregroundColor) == [.red])
}

@MainActor
@Test("Renderers' views move apart when the block spacing grows")
func customBlocksTakeNewSpacing() async throws {
    let probe = RendererProbe()
    var style = TextSize.standard.style
    let document = ReplyDocument(width: LayoutSample.width, style: style)
    let layout = document.layout
    layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "```\na\n```\n\n```\nb\n```", isComplete: true)
    await layout.laidOut()
    let ids = layout.customBlocks(in: wholeReply(of: document)).map(\.id)
    try #require(ids.count == 2)
    for id in ids {
        layout.setHeight(50, ofCustomBlock: id)
    }
    style.blockSpacing = 55
    layout.setStyle(style)
    for id in ids {
        layout.setHeight(50, ofCustomBlock: id)
    }

    #expect(layout.height == 155)
}

/// Draws code blocks with an empty UIKit view.
private struct EmptyViewRenderer: MarkdownCodeBlockViewRepresentable {
    func makeUIView(language: String?) -> UIView {
        UIView()
    }

    func append(_ code: String, to view: UIView) {}

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        true
    }
}

/// Counts its calls and colors nothing.
private final class CountingHighlighter: MarkdownCodeHighlighter {
    private let count = Mutex(0)

    var calls: Int {
        count.withLock { $0 }
    }

    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        count.withLock { $0 += 1 }
        return []
    }

    static func == (lhs: CountingHighlighter, rhs: CountingHighlighter) -> Bool {
        lhs === rhs
    }
}

@MainActor
@Test("The built-in block calls the highlighter once a UIKit renderer stops drawing it")
func builtInBlockColorsAfterUIKitRenderer() async {
    let highlighter = CountingHighlighter()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { _ in }
    )
    document.layout.codeHighlighter = CodeHighlighter(highlighter)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(EmptyViewRenderer())]
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.laidOut()

    #expect(highlighter.calls == 0)

    document.layout.codeBlockRenderers = []
    await document.layout.laidOut()

    #expect(highlighter.calls == 1)
}

/// Makes a window without a scene, so that views in it lay out as on screen.
///
/// The test app has no scene, and UIKit deprecates the initializers of `UIWindow` that take
/// none. The call goes through the initializer of `UIView` instead.
@MainActor
private func makeWindow() throws -> UIWindow {
    let frame = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    return try #require((UIWindow.self as UIView.Type).init(frame: frame) as? UIWindow)
}

@MainActor
@Test("A live view on screen takes the height of the lines that reach it in the same frame")
func liveViewMeasuresNewLines() async throws {
    let frames = Frames()
    let probe = RendererProbe()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    window.addSubview(surface)
    window.isHidden = false
    surface.reply = document.layout
    document.update(text: "```swift\nlet a = 1", isComplete: false)
    await document.layout.laidOut()
    frames.run()
    surface.layoutIfNeeded()
    let oneLine = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)

    document.update(text: "```swift\nlet a = 1\nlet b = 2", isComplete: false)
    await document.layout.laidOut()
    frames.run()
    surface.layoutIfNeeded()
    let twoLines = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)

    #expect(!twoLines.needsHeight)
    #expect(twoLines.frame.height > oneLine.frame.height)
}

@MainActor
@Test("Views measured one after another move the anchored text only by their own change")
func measurementsKeepOneAnchor() async throws {
    let probe = RendererProbe()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    let lines = (1...12).map { "let value\($0) = \($0)" }.joined(separator: "\n")
    let code = "```swift\n" + lines + "\n```\n\n"
    document.update(text: code + code + "After", isComplete: true)
    await document.layout.laidOut()
    let layout = document.layout
    let blocks = layout.customBlocks(in: wholeReply(of: document))
    try #require(blocks.count == 2)
    layout.anchor = blocks[0].frame.minY + 200
    var shifts: [CGFloat] = []
    layout.onChange = { shifts.append($0) }

    layout.setHeight(50, ofCustomBlock: blocks[0].id)
    layout.setHeight(50, ofCustomBlock: blocks[1].id)

    #expect(shifts.count == 2)
    #expect(shifts.first.map { $0 < 0 } == true)
    #expect(shifts.last == 0)
}

@MainActor
@Test("A closed view takes its height again at a width where it was measured before")
func closedViewKeepsHeightsAfterEmptyMeasurement() async throws {
    let probe = RendererProbe()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.laidOut()
    let layout = document.layout
    let id = try #require(layout.customBlocks(in: wholeReply(of: document)).first).id
    layout.setHeight(120, ofCustomBlock: id)
    layout.setWidth(LayoutSample.width / 2)
    layout.setHeight(0, ofCustomBlock: id)
    layout.setWidth(LayoutSample.width / 3)

    layout.setWidth(LayoutSample.width)
    let block = try #require(layout.customBlocks(in: wholeReply(of: document)).first)

    #expect(block.isShown)
    #expect(!block.needsHeight)
    #expect(block.frame.height == 120)
}

@MainActor
@Test("A closed live block stays complete while two style changes rebuild its lines")
func liveBlockStaysCompleteWhileRestyled() async throws {
    let frames = Frames()
    let probe = RendererProbe()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.laidOut()
    frames.run()
    let block = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)
    guard case .swiftUI(let view) = block.content else {
        Issue.record("A live SwiftUI renderer gave content of another kind.")
        return
    }
    _ = UIHostingController(rootView: view).sizeThatFits(in: CGSize(width: 300, height: 1_000))
    let code = try #require(probe.streamingCode)
    try #require(code.isComplete)

    document.layout.setStyle(TextSize.largest.style)
    await document.layout.laidOut()
    document.layout.setStyle(TextSize.standard.style)
    frames.run()

    #expect(code.isComplete)
}

/// Records the Dynamic Type sizes that the views of ``SizeRenderer`` read.
@MainActor
private final class SizeProbe {
    var sizes: [DynamicTypeSize] = []
}

/// Shows the Dynamic Type size of its environment and records it.
private struct SizeReader: View {
    let probe: SizeProbe
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        probe.sizes.append(size)
        return Text(verbatim: "\(size)")
    }
}

/// Draws closed code blocks with a ``SizeReader``.
private struct SizeRenderer: MarkdownCodeBlockRenderer {
    let probe: SizeProbe

    func makeBody(code: MarkdownCode) -> some View {
        SizeReader(probe: probe)
    }

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.probe === rhs.probe
    }
}

@MainActor
@Test("A view that a renderer draws reads a text size that changes together with the text")
func rendererViewReadsTextSizeThatChangesWithText() async throws {
    let probe = SizeProbe()
    func reply(_ text: String, size: DynamicTypeSize) -> AnyView {
        AnyView(
            Markdown("```swift\nlet a = 1\n```\n\n" + text, isComplete: false)
                .markdownCodeBlockRenderer(SizeRenderer(probe: probe))
                .dynamicTypeSize(size)
        )
    }
    let controller = UIHostingController(rootView: reply("One", size: .large))
    let window = try makeWindow()
    window.rootViewController = controller
    window.isHidden = false
    func settle(until condition: () -> Bool) async throws {
        for _ in 0..<500 where !condition() {
            window.layoutIfNeeded()
            try await Task.sleep(for: .milliseconds(10))
        }
    }
    try await settle { probe.sizes.last == .large }
    try #require(probe.sizes.last == .large)

    controller.rootView = reply("One two", size: .xxxLarge)
    try await settle { probe.sizes.last == .xxxLarge }

    #expect(probe.sizes.last == .xxxLarge)
}
