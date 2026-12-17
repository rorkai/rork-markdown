import Metal
import RorkMarkdown
import Testing
import UIKit

@MainActor
@Test("A surface draws plain units with Metal, keeps tiles for a task list and draws on change")
func surfaceDrawsPlainUnitsWithMetal() async throws {
    try await loadSharedGlyphRenderer()
    let text = """
        A first paragraph that wraps onto a second line, because it is longer than the view.

        - [ ] A task

        > A quote of one line.

        A last paragraph.
        """
    let tiles = try await HostedSurface(text: text, drawsTextWithMetal: false).tileCount
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    #expect(tiles == 4)
    #expect(hosted.tileCount == 1)
    let layer = try #require(hosted.surface.textLayer)
    #expect(layer.superlayer === hosted.surface.layer)
    CATransaction.flush()
    let drawCount = layer.drawCount
    #expect(drawCount > 0)
    hosted.surface.setNeedsLayout()
    hosted.surface.layoutIfNeeded()
    CATransaction.flush()
    #expect(layer.drawCount == drawCount)
    hosted.document.update(text: text + " It grew.", isComplete: true)
    hosted.surface.layoutIfNeeded()
    CATransaction.flush()
    #expect(layer.drawCount == drawCount + 1)
}

@MainActor
@Test(
    "A text layer follows the visible area through a reply at one size and goes back to the pool off screen"
)
func textLayerFollowsTheVisibleArea() async throws {
    try await loadSharedGlyphRenderer()
    let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)
    let drawCount = layer.drawCount
    let resizeCount = MetalTextLayer.drawableResizeCount
    let height = hosted.document.layout.height
    #expect(layer.frame.minY == 0)
    #expect(layer.frame.height == 1_200)

    hosted.scrollView.contentOffset.y = 200
    CATransaction.flush()
    #expect(layer.drawCount == drawCount)

    hosted.scrollView.contentOffset.y = 600
    CATransaction.flush()
    #expect(layer.drawCount == drawCount + 1)
    #expect(layer.frame.minY == 400)
    #expect(layer.frame.height == 1_200)

    hosted.scrollView.contentOffset.y = height - 800
    CATransaction.flush()
    #expect(layer.drawCount == drawCount + 2)
    #expect(layer.frame.height == 1_200)
    #expect(abs(layer.frame.maxY - height) < 1)
    #expect(MetalTextLayer.drawableResizeCount == resizeCount)

    let created = MetalTextLayer.creationCount
    hosted.surface.removeFromSuperview()
    #expect(hosted.surface.textLayer == nil)
    #expect(layer.superlayer == nil)
    MetalTextLayer.clearReusableLayers()
    CATransaction.flush()
    hosted.scrollView.addSubview(hosted.surface)
    hosted.surface.layoutIfNeeded()
    #expect(hosted.surface.textLayer != nil)
    #expect(MetalTextLayer.creationCount == created)
}

@MainActor
@Test("A scroll moves the reply's anchor before the layout pass")
func scrollMovesTheAnchorBeforeTheLayoutPass() async throws {
    let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: false)
    hosted.scrollView.contentOffset.y = 900
    #expect(hosted.document.layout.anchor == 900)
    hosted.scrollView.contentOffset.y = 0
    #expect(hosted.document.layout.anchor == 0)
}

@MainActor
@Test(
    "A text layer stays in place if a move of its view cancels an offset change in one transaction"
)
func textLayerFollowsTheVisibleAreaAfterItsViewMoves() async throws {
    try await loadSharedGlyphRenderer()
    let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)
    let frame = layer.frame
    let drawCount = layer.drawCount

    hosted.scrollView.contentOffset.y = 600
    hosted.surface.frame.origin.y = 600
    CATransaction.flush()
    #expect(layer.frame == frame)
    #expect(layer.drawCount == drawCount)
}

