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
@Test("A live view's height stays estimated while its new lines wait for the next frame")
func liveLinesKeepHeightEstimatedUntilTheirFrame() async throws {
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
    document.layout.setHeight(40, ofCustomBlock: block.id)
    try #require(!document.layout.isHeightEstimated)

    document.update(text: "```swift\nlet a = 1\nlet b = 2", isComplete: false)
    await document.layout.laidOut()

    #expect(frames.scheduled == 1)
    #expect(document.layout.isHeightEstimated)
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

@MainActor
@Test("Renderers' views that take blocks over after a style change get its spacing at once")
func customBlocksTakeSpacingOfAWaitingStyle() async throws {
    let probe = RendererProbe()
    var style = TextSize.standard.style
    let document = ReplyDocument(width: LayoutSample.width, style: style)
    let layout = document.layout
    document.update(text: "```\na\n```\n\n```\nb\n```", isComplete: true)
    await layout.laidOut()
    let ids = layout.codeBlocks(in: wholeReply(of: document)).map(\.id)
    try #require(ids.count == 2)
    style.blockSpacing = 55
    layout.setStyle(style)
    layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    for id in ids {
        layout.setHeight(50, ofCustomBlock: id)
    }

    #expect(layout.height == 155)
}

/// Draws code blocks with an empty UIKit view.
private struct EmptyViewRenderer: MarkdownCodeBlockUIViewRepresentable {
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
func makeWindow() throws -> UIWindow {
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

extension EnvironmentValues {
    /// A value that a test sets around a reply and that the views of its renderers read.
    @Entry var replyPhase = ""
}

/// Records what the views of ``EnvironmentRenderer`` read from their environment.
@MainActor
private final class EnvironmentProbe {
    var sizes: [DynamicTypeSize] = []
    var phases: [String] = []
}

/// Shows the Dynamic Type size and the reply phase of its environment and records them.
private struct EnvironmentReader: View {
    let probe: EnvironmentProbe
    @Environment(\.dynamicTypeSize) private var size
    @Environment(\.replyPhase) private var phase

    var body: some View {
        probe.sizes.append(size)
        probe.phases.append(phase)
        return Text(verbatim: "\(size) \(phase)")
    }
}

/// Draws closed code blocks with an ``EnvironmentReader``.
private struct EnvironmentRenderer: MarkdownCodeBlockRenderer {
    let probe: EnvironmentProbe

    func makeBody(code: MarkdownCode) -> some View {
        EnvironmentReader(probe: probe)
    }

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.probe === rhs.probe
    }
}

/// A SwiftUI view in a window, laid out until it shows what a test waits for.
@MainActor
private final class HostedView {
    let controller: UIHostingController<AnyView>
    private let window: UIWindow

    init(_ view: AnyView) throws {
        controller = UIHostingController(rootView: view)
        window = try makeWindow()
        window.rootViewController = controller
        window.isHidden = false
    }

    /// Lays the window out until a condition holds, for at most five seconds.
    func settle(until condition: () -> Bool) async throws {
        for _ in 0..<500 where !condition() {
            window.layoutIfNeeded()
            try await Task.sleep(for: .milliseconds(10))
        }
    }
}

@MainActor
@Test("A view that a renderer draws reads a text size that changes together with the text")
func rendererViewReadsTextSizeThatChangesWithText() async throws {
    let probe = EnvironmentProbe()
    func reply(_ text: String, size: DynamicTypeSize) -> AnyView {
        AnyView(
            Markdown("```swift\nlet a = 1\n```\n\n" + text, isComplete: false)
                .markdownCodeBlockRenderer(EnvironmentRenderer(probe: probe))
                .dynamicTypeSize(size)
        )
    }
    let hosted = try HostedView(reply("One", size: .large))
    try await hosted.settle { probe.sizes.last == .large }
    try #require(probe.sizes.last == .large)

    hosted.controller.rootView = reply("One two", size: .xxxLarge)
    try await hosted.settle { probe.sizes.last == .xxxLarge }

    #expect(probe.sizes.last == .xxxLarge)
}

@MainActor
@Test("A view that a renderer draws reads app values that change together with the text")
func rendererViewReadsValuesThatChangeWithText() async throws {
    let probe = EnvironmentProbe()
    func reply(_ text: String, isComplete: Bool, phase: String) -> AnyView {
        AnyView(
            Markdown("```swift\nlet a = 1\n```\n\n" + text, isComplete: isComplete)
                .markdownCodeBlockRenderer(EnvironmentRenderer(probe: probe))
                .environment(\.replyPhase, phase)
        )
    }
    let hosted = try HostedView(reply("One", isComplete: false, phase: "first"))
    try await hosted.settle { probe.phases.last == "first" }
    try #require(probe.phases.last == "first")

    hosted.controller.rootView = reply("One two", isComplete: false, phase: "streaming")
    try await hosted.settle { probe.phases.last == "streaming" }

    #expect(probe.phases.last == "streaming")

    hosted.controller.rootView = reply("One two three", isComplete: true, phase: "done")
    try await hosted.settle { probe.phases.last == "done" }

    #expect(probe.phases.last == "done")
}

/// A clear box 40 points tall, or 80 points at an accessibility text size, that records each
/// text size it reads in a probe.
private struct TextSizeBox: View {
    var probe: EnvironmentProbe?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        probe?.sizes.append(size)
        return Color.clear.frame(height: size.isAccessibilitySize ? 80 : 40)
    }
}

/// Draws closed code blocks with a ``TextSizeBox``.
private struct TextSizeRenderer: MarkdownCodeBlockRenderer {
    var probe: EnvironmentProbe?

    func makeBody(code: MarkdownCode) -> some View {
        TextSizeBox(probe: probe)
    }

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.probe === rhs.probe
    }
}

