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
private func wholeDocument(of document: DocumentStorage) -> CGRect {
    CGRect(x: 0, y: 0, width: document.layout.width, height: document.layout.height)
}

@MainActor
@Test("A closed code block calls its renderer once while the document grows after it")
func closedBlockCallsRendererOnce() async {
    let probe = RendererProbe()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    let code = "```swift\nlet a = 1\nlet b = 2\n```\n\n"
    document.update(text: code + "More", isComplete: false)
    await document.layout.waitForLayout()
    document.update(text: code + "More text after the block", isComplete: false)
    await document.layout.waitForLayout()
    document.update(text: code + "More text after the block.", isComplete: true)
    await document.layout.waitForLayout()

    #expect(probe.closedViews == 1)
    #expect(document.layout.customBlocks(in: wholeDocument(of: document)).count == 1)
}

@MainActor
@Test(
    "A closed code block in a list keeps its view when a new item changes the list",
    arguments: [
        ("1. ```swift\n   let a = 1\n   ```\n2. Two", "\n\n3. Three"),
        ("98. ```swift\n    let a = 1\n    ```\n99. Two", "\n100. Three"),
    ]
)
func nestedBlockKeepsItsView(list: String, item: String) async {
    let probe = RendererProbe()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    for text in [list, list + item] {
        document.update(text: text, isComplete: false)
        await document.layout.waitForLayout()
    }

    #expect(probe.closedViews == 1)
}

@MainActor
@Test("A code block at the end of a streaming document closes once a later block starts or it ends")
func lastCodeBlockClosesLater() async {
    let probe = RendererProbe()
    let streamed = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    streamed.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    let code = "Intro\n\n```swift\nlet a = 1\n```"
    streamed.update(text: code, isComplete: false)
    await streamed.layout.waitForLayout()

    #expect(probe.closedViews == 0)
    #expect(streamed.layout.customBlocks(in: wholeDocument(of: streamed)).isEmpty)

    streamed.update(text: code + "\n\nNext", isComplete: false)
    await streamed.layout.waitForLayout()

    #expect(probe.closedViews == 1)

    let complete = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    complete.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    complete.update(text: code, isComplete: false)
    await complete.layout.waitForLayout()
    complete.update(text: code, isComplete: true)
    await complete.layout.waitForLayout()

    #expect(probe.closedViews == 2)
}

@MainActor
@Test("A code block at the end of a streaming document closes when one update adds several blocks")
func lastCodeBlockClosesOnLongAppend() async {
    let probe = RendererProbe()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    let code = "Intro\n\n```swift\nlet a = 1\n```\n\n"
    document.update(text: code, isComplete: false)
    await document.layout.waitForLayout()
    document.update(text: code + "Hello\n\nWorld", isComplete: false)
    await document.layout.waitForLayout()

    #expect(probe.closedViews == 1)
}

@MainActor
@Test("A live view that measured zero points is measured again when its code grows")
func zeroHeightLiveViewMeasuresAgain() async throws {
    let frames = Frames()
    let probe = RendererProbe()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1", isComplete: false)
    await document.layout.waitForLayout()
    frames.run()
    let block = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)
    document.layout.setHeight(0, ofCustomBlock: block.id)

    document.update(text: "```swift\nlet a = 1\nlet b = 2", isComplete: false)
    await document.layout.waitForLayout()
    frames.run()
    let grown = document.layout.customBlocks(in: wholeDocument(of: document))

    #expect(document.layout.height > 0)
    #expect(grown.map(\.id) == [block.id])
    #expect(grown.first?.needsHeight == true)
}

@MainActor
@Test("A live view's height stays estimated while its new lines wait for the next frame")
func liveLinesKeepHeightEstimatedUntilTheirFrame() async throws {
    let frames = Frames()
    let probe = RendererProbe()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1", isComplete: false)
    await document.layout.waitForLayout()
    frames.run()
    let block = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)
    document.layout.setHeight(40, ofCustomBlock: block.id)
    try #require(!document.layout.isHeightEstimated)

    document.update(text: "```swift\nlet a = 1\nlet b = 2", isComplete: false)
    await document.layout.waitForLayout()

    #expect(frames.scheduled == 1)
    #expect(document.layout.isHeightEstimated)
}