@MainActor
@Test(
    "A text layer moves only with a drawable at its new frame and draws again after a missed one"
)
func textLayerMovesOnlyWithADrawable() async throws {
    try await loadSharedGlyphRenderer()
    let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)
    let drawCount = layer.drawCount
    try #require(layer.frame.minY == 0)

    let device = layer.device
    layer.device = nil
    hosted.scrollView.contentOffset.y = 600
    CATransaction.flush()
    #expect(layer.drawCount == drawCount)
    #expect(layer.frame.minY == 0)
    #expect(layer.targetFrame.minY == 400)

    layer.device = device
    hosted.scrollView.contentOffset.y = 620
    hosted.surface.layoutIfNeeded()
    CATransaction.flush()
    #expect(layer.drawCount == drawCount + 1)
    #expect(layer.frame.minY > 0)
    #expect(layer.frame == layer.targetFrame)
}

@MainActor
@Test("A text layer presents a moved drawable after waiting one refresh for a busy GPU")
func textLayerPresentsWhileTheGPUIsBusy() async throws {
    try await loadSharedGlyphRenderer()
    let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)
    let commandQueue = try #require(SharedGlyphRenderer.renderer?.commandQueue)
    let busyWork = try makeBusyWork(on: commandQueue, fills: 4_000)
    let (busyWorkCompletion, continuation) = AsyncStream<Never>.makeStream()
    busyWork.addCompletedHandler { @Sendable _ in
        continuation.finish()
    }
    let drawCount = layer.drawCount
    let timeoutCount = MetalTextLayer.gpuWaitTimeoutCount

    let clock = ContinuousClock()
    let start = clock.now
    busyWork.commit()
    hosted.scrollView.contentOffset.y = 600
    CATransaction.flush()
    let wait = clock.now - start
    #expect(busyWork.status != .completed)
    #expect(wait < .milliseconds(100))
    #expect(layer.drawCount == drawCount + 1)
    #expect(layer.frame.minY == 400)
    #expect(MetalTextLayer.gpuWaitTimeoutCount == timeoutCount + 1)
    for await _ in busyWorkCompletion {}
}

@MainActor
@Test("A text layer presents once in a transaction and moves again in the next one")
func textLayerPresentsOncePerTransaction() async throws {
    try await loadSharedGlyphRenderer()
    let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)
    let drawCount = layer.drawCount

    hosted.scrollView.contentOffset.y = 600
    hosted.surface.layoutIfNeeded()
    layer.display()
    #expect(layer.drawCount == drawCount + 1)
    #expect(layer.frame.minY == 400)

    hosted.scrollView.contentOffset.y = 1_200
    hosted.surface.layoutIfNeeded()
    layer.display()
    let target = layer.targetFrame
    #expect(target.minY > 400)
    #expect(layer.drawCount == drawCount + 1)
    #expect(layer.frame.minY == 400)

    CATransaction.flush()
    await Task.yield()
    CATransaction.flush()
    #expect(layer.drawCount == drawCount + 2)
    #expect(layer.frame == target)
}

@MainActor
@Test("A text layer that a caller displays inside its own transaction draws once in the commit")
func textLayerDrawsOnceWhenDisplayedInANestedTransaction() async throws {
    try await loadSharedGlyphRenderer()
    let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)
    let drawCount = layer.drawCount

    hosted.scrollView.contentOffset.y = 600
    hosted.surface.layoutIfNeeded()
    CATransaction.begin()
    layer.displayIfNeeded()
    CATransaction.commit()
    hosted.scrollView.contentOffset.y = 1_200
    hosted.surface.layoutIfNeeded()
    let target = layer.targetFrame
    layer.display()
    layer.display()
    #expect(layer.drawCount == drawCount + 1)
    #expect(layer.frame.minY == 400)
    #expect(layer.waitsForDrawable)

    CATransaction.flush()
    await Task.yield()
    CATransaction.flush()
    #expect(layer.drawCount == drawCount + 2)
    #expect(layer.frame == target)
}