@MainActor
@Test("A renderer's view takes its height at a new text size in the pass that shows the text size")
func rendererViewMeasuresAtANewTextSize() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(TextSizeRenderer())]
    document.update(text: "A paragraph.\n\n```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.laidOut()
    let window = try makeWindow()
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: window.bounds)
    surface.spareTimeQueue = SpareTimeQueue(now: { 0 })
    surface.setRendererEnvironment(EnvironmentValues())
    surface.reply = document.layout
    window.addSubview(surface)
    surface.layoutIfNeeded()
    surface.layoutIfNeeded()
    let block = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)
    try #require(block.isShown)
    try #require(block.frame.height == 40)

    var environment = EnvironmentValues()
    environment.dynamicTypeSize = .accessibility3
    document.layout.setStyle(TextSize.largest.style)
    surface.setRendererEnvironment(environment)
    await document.layout.laidOut()
    surface.layoutIfNeeded()

    let resized = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)
    #expect(resized.frame.height == 80)
}

/// Returns a surface that shows a reply in a window, after two layout passes.
///
/// - Parameters:
///   - layout: The reply.
///   - window: The window that the surface goes in.
///   - environment: The environment that the surface gives the views of renderers.
/// - Returns: The surface.
@MainActor
private func shownSurface(
    of layout: ReplyLayout,
    in window: UIWindow,
    environment: EnvironmentValues
) -> MarkdownSurfaceView {
    let surface = MarkdownSurfaceView(frame: window.bounds)
    surface.spareTimeQueue = SpareTimeQueue(now: { 0 })
    surface.setRendererEnvironment(environment)
    surface.reply = layout
    window.addSubview(surface)
    surface.layoutIfNeeded()
    surface.layoutIfNeeded()
    return surface
}

/// Returns a reply with a code block between two paragraphs that a ``TextSizeRenderer`` draws
/// 40 points tall, shown in a window at the default text size.
///
/// - Parameters:
///   - jobs: The jobs that lay out the reply, which run at once until the test holds them.
///   - probe: The probe that records the text sizes that the renderer's view reads.
/// - Returns: The reply, the window and the surface that shows the reply.
/// - Throws: An error if the window cannot be made, or if the surface does not show the block
///   40 points tall.
@MainActor
private func shownTextSizeReply(
    jobs: HeldJobs,
    probe: EnvironmentProbe
) async throws -> (document: ReplyDocument, window: UIWindow, surface: MarkdownSurfaceView) {
    jobs.isHolding = false
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let layout = document.layout
    layout.codeBlockRenderers = [CodeBlockRenderer(TextSizeRenderer(probe: probe))]
    document.update(text: "Before.\n\n```swift\nlet a = 1\n```\n\nAfter.", isComplete: true)
    await layout.laidOut()
    let window = try makeWindow()
    window.isHidden = false
    let surface = shownSurface(of: layout, in: window, environment: EnvironmentValues())
    let block = try #require(layout.customBlocks(in: wholeReply(of: document)).first)
    try #require(block.isShown)
    try #require(block.frame.height == 40)
    return (document, window, surface)
}