@MainActor
@Test("A renderer's view of code stays when its task is checked, and goes when the code changes")
func checkedTaskKeepsTheViewOfItsCode() async {
    let probe = RendererProbe()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    let text = "- [ ] Pack\n  ```md\n  - [ ] Coat\n  ```\n- [ ] Leave"
    document.update(text: text, isComplete: true)
    await document.layout.waitForLayout()
    #expect(probe.closedViews == 1)

    document.update(text: text.replacing("[ ] Pack", with: "[x] Pack"), isComplete: true)
    await document.layout.waitForLayout()
    #expect(probe.closedViews == 1)

    document.update(text: text.replacing("[ ] Coat", with: "[x] Coat"), isComplete: true)
    await document.layout.waitForLayout()
    #expect(probe.closedViews == 2)
    #expect(document.layout.customBlocks(in: wholeDocument(of: document)).count == 1)
}

@MainActor
@Test("Streamed lines reach a live view in one change per frame")
func liveLinesChangeOncePerFrame() async throws {
    let frames = Frames()
    let probe = RendererProbe()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1", isComplete: false)
    await document.layout.waitForLayout()
    frames.run()
    let block = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)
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
    await document.layout.waitForLayout()
    document.update(text: "```swift\nlet a = 1\nlet b = 2\nlet c = 3", isComplete: false)
    await document.layout.waitForLayout()

    #expect(frames.scheduled == 1)
    #expect(lines() == [Array("let a = 1".unicodeScalars)])

    frames.run()

    #expect(lines() == ["let a = 1", "let b = 2", "let c = 3"].map { Array($0.unicodeScalars) })
    #expect(code.lines.map(\.id) == [0, 1, 2])
}

/// The observer can assume the main actor, because the lines change only there and observation
/// calls it during the change.
@MainActor
@Test("A live view shows its block as complete when an observer of its lines ends the document")
func liveViewCompletesWhenItsObserverEndsTheDocument() async throws {
    let frames = Frames()
    let probe = RendererProbe()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1", isComplete: false)
    await document.layout.waitForLayout()
    let block = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)
    guard case .swiftUI(let view) = block.content else {
        Issue.record("A live SwiftUI renderer gave content of another kind.")
        return
    }
    let host = UIHostingController(rootView: view)
    _ = host.sizeThatFits(in: CGSize(width: LayoutSample.width, height: 10_000))
    let code = try #require(probe.streamingCode)
    withObservationTracking {
        _ = code.lines
    } onChange: {
        MainActor.assumeIsolated {
            document.update(text: "```swift\nlet a = 1", isComplete: true)
        }
    }

    frames.run()
    await document.layout.waitForLayout()
    frames.run()

    #expect(code.lines.count == 1)
    #expect(code.isComplete)
}

@MainActor
@Test("A closed view that measured zero points is measured again at a new width")
func zeroHeightClosedViewMeasuresAtNewWidth() async throws {
    let probe = RendererProbe()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    let layout = document.layout
    layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await layout.waitForLayout()
    let block = try #require(layout.customBlocks(in: wholeDocument(of: document)).first)
    layout.setHeight(0, ofCustomBlock: block.id)

    #expect(layout.height == 0)

    layout.setWidth(LayoutSample.width / 2)
    await layout.waitForLayout()
    let resized = layout.customBlocks(in: wholeDocument(of: document))

    #expect(layout.height > 0)
    #expect(resized.map(\.id) == [block.id])
    #expect(resized.first?.needsHeight == true)
}

