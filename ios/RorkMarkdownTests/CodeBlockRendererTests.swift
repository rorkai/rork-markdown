import RorkMarkdown
import SwiftUI
import Synchronization
import Testing
import UIKit

/// Counts the views that a test's renderers make and keeps the code a live view reads.
@MainActor
private final class RendererProbe {
    var closedViews = 0
    var uiKitViews = 0
    var uiKitMeasurements = 0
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

/// Counts the UIKit views it makes, each of which asks for a height of 40 points.
private struct CountingViewRenderer: MarkdownCodeBlockViewRepresentable {
    let probe: RendererProbe

    func makeUIView(language: String?) -> FixedHeightView {
        probe.uiKitViews += 1
        return FixedHeightView(probe: probe)
    }

    func append(_ code: String, to view: FixedHeightView) {}

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.probe === rhs.probe
    }
}

/// A view that asks for a height of 40 points at any width and counts how often it is asked.
private final class FixedHeightView: UIView {
    private let probe: RendererProbe

    init(probe: RendererProbe) {
        self.probe = probe
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("FixedHeightView is created in code only.")
    }

    override func sizeThatFits(_ size: CGSize) -> CGSize {
        probe.uiKitMeasurements += 1
        return CGSize(width: size.width, height: 40)
    }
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
@Test("A layout pass past its frame budget makes one view and puts boxes in place of the rest")
func layoutPassLeavesViewsForSpareTime() async throws {
    let time = TestTime()
    let queue = SpareTimeQueue(now: { time.now })
    let probe = RendererProbe()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingViewRenderer(probe: probe))]
    let blocks = (1...25).map { "```swift\nlet value\($0) = \($0)\n```" }
    document.update(text: blocks.joined(separator: "\n\n"), isComplete: true)
    await document.layout.laidOut()
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 4_000)
    )
    surface.spareTimeQueue = queue
    surface.reply = document.layout
    func measuredViews() -> Int {
        document.layout.customBlocks(in: wholeReply(of: document)).count { !$0.needsHeight }
    }

    time.now = 1
    window.addSubview(surface)
    window.isHidden = false
    surface.layoutIfNeeded()

    #expect(probe.uiKitViews == 1)
    #expect(measuredViews() == 1)
    let covered =
        shownViews(FixedHeightView.self, in: surface).map(\.frame.minY)
        + placeholderFrames(in: surface).map(\.minY)
    let placed = document.layout.customBlocks(in: surface.bounds)
    #expect(placed.count == 25)
    #expect(placed.allSatisfy { block in covered.contains { abs($0 - block.frame.minY) < 1 } })

    for _ in 0..<200 where queue.hasWaitingWork {
        queue.startTurn()
        queue.doWaitingWork()
    }
    surface.layoutIfNeeded()

    #expect(probe.uiKitViews == 25)
    #expect(measuredViews() == 25)
    #expect(placeholderFrames(in: surface).isEmpty)
}

/// Returns the views of a type that a view shows, at any depth below it.
@MainActor
private func shownViews<Shown: UIView>(_ type: Shown.Type, in view: UIView) -> [Shown] {
    view.subviews.flatMap { subview -> [Shown] in
        guard !subview.isHidden else {
            return []
        }
        if let shown = subview as? Shown {
            return [shown]
        }
        return shownViews(type, in: subview)
    }
}

/// Returns a reply of three code blocks that a ``CountingViewRenderer`` draws.
@MainActor
private func threeViewReply(probe: RendererProbe) async -> ReplyDocument {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingViewRenderer(probe: probe))]
    let blocks = (1...3).map { "```swift\nlet value\($0) = \($0)\n```" }
    document.update(text: blocks.joined(separator: "\n\n"), isComplete: true)
    await document.layout.laidOut()
    return document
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
    let document = await threeViewReply(probe: RendererProbe())
    let window = try makeWindow()
    window.isHidden = false
    let surface = tallSurface(showing: document.layout, in: window, queue: queue)
    let oldViews = shownViews(FixedHeightView.self, in: surface)
    try #require(oldViews.count == 3)

    document.layout.codeBlockRenderers = [
        CodeBlockRenderer(CountingViewRenderer(probe: RendererProbe()))
    ]
    await document.layout.laidOut()
    time.now = 1
    surface.layoutIfNeeded()

    let shown = shownViews(FixedHeightView.self, in: surface)
    #expect(!shown.contains { view in oldViews.contains { $0 === view } })
}

