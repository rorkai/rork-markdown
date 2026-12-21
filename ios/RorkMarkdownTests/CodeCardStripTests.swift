import IOSurface
import RorkMarkdown
import Testing
import UIKit

extension StripTests {
    @Test(
        "Strips draw a code card on the GPU and in a snapshot with the pixels of its tiles",
        arguments: [2, 3] as [CGFloat],
        [.light, .dark] as [UIUserInterfaceStyle]
    )
    func stripsDrawCodeCardsLikeTiles(scale: CGFloat, appearance: UIUserInterfaceStyle)
        async throws
    {
        try await loadStripRenderer()
        let strips = try await HostedSurface(
            text: wideCode,
            drawsTextWithMetal: true,
            scale: scale,
            userInterfaceStyle: appearance
        )
        for offset in [0, 37] as [CGFloat] {
            try await scrollCode(of: strips, to: offset)
            try await expectCardMatchesTiles(strips, text: wideCode, offset: offset)
        }
    }

    @Test(
        "Strips draw a square code card with a border with the pixels of its tiles",
        arguments: [2, 3] as [CGFloat]
    )
    func stripsDrawSquareCardsLikeTiles(scale: CGFloat) async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.codeBlockBackground?.cornerRadius = 0
        let strips = try await HostedSurface(
            text: wideCode,
            drawsTextWithMetal: true,
            style: style,
            scale: scale
        )
        try await expectCardMatchesTiles(strips, text: wideCode, offset: 0, style: style)
    }

    @Test(
        "A sideways drag draws a card's strips twice and its code from two surfaces, covering the card at each step"
    )
    func sidewaysDragDrawsStripsTwice() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let card = try #require(codeCard(of: hosted.surface))
        let cardStrips = hosted.surface.stripFrames.values.count { $0.intersects(card.frame) }
        let rendered = StripCache.shared.statistics.stripsRendered
        card.touchDown()
        hosted.surface.layoutIfNeeded()
        let layer = try #require(card.codeTextLayer)
        await settle(hosted)
        #expect(layer.isReady)
        #expect(!layer.isHidden)
        var uncoveredSteps = 0
        for step in 1...150 {
            card.scrollView.contentOffset = CGPoint(x: CGFloat(step) * 8, y: 0)
            if layer.isHidden || !layer.isCovering {
                uncoveredSteps += 1
            }
            await settle(hosted)
        }
        #expect(uncoveredSteps == 0)
        #expect(card.codeTextLayer === layer)
        card.touchUp()
        await settle(hosted)
        #expect(card.codeTextLayer == nil)
        #expect(cardStrips > 0)
        #expect(StripCache.shared.statistics.stripsRendered - rendered == 2 * cardStrips)
        #expect(layer.imageCount >= 3)
        #expect(layer.surfaceCount <= 2)
        try await expectCardMatchesTiles(hosted, text: wideCode, offset: 1_200)
    }

    @Test("A pull past the start of a card's code at rest shows the code once in each frame")
    func pullPastTheStartShowsTheCodeOnce() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let card = try #require(codeCard(of: hosted.surface))
        card.touchDown()
        await settle(hosted)
        let layer = try #require(card.codeTextLayer)
        #expect(layer.isReady)
        for offset in [-8, -16, -32, -64] as [CGFloat] {
            card.scrollView.contentOffset = CGPoint(x: offset, y: 0)
            hosted.surface.layoutIfNeeded()
            let state = try #require(hosted.surface.codeCardState(of: card))
            #expect(!state.isDoubled)
            #expect(!state.isBehind)
            #expect(!state.isUncovered)
        }
        card.scrollView.contentOffset = .zero
        card.touchUp()
        await settle(hosted)
        #expect(card.codeTextLayer == nil)
        try await expectCardMatchesTiles(hosted, text: wideCode, offset: 0)
    }

    @Test(
        "A card whose code scrolls without a code layer leaves the code to its tiles until the scroll ends"
    )
    func codeScrollingWithoutALayerKeepsTiles() async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.codeBlockBackground?.borderColor = UIColor.black.withAlphaComponent(0.25)
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true, style: style)
        let card = try #require(codeCard(of: hosted.surface))
        #expect(hosted.surface.codeCardState(of: card)?.isDrawnByRenderer == true)
        card.touchDown()
        await settle(hosted)
        #expect(card.codeTextLayer == nil)
        for step in 1...12 {
            card.scrollView.contentOffset = CGPoint(x: CGFloat(step) * 8, y: 0)
            hosted.surface.layoutIfNeeded()
            let state = try #require(hosted.surface.codeCardState(of: card))
            #expect(!state.isDrawnByRenderer)
            #expect(!state.isBehind)
            #expect(!state.isUncovered)
        }
        card.touchUp()
        await settle(hosted)
        #expect(hosted.surface.codeCardState(of: card)?.isDrawnByRenderer == true)
        try await expectCardMatchesTiles(hosted, text: wideCode, offset: 96, style: style)
    }

    @Test("The image of a card's code layer has the pixels of the strips at the same offset")
    func codeLayerImageMatchesTheStrips() async throws {
        try await loadStripRenderer()
        let touched = try await HostedSurface(text: wideCode, drawsTextWithMetal: true, scale: 3)
        let resting = try await HostedSurface(text: wideCode, drawsTextWithMetal: true, scale: 3)
        for hosted in [touched, resting] {
            try await scrollCode(of: hosted, to: 37)
        }
        let card = try #require(codeCard(of: touched.surface))
        card.touchDown()
        touched.surface.layoutIfNeeded()
        let layer = try #require(card.codeTextLayer)
        await settle(touched)
        let image = try #require(layer.image)
        let scale = touched.surface.traitCollection.displayScale
        let header = TextSize.standard.style.codeHeader?.height ?? 0
        let corner = 1.6 * (TextSize.standard.style.codeBlockBackground?.cornerRadius ?? 0)
        let inside = CGRect(
            x: card.frame.minX + 1,
            y: card.frame.minY + header,
            width: card.frame.width - 2,
            height: card.frame.height - header - corner
        )
        let frame = image.frame.offsetBy(dx: card.frame.minX, dy: card.frame.minY)
        let compared = inside.intersection(frame)
        let expected = stripPixels(of: resting.surface)
        let width = Int(touched.surface.bounds.width * scale)
        image.surface.lock(options: .readOnly, seed: nil)
        defer { image.surface.unlock(options: .readOnly, seed: nil) }
        let bytes = image.surface.baseAddress.assumingMemoryBound(to: UInt8.self)
        var different = 0
        var pixels = 0
        for row in Int(compared.minY * scale)..<Int(compared.maxY * scale) {
            for column in Int(compared.minX * scale)..<Int(compared.maxX * scale) {
                let x = column - Int((frame.minX * scale).rounded())
                let y = row - Int((frame.minY * scale).rounded())
                let source = y * image.surface.bytesPerRow + x * 4
                let target = (row * width + column) * 4
                let drawn = [
                    bytes[source + 2], bytes[source + 1], bytes[source], bytes[source + 3],
                ]
                pixels += 1
                if drawn != Array(expected[target..<target + 4]) {
                    different += 1
                }
            }
        }
        #expect(pixels > 50_000)
        #expect(different == 0)
    }

    @Test("A dark mode switch during a drag ends with the card's code in dark colors")
    func darkModeSwitchDuringADragEndsInDarkColors() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let card = try #require(codeCard(of: hosted.surface))
        try await drag(card, of: hosted, to: 96)
        hosted.surface.traitOverrides.userInterfaceStyle = .dark
        await settle(hosted)
        card.touchUp()
        await settle(hosted)
        #expect(card.codeTextLayer == nil)
        try await expectCardMatchesTiles(hosted, text: wideCode, offset: 96)
    }

    @Test("Code that streams into a card during a drag ends where the drag stopped")
    func codeStreamingDuringADragEndsWhereTheDragStopped() async throws {
        try await loadStripRenderer()
        let marker = try #require(wideCode.range(of: "let answer = 42\n"))
        let start = String(wideCode.prefix(upTo: marker.upperBound))
        let hosted = try await HostedSurface(
            text: start,
            drawsTextWithMetal: true,
            isComplete: false
        )
        let card = try #require(codeCard(of: hosted.surface))
        try await drag(card, of: hosted, to: 96)
        let streamed = start + "let more = answer * 2\n"
        hosted.document.update(text: streamed, isComplete: false)
        await hosted.document.layout.laidOut()
        await settle(hosted)
        hosted.surface.frame.size.height = hosted.document.layout.height
        hosted.scrollView.contentSize = hosted.surface.frame.size
        await settle(hosted)
        card.touchUp()
        await settle(hosted)
        #expect(card.codeTextLayer == nil)
        try await expectCardMatchesTiles(hosted, text: streamed, offset: 96, isComplete: false)
    }

    @Test("Turning Metal off during a drag leaves the card's code to its tiles at once")
    func turningMetalOffDuringADragLeavesTheCodeToTiles() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let card = try #require(codeCard(of: hosted.surface))
        try await drag(card, of: hosted, to: 96)
        hosted.surface.drawsTextWithMetal = false
        hosted.surface.layoutIfNeeded()
        #expect(card.codeTextLayer == nil)
        #expect(card.layer.backgroundColor != nil)
        #expect(!(card.contentView.layer.sublayers?.isEmpty ?? true))
        card.touchUp()
        await settle(hosted)
        try await expectCardMatchesTiles(hosted, text: wideCode, offset: 96, drawsWithStrips: false)
    }

    @Test("A card that the surface stops showing during a drag drops its code layer")
    func cardThatGoesDuringADragDropsItsLayer() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let card = try #require(codeCard(of: hosted.surface))
        try await drag(card, of: hosted, to: 96)
        let other = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        other.update(text: "A reply without code.", isComplete: true)
        await other.layout.laidOut()
        hosted.surface.reply = other.layout
        await settle(hosted)
        #expect(card.isHidden)
        #expect(card.codeTextLayer == nil)
    }

    @Test("A narrower view during a drag shows the card's code once and with its scroll view")
    func narrowerViewDuringADragShowsTheCodeOnce() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let layout = hosted.document.layout
        let card = try #require(codeCard(of: hosted.surface))
        try await drag(card, of: hosted, to: 96)
        let width = card.frame.width
        hosted.surface.frame.size.width -= 40
        for offset in [104, 112, 120] as [CGFloat] {
            card.scrollView.contentOffset = CGPoint(x: offset, y: 0)
            hosted.surface.layoutIfNeeded()
            try expectCodeShownOnce(card, of: hosted)
        }
        await layout.laidOut()
        for offset in [128, 136, 144] as [CGFloat] {
            card.scrollView.contentOffset = CGPoint(x: offset, y: 0)
            hosted.surface.layoutIfNeeded()
            try expectCodeShownOnce(card, of: hosted)
            await StripCache.shared.rendersFinished()
            hosted.surface.layoutIfNeeded()
            try expectCodeShownOnce(card, of: hosted)
        }
        await settle(hosted)
        #expect(card.frame.width == width - 40)
        #expect(hosted.surface.codeCardState(of: card)?.isDrawnByRenderer == false)
        card.touchUp()
        await settle(hosted)
        #expect(card.codeTextLayer == nil)
        #expect(hosted.surface.countStaleVisibleStrips() == 0)
        #expect(hosted.surface.codeCardState(of: card)?.isDrawnByRenderer == true)
        #expect(hosted.surface.codeCardState(of: card)?.isBehind == false)
    }

    @Test("A narrower view right after a drag ends shows the card's code once where it stopped")
    func narrowerViewAfterADragShowsTheCodeOnce() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let layout = hosted.document.layout
        let card = try #require(codeCard(of: hosted.surface))
        try await drag(card, of: hosted, to: 96)
        card.touchUp()
        hosted.surface.layoutIfNeeded()
        hosted.surface.frame.size.width -= 40
        hosted.surface.layoutIfNeeded()
        try expectCodeShownOnce(card, of: hosted)
        await layout.laidOut()
        hosted.surface.layoutIfNeeded()
        try expectCodeShownOnce(card, of: hosted)
        await settle(hosted)
        try expectCodeShownOnce(card, of: hosted)
        #expect(card.codeTextLayer == nil)
        #expect(card.scrollView.contentOffset.x == 96)
        #expect(hosted.surface.countStaleVisibleStrips() == 0)
    }
}