@MainActor
@Test("A renderer's view keeps the height measured at each width")
func customHeightPerWidth() async throws {
    let probe = RendererProbe()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1\n```\n\nNext", isComplete: true)
    await document.layout.waitForLayout()
    let layout = document.layout
    var block = try #require(layout.customBlocks(in: wholeDocument(of: document)).first)

    #expect(block.needsHeight)

    layout.setHeight(120, ofCustomBlock: block.id)
    layout.setWidth(LayoutSample.width / 2)
    block = try #require(layout.customBlocks(in: wholeDocument(of: document)).first)

    #expect(block.needsHeight)

    layout.setHeight(240, ofCustomBlock: block.id)
    layout.setWidth(LayoutSample.width)
    block = try #require(layout.customBlocks(in: wholeDocument(of: document)).first)

    #expect(!block.needsHeight)
    #expect(block.frame.height == 120)
}

@MainActor
@Test("VoiceOver reads a block that a renderer draws between the text around it")
func customBlockKeepsReadingOrder() async throws {
    let probe = RendererProbe()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "Before\n\n```swift\nlet a = 1\n```\n\nAfter", isComplete: true)
    await document.layout.waitForLayout()
    let block = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)
    document.layout.setHeight(80, ofCustomBlock: block.id)
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.layout = document.layout

    let labels = (surface.accessibilityElements ?? []).map {
        ($0 as? UIAccessibilityElement)?.accessibilityLabel ?? "?"
    }

    #expect(labels == ["Before", "let a = 1", "After"])
}

/// Colors the first four Unicode scalars of a block's code.
struct PrefixHighlighter: MarkdownCodeHighlighter {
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
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeHighlighter = CodeHighlighter(PrefixHighlighter())
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    document.update(text: "```swift\ncafe\u{301}\n```", isComplete: true)
    await document.layout.waitForLayout()
    frames.run()
    await document.layout.waitForLayout()
    frames.run()
    let block = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)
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
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    let layout = document.layout
    layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "```\na\n```\n\n```\nb\n```", isComplete: true)
    await layout.waitForLayout()
    let ids = layout.customBlocks(in: wholeDocument(of: document)).map(\.id)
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
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    let layout = document.layout
    document.update(text: "```\na\n```\n\n```\nb\n```", isComplete: true)
    await layout.waitForLayout()
    let ids = layout.cards(in: wholeDocument(of: document)).map(\.id.block)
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
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { _ in }
    )
    document.layout.codeHighlighter = CodeHighlighter(highlighter)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(EmptyViewRenderer())]
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.waitForLayout()

    #expect(highlighter.calls == 0)

    document.layout.codeBlockRenderers = []
    await document.layout.waitForLayout()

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
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    window.addSubview(surface)
    window.isHidden = false
    surface.layout = document.layout
    document.update(text: "```swift\nlet a = 1", isComplete: false)
    await document.layout.waitForLayout()
    frames.run()
    surface.layoutIfNeeded()
    let oneLine = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)

    document.update(text: "```swift\nlet a = 1\nlet b = 2", isComplete: false)
    await document.layout.waitForLayout()
    frames.run()
    surface.layoutIfNeeded()
    let twoLines = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)

    #expect(!twoLines.needsHeight)
    #expect(twoLines.frame.height > oneLine.frame.height)
}

@MainActor
@Test("Views measured one after another move the anchored text only by their own change")
func measurementsKeepOneAnchor() async throws {
    let probe = RendererProbe()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    let lines = (1...12).map { "let value\($0) = \($0)" }.joined(separator: "\n")
    let code = "```swift\n" + lines + "\n```\n\n"
    document.update(text: code + code + "After", isComplete: true)
    await document.layout.waitForLayout()
    let layout = document.layout
    let blocks = layout.customBlocks(in: wholeDocument(of: document))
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
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.waitForLayout()
    let layout = document.layout
    let id = try #require(layout.customBlocks(in: wholeDocument(of: document)).first).id
    layout.setHeight(120, ofCustomBlock: id)
    layout.setWidth(LayoutSample.width / 2)
    layout.setHeight(0, ofCustomBlock: id)
    layout.setWidth(LayoutSample.width / 3)

    layout.setWidth(LayoutSample.width)
    let block = try #require(layout.customBlocks(in: wholeDocument(of: document)).first)

    #expect(block.isShown)
    #expect(!block.needsHeight)
    #expect(block.frame.height == 120)
}

@MainActor
@Test("Code whose view had no height keeps room at a new width until the view has one there")
func codeWithAnEmptyViewKeepsRoomAtANewWidth() async throws {
    let probe = RendererProbe()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.waitForLayout()
    let layout = document.layout
    let id = try #require(layout.customBlocks(in: wholeDocument(of: document)).first).id
    layout.setHeight(0, ofCustomBlock: id)
    layout.didDraw()
    layout.estimatesNewWidths = true
    layout.setWidth(LayoutSample.width / 2)
    #expect(layout.height > 0)
}