@MainActor
@Test("Views that spare time makes for a measured reply show once the surface lays out")
func viewsMadeInSpareTimeShow() async throws {
    let time = TestTime()
    let queue = SpareTimeQueue(now: { time.now })
    let document = await threeViewReply(probe: RendererProbe())
    let window = try makeWindow()
    window.isHidden = false
    let first = tallSurface(showing: document.layout, in: window, queue: queue)
    try #require(shownViews(FixedHeightView.self, in: first).count == 3)
    first.reply = nil
    first.removeFromSuperview()

    time.now = 1
    let second = tallSurface(showing: document.layout, in: window, queue: queue)
    for _ in 0..<20 where queue.hasWaitingWork {
        queue.startTurn()
        queue.doWaitingWork()
    }
    second.layoutIfNeeded()

    let shown = shownViews(FixedHeightView.self, in: second)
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
        document.update(
            text: Self.text(code: code, isStreaming: isStreaming),
            isComplete: !isStreaming
        )
        await document.layout.laidOut()
        frames.run()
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

@MainActor
@Test("A view measured ahead of the screen is not measured again after the reader scrolls back")
func viewMeasuredAheadKeepsItsHeight() async throws {
    let probe = RendererProbe()
    let reply = try await ReplyAboveBlock(
        renderer: CodeBlockRenderer(CountingViewRenderer(probe: probe))
    )
    reply.scrollView.contentOffset.y = reply.offsetAboveBlock
    reply.surface.layoutIfNeeded()

    reply.takeTurns { probe.uiKitMeasurements > 0 }
    #expect(probe.uiKitMeasurements == 1)
    reply.scrollView.contentOffset.y = 0
    reply.scrollView.contentOffset.y = reply.offsetAboveBlock
    reply.takeTurns { !reply.queue.hasWaitingWork }

    #expect(probe.uiKitMeasurements == 1)
    #expect(reply.block?.needsHeight == false)
}

/// Draws code blocks in views 120 points tall that keep the default `sizeThatFits(_:)`, which
/// returns the size that a view has.
private struct DefaultSizeViewRenderer: MarkdownCodeBlockViewRepresentable {
    func makeUIView(language: String?) -> UIView {
        UIView(frame: CGRect(x: 0, y: 0, width: 100, height: 120))
    }

    func append(_ code: String, to view: UIView) {}
}

@MainActor
@Test("A view made ahead of the screen takes the height that it has before the surface sizes it")
func viewMadeAheadKeepsItsOwnHeight() async throws {
    let reply = try await ReplyAboveBlock(renderer: CodeBlockRenderer(DefaultSizeViewRenderer()))
    reply.scrollView.contentOffset.y = reply.offsetAboveBlock
    reply.surface.layoutIfNeeded()

    reply.takeTurns { !reply.queue.hasWaitingWork }

    #expect(reply.block?.needsHeight == false)
    #expect(reply.block?.frame.height == 120)
}

@MainActor
@Test("A view near the screen stays visible while it waits to be measured after new code")
func viewNearScreenStaysVisibleWhileItWaits() async throws {
    let probe = RendererProbe()
    let reply = try await ReplyAboveBlock(
        renderer: CodeBlockRenderer(CountingViewRenderer(probe: probe)),
        isStreaming: true
    )
    reply.scrollView.contentOffset.y = reply.offsetAboveBlock
    reply.surface.layoutIfNeeded()
    reply.takeTurns { !reply.queue.hasWaitingWork }
    try #require(shownViews(FixedHeightView.self, in: reply.surface).count == 1)

    await reply.update(code: "let value = 1\nlet other = 2")
    reply.surface.layoutIfNeeded()

    #expect(reply.block?.needsHeight == true)
    #expect(shownViews(FixedHeightView.self, in: reply.surface).count == 1)
}

/// Draws code blocks in views that grow by 40 points with each piece of code and keep the default
/// `sizeThatFits(_:)`, which returns the size that a view has.
private struct GrowingViewRenderer: MarkdownCodeBlockViewRepresentable {
    func makeUIView(language: String?) -> UIView {
        UIView(frame: CGRect(x: 0, y: 0, width: 100, height: 10))
    }

    func append(_ code: String, to view: UIView) {
        view.frame.size.height += 40
    }
}

@MainActor
@Test("A view near the screen that grows with new code takes the height that it grew to")
func viewNearScreenTakesHeightItGrewTo() async throws {
    let reply = try await ReplyAboveBlock(
        renderer: CodeBlockRenderer(GrowingViewRenderer()),
        isStreaming: true
    )
    reply.scrollView.contentOffset.y = reply.offsetAboveBlock
    reply.surface.layoutIfNeeded()
    reply.takeTurns { !reply.queue.hasWaitingWork }
    let first = try #require(reply.block?.frame.height)

    await reply.update(code: "let value = 1\nlet other = 2")
    reply.surface.layoutIfNeeded()
    reply.takeTurns { !reply.queue.hasWaitingWork }

    #expect(reply.block?.frame.height == first + 40)
}

@MainActor
@Test("VoiceOver reads the code of a block until the block's new view shows")
func voiceOverReadsCodeUntilViewShows() async throws {
    let probe = RendererProbe()
    let reply = try await ReplyAboveBlock(
        renderer: CodeBlockRenderer(CountingViewRenderer(probe: probe))
    )
    reply.scrollView.contentOffset.y = reply.offsetAboveBlock
    reply.surface.layoutIfNeeded()
    reply.takeTurns { probe.uiKitViews > 0 }
    try #require(shownViews(FixedHeightView.self, in: reply.surface).isEmpty)

    let elements = reply.surface.accessibilityElements ?? []

    #expect(!elements.contains { $0 is FixedHeightView })
    #expect(
        elements.contains {
            ($0 as? UIAccessibilityElement)?.accessibilityLabel?.contains("let value = 1") == true
        }
    )
}