/// The environment of the largest text size, which ``TextSize/largest`` lays text out at.
@MainActor
private var accessibilityEnvironment: EnvironmentValues {
    var environment = EnvironmentValues()
    environment.dynamicTypeSize = .accessibility5
    return environment
}

@MainActor
@Test("A renderer's view keeps its height while the text around it waits for a new text size")
func rendererViewKeepsItsHeightUntilTheTextTakesANewSize() async throws {
    let jobs = HeldJobs()
    let probe = EnvironmentProbe()
    let (document, window, surface) = try await shownTextSizeReply(jobs: jobs, probe: probe)
    let layout = document.layout
    let height = layout.height

    jobs.isHolding = true
    layout.setStyle(TextSize.largest.style)
    surface.setRendererEnvironment(accessibilityEnvironment)
    surface.layoutIfNeeded()
    window.layoutIfNeeded()

    #expect(layout.customBlocks(in: wholeReply(of: document)).first?.frame.height == 40)
    #expect(layout.height == height)
    #expect(!probe.sizes.contains { $0.isAccessibilitySize })

    jobs.isHolding = false
    jobs.startNext()
    await layout.laidOut()
    surface.layoutIfNeeded()

    #expect(layout.customBlocks(in: wholeReply(of: document)).first?.frame.height == 80)
}

@MainActor
@Test("A renderer that replaces another while views wait for a new style reads the new environment")
func replacingRendererReadsTheNewEnvironment() async throws {
    let jobs = HeldJobs()
    let (document, window, surface) = try await shownTextSizeReply(
        jobs: jobs,
        probe: EnvironmentProbe()
    )
    let layout = document.layout
    jobs.isHolding = true
    layout.setStyle(TextSize.largest.style)
    surface.setRendererEnvironment(accessibilityEnvironment)
    surface.layoutIfNeeded()
    let probe = EnvironmentProbe()
    layout.codeBlockRenderers = [CodeBlockRenderer(TextSizeRenderer(probe: probe))]
    try #require(jobs.heldCount == 2)
    jobs.start(at: 1)
    while layout.customBlocks(in: wholeReply(of: document)).isEmpty {
        await withCheckedContinuation { continuation in
            layout.onChange = { _ in
                layout.onChange = nil
                continuation.resume()
            }
        }
    }
    surface.layoutIfNeeded()
    let queue = surface.spareTimeQueue
    for _ in 0..<20 where queue.hasWaitingWork {
        queue.startTurn()
        queue.doWaitingWork()
        surface.layoutIfNeeded()
    }

    #expect(!probe.sizes.isEmpty)
    #expect(!probe.sizes.contains { $0 != .accessibility5 })
    withExtendedLifetime(window) {}
}

@MainActor
@Test("A renderer's view on a new surface during a style wait takes the new style at once")
func rendererViewOnANewSurfaceTakesTheNewStyle() async throws {
    let jobs = HeldJobs()
    let probe = EnvironmentProbe()
    let (document, window, surface) = try await shownTextSizeReply(jobs: jobs, probe: probe)
    let layout = document.layout
    jobs.isHolding = true
    layout.setStyle(TextSize.largest.style)
    surface.removeFromSuperview()
    probe.sizes.removeAll()
    let replacement = shownSurface(of: layout, in: window, environment: accessibilityEnvironment)
    let queue = replacement.spareTimeQueue
    for _ in 0..<20 where queue.hasWaitingWork {
        queue.startTurn()
        queue.doWaitingWork()
        replacement.layoutIfNeeded()
    }

    #expect(!probe.sizes.isEmpty)
    #expect(!probe.sizes.contains { $0 != .accessibility5 })
    #expect(layout.customBlocks(in: wholeReply(of: document)).first?.frame.height == 80)
    #expect(jobs.isHoldingAJob)
}