/// Expects a surface to show its card's code at its scroll view's offset and nowhere twice.
@MainActor
private func expectCodeShownOnce(_ card: CodeBlockView, of hosted: HostedSurface) throws {
    let state = try #require(hosted.surface.codeCardState(of: card))
    #expect(!state.isBehind)
    #expect(!state.isDoubled)
}

/// A reply with a code block whose first line is many times wider than the card, between two
/// paragraphs.
private let wideCode = """
    A paragraph above the code.

    ```swift
    let greeting = "\(String(repeating: "A line of code far wider than the card. ", count: 8))"
    let answer = 42
    ```

    A paragraph below the code.
    """

/// Returns the card of the first code block that a surface shows.
@MainActor
private func codeCard(of surface: MarkdownSurfaceView) -> CodeBlockView? {
    codeCards(of: surface).lazy.compactMap { $0 as? CodeBlockView }.first
}

/// Lays a surface out and waits for the strips and images that it asks for, twice, so that what
/// the first images start also finishes.
@MainActor
private func settle(_ hosted: HostedSurface) async {
    for _ in 0..<2 {
        hosted.surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
    }
    hosted.surface.layoutIfNeeded()
    CATransaction.flush()
}

/// Scrolls the code of a surface's first card sideways to an offset, as code does, and waits for
/// the strips that the offset needs.
@MainActor
private func scrollCode(of hosted: HostedSurface, to offset: CGFloat) async throws {
    let card = try #require(codeCard(of: hosted.surface))
    card.scrollView.contentOffset = CGPoint(x: offset, y: 0)
    await settle(hosted)
}