/// A view that asks for a height that is not a number.
private final class UnmeasurableView: UIView {
    override func sizeThatFits(_ size: CGSize) -> CGSize {
        CGSize(width: size.width, height: .nan)
    }
}

/// Draws code blocks in views that ask for a height that is not a number.
private struct UnmeasurableViewRenderer: MarkdownCodeBlockViewRepresentable {
    func makeUIView(language: String?) -> UnmeasurableView {
        UnmeasurableView()
    }

    func append(_ code: String, to view: UnmeasurableView) {}
}

@MainActor
@Test("A view that asks for a height that is not a number takes a height of 0")
func unmeasurableViewTakesZeroHeight() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(UnmeasurableViewRenderer())]
    document.update(text: "Before\n\n```swift\nlet value = 1\n```\n\nAfter", isComplete: true)
    await document.layout.laidOut()
    let window = try makeWindow()
    window.isHidden = false
    _ = tallSurface(showing: document.layout, in: window, queue: SpareTimeQueue(now: { 0 }))

    let block = document.layout.customBlocks(in: wholeReply(of: document)).first
    #expect(block?.needsHeight == false)
    #expect(block?.frame.height == 0)
}

@MainActor
@Test("Surfaces that share a queue make one view on screen in a turn past its frame budget")
func surfacesShareTheViewOfALongTurn() async throws {
    let time = TestTime()
    let queue = SpareTimeQueue(now: { time.now })
    let probe = RendererProbe()
    let first = await threeViewReply(probe: probe)
    let second = await threeViewReply(probe: probe)
    let window = try makeWindow()
    window.isHidden = false

    time.now = 1
    _ = tallSurface(showing: first.layout, in: window, queue: queue)
    _ = tallSurface(showing: second.layout, in: window, queue: queue)

    #expect(probe.uiKitViews == 1)
}