@MainActor
@Test("A renderer's view without a measurement takes a new style at once")
func unmeasuredRendererViewTakesANewStyleAtOnce() async throws {
    let jobs = HeldJobs()
    let (document, id) = try await replyWithRendererView(
        style: TextSize.standard.style,
        jobs: jobs
    )
    let layout = document.layout
    jobs.isHolding = false
    jobs.startNext()
    await layout.laidOut()
    layout.setStyle(TextSize.largest.style)
    await layout.laidOut()
    try #require(layout.customBlock(withID: id)?.needsHeight == true)
    jobs.isHolding = true
    var style = TextSize.largest.style
    style.blockSpacing = 55
    layout.setStyle(style)
    let paragraph = try #require(layout.allUnits().first)
    let block = try #require(layout.customBlock(withID: id))

    #expect(block.frame.minY == paragraph.top + paragraph.layout.height + 55)
}

@MainActor
@Test("A renderer's view made in the new style during a wait keeps its measurement when it ends")
func rendererViewMadeInTheNewStyleKeepsItsMeasurement() async throws {
    let jobs = HeldJobs()
    let (document, _) = try await replyWithRendererView(
        style: TextSize.standard.style,
        jobs: jobs
    )
    let layout = document.layout
    jobs.startNext()
    await layout.laidOut()
    layout.setStyle(TextSize.largest.style)
    layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: RendererProbe()))]
    try #require(jobs.heldCount == 2)
    jobs.start(at: 1)
    while layout.customBlocks(in: wholeReply(of: document)).isEmpty {
        await withCheckedContinuation { continuation in
            layout.onChange = { _ in
                layout.onChange = nil
                continuation.resume()
            }
        }
    }
    let id = try #require(layout.customBlocks(in: wholeReply(of: document)).first?.id)
    layout.setHeight(30, ofCustomBlock: id)
    jobs.isHolding = false
    jobs.startNext()
    await layout.laidOut()
    let block = try #require(layout.customBlock(withID: id))

    #expect(!block.needsHeight)
    #expect(block.frame.height == 30)
}

/// Returns a reply with a paragraph and a code block that a SwiftUI renderer draws 40 points
/// tall, whose layout job waits for the test to start it.
///
/// - Parameters:
///   - style: The style that the reply starts with.
///   - jobs: The jobs that hold the reply's layout job.
/// - Returns: The reply and the identifier of its code block.
/// - Throws: An error if the reply does not hold exactly its layout job and the build of its
///   code block, or has no view of a renderer.
@MainActor
private func replyWithRendererView(
    style: LayoutStyle,
    jobs: HeldJobs
) async throws -> (document: ReplyDocument, id: UInt64) {
    let document = ReplyDocument(width: LayoutSample.width, style: style, schedule: jobs.schedule)
    let layout = document.layout
    layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: RendererProbe()))]
    document.update(text: "Before.\n\n```swift\nlet a = 1\n```", isComplete: true)
    try #require(jobs.heldCount == 2)
    await withCheckedContinuation { continuation in
        layout.onChange = { _ in
            layout.onChange = nil
            continuation.resume()
        }
        jobs.startNext()
    }
    try #require(jobs.heldCount == 1)
    let id = try #require(layout.customBlocks(in: wholeReply(of: document)).first?.id)
    layout.setHeight(40, ofCustomBlock: id)
    return (document, id)
}

@MainActor
@Test("A renderer's view takes a new style once the text around it is laid out on the main actor")
func rendererViewTakesStyleOfTextLaidOutOnTheMainActor() async throws {
    let jobs = HeldJobs()
    var style = TextSize.standard.style
    let (document, id) = try await replyWithRendererView(style: style, jobs: jobs)
    let layout = document.layout
    jobs.startNext()
    style.blockSpacing = 55
    layout.setStyle(style)
    layout.ensureLayout(in: 0..<2_000)
    await layout.laidOut()
    let paragraph = try #require(layout.allUnits().first)
    let block = try #require(layout.customBlock(withID: id))

    #expect(block.needsHeight)
    #expect(block.frame.minY == paragraph.top + paragraph.layout.height + 55)
}

@MainActor
@Test("A reply's height counts as estimated while a renderer's view waits for a new style")
func heightIsEstimatedWhileRendererViewWaitsForStyle() async throws {
    let jobs = HeldJobs()
    let (document, _) = try await replyWithRendererView(
        style: TextSize.standard.style,
        jobs: jobs
    )
    let layout = document.layout
    layout.setStyle(TextSize.largest.style)
    layout.ensureLayout(in: 0..<2_000)

    #expect(layout.isHeightEstimated)
}