/// Touches a card's code and drags it sideways to an offset in steps of 8 points, waiting for
/// the images that each step asks for.
@MainActor
private func drag(_ card: CodeBlockView, of hosted: HostedSurface, to offset: CGFloat) async throws
{
    card.touchDown()
    await settle(hosted)
    try #require(card.codeTextLayer?.isReady == true)
    var current = card.scrollView.contentOffset.x
    while current < offset {
        current = min(offset, current + 8)
        card.scrollView.contentOffset = CGPoint(x: current, y: 0)
        await settle(hosted)
    }
}

/// Expects a surface that draws with strips to show its first card as the tiles of a surface
/// with the same reply do with the card's code at an offset, in a snapshot of the whole surface
/// and in the pixels that the GPU drew for the card.
///
/// The card's header holds views that only a snapshot draws, so the GPU's pixels are compared
/// apart from those views. A surface that draws with tiles is compared only in a snapshot.
@MainActor
private func expectCardMatchesTiles(
    _ strips: HostedSurface,
    text: String,
    offset: CGFloat,
    isComplete: Bool = true,
    drawsWithStrips: Bool = true,
    style: LayoutStyle = TextSize.standard.style
) async throws {
    let tiles = try await HostedSurface(
        text: text,
        drawsTextWithMetal: false,
        style: style,
        isComplete: isComplete,
        scale: strips.surface.traitCollection.displayScale,
        userInterfaceStyle: strips.surface.traitCollection.userInterfaceStyle
    )
    try await scrollCode(of: tiles, to: offset)
    let card = try #require(codeCard(of: strips.surface))
    #expect(card.scrollView.contentOffset.x == offset)
    #expect(card.codeTextLayer == nil)
    let expected = tiles.renderedPixels()
    #expect(differentPixels(strips.renderedPixels(), expected) == 0)
    guard drawsWithStrips else {
        return
    }
    #expect(card.contentView.layer.sublayers?.isEmpty ?? true)
    #expect(card.layer.backgroundColor == nil)
    let header = CodeBlockView.headerFrames(width: card.bounds.width, style: style)
    let excluded = [header?.label, header?.button].compactMap { $0 }.map {
        $0.offsetBy(dx: card.frame.minX, dy: card.frame.minY).insetBy(dx: -2, dy: -2)
    }
    let scale = strips.surface.traitCollection.displayScale
    let width = Int(strips.surface.bounds.width * scale)
    let background =
        Int(
            ((card.frame.maxY - 12) * scale).rounded(.down) * CGFloat(width)
                + ((card.frame.maxX - 12) * scale).rounded(.down)
        ) * 4
    let drawn = stripPixels(of: strips.surface)
    let ink = countPixels(in: card.frame, excluding: excluded, of: strips.surface) { start in
        (start..<start + 3).contains {
            abs(Int(expected[$0]) - Int(expected[$0 - start + background])) > 32
        }
    }
    let different = countPixels(in: card.frame, excluding: excluded, of: strips.surface) { start in
        (start..<start + 4).contains { abs(Int(drawn[$0]) - Int(expected[$0])) > 2 }
    }
    #expect(ink > 200)
    #expect(different == 0)
}