@MainActor
@Test("Code below the screen whose view had no height gets a layout once the turn has ended")
func codeWithAnEmptyViewBelowTheScreenWaitsForTheTurn() async throws {
    let probe = RendererProbe()
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let layout = document.layout
    layout.codeBlockRenderers = [CodeBlockRenderer(CountingRenderer(probe: probe))]
    jobs.isHolding = false
    let paragraphs = String(repeating: "Text above the code.\n\n", count: 30)
    document.update(text: paragraphs + "```swift\nlet a = 1\n```", isComplete: true)
    await layout.waitForLayout()
    jobs.isHolding = true
    let id = try #require(layout.customBlocks(in: wholeDocument(of: document)).first).id
    layout.setHeight(0, ofCustomBlock: id)
    layout.visibleHeight = 200
    layout.didDraw()
    layout.estimatesNewWidths = true
    layout.keepHeightsOffScreen()
    let height = layout.height

    layout.setWidth(LayoutSample.width / 2)
    #expect(layout.height > height)
    try #require(jobs.isHoldingAJob)
    jobs.startNext()
    await nextChange(of: layout)
    #expect(layout.hasCurrentLayout(in: 0..<200))
    let end = wholeDocument(of: document).divided(atDistance: 100, from: .maxYEdge).slice
    #expect(layout.fragments(in: end).isEmpty)
    #expect(!jobs.isHoldingAJob)

    layout.updateHeightsOffScreen()
    #expect(jobs.isHoldingAJob)
}

@MainActor
@Test("A closed live block stays complete while two style changes rebuild its lines")
func liveBlockStaysCompleteWhileRestyled() async throws {
    let frames = Frames()
    let probe = RendererProbe()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LineRenderer(probe: probe))]
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.waitForLayout()
    frames.run()
    let block = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)
    guard case .swiftUI(let view) = block.content else {
        Issue.record("A live SwiftUI renderer gave content of another kind.")
        return
    }
    _ = UIHostingController(rootView: view).sizeThatFits(in: CGSize(width: 300, height: 1_000))
    let code = try #require(probe.streamingCode)
    try #require(code.isComplete)

    document.layout.setStyle(TextSize.largest.style)
    await document.layout.waitForLayout()
    document.layout.setStyle(TextSize.standard.style)
    frames.run()

    #expect(code.isComplete)
}

extension EnvironmentValues {
    /// A value that a test sets around a document and that the views of its renderers read.
    @Entry var documentPhase = ""
}

/// Records what the views of ``EnvironmentRenderer`` read from their environment.
@MainActor
private final class EnvironmentProbe {
    var sizes: [DynamicTypeSize] = []
    var phases: [String] = []
}

/// Shows the Dynamic Type size and the document phase of its environment and records them.
private struct EnvironmentReader: View {
    let probe: EnvironmentProbe
    @Environment(\.dynamicTypeSize) private var size
    @Environment(\.documentPhase) private var phase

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
    func text(_ text: String, size: DynamicTypeSize) -> AnyView {
        AnyView(
            Markdown("```swift\nlet a = 1\n```\n\n" + text, isComplete: false)
                .markdownCodeBlockRenderer(EnvironmentRenderer(probe: probe))
                .dynamicTypeSize(size)
        )
    }
    let hosted = try HostedView(text("One", size: .large))
    try await hosted.settle { probe.sizes.last == .large }
    try #require(probe.sizes.last == .large)

    hosted.controller.rootView = text("One two", size: .xxxLarge)
    try await hosted.settle { probe.sizes.last == .xxxLarge }

    #expect(probe.sizes.last == .xxxLarge)
}

@MainActor
@Test("A view that a renderer draws reads app values that change together with the text")
func rendererViewReadsValuesThatChangeWithText() async throws {
    let probe = EnvironmentProbe()
    func text(_ text: String, isComplete: Bool, phase: String) -> AnyView {
        AnyView(
            Markdown("```swift\nlet a = 1\n```\n\n" + text, isComplete: isComplete)
                .markdownCodeBlockRenderer(EnvironmentRenderer(probe: probe))
                .environment(\.documentPhase, phase)
        )
    }
    let hosted = try HostedView(text("One", isComplete: false, phase: "first"))
    try await hosted.settle { probe.phases.last == "first" }
    try #require(probe.phases.last == "first")

    hosted.controller.rootView = text("One two", isComplete: false, phase: "streaming")
    try await hosted.settle { probe.phases.last == "streaming" }

    #expect(probe.phases.last == "streaming")

    hosted.controller.rootView = text("One two three", isComplete: true, phase: "done")
    try await hosted.settle { probe.phases.last == "done" }

    #expect(probe.phases.last == "done")
}