@MainActor
@Test("A renderer's view takes a new style after the first job in it while the reply streams")
func rendererViewTakesStyleWhileTheReplyStreams() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let layout = document.layout
    layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: RendererProbe()))]
    let code = "```swift\nlet a = 1\n```\n\n"
    document.update(text: code + "After", isComplete: false)
    await layout.laidOut()
    let id = try #require(layout.customBlocks(in: wholeReply(of: document)).first?.id)
    layout.setHeight(40, ofCustomBlock: id)
    jobs.isHolding = true
    layout.setStyle(TextSize.largest.style)
    document.update(text: code + "After more", isComplete: false)
    try #require(jobs.heldCount == 1)
    jobs.startNext()
    document.update(text: code + "After more text", isComplete: false)
    await jobs.held()

    #expect(layout.customBlock(withID: id)?.needsHeight == true)
}

@MainActor
@Test("A UIKit renderer's view takes a new style at once")
func uiKitRendererViewTakesStyleAtOnce() throws {
    let jobs = HeldJobs()
    var style = TextSize.standard.style
    let document = ReplyDocument(width: LayoutSample.width, style: style, schedule: jobs.schedule)
    let layout = document.layout
    layout.codeBlockRenderers = [CodeBlockRenderer(EmptyViewRenderer())]
    document.update(text: "Before.\n\n```swift\nlet a = 1\n```", isComplete: true)
    let id = try #require(layout.customBlocks(in: wholeReply(of: document)).first?.id)
    layout.setHeight(40, ofCustomBlock: id)
    style.blockSpacing = 55
    layout.setStyle(style)

    #expect(layout.customBlock(withID: id)?.needsHeight == true)
}

@MainActor
@Test("A style change lays out the block of a renderer's view that measured zero points")
func styleChangeLaysOutBlockOfEmptyRendererView() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let layout = document.layout
    layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: RendererProbe()))]
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await layout.laidOut()
    let id = try #require(layout.customBlocks(in: wholeReply(of: document)).first?.id)
    layout.setHeight(0, ofCustomBlock: id)
    jobs.isHolding = true
    layout.setStyle(TextSize.largest.style)

    #expect(jobs.isHoldingAJob)
}

/// A time in seconds that a test sets.
@MainActor
private final class TestTime {
    var now = 0.0
}

/// Returns the frames of the boxes that stand in for views on screen that wait to be made.
@MainActor
private func placeholderFrames(in surface: MarkdownSurfaceView) -> [CGRect] {
    surface.layer.sublayers?.first?.sublayers?.map(\.frame) ?? []
}

@MainActor
@Test("A layout pass past its frame budget makes one card view and puts boxes in place of the rest")
func layoutPassLeavesViewsForSpareTime() async throws {
    let time = TestTime()
    let queue = SpareTimeQueue(now: { time.now })
    let document = await cachedCardReply(count: 12)
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 4_000)
    )
    surface.spareTimeQueue = queue
    surface.reply = document.layout

    time.now = 1
    window.addSubview(surface)
    window.isHidden = false
    surface.layoutIfNeeded()

    #expect(shownCardViews(in: surface).count == 1)
    let covered =
        shownCardViews(in: surface).map(\.frame.minY) + placeholderFrames(in: surface).map(\.minY)
    let placed = document.layout.customBlocks(in: window.bounds)
    #expect(placed.count == 12)
    #expect(placed.allSatisfy { block in covered.contains { abs($0 - block.frame.minY) < 1 } })

    for _ in 0..<200 where queue.hasWaitingWork {
        queue.startTurn()
        queue.doWaitingWork()
    }
    surface.layoutIfNeeded()

    #expect(shownCardViews(in: surface).count == 12)
    #expect(placeholderFrames(in: surface).isEmpty)
}

/// Returns a reply of closed code blocks that a ``CountingRenderer`` draws, each with a height of
/// 40 points that the reply already knows, as it does for a message that comes back on screen.
@MainActor
private func cachedCardReply(count: Int) async -> ReplyDocument {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [
        CodeBlockRenderer(CountingRenderer(probe: RendererProbe()))
    ]
    let blocks = (1...count).map { "```swift\nlet value\($0) = \($0)\n```" }
    document.update(text: blocks.joined(separator: "\n\n"), isComplete: true)
    await document.layout.laidOut()
    for block in document.layout.customBlocks(in: wholeReply(of: document)) {
        document.layout.setHeight(40, ofCustomBlock: block.id)
    }
    return document
}