/// Returns the RGBA pixels, premultiplied and from the top row down, of the surfaces of a
/// view's shown strips at the display scale, where the GPU drew them.
@MainActor
private func stripPixels(of surface: MarkdownSurfaceView) -> [UInt8] {
    let scale = surface.traitCollection.displayScale
    let width = Int(surface.bounds.width * scale)
    let height = Int(surface.bounds.height * scale)
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    for case let strip as StripLayer in surface.layer.sublayers ?? [] where !strip.isHidden {
        guard let image = strip.contents.map({ $0 as AnyObject }) as? IOSurface else {
            continue
        }
        image.lock(options: .readOnly, seed: nil)
        defer { image.unlock(options: .readOnly, seed: nil) }
        let left = Int((strip.frame.minX * scale).rounded())
        let top = Int((strip.frame.minY * scale).rounded())
        let bytes = image.baseAddress.assumingMemoryBound(to: UInt8.self)
        for row in 0..<image.height where (0..<height).contains(top + row) {
            for column in 0..<image.width where (0..<width).contains(left + column) {
                let source = row * image.bytesPerRow + column * 4
                let target = ((top + row) * width + left + column) * 4
                pixels[target] = bytes[source + 2]
                pixels[target + 1] = bytes[source + 1]
                pixels[target + 2] = bytes[source]
                pixels[target + 3] = bytes[source + 3]
            }
        }
    }
    return pixels
}

/// Counts the pixels of a part of a surface, apart from some rectangles, that pass a test of
/// the offset of their first byte.
@MainActor
private func countPixels(
    in rect: CGRect,
    excluding excluded: [CGRect],
    of surface: MarkdownSurfaceView,
    where isCounted: (Int) -> Bool
) -> Int {
    let scale = surface.traitCollection.displayScale
    let width = Int(surface.bounds.width * scale)
    let rect = rect.intersection(surface.bounds)
    var count = 0
    for row in Int(rect.minY * scale)..<Int(rect.maxY * scale) {
        for column in Int(rect.minX * scale)..<Int(rect.maxX * scale) {
            let point = CGPoint(x: (CGFloat(column) + 0.5) / scale, y: (CGFloat(row) + 0.5) / scale)
            if !excluded.contains(where: { $0.contains(point) }),
                isCounted((row * width + column) * 4)
            {
                count += 1
            }
        }
    }
    return count
}