@MainActor
@Test("A text layer that a caller displays before each snapshot renders its newest text into it")
func textLayerDisplayedBeforeASnapshotRendersItsNewText() async throws {
    try await loadSharedGlyphRenderer()
    let text = "A paragraph that wraps onto a second line, because it is longer than the view."
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)
    let pixels = hosted.renderedPixels()
    let drawCount = layer.drawCount

    hosted.document.update(text: text + " It grew.", isComplete: true)
    hosted.surface.layoutIfNeeded()
    CATransaction.begin()
    layer.displayIfNeeded()
    CATransaction.commit()
    let grownPixels = hosted.renderedPixels()
    #expect(grownPixels != pixels)
    #expect(layer.drawCount == drawCount + 1)

    hosted.document.update(text: text + " It grew again.", isComplete: true)
    hosted.surface.layoutIfNeeded()
    CATransaction.begin()
    layer.displayIfNeeded()
    CATransaction.commit()
    let grownAgainPixels = hosted.renderedPixels()
    #expect(grownAgainPixels != grownPixels)
    #expect(layer.drawCount == drawCount + 1)

    CATransaction.flush()
    #expect(layer.drawCount == drawCount + 1)
    #expect(layer.waitsForDrawable)
    await Task.yield()
    CATransaction.flush()
    #expect(layer.drawCount == drawCount + 2)
    #expect(!layer.waitsForDrawable)
    #expect(hosted.renderedPixels() == grownAgainPixels)
}

@MainActor
@Test("A text layer that waits after a snapshot renders the waiting text and then stays idle")
func textLayerWaitingAfterASnapshotRendersItsTextAndStaysIdle() async throws {
    try await loadSharedGlyphRenderer()
    let text = "A paragraph that wraps onto a second line, because it is longer than the view."
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)

    hosted.document.update(text: text + " It grew.", isComplete: true)
    hosted.surface.layoutIfNeeded()
    CATransaction.begin()
    layer.displayIfNeeded()
    CATransaction.commit()
    let grownPixels = hosted.renderedPixels()
    hosted.document.update(text: text + " It grew again.", isComplete: true)
    hosted.surface.layoutIfNeeded()
    CATransaction.flush()
    #expect(layer.waitsForDrawable)
    #expect(hosted.renderedPixels() != grownPixels)

    hosted.document.update(text: text + " It grew once more.", isComplete: true)
    hosted.surface.layoutIfNeeded()
    CATransaction.flush()
    #expect(!layer.waitsForDrawable)
    let drawCount = layer.drawCount
    await Task.yield()
    CATransaction.flush()
    #expect(layer.drawCount == drawCount)
}

@MainActor
@Test(
    "Two long replies that share the screen each get a full-height text layer inside the reply",
    arguments: [(800.0, 400.0), (320.0, 160.0), (800.0, 600.0), (800.0, 800.0)]
)
func repliesSharingTheScreenTakeTheirPart(
    visibleHeight: CGFloat,
    shownHeightOfFirst: CGFloat
) async throws {
    try await loadSharedGlyphRenderer()
    let window = try makeWindow()
    let scrollView = UIScrollView(
        frame: CGRect(x: 0, y: 0, width: window.bounds.width, height: visibleHeight)
    )
    window.addSubview(scrollView)
    window.isHidden = false
    let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
    var documents: [ReplyDocument] = []
    var surfaces: [MarkdownSurfaceView] = []
    var contentHeight: CGFloat = 0
    for _ in 0..<2 {
        let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        document.update(text: text, isComplete: true)
        await document.layout.laidOut()
        let surface = MarkdownSurfaceView(
            frame: CGRect(
                x: 0,
                y: contentHeight,
                width: scrollView.bounds.width,
                height: document.layout.height
            )
        )
        surface.drawsTextWithMetal = true
        surface.reply = document.layout
        scrollView.addSubview(surface)
        contentHeight += document.layout.height
        documents.append(document)
        surfaces.append(surface)
    }
    scrollView.contentSize = CGSize(width: scrollView.bounds.width, height: contentHeight)
    scrollView.contentOffset.y = documents[0].layout.height - shownHeightOfFirst
    for surface in surfaces {
        surface.layoutIfNeeded()
    }
    CATransaction.flush()
    let first = try #require(surfaces[0].textLayer).frame
    let second = try #require(surfaces[1].textLayer).frame
    #expect(first.height == visibleHeight * 1.5)
    #expect(second.height == visibleHeight * 1.5)
    #expect(abs(first.maxY - documents[0].layout.height) < 1)
    #expect(second.minY == 0)
}