/// Returns the hosting views that a view shows, at any depth below it, which are the views of
/// closed code blocks.
@MainActor
private func shownCardViews(in view: UIView) -> [UIView] {
    view.subviews.flatMap { subview -> [UIView] in
        guard !subview.isHidden else {
            return []
        }
        if String(describing: type(of: subview)).hasPrefix("_UIHostingView") {
            return [subview]
        }
        return shownCardViews(in: subview)
    }
}

/// Returns a surface as tall as its reply can be, which shows a reply in a window.
@MainActor
private func tallSurface(
    showing reply: ReplyLayout,
    in window: UIWindow,
    queue: SpareTimeQueue
) -> MarkdownSurfaceView {
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 4_000)
    )
    surface.spareTimeQueue = queue
    surface.reply = reply
    window.addSubview(surface)
    surface.layoutIfNeeded()
    return surface
}

@MainActor
@Test("A renderer's old views go away while the new renderer's views wait for spare time")
func replacedViewsGoWhileNewViewsWait() async throws {
    let time = TestTime()
    let queue = SpareTimeQueue(now: { time.now })
    let document = await cachedCardReply(count: 3)
    let window = try makeWindow()
    window.isHidden = false
    let surface = tallSurface(showing: document.layout, in: window, queue: queue)
    let oldViews = shownCardViews(in: surface)
    try #require(oldViews.count == 3)

    document.layout.codeBlockRenderers = [
        CodeBlockRenderer(CountingRenderer(probe: RendererProbe()))
    ]
    await document.layout.laidOut()
    time.now = 1
    surface.layoutIfNeeded()

    let shown = shownCardViews(in: surface)
    #expect(!shown.contains { view in oldViews.contains { $0 === view } })
}

@MainActor
@Test("Views that spare time makes for a measured reply show once the surface lays out")
func viewsMadeInSpareTimeShow() async throws {
    let time = TestTime()
    let queue = SpareTimeQueue(now: { time.now })
    let document = await cachedCardReply(count: 3)
    let window = try makeWindow()
    window.isHidden = false
    let first = tallSurface(showing: document.layout, in: window, queue: queue)
    try #require(shownCardViews(in: first).count == 3)
    first.reply = nil
    first.removeFromSuperview()

    time.now = 1
    let second = tallSurface(showing: document.layout, in: window, queue: queue)
    for _ in 0..<20 where queue.hasWaitingWork {
        queue.startTurn()
        queue.doWaitingWork()
    }
    second.layoutIfNeeded()

    let shown = shownCardViews(in: second)
    #expect(shown.count == 3)
    #expect(shown.allSatisfy { $0.bounds.height == 40 })
}

/// A reply of 80 paragraphs and one code block that a renderer draws, in a scroll view.
///
/// At ``offsetAboveBlock``, the visible area ends a quarter of a screen above the block, so the
/// block lies in the area that the queue prepares ahead of the screen. A reply that streams keeps
/// its code block open and applies an update when the test runs ``frames``.
@MainActor
private final class ReplyAboveBlock {
    let document: ReplyDocument
    let frames = Frames()
    let queue: SpareTimeQueue
    let scrollView: UIScrollView
    let surface: MarkdownSurfaceView
    let offsetAboveBlock: CGFloat
    private let isStreaming: Bool
    private let window: UIWindow