/// A clear box 40 points tall, or 80 points at an accessibility text size.
private struct TextSizeBox: View {
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        Color.clear.frame(height: size.isAccessibilitySize ? 80 : 40)
    }
}

/// Draws closed code blocks with a ``TextSizeBox``.
private struct TextSizeRenderer: MarkdownCodeBlockRenderer {
    func makeBody(code: MarkdownCode) -> some View {
        TextSizeBox()
    }

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        true
    }
}

@MainActor
@Test("A renderer's view takes its height at a new text size in the pass that shows the text size")
func rendererViewMeasuresAtANewTextSize() async throws {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(TextSizeRenderer())]
    document.update(text: "A paragraph.\n\n```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.waitForLayout()
    let window = try makeWindow()
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: window.bounds)
    surface.idleQueue = IdleQueue(now: { 0 })
    surface.setRendererEnvironment(EnvironmentValues())
    surface.layout = document.layout
    window.addSubview(surface)
    surface.layoutIfNeeded()
    surface.layoutIfNeeded()
    let block = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)
    try #require(block.isShown)
    try #require(block.frame.height == 40)

    var environment = EnvironmentValues()
    environment.dynamicTypeSize = .accessibility3
    document.layout.setStyle(TextSize.largest.style)
    surface.setRendererEnvironment(environment)
    await document.layout.waitForLayout()
    surface.layoutIfNeeded()

    let resized = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)
    #expect(resized.frame.height == 80)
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
    let queue = IdleQueue(now: { time.now })
    let document = await cachedCardDocument(count: 12)
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 4_000)
    )
    surface.idleQueue = queue
    surface.layout = document.layout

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

/// Returns a document of closed code blocks that a ``CountingRenderer`` draws, each with a height
/// of 40 points that the document already knows, as it does for a message that comes back on
/// screen.
@MainActor
private func cachedCardDocument(count: Int) async -> DocumentStorage {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [
        CodeBlockRenderer(CountingRenderer(probe: RendererProbe()))
    ]
    let blocks = (1...count).map { "```swift\nlet value\($0) = \($0)\n```" }
    document.update(text: blocks.joined(separator: "\n\n"), isComplete: true)
    await document.layout.waitForLayout()
    for block in document.layout.customBlocks(in: wholeDocument(of: document)) {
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

/// Returns a surface as tall as its document can be, which shows a document in a window.
@MainActor
private func tallSurface(
    showing layout: DocumentLayout,
    in window: UIWindow,
    queue: IdleQueue
) -> MarkdownSurfaceView {
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 4_000)
    )
    surface.idleQueue = queue
    surface.layout = layout
    window.addSubview(surface)
    surface.layoutIfNeeded()
    return surface
}

@MainActor
@Test("A renderer's old views go away while the new renderer's views wait for spare time")
func replacedViewsGoWhileNewViewsWait() async throws {
    let time = TestTime()
    let queue = IdleQueue(now: { time.now })
    let document = await cachedCardDocument(count: 3)
    let window = try makeWindow()
    window.isHidden = false
    let surface = tallSurface(showing: document.layout, in: window, queue: queue)
    let oldViews = shownCardViews(in: surface)
    try #require(oldViews.count == 3)

    document.layout.codeBlockRenderers = [
        CodeBlockRenderer(CountingRenderer(probe: RendererProbe()))
    ]
    await document.layout.waitForLayout()
    time.now = 1
    surface.layoutIfNeeded()

    let shown = shownCardViews(in: surface)
    #expect(!shown.contains { view in oldViews.contains { $0 === view } })
}