@MainActor
@Test(
    "A pooled text layer clears outside the caller's transaction and stays pooled until it commits"
)
func pooledTextLayerClearsItsDrawable() async throws {
    try await loadSharedGlyphRenderer()
    let hosted = try await HostedSurface(text: LayoutSamples.latin, drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)
    MetalTextLayer.clearReusableLayers()
    CATransaction.flush()
    for _ in 0..<2 {
        _ = MetalTextLayer.dequeueReusableLayer(height: 0)
    }
    let clearCount = layer.clearCount

    CATransaction.begin()
    hosted.surface.removeFromSuperview()
    CATransaction.commit()
    #expect(layer.clearCount == clearCount)
    #expect(MetalTextLayer.dequeueReusableLayer(height: layer.bounds.height) !== layer)

    MetalTextLayer.clearReusableLayers()
    #expect(layer.clearCount == clearCount + 1)
    #expect(MetalTextLayer.dequeueReusableLayer(height: layer.bounds.height) !== layer)

    CATransaction.flush()
    #expect(MetalTextLayer.dequeueReusableLayer(height: layer.bounds.height) === layer)
}

@MainActor
@Test(
    "A short reply in a short scroll view gets a text layer of its height rounded up to 256 points"
)
func shortReplyInAShortScrollViewTakesItsHeight() async throws {
    try await loadSharedGlyphRenderer()
    let window = try makeWindow()
    let scrollView = UIScrollView(
        frame: CGRect(x: 0, y: 0, width: window.bounds.width, height: 320)
    )
    window.addSubview(scrollView)
    window.isHidden = false
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "A short reply.", isComplete: true)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: scrollView.bounds.width, height: document.layout.height)
    )
    surface.drawsTextWithMetal = true
    surface.reply = document.layout
    scrollView.addSubview(surface)
    scrollView.contentSize = surface.frame.size
    surface.layoutIfNeeded()
    CATransaction.flush()
    #expect(try #require(surface.textLayer).frame.height == 256)
}

@MainActor
@Test(
    "A text layer keeps its height while its view grows by a few lines, also in a scroll view that grows with it",
    arguments: [false, true]
)
func textLayerKeepsItsHeightWhileItsViewGrows(inScrollView: Bool) async throws {
    try await loadSharedGlyphRenderer()
    let window = try makeWindow()
    window.isHidden = false
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: window.bounds.width, height: 0)
    )
    surface.drawsTextWithMetal = true
    let scrollView = UIScrollView(frame: surface.frame)
    if inScrollView {
        window.addSubview(scrollView)
        scrollView.addSubview(surface)
    } else {
        window.addSubview(surface)
    }
    surface.reply = document.layout
    var text = ""
    var viewHeights: [CGFloat] = []
    var layerHeights: [CGFloat] = []
    for line in 1...3 {
        text += "Line \(line).\n\n"
        document.update(text: text, isComplete: false)
        await document.layout.laidOut()
        surface.frame.size.height = document.layout.height
        scrollView.frame.size.height = document.layout.height
        scrollView.contentSize = surface.frame.size
        surface.layoutIfNeeded()
        CATransaction.flush()
        viewHeights.append(surface.bounds.height)
        layerHeights.append(try #require(surface.textLayer).frame.height)
    }
    #expect(viewHeights[0] < viewHeights[1] && viewHeights[1] < viewHeights[2])
    #expect(layerHeights == [256, 256, 256])
}