    init(renderer: CodeBlockRenderer, isStreaming: Bool = false) async throws {
        let time = TestTime()
        queue = SpareTimeQueue(now: { time.now })
        self.isStreaming = isStreaming
        if isStreaming {
            let frames = frames
            document = ReplyDocument(
                width: LayoutSample.width,
                style: TextSize.standard.style,
                nextFrame: { frames.schedule($0) }
            )
        } else {
            document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        }
        document.layout.codeBlockRenderers = [renderer]
        document.update(
            text: Self.text(code: "let value = 1", isStreaming: isStreaming),
            isComplete: !isStreaming
        )
        await document.layout.laidOut()
        frames.run()
        window = try makeWindow()
        window.isHidden = false
        scrollView = UIScrollView(frame: window.bounds)
        window.addSubview(scrollView)
        surface = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: document.layout.height)
        )
        surface.spareTimeQueue = queue
        surface.reply = document.layout
        scrollView.addSubview(surface)
        scrollView.contentSize = surface.frame.size
        let block = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)
        let height = window.bounds.height
        offsetAboveBlock = block.frame.minY - height * 1.25
        try #require(offsetAboveBlock > height * 0.75)
    }

    /// The code block as the reply places it.
    var block: PlacedCustomBlock? {
        document.layout.customBlocks(in: wholeReply(of: document)).first
    }

    /// Gives the code block new code and applies it as the next frame does.
    func update(code: String) async {
        await send(code: code)
        frames.run()
    }

    /// Gives the code block new code, which a streaming reply applies when the test runs
    /// ``frames``.
    func send(code: String) async {
        document.update(
            text: Self.text(code: code, isStreaming: isStreaming),
            isComplete: !isStreaming
        )
        await document.layout.laidOut()
    }

    /// Runs turns of the queue, each followed by a layout pass, until `done` returns `true`.
    func takeTurns(until done: () -> Bool) {
        for _ in 0..<50 where !done() {
            queue.startTurn()
            queue.doWaitingWork()
            surface.layoutIfNeeded()
        }
    }

    private static func text(code: String, isStreaming: Bool) -> String {
        let paragraphs = (1...80).map { "Paragraph \($0) of the reply." }
        let block = isStreaming ? "```swift\n\(code)" : "```swift\n\(code)\n```"
        return (paragraphs + [block]).joined(separator: "\n\n")
    }
}

/// A height in points that the views of ``ObservedHeightRenderer`` take, which a test can change
/// after the views were measured.
@MainActor
@Observable
private final class ObservedHeight {
    var points: CGFloat = 40
}

/// Draws closed code blocks in views as tall as an ``ObservedHeight``.
private struct ObservedHeightRenderer: MarkdownCodeBlockRenderer {
    let height: ObservedHeight

    func makeBody(code: MarkdownCode) -> some View {
        ObservedHeightView(height: height)
    }

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.height === rhs.height
    }
}

/// A view as tall as an ``ObservedHeight``.
private struct ObservedHeightView: View {
    let height: ObservedHeight

    var body: some View {
        Color.clear.frame(height: height.points)
    }
}

@MainActor
@Test(
    "A closed view measured ahead of the screen is not measured again after the reader scrolls back"
)
func viewMeasuredAheadKeepsItsHeight() async throws {
    let height = ObservedHeight()
    let reply = try await ReplyAboveBlock(
        renderer: CodeBlockRenderer(ObservedHeightRenderer(height: height))
    )
    reply.scrollView.contentOffset.y = reply.offsetAboveBlock
    reply.surface.layoutIfNeeded()
    reply.takeTurns { reply.block?.heightAhead != nil }
    try #require(reply.block?.needsHeight == true)
    height.points = 80

    reply.scrollView.contentOffset.y = 0
    reply.surface.layoutIfNeeded()
    reply.scrollView.contentOffset.y = reply.offsetAboveBlock
    reply.takeTurns { !reply.queue.hasWaitingWork }

    #expect(reply.block?.needsHeight == false)
    #expect(reply.block?.frame.height == 40)
}

@MainActor
@Test("A streaming view near the screen takes the height of its new lines in the same frame")
func streamingViewNearScreenMeasuresNewLines() async throws {
    let probe = RendererProbe()
    let reply = try await ReplyAboveBlock(
        renderer: CodeBlockRenderer(LineRenderer(probe: probe)),
        isStreaming: true
    )
    reply.scrollView.contentOffset.y = reply.offsetAboveBlock
    reply.surface.layoutIfNeeded()
    reply.takeTurns { !reply.queue.hasWaitingWork }
    let first = try #require(reply.block)
    try #require(!first.needsHeight)

    await reply.update(code: "let value = 1\nlet other = 2\nlet third = 3\n")
    reply.surface.layoutIfNeeded()
    let grown = try #require(reply.block)

    #expect(!grown.needsHeight)
    #expect(grown.frame.height > first.frame.height)
}