@MainActor
@Test("Views that spare time makes for a measured document show once the surface lays out")
func viewsMadeInSpareTimeShow() async throws {
    let time = TestTime()
    let queue = IdleQueue(now: { time.now })
    let document = await cachedCardDocument(count: 3)
    let window = try makeWindow()
    window.isHidden = false
    let first = tallSurface(showing: document.layout, in: window, queue: queue)
    try #require(shownCardViews(in: first).count == 3)
    first.layout = nil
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

/// A document of 80 paragraphs and one code block that a renderer draws, in a scroll view.
///
/// At ``offsetAboveBlock``, the visible area ends a quarter of a screen above the block, so the
/// block lies in the area that the queue prepares ahead of the screen. A document that streams
/// keeps its code block open and applies an update when the test runs ``frames``.
@MainActor
private final class DocumentAboveBlock {
    let document: DocumentStorage
    let frames = Frames()
    let queue: IdleQueue
    let scrollView: UIScrollView
    let surface: MarkdownSurfaceView
    let offsetAboveBlock: CGFloat
    private let isStreaming: Bool
    private let window: UIWindow

    init(renderer: CodeBlockRenderer, isStreaming: Bool = false) async throws {
        let time = TestTime()
        queue = IdleQueue(now: { time.now })
        self.isStreaming = isStreaming
        if isStreaming {
            let frames = frames
            document = DocumentStorage(
                width: LayoutSample.width,
                style: TextSize.standard.style,
                nextFrame: { frames.schedule($0) }
            )
        } else {
            document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
        }
        document.layout.codeBlockRenderers = [renderer]
        document.update(
            text: Self.text(code: "let value = 1", isStreaming: isStreaming),
            isComplete: !isStreaming
        )
        await document.layout.waitForLayout()
        frames.run()
        window = try makeWindow()
        window.isHidden = false
        scrollView = UIScrollView(frame: window.bounds)
        window.addSubview(scrollView)
        surface = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: document.layout.height)
        )
        surface.idleQueue = queue
        surface.layout = document.layout
        scrollView.addSubview(surface)
        scrollView.contentSize = surface.frame.size
        let block = try #require(
            document.layout.customBlocks(in: wholeDocument(of: document)).first
        )
        let height = window.bounds.height
        offsetAboveBlock = block.frame.minY - height * 1.25
        try #require(offsetAboveBlock > height * 0.75)
    }

    /// The code block as the document places it.
    var block: PlacedCustomBlock? {
        document.layout.customBlocks(in: wholeDocument(of: document)).first
    }

    /// Gives the code block new code and applies it as the next frame does.
    func update(code: String) async {
        await send(code: code)
        frames.run()
    }

    /// Gives the code block new code, which a streaming document applies when the test runs
    /// ``frames``.
    func send(code: String) async {
        document.update(
            text: Self.text(code: code, isStreaming: isStreaming),
            isComplete: !isStreaming
        )
        await document.layout.waitForLayout()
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
        let paragraphs = (1...80).map { "Paragraph \($0) of the document." }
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
    let document = try await DocumentAboveBlock(
        renderer: CodeBlockRenderer(ObservedHeightRenderer(height: height))
    )
    document.scrollView.contentOffset.y = document.offsetAboveBlock
    document.surface.layoutIfNeeded()
    document.takeTurns { document.block?.heightAhead != nil }
    try #require(document.block?.needsHeight == true)
    height.points = 80

    document.scrollView.contentOffset.y = 0
    document.surface.layoutIfNeeded()
    document.scrollView.contentOffset.y = document.offsetAboveBlock
    document.takeTurns { !document.queue.hasWaitingWork }

    #expect(document.block?.needsHeight == false)
    #expect(document.block?.frame.height == 40)
}

@MainActor
@Test("A streaming view near the screen takes the height of its new lines in the same frame")
func streamingViewNearScreenMeasuresNewLines() async throws {
    let probe = RendererProbe()
    let document = try await DocumentAboveBlock(
        renderer: CodeBlockRenderer(LineRenderer(probe: probe)),
        isStreaming: true
    )
    document.scrollView.contentOffset.y = document.offsetAboveBlock
    document.surface.layoutIfNeeded()
    document.takeTurns { !document.queue.hasWaitingWork }
    let first = try #require(document.block)
    try #require(!first.needsHeight)

    await document.update(code: "let value = 1\nlet other = 2\nlet third = 3\n")
    document.surface.layoutIfNeeded()
    let grown = try #require(document.block)

    #expect(!grown.needsHeight)
    #expect(grown.frame.height > first.frame.height)
}