@MainActor
@Test(
    "A unit that draws far past the view keeps its tiles, and the text layer spans the view's width"
)
func unitPastTheViewKeepsItsTiles() async throws {
    try await loadSharedGlyphRenderer()
    let text = "A short paragraph.\n\na" + String(repeating: " ", count: 1_000) + "b"
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)
    let bounds = hosted.surface.bounds
    #expect(hosted.tileCount >= 1)
    #expect(layer.frame.minX == bounds.minX)
    #expect(layer.frame.width == bounds.width)
}

@MainActor
@Test(
    "A text layer reaches past the view's left side when a j at the start of a line hangs past it"
)
func textLayerReachesPastASideThatInkCrosses() async throws {
    try await loadSharedGlyphRenderer()
    let hosted = try await HostedSurface(text: "just a j.", drawsTextWithMetal: true)
    let layer = try #require(hosted.surface.textLayer)
    let bounds = hosted.surface.bounds
    #expect(hosted.tileCount == 0)
    #expect(layer.frame.minX == bounds.minX - 64)
    #expect(layer.frame.maxX == bounds.maxX)
}

@MainActor
@Test("A surface outside a scroll view that is taller than a drawable keeps its tiles")
func surfaceTallerThanADrawableKeepsItsTiles() async throws {
    try await loadSharedGlyphRenderer()
    let window = try makeWindow()
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    let text = Array(repeating: LayoutSamples.latin, count: 160).joined(separator: "\n\n")
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    let height = document.layout.height
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: window.bounds.width, height: height)
    )
    surface.drawsTextWithMetal = true
    window.addSubview(surface)
    window.isHidden = false
    surface.reply = document.layout
    surface.layoutIfNeeded()
    let units = document.layout.units(in: CGRect(x: 0, y: 0, width: 1, height: height))
    let tiles = (surface.layer.sublayers ?? []).dropFirst().count {
        !($0 is MetalTextLayer) && !($0.delegate is UIView)
    }
    #expect(height * surface.traitCollection.displayScale > MetalTextLayer.maximumPixelSide)
    #expect(surface.textLayer == nil)
    #expect(tiles >= units.count)
}

@MainActor
@Test(
    "A surface outside a scroll view draws with Metal if a drawable can hold its height but not that height rounded up to 256 points"
)
func surfaceThatADrawableCanHoldDrawsWithMetal() async throws {
    try await loadSharedGlyphRenderer()
    let window = try makeWindow()
    window.isHidden = false
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: window.bounds.width, height: 0)
    )
    surface.drawsTextWithMetal = true
    surface.traitOverrides.displayScale = 3
    window.addSubview(surface)
    let maximumSide = MetalTextLayer.maximumSide(scale: 3)
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    var text = Array(repeating: LayoutSamples.latin, count: 50).joined(separator: "\n\n")
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    while MetalTextLayer.height(covering: document.layout.height) <= maximumSide {
        text += "\n\nA line."
        document.update(text: text, isComplete: true)
        await document.layout.laidOut()
    }
    try #require(document.layout.height <= maximumSide)
    surface.frame.size.height = document.layout.height
    surface.reply = document.layout
    surface.layoutIfNeeded()
    #expect(try #require(surface.textLayer).targetFrame.height == maximumSide)
}