@MainActor
@Test("A shown view just off screen takes its new height in the pass that narrows the reply")
func shownViewOffScreenMeasuresAtNewWidth() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [
        CodeBlockRenderer(CountingRenderer(probe: RendererProbe()))
    ]
    let words = Array(repeating: "word", count: 60).joined(separator: " ")
    let paragraphs = (1...80).map { "Paragraph \($0) of the reply." }
    document.update(
        text: (["```text\n\(words)\n```"] + paragraphs).joined(separator: "\n\n"),
        isComplete: true
    )
    await document.layout.laidOut()
    let window = try makeWindow()
    window.isHidden = false
    let scrollView = UIScrollView(frame: window.bounds)
    window.addSubview(scrollView)
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: document.layout.height)
    )
    surface.spareTimeQueue = SpareTimeQueue(now: { 0 })
    surface.reply = document.layout
    scrollView.addSubview(surface)
    scrollView.contentSize = surface.frame.size
    surface.layoutIfNeeded()
    let wide = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)
    try #require(wide.isShown)
    scrollView.contentOffset.y = wide.frame.maxY + window.bounds.height / 4
    surface.layoutIfNeeded()

    surface.frame.size.width = LayoutSample.width / 2
    surface.layoutIfNeeded()
    let narrow = try #require(document.layout.customBlocks(in: wholeReply(of: document)).first)

    #expect(!narrow.needsHeight)
    #expect(narrow.frame.height > wide.frame.height)
}

/// A view 10 points tall plus 40 points for each line of code that it received, which keeps the
/// default `sizeThatFits(_:)`.
private final class LineCountView: UIView {
    var received = ""
}

/// Draws `log` blocks in ``LineCountView``s.
private struct LogViewRenderer: MarkdownCodeBlockUIViewRepresentable {
    func drawsBlocks(in language: String?) -> Bool {
        language == "log"
    }

    func makeUIView(language: String?) -> LineCountView {
        LineCountView(frame: CGRect(x: 0, y: 0, width: 100, height: 10))
    }

    func append(_ code: String, to view: LineCountView) {
        view.received += code
        let lines = view.received.split(separator: "\n", omittingEmptySubsequences: false).count
        view.frame.size.height = 10 + 40 * CGFloat(lines)
    }
}

/// Draws closed code blocks in views whose first layout moves a test's time on by 6 ms, longer
/// than a layout pass may spend measuring live views.
private struct SlowLayoutRenderer: MarkdownCodeBlockRenderer {
    let time: TestTime

    func makeBody(code: MarkdownCode) -> some View {
        SlowLayoutView(time: time)
    }

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.time === rhs.time
    }
}

/// A view 40 points tall whose body moves a test's time on by 6 ms.
private struct SlowLayoutView: View {
    let time: TestTime

    var body: some View {
        time.now += 0.006
        return Color.clear.frame(height: 40)
    }
}

@MainActor
@Test("A closed view that lays out slowly leaves the live views after it their measurement")
func slowClosedViewLeavesLiveViewsTheirBudget() async throws {
    let time = TestTime()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [
        CodeBlockRenderer(LogViewRenderer()), CodeBlockRenderer(SlowLayoutRenderer(time: time)),
    ]
    let blocks = "```log\na\nb\n```\n\n```chart\npie\n```\n\n```log\nc\nd\n```"
    let paragraphs = (1...20).map { "Paragraph \($0) of the reply." }
    document.update(text: ([blocks] + paragraphs).joined(separator: "\n\n"), isComplete: true)
    await document.layout.laidOut()
    let chart = try #require(
        document.layout.customBlocks(in: wholeReply(of: document)).first { !$0.isLive }
    )
    document.layout.setHeight(40, ofCustomBlock: chart.id)
    let window = try makeWindow()
    window.isHidden = false
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.spareTimeQueue = SpareTimeQueue(now: { time.now })
    surface.reply = document.layout
    window.addSubview(surface)
    surface.layoutIfNeeded()
    surface.layoutIfNeeded()

    let live = document.layout.customBlocks(in: wholeReply(of: document)).filter(\.isLive)
    #expect(live.map(\.frame.height) == [90, 90])
}

@MainActor
@Test("Surfaces that share a queue make one view on screen in a turn past its frame budget")
func surfacesShareTheViewOfALongTurn() async throws {
    let time = TestTime()
    let queue = SpareTimeQueue(now: { time.now })
    let first = await cachedCardReply(count: 3)
    let second = await cachedCardReply(count: 3)
    let window = try makeWindow()
    window.isHidden = false

    time.now = 1
    let surfaces = [
        tallSurface(showing: first.layout, in: window, queue: queue),
        tallSurface(showing: second.layout, in: window, queue: queue),
    ]

    #expect(surfaces.map { shownCardViews(in: $0).count }.reduce(0, +) == 1)
}