@MainActor
@Test("A shown view just off screen takes its new height in the pass that narrows the document")
func shownViewOffScreenMeasuresAtNewWidth() async throws {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [
        CodeBlockRenderer(CountingRenderer(probe: RendererProbe()))
    ]
    let words = Array(repeating: "word", count: 60).joined(separator: " ")
    let paragraphs = (1...80).map { "Paragraph \($0) of the document." }
    document.update(
        text: (["```text\n\(words)\n```"] + paragraphs).joined(separator: "\n\n"),
        isComplete: true
    )
    await document.layout.waitForLayout()
    let window = try makeWindow()
    window.isHidden = false
    let scrollView = UIScrollView(frame: window.bounds)
    window.addSubview(scrollView)
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: document.layout.height)
    )
    surface.idleQueue = IdleQueue(now: { 0 })
    surface.layout = document.layout
    scrollView.addSubview(surface)
    scrollView.contentSize = surface.frame.size
    surface.layoutIfNeeded()
    let wide = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)
    try #require(wide.isShown)
    scrollView.contentOffset.y = wide.frame.maxY + window.bounds.height / 4
    surface.layoutIfNeeded()

    surface.frame.size.width = LayoutSample.width / 2
    surface.layoutIfNeeded()
    let narrow = try #require(document.layout.customBlocks(in: wholeDocument(of: document)).first)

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
@Test("A live view gets its code again when an app checks a task inside the code")
func liveViewTakesCheckedTasks() async throws {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(LogViewRenderer())]
    let window = try makeWindow()
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: window.bounds)
    surface.layout = document.layout
    window.addSubview(surface)
    func logViews(in view: UIView) -> [LineCountView] {
        view.subviews.flatMap { ($0 as? LineCountView).map { [$0] } ?? logViews(in: $0) }
    }
    func receivedCode() async -> [String] {
        await document.layout.waitForLayout()
        surface.layoutIfNeeded()
        return logViews(in: surface).map(\.received)
    }
    document.update(text: "```log\n- [ ] a\n- [ ] b\n```", isComplete: true)
    #expect(await receivedCode() == ["- [ ] a\n- [ ] b"])
    document.update(text: "```log\n- [ ] a\n- [x] b\n```", isComplete: true)
    #expect(await receivedCode() == ["- [ ] a\n- [x] b"])
}

@MainActor
@Test("A closed view that lays out slowly leaves the live views after it their measurement")
func slowClosedViewLeavesLiveViewsTheirBudget() async throws {
    let time = TestTime()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [
        CodeBlockRenderer(LogViewRenderer()), CodeBlockRenderer(SlowLayoutRenderer(time: time)),
    ]
    let blocks = "```log\na\nb\n```\n\n```chart\npie\n```\n\n```log\nc\nd\n```"
    let paragraphs = (1...20).map { "Paragraph \($0) of the document." }
    document.update(text: ([blocks] + paragraphs).joined(separator: "\n\n"), isComplete: true)
    await document.layout.waitForLayout()
    let chart = try #require(
        document.layout.customBlocks(in: wholeDocument(of: document)).first { !$0.isLive }
    )
    document.layout.setHeight(40, ofCustomBlock: chart.id)
    let window = try makeWindow()
    window.isHidden = false
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.idleQueue = IdleQueue(now: { time.now })
    surface.layout = document.layout
    window.addSubview(surface)
    surface.layoutIfNeeded()
    surface.layoutIfNeeded()

    let live = document.layout.customBlocks(in: wholeDocument(of: document)).filter(\.isLive)
    #expect(live.map(\.frame.height) == [90, 90])
}

@MainActor
@Test("Surfaces that share a queue make one view on screen in a turn past its frame budget")
func surfacesShareTheViewOfALongTurn() async throws {
    let time = TestTime()
    let queue = IdleQueue(now: { time.now })
    let first = await cachedCardDocument(count: 3)
    let second = await cachedCardDocument(count: 3)
    let window = try makeWindow()
    window.isHidden = false

    time.now = 1
    let surfaces = [
        tallSurface(showing: first.layout, in: window, queue: queue),
        tallSurface(showing: second.layout, in: window, queue: queue),
    ]

    #expect(surfaces.map { shownCardViews(in: $0).count }.reduce(0, +) == 1)
}