@MainActor
@Test("A view holds a text layer only while text lies within the margins of the visible area")
func textLayerNeedsTextWithinTheMargins() async throws {
    try await loadSharedGlyphRenderer()
    let code = (1...20).map { "let line\($0) = \($0)" }.joined(separator: "\n")
    let paragraphs = Array(repeating: LayoutSamples.latin, count: 10).joined(separator: "\n\n")
    let window = try makeWindow()
    let scrollView = UIScrollView(frame: window.bounds)
    window.addSubview(scrollView)
    window.isHidden = false
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "```swift\n\(code)\n```\n\n\(paragraphs)", isComplete: true)
    await document.layout.laidOut()
    let reply = document.layout
    let textTop = try #require(
        reply.units(in: CGRect(x: 0, y: 0, width: 1, height: reply.height)).first {
            $0.codeBlock == nil
        }
    ).top
    try #require(textTop < 1_000)
    try #require(MetalTextLayer.height(covering: textTop - 10) > textTop + 20)
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 1_000, width: scrollView.bounds.width, height: reply.height)
    )
    surface.drawsTextWithMetal = true
    surface.reply = reply
    scrollView.addSubview(surface)
    scrollView.contentSize = CGSize(width: scrollView.bounds.width, height: 1_000 + reply.height)
    scrollView.contentOffset.y = textTop - 10
    surface.layoutIfNeeded()
    #expect(surface.textLayer == nil)

    scrollView.contentOffset.y = textTop + 100
    surface.layoutIfNeeded()
    #expect(surface.textLayer != nil)

    scrollView.contentOffset.y = textTop - 10
    surface.layoutIfNeeded()
    #expect(surface.textLayer == nil)
}

@MainActor
@Test("A text layer outside a scroll view draws no paragraph that lies past its view's margin")
func textLayerOutsideAScrollViewDrawsOnlyNearItsView() async throws {
    try await loadSharedGlyphRenderer()
    let window = try makeWindow()
    window.isHidden = false
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    let text = Array(repeating: LayoutSamples.latin, count: 6).joined(separator: "\n\n")
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: window.bounds.width, height: 40)
    )
    surface.drawsTextWithMetal = true
    window.addSubview(surface)
    surface.reply = document.layout
    surface.layoutIfNeeded()
    CATransaction.flush()
    let reply = document.layout
    let units = reply.units(in: CGRect(x: 0, y: 0, width: 1, height: reply.height))
    let secondTop = try #require(units.dropFirst().first).top
    let layer = try #require(surface.textLayer)
    try #require(layer.frame.minY == 0)
    try #require(secondTop > surface.bounds.height * 1.25 && secondTop + 20 < layer.frame.maxY)
    let rendering = BoundedRendering(of: layer)
    let width = Int(layer.bounds.width.rounded(.up)) + 2 * BoundedRendering.margin
    let firstRow = BoundedRendering.margin + Int(secondTop.rounded(.up))
    let lastRow = BoundedRendering.margin + Int(layer.bounds.height)
    let inkPastTheMargin = (firstRow..<lastRow).reduce(0) { count, row in
        count + (0..<width).count { rendering.pixels[(row * width + $0) * 4 + 3] > 0 }
    }
    #expect(rendering.ink > 0)
    #expect(inkPastTheMargin == 0)
}

@MainActor
@Test("A surface that draws text with Metal renders it into a context as its tiles do")
func surfaceRendersMetalTextLikeTiles() async throws {
    try await loadSharedGlyphRenderer()
    let text = """
        A first paragraph that wraps onto a second line, because it is longer than the view.

        > A quote of one line with `code` in it.

        - An item
        - Another item
        """
    let tiles = try await HostedSurface(text: text, drawsTextWithMetal: false)
    let metal = try await HostedSurface(text: text, drawsTextWithMetal: true)
    CATransaction.flush()
    #expect(metal.surface.textLayer != nil)
    #expect(metal.tileCount == 0)
    let expected = tiles.renderedPixels()
    let rendered = metal.renderedPixels()
    let ink = stride(from: 0, to: expected.count, by: 4).count { expected[$0 + 3] >= 24 }
    let different = stride(from: 0, to: expected.count, by: 4).count { start in
        (start..<start + 4).contains { abs(Int(rendered[$0]) - Int(expected[$0])) > 2 }
    }
    #expect(ink > 10_000)
    #expect(different == 0)
}

@MainActor
@Test(
    "A copy of the text layer that Core Animation animates renders the layer's text, and neither draws outside the layer's bounds"
)
func textLayerCopiesRenderTheLayersText() async throws {
    try await loadSharedGlyphRenderer()
    let paragraph = String(
        repeating: "A paragraph that wraps onto many lines of the view. ",
        count: 30
    )
    let text = Array(repeating: paragraph, count: 12).joined(separator: "\n\n")
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    CATransaction.flush()
    let layer = try #require(hosted.surface.textLayer)
    let copy = try #require(layer.presentation())
    let original = BoundedRendering(of: layer)
    let copied = BoundedRendering(of: copy)
    let different = zip(copied.pixels, original.pixels).count { $0 != $1 }
    #expect(different == 0)
    #expect(original.ink > 10_000)
    #expect(original.inkOutsideBounds == 0)
}

@MainActor
@Test(
    "A text layer's snapshot while a new frame waits matches the commit, or the screen if transformed",
    arguments: [(1.0, 0.0, false), (0.5, 0.0, false), (1.0, 0.5, false), (1.0, 0.0, true)]
)
func textLayerSnapshotWhileAFrameWaits(
    scale: CGFloat,
    shear: CGFloat,
    isGeometryFlipped: Bool
) async throws {
    try await loadSharedGlyphRenderer()
    let text = "A paragraph that wraps onto a second line, because it is longer than the view."
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
    CATransaction.flush()
    let layer = try #require(hosted.surface.textLayer)
    let corner = CGPoint(x: -layer.bounds.width / 2, y: -layer.bounds.height / 2)
    let linear = CGAffineTransform(a: scale, b: 0, c: shear, d: scale, tx: 0, ty: 0)
    let movedCorner = corner.applying(linear)
    layer.setAffineTransform(
        linear.concatenating(
            CGAffineTransform(translationX: corner.x - movedCorner.x, y: corner.y - movedCorner.y)
        )
    )
    layer.isGeometryFlipped = isGeometryFlipped
    hosted.surface.layer.sublayerTransform = CATransform3DMakeTranslation(10, 0, 0)
    defer {
        layer.transform = CATransform3DIdentity
        layer.isGeometryFlipped = false
        hosted.surface.layer.sublayerTransform = CATransform3DIdentity
    }
    let isTransformed = !CATransform3DIsIdentity(layer.transform) || isGeometryFlipped
    func snapshot() -> [UInt8] {
        BoundedRendering(of: hosted.surface.layer).pixels
    }
    #expect(BoundedRendering(of: hosted.surface.layer).ink > 1_000)

    let frames: [(CGRect) -> CGRect] = [
        { $0 },
        { $0.offsetBy(dx: 0, dy: 32) },
        { CGRect(x: $0.minX, y: $0.minY, width: $0.width * 0.6, height: $0.height - 64) },
    ]
    for (index, nextFrame) in frames.enumerated() {
        let shownPixels = snapshot()
        let movesLayer = index > 0
        if !movesLayer {
            hosted.document.update(text: text + " It grew.", isComplete: true)
            hosted.surface.layoutIfNeeded()
        }
        layer.setFrame(nextFrame(layer.frame), scale: layer.contentsScale + (movesLayer ? 0 : 1))
        #expect(layer.waitsForDrawable)
        let waitingPixels = snapshot()
        CATransaction.flush()
        #expect(!layer.waitsForDrawable)
        let matches = waitingPixels == (isTransformed && movesLayer ? shownPixels : snapshot())
        #expect(matches)
    }
}

/// The pixels that `render(in:)` of a layer draws at a scale of 1 into a context with room
/// around the layer's bounds.
@MainActor
private struct BoundedRendering {
    static let margin = 400

    /// The pixels as RGBA, premultiplied, from the top row down.
    let pixels: [UInt8]
    let ink: Int
    let inkOutsideBounds: Int

    init(of layer: CALayer) {
        let margin = Self.margin
        let inner = CGRect(
            x: CGFloat(margin),
            y: CGFloat(margin),
            width: layer.bounds.width.rounded(.up),
            height: layer.bounds.height.rounded(.up)
        )
        let width = Int(inner.width) + 2 * margin
        let height = Int(inner.height) + 2 * margin
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        pixels.withUnsafeMutableBytes { buffer in
            guard
                let context = CGContext(
                    data: buffer.baseAddress,
                    width: width,
                    height: height,
                    bitsPerComponent: 8,
                    bytesPerRow: width * 4,
                    space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                )
            else {
                return
            }
            context.translateBy(x: 0, y: CGFloat(height))
            context.scaleBy(x: 1, y: -1)
            context.translateBy(x: CGFloat(margin), y: CGFloat(margin))
            layer.render(in: context)
        }
        var ink = 0
        var inkOutsideBounds = 0
        for row in 0..<height {
            for column in 0..<width where pixels[(row * width + column) * 4 + 3] > 0 {
                ink += 1
                if !inner.contains(CGPoint(x: CGFloat(column) + 0.5, y: CGFloat(row) + 0.5)) {
                    inkOutsideBounds += 1
                }
            }
        }
        self.pixels = pixels
        self.ink = ink
        self.inkOutsideBounds = inkOutsideBounds
    }
}

/// A surface in a scroll view as tall as a window, with all of its text laid out, so that no
/// layout job installs new layouts while a test runs.
@MainActor
private struct HostedSurface {
    let window: UIWindow
    let scrollView: UIScrollView
    let document: ReplyDocument
    let surface: MarkdownSurfaceView

    init(text: String, drawsTextWithMetal: Bool) async throws {
        window = try makeWindow()
        scrollView = UIScrollView(frame: window.bounds)
        window.addSubview(scrollView)
        window.isHidden = false
        document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        document.update(text: text, isComplete: true)
        await document.layout.laidOut()
        surface = MarkdownSurfaceView(frame: scrollView.bounds)
        surface.drawsTextWithMetal = drawsTextWithMetal
        surface.reply = document.layout
        scrollView.addSubview(surface)
        surface.layoutIfNeeded()
        surface.frame.size.height = document.layout.height
        scrollView.contentSize = surface.frame.size
        surface.layoutIfNeeded()
        CATransaction.flush()
    }

    /// Returns the RGBA pixels, premultiplied and from the top row down, that `render(in:)` of
    /// the surface's layer draws at the display scale.
    func renderedPixels() -> [UInt8] {
        let scale = surface.traitCollection.displayScale
        let width = Int(surface.bounds.width * scale)
        let height = Int(surface.bounds.height * scale)
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        pixels.withUnsafeMutableBytes { buffer in
            guard
                let context = CGContext(
                    data: buffer.baseAddress,
                    width: width,
                    height: height,
                    bitsPerComponent: 8,
                    bytesPerRow: width * 4,
                    space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                )
            else {
                return
            }
            context.translateBy(x: 0, y: CGFloat(height))
            context.scaleBy(x: scale, y: -scale)
            surface.layer.render(in: context)
        }
        return pixels
    }

    /// The number of tiles, which are the surface's own sublayers apart from the first, which
    /// holds the block backgrounds, the text layer and the layers of subviews.
    var tileCount: Int {
        (surface.layer.sublayers ?? []).dropFirst().count {
            !($0 is MetalTextLayer) && !($0.delegate is UIView)
        }
    }
}

@MainActor
private func loadSharedGlyphRenderer() async throws {
    try #require(MTLCreateSystemDefaultDevice() != nil)
    await withCheckedContinuation { continuation in
        SharedGlyphRenderer.load {
            continuation.resume()
        }
    }
}

@MainActor
private func makeBusyWork(
    on commandQueue: any MTLCommandQueue,
    fills: Int
) throws -> any MTLCommandBuffer {
    let length = 64 << 20
    let buffer = try #require(
        commandQueue.device.makeBuffer(length: length, options: .storageModePrivate)
    )
    let commandBuffer = try #require(commandQueue.makeCommandBuffer())
    let encoder = try #require(commandBuffer.makeBlitCommandEncoder())
    for index in 0..<fills {
        encoder.fill(buffer: buffer, range: 0..<length, value: UInt8(truncatingIfNeeded: index))
    }
    encoder.endEncoding()
    return commandBuffer
}
