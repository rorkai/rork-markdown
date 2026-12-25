import CoreText
import IOSurface
import Metal
import RorkMarkdown
import Testing
import UIKit

/// The tests share the strip cache and the renderer, so they run one at a time.
@MainActor
@Suite(.serialized)
struct StripTests {
    @Test(
        "A surface draws plain units in strips, keeps tiles for a directional isolate and draws again on change"
    )
    func surfaceDrawsPlainUnitsInStrips() async throws {
        try await loadStripRenderer()
        let text = """
            A first paragraph that wraps onto a second line, because it is longer than the view.

            A paragraph with an \u{2066}isolate\u{2069} in it.

            > A quote of one line.

            A last paragraph.
            """
        let tiles = try await HostedSurface(text: text, drawsTextWithMetal: false).tileCount
        let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
        #expect(tiles == 4)
        #expect(hosted.tileCount == 1)
        #expect(!hosted.surface.stripFrames.isEmpty)
        let rendered = StripCache.shared.statistics.stripsRendered
        hosted.surface.setNeedsLayout()
        hosted.surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        #expect(StripCache.shared.statistics.stripsRendered == rendered)
        hosted.document.update(text: text + " It grew.", isComplete: true)
        await hosted.document.layout.laidOut()
        hosted.surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        #expect(StripCache.shared.statistics.stripsRendered > rendered)
    }

    @Test(
        "Strips cover the visible area of a long reply, reach farther ahead in a fast scroll and come back from the cache"
    )
    func stripsFollowTheVisibleArea() async throws {
        try await loadStripRenderer()
        StripCache.shared.keepsHiddenStrips = true
        defer { StripCache.shared.keepsHiddenStrips = false }
        let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
        let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
        let visibleHeight = hosted.scrollView.bounds.height
        let width = hosted.surface.bounds.width
        let stripHeight = StripCache.stripHeight
        let near = StripCache.trailingDistance + stripHeight
        let atRest = hosted.surface.stripFrames
        #expect(atRest.values.allSatisfy { $0.minX == 0 && $0.width == width })
        #expect(atRest.values.allSatisfy { $0.height == stripHeight })
        #expect(atRest.values.map(\.minY).min() == 0)
        #expect(try #require(atRest.values.map(\.maxY).max()) >= visibleHeight)
        #expect(atRest.values.allSatisfy { $0.minY < visibleHeight + near })

        var now = CACurrentMediaTime() + 1
        hosted.surface.currentTime = { now }
        hosted.scrollView.contentOffset.y = 600
        hosted.surface.layoutIfNeeded()
        now += 0.01
        hosted.scrollView.contentOffset.y = 900
        hosted.surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        let scrolled = hosted.surface.stripFrames
        #expect(try #require(scrolled.values.map(\.minY).min()) <= 900)
        #expect(scrolled.values.allSatisfy { $0.maxY > 900 - near })
        #expect(
            try #require(scrolled.values.map(\.maxY).max())
                >= 900 + visibleHeight + StripCache.lead(atVelocity: 12_000) - stripHeight
        )

        hosted.surface.removeFromSuperview()
        #expect(hosted.surface.stripFrames.isEmpty)
        hosted.scrollView.addSubview(hosted.surface)
        hosted.surface.layoutIfNeeded()
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.tileCount == 0)
    }

    @Test(
        "A surface keeps its tiles until the strips of its visible area are ready, then replaces them in one pass"
    )
    func surfaceKeepsTilesUntilItsStripsAreReady() async throws {
        try await loadStripRenderer()
        let text = Array(repeating: LayoutSamples.latin, count: 8).joined(separator: "\n\n")
        let tiles = try await HostedSurface(text: text, drawsTextWithMetal: false)
        let hosted = try await HostedSurface(
            text: text,
            drawsTextWithMetal: true,
            waitsForStrips: false
        )
        #expect(hosted.surface.stripFrames.isEmpty)
        #expect(hosted.tileCount == tiles.tileCount)
        #expect(hosted.renderedPixels() == tiles.renderedPixels())
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.tileCount == 0)
    }

    @Test("A scroll moves the reply's anchor before the layout pass")
    func scrollMovesTheAnchorBeforeTheLayoutPass() async throws {
        let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
        let hosted = try await HostedSurface(text: text, drawsTextWithMetal: false)
        hosted.scrollView.contentOffset.y = 900
        #expect(hosted.document.layout.anchor == 900)
        hosted.scrollView.contentOffset.y = 0
        #expect(hosted.document.layout.anchor == 0)
    }

    @Test(
        "A unit whose ink reaches far past the view keeps its tiles, a line of spaces draws in strips, and strips span the view's width"
    )
    func unitPastTheViewKeepsItsTiles() async throws {
        try await loadStripRenderer()
        var swash = TextSize.standard.style
        swash.headings[0].font = try #require(UIFont(name: "Zapfino", size: 80))
        let past = try await HostedSurface(
            text: "# fjord\n\nA short paragraph.",
            drawsTextWithMetal: true,
            style: swash
        )
        let spaces = try await HostedSurface(
            text: "A short paragraph.\n\na" + String(repeating: " ", count: 1_000) + "b",
            drawsTextWithMetal: true
        )
        #expect(past.tileCount >= 1)
        #expect(spaces.tileCount == 0)
        for hosted in [past, spaces] {
            let bounds = hosted.surface.bounds
            let strips = hosted.surface.stripFrames
            #expect(!strips.isEmpty)
            #expect(
                strips.values.allSatisfy { $0.minX == bounds.minX && $0.width == bounds.width }
            )
        }
    }

    @Test(
        "At each accessibility text size, strips draw every unit whose ink stays near the view, as its tiles draw it"
    )
    func stripsDrawEveryUnitAtAccessibilitySizes() async throws {
        try await loadStripRenderer()
        let categories: [UIContentSizeCategory] = [
            .accessibilityMedium, .accessibilityLarge, .accessibilityExtraLarge,
            .accessibilityExtraExtraLarge, .accessibilityExtraExtraExtraLarge,
        ]
        let texts = [
            "A *jiffy* of rain fell on the café terrace, and the gauge measured it again.",
            "- [ ] Charge the ~~spare~~ battery 🔋\n- [x] Read the [guide](https://example.com)",
            "> Mưa rơi nhẹ trên mái nhà, *then* the light blinks.",
        ]
        for category in categories {
            var style = LayoutStyle.standard(for: .traits(.light, category))
            style.link.isUnderlined = true
            for text in texts {
                let tiles = try await HostedSurface(
                    text: text,
                    drawsTextWithMetal: false,
                    style: style
                )
                let strips = try await HostedSurface(
                    text: text,
                    drawsTextWithMetal: true,
                    style: style
                )
                let expected = tiles.renderedPixels()
                let rendered = strips.renderedPixels()
                let ink = stride(from: 0, to: expected.count, by: 4).count {
                    expected[$0 + 3] >= 24
                }
                #expect(strips.tileCount == 0, "\(category.rawValue): \(text)")
                #expect(ink > 1_000, "\(category.rawValue): \(text)")
                #expect(
                    differentPixels(rendered, expected) == 0,
                    "\(category.rawValue): \(text)"
                )
            }
        }
    }

    @Test("A strip reaches past the view's left side when a j at the start of a line hangs past it")
    func stripReachesPastASideThatInkCrosses() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: "just a j.", drawsTextWithMetal: true)
        let bounds = hosted.surface.bounds
        let strip = try #require(hosted.surface.stripFrames[0])
        #expect(hosted.tileCount == 0)
        #expect(strip.minX == bounds.minX - StripRenderer.horizontalMargin)
        #expect(strip.maxX == bounds.maxX)
    }

    @Test("A surface too wide for a strip's texture keeps its tiles")
    func surfaceTooWideForAStripKeepsItsTiles() async throws {
        try await loadStripRenderer()
        let window = try makeWindow()
        window.isHidden = false
        let width: CGFloat = 6_000
        let document = ReplyDocument(width: width, style: TextSize.standard.style)
        document.update(text: "A short paragraph.", isComplete: true)
        await document.layout.laidOut()
        let surface = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: width, height: document.layout.height)
        )
        surface.drawsTextWithMetal = true
        surface.traitOverrides.displayScale = 3
        window.addSubview(surface)
        surface.reply = document.layout
        surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        #expect(surface.stripFrames.isEmpty)
        #expect(countTiles(of: surface) >= 1)
    }

    @Test("A surface that draws text in strips renders it into a context as its tiles do")
    func surfaceRendersStripsLikeTiles() async throws {
        try await loadStripRenderer()
        let text = """
            A first paragraph that wraps onto a second line, because it is longer than the view.

            > A quote of one line with `code` in it.

            - An item
            - Another item
            """
        let tiles = try await HostedSurface(text: text, drawsTextWithMetal: false)
        let strips = try await HostedSurface(text: text, drawsTextWithMetal: true)
        #expect(!strips.surface.stripFrames.isEmpty)
        #expect(strips.tileCount == 0)
        let expected = tiles.renderedPixels()
        let rendered = strips.renderedPixels()
        let ink = stride(from: 0, to: expected.count, by: 4).count { expected[$0 + 3] >= 24 }
        let different = stride(from: 0, to: expected.count, by: 4).count { start in
            (start..<start + 4).contains { abs(Int(rendered[$0]) - Int(expected[$0])) > 2 }
        }
        #expect(ink > 10_000)
        #expect(different == 0)
    }

    @Test(
        "Strips draw the text that the core lays out as its tiles do, with the ink above a unit's first line"
    )
    func stripsDrawCoreUnitsLikeTiles() async throws {
        try await loadStripRenderer()
        let marks = String(repeating: "\u{0301}", count: 8)
        let text = """
            # A heading with **bold** text

            A first paragraph that wraps onto a second line, because it is longer than the view.

            > A quote of one line with `code` and a [link](https://example.com) in it.

            - An item in *italics*
            - שלום עולם and some English after it

            A\(marks) rises above its line.
            """
        let tiles = try await HostedSurface(
            text: text,
            drawsTextWithMetal: false,
            laysOutTextWithCore: true
        )
        let strips = try await HostedSurface(
            text: text,
            drawsTextWithMetal: true,
            laysOutTextWithCore: true
        )
        let units = tiles.document.layout.units(in: tiles.surface.bounds)
        #expect(units.count == 6)
        #expect(units.allSatisfy { $0.layout is CoreBlockLayout })
        #expect(!strips.surface.stripFrames.isEmpty)
        #expect(strips.tileCount == 0)
        let expected = tiles.renderedPixels()
        let rendered = strips.renderedPixels()
        let ink = stride(from: 0, to: expected.count, by: 4).count { expected[$0 + 3] >= 24 }
        #expect(ink > 10_000)
        #expect(differentPixels(rendered, expected) == 0)
        let marked = try #require(units.last)
        let inkTop = try #require(marked.layout.verticalInkExtent).lowerBound
        #expect(inkTop < -4)
        let scale = tiles.surface.traitCollection.displayScale
        let width = Int(tiles.surface.bounds.width * scale)
        let rows = Int((marked.top + inkTop) * scale)..<Int(marked.top * scale)
        let inkAbove = rows.contains { row in
            (0..<width).contains { expected[(row * width + $0) * 4 + 3] >= 24 }
        }
        #expect(inkAbove, "The marks above the last paragraph's first line do not draw.")
    }

    @Test("Tiles and strips draw the ink of a unit whose box lies far below the visible area")
    func inkFarAboveItsUnitDraws() async throws {
        try await loadStripRenderer()
        let marks = String(repeating: "\u{0301}", count: 160)
        let text = "An introduction.\n\nA\(marks) rises far above its line."
        let viewport: CGFloat = 320
        let tiles = try await HostedSurface(
            text: text,
            drawsTextWithMetal: false,
            laysOutTextWithCore: true,
            viewportHeight: viewport
        )
        let strips = try await HostedSurface(
            text: text,
            drawsTextWithMetal: true,
            laysOutTextWithCore: true,
            viewportHeight: viewport
        )
        let units = strips.document.layout.allUnits()
        try #require(units.count == 2)
        let ink = try #require(units[1].layout.verticalInkExtent)
        #expect(units[1].top > 2 * viewport)
        #expect(units[1].top + ink.lowerBound < viewport / 4)
        #expect(strips.tileCount == 0)
        let scale = tiles.surface.traitCollection.displayScale
        let width = Int(tiles.surface.bounds.width * scale)
        let shown = Int(viewport * scale) * width * 4
        let expected = Array(tiles.renderedPixels().prefix(shown))
        let firstRow = Int((units[0].top + units[0].layout.height + 8) * scale)
        let inkRows = (firstRow..<Int(viewport * scale)).count { row in
            (0..<width).contains { expected[(row * width + $0) * 4 + 3] >= 24 }
        }
        #expect(inkRows > (Int(viewport * scale) - firstRow) / 2)
        #expect(differentPixels(Array(strips.renderedPixels().prefix(shown)), expected) == 0)
    }

    @Test("A line whose ink is many screens tall draws in tiles of at most the tile height")
    func tilesOfVeryTallInkStayBounded() async throws {
        let marks = String(repeating: "\u{0301}", count: 2_000)
        let hosted = try await HostedSurface(
            text: "An introduction.\n\nA\(marks) rises far above its line.",
            drawsTextWithMetal: false,
            laysOutTextWithCore: true,
            viewportHeight: 320
        )
        let units = hosted.document.layout.allUnits()
        try #require(units.count == 2 && units[1].layout is CoreBlockLayout)
        let ink = try #require(units[1].layout.verticalInkExtent)
        try #require(ink.upperBound - ink.lowerBound > 8 * ReplyLayout.maximumTileHeight)
        let tiles = (hosted.surface.layer.sublayers ?? []).dropFirst().filter {
            !($0 is StripLayer) && !($0.delegate is UIView)
        }
        try #require(!tiles.isEmpty)
        #expect(tiles.allSatisfy { $0.bounds.height <= ReplyLayout.maximumTileHeight })
    }

    @Test("VoiceOver finds the text of a unit whose ink lies far above its box where the ink lies")
    func voiceOverFrameCoversInkFarAboveItsUnit() async throws {
        let marks = String(repeating: "\u{0301}", count: 160)
        let hosted = try await HostedSurface(
            text: "An introduction.\n\nA\(marks) rises far above its line.",
            drawsTextWithMetal: false,
            laysOutTextWithCore: true,
            viewportHeight: 320
        )
        let units = hosted.document.layout.allUnits()
        try #require(units.count == 2)
        let ink = try #require(units[1].layout.verticalInkExtent)
        let element = try #require(
            (hosted.surface.accessibilityElements ?? []).compactMap {
                $0 as? UIAccessibilityElement
            }
            .first { $0.accessibilityLabel?.hasSuffix("rises far above its line.") == true }
        )
        let frame = element.accessibilityFrameInContainerSpace
        #expect(frame.minY <= units[1].top + ink.lowerBound)
        #expect(frame.maxY >= units[1].top + units[1].layout.height)
    }

    @Test("Strips draw task boxes as tiles do, and draw a box again when a change checks it")
    func stripsDrawTaskBoxesLikeTiles() async throws {
        try await loadStripRenderer()
        let open = """
            - [ ] Water the plants
            - [x] Buy milk
            """
        let checked = open.replacingOccurrences(of: "[ ]", with: "[x]")
        let tiles = try await HostedSurface(text: open, drawsTextWithMetal: false)
        let strips = try await HostedSurface(text: open, drawsTextWithMetal: true)
        #expect(!strips.surface.stripFrames.isEmpty)
        #expect(strips.tileCount == 0)
        let openPixels = tiles.renderedPixels()
        #expect(differentPixels(strips.renderedPixels(), openPixels) == 0)
        let rendered = StripCache.shared.statistics.stripsRendered
        for hosted in [tiles, strips] {
            hosted.document.update(text: checked, isComplete: true)
            await hosted.document.layout.laidOut()
            hosted.surface.layoutIfNeeded()
        }
        await StripCache.shared.rendersFinished()
        strips.surface.layoutIfNeeded()
        CATransaction.flush()
        #expect(StripCache.shared.statistics.stripsRendered > rendered)
        #expect(strips.tileCount == 0)
        let checkedPixels = tiles.renderedPixels()
        #expect(differentPixels(checkedPixels, openPixels) > 50)
        #expect(differentPixels(strips.renderedPixels(), checkedPixels) == 0)
    }

    @Test(
        "Strips and tiles put text on the same pixels after the strip origin moved by part of one"
    )
    func stripsDrawLikeTilesAtAMovedOrigin() async throws {
        try await loadStripRenderer()
        let window = try makeWindow()
        window.overrideUserInterfaceStyle = .light
        let scale = window.traitCollection.displayScale
        var style = TextSize.standard.style
        style.blockSpacing += 1.5 / scale
        style.headingPadding[0].top += 1.5 / scale
        let paragraphs: [TestBlock] = (2...12).map {
            .paragraph([.text("Paragraph \($0). " + LayoutSamples.latin)])
        }
        let short = TestDocument([.paragraph([.text("An opening.")])] + paragraphs)
        let long = TestDocument([.heading(1, [.text("An opening.")])] + paragraphs)
        let reply = ReplyLayout(width: LayoutSample.width, style: style)
        var replacement = PatchChanges()
        replacement.isFullReplacement = true
        reply.apply(replacement, blocks: short.blocks, source: short.source, plainTextFrom: nil)
        await reply.laidOut()
        let scrollView = UIScrollView(frame: window.bounds)
        window.addSubview(scrollView)
        window.isHidden = false
        let surface = MarkdownSurfaceView(frame: scrollView.bounds)
        surface.stripWaitLimit = .infinity
        surface.drawsTextWithMetal = true
        surface.reply = reply
        scrollView.addSubview(surface)
        surface.frame.size.height = reply.height
        scrollView.contentSize = surface.frame.size
        scrollView.contentOffset.y = scrollView.bounds.height / 2
        surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        surface.layoutIfNeeded()
        var changes = PatchChanges()
        changes.changedBlocks[1] = 1
        reply.apply(changes, blocks: long.blocks, source: long.source, plainTextFrom: nil)
        await reply.laidOut()
        surface.frame.size.height = reply.height
        scrollView.contentSize = surface.frame.size
        surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        surface.layoutIfNeeded()
        try #require(surface.traitCollection.displayScale == scale)
        let origin = reply.stripOrigin * scale
        try #require(abs(origin - origin.rounded()) >= 0.25, "\(origin)")
        try #require(!surface.stripFrames.isEmpty)
        try #require(countTiles(of: surface) == 0)
        let strips = layerPixels(of: surface)
        surface.drawsTextWithMetal = false
        surface.layoutIfNeeded()
        CATransaction.flush()
        try #require(surface.stripFrames.isEmpty)
        let tiles = layerPixels(of: surface)
        let rowBytes = Int(surface.bounds.width * scale) * 4
        let visible = scrollView.convert(scrollView.bounds, to: surface)
        let rows = Int(visible.minY * scale) * rowBytes..<Int(visible.maxY * scale) * rowBytes
        let pixels = stride(from: rows.lowerBound, to: min(rows.upperBound, tiles.count), by: 4)
        let ink = pixels.count { tiles[$0 + 3] >= 24 }
        let different = pixels.count { start in
            (start..<start + 4).contains { abs(Int(strips[$0]) - Int(tiles[$0])) > 2 }
        }
        #expect(ink > 10_000)
        #expect(different == 0)
    }

    @Test(
        "A strip asked for again while it draws hands its waiter only the strip of the newest units"
    )
    func stripAskedForWhileDrawingHandsOverTheNewestUnits() async throws {
        try await loadStripRenderer()
        let cache = StripCache()
        let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        let reply = document.layout
        let key = StripKey(
            reply: ObjectIdentifier(reply),
            width: 100,
            scale: 2,
            style: .light,
            contrast: .normal,
            level: .base,
            index: 0
        )
        let first = StripSignature(
            units: [StripUnit(serial: 1, top: 0, heights: 0..<20)],
            height: 128
        )
        let second = StripSignature(
            units: [StripUnit(serial: 2, top: 0, heights: 0..<20)],
            height: 64
        )
        var heights: [CGFloat] = []
        for signature in [first, second] {
            requestShownStrip(
                key,
                of: reply,
                signature: signature,
                in: cache,
                drawing: { emptyStrip(width: 100, height: signature.height, scale: 2) }
            ) { image in
                heights.append(image?.frame.height ?? 0)
            }
        }
        await cache.rendersFinished()
        #expect(cache.statistics.stripsRendered == 2)
        #expect(heights == [64])
        #expect(cache.image(for: key, of: reply, signature: first) == nil)
        #expect(cache.image(for: key, of: reply, signature: second)?.frame.height == 64)
    }

    @Test("The strip cache drops the least recently used strip once its strips outgrow the budget")
    func stripCacheDropsTheLeastRecentlyUsedStrip() async throws {
        try await loadStripRenderer()
        let cache = StripCache()
        cache.fitBudget(toScreen: CGSize(width: 20, height: 0), scale: 1)
        let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        let reply = document.layout
        let signature = StripSignature(
            units: [StripUnit(serial: 1, top: 0, heights: 0..<20)],
            height: 128
        )
        func key(_ index: Int) -> StripKey {
            StripKey(
                reply: ObjectIdentifier(reply),
                width: 100,
                scale: 1,
                style: .light,
                contrast: .normal,
                level: .base,
                index: index
            )
        }
        func isCached(_ index: Int) -> Bool {
            cache.contains(key(index), of: reply, signature: signature)
        }
        var count = 0
        var dropped: [Int] = []
        while dropped.isEmpty, count < 32 {
            if count > 0 {
                #expect(isCached(0))
            }
            requestShownStrip(
                key(count),
                of: reply,
                signature: signature,
                in: cache,
                drawing: { emptyStrip(width: 100, height: 128, scale: 1) }
            )
            await cache.rendersFinished()
            count += 1
            dropped = (0..<count).filter { !isCached($0) }
        }
        #expect(count > 2)
        #expect(dropped == [1])
    }

    @Test(
        "A strip is purgeable while no layer shows it, and the cache draws it again once the system discards its pixels"
    )
    func hiddenStripIsPurgeable() async throws {
        try await loadStripRenderer()
        let cache = StripCache()
        let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        let reply = document.layout
        let key = StripKey(
            reply: ObjectIdentifier(reply),
            width: 100,
            scale: 2,
            style: .light,
            contrast: .normal,
            level: .base,
            index: 0
        )
        let signature = StripSignature(
            units: [StripUnit(serial: 1, top: 0, heights: 0..<20)],
            height: 128
        )
        func request() {
            requestShownStrip(
                key,
                of: reply,
                signature: signature,
                in: cache,
                drawing: { emptyStrip(width: 100, height: 128, scale: 2) }
            )
        }
        func state(of image: StripImage) -> IOSurfacePurgeabilityState {
            var state: IOSurfacePurgeabilityState = []
            image.surface.setPurgeable(.purgeableKeepCurrent, oldState: &state)
            return state
        }
        request()
        await cache.rendersFinished()
        #expect(cache.contains(key, of: reply, signature: signature))
        let image = try #require(cache.image(for: key, of: reply, signature: signature))
        #expect(state(of: image) == [])
        cache.noteShowing(image)
        cache.noteStoppedShowing(image)
        #expect(state(of: image) == [])
        cache.noteStoppedShowing(image)
        #expect([.purgeableVolatile, .purgeableEmpty].contains(state(of: image)))

        image.surface.setPurgeable(.purgeableEmpty, oldState: nil)
        #expect(!cache.contains(key, of: reply, signature: signature))
        #expect(cache.image(for: key, of: reply, signature: signature) == nil)
        request()
        await cache.rendersFinished()
        #expect(cache.statistics.stripsRendered == 2)
        #expect(cache.contains(key, of: reply, signature: signature))
    }

    @Test(
        "The strip cache starts a strip that a view waits for before the strips that only a host asked for"
    )
    func waitedForStripDrawsFirst() async throws {
        try await loadStripRenderer()
        let strips = HeldStrips()
        let cache = StripCache(drawStrip: { await strips.draw($0) })
        let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        let reply = document.layout
        let signature = StripSignature(
            units: [StripUnit(serial: 1, top: 0, heights: 0..<20)],
            height: 128
        )
        func request(_ index: Int, completion: ((StripImage?, StripSignature) -> Void)? = nil) {
            cache.request(
                StripKey(
                    reply: ObjectIdentifier(reply),
                    width: 100,
                    scale: 2,
                    style: .light,
                    contrast: .normal,
                    level: .base,
                    index: index
                ),
                of: reply,
                signature: signature,
                drawing: { emptyStrip(width: 100 + CGFloat(index), height: 128, scale: 2) },
                owner: completion == nil ? nil : ObjectIdentifier(document),
                completion: completion
            )
        }
        for index in 0..<6 {
            request(index)
        }
        var isShown = false
        request(6) { image, _ in
            isShown = image != nil
        }

        await strips.started(atLeast: 2)
        strips.finishFirstHeld()
        await strips.started(atLeast: 3)

        #expect(strips.startedWidths == [100, 101, 106])
        strips.finishAll()
        await cache.rendersFinished()
        #expect(isShown)
        #expect(cache.statistics.stripsRendered == 7)
    }

    @Test("The strips of a pass resolve a color once, and the next pass resolves it again")
    func stripsOfAPassResolveAColorOnce() throws {
        var resolutions = 0
        var theme = UIColor.black
        var style = TextSize.standard.style
        style.body.color = UIColor { _ in
            MainActor.assumeIsolated {
                resolutions += 1
                return theme
            }
        }
        let sample = LayoutSample(name: "paragraph", document: .paragraph(LayoutSamples.latin))
        let layout = try #require(sample.layouts(style: style).first)
        layout.prepareGlyphRuns()
        resolutions = 0
        for (pass, color) in [UIColor.black, .white].enumerated() {
            theme = color
            var colors = ResolvedColors(traits: UITraitCollection(userInterfaceStyle: .light))
            for _ in 0..<3 {
                let strip = StripDrawing(
                    units: [
                        .init(
                            lines: RangeSet(0..<1),
                            of: layout,
                            top: 0,
                            stripHeight: 128,
                            scale: 1
                        )
                    ],
                    width: LayoutSample.width,
                    height: 128,
                    scale: 1,
                    colors: &colors
                )
                var white: CGFloat = 0.5
                strip.content().runs.first?.color.getWhite(&white, alpha: nil)
                #expect(white == CGFloat(pass))
            }
            #expect(resolutions == pass + 1)
        }
    }

    @Test("Dynamic colors whose providers belong to the main actor draw in strips")
    func mainActorColorsDrawInStrips() async throws {
        try await loadStripRenderer()
        func mainActorColor() -> UIColor {
            UIColor { traits in
                MainActor.assertIsolated()
                return traits.userInterfaceStyle == .dark ? .white : .black
            }
        }
        var style = TextSize.standard.style
        style.body.color = mainActorColor()
        style.codeSpan.color = mainActorColor()
        style.codeSpan.background = mainActorColor()
        style.link.color = mainActorColor()
        style.link.isUnderlined = true
        style.inlineMath.color = mainActorColor()
        style.lists.updateEach { list in
            list.taskBox.borderColor = mainActorColor()
            list.taskBox.fillColor = mainActorColor()
            list.taskBox.checkColor = mainActorColor()
        }
        style.quoteRuleColor = mainActorColor()
        style.quoteTextColor = mainActorColor()
        style.thematicBreakColor = mainActorColor()
        style.table.headerColor = mainActorColor()
        style.table.headerBackground = mainActorColor()
        style.table.card.borderColor = mainActorColor()
        let hosted = try await HostedSurface(
            text: """
                A `span`, ~~struck~~ text, a [link](https://example.com) and \\(\\frac{1}{2}\\).

                - [ ] Open
                - [x] Done

                > Quoted

                ---

                | One | Two |
                | --- | --- |
                | `a` | b |
                """,
            drawsTextWithMetal: true,
            style: style,
            laysOutTextWithCore: true,
            mathDelimiters: .all
        )
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.tileCount == 0)
    }

    @Test("A strip draws the lines that it was asked for after a later change replaces them")
    func waitingStripDrawsTheLinesItWasAskedFor() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(
            text: "One",
            drawsTextWithMetal: true,
            isComplete: false,
            laysOutTextWithCore: true
        )
        let layout = hosted.document.layout
        let cache = StripCache.shared
        let drawStrip = cache.drawStrip
        let strips = HeldStrips()
        var drawnGlyphs: [Int] = []
        cache.drawStrip = { drawing in
            let image = await strips.draw(drawing)
            drawnGlyphs.append(image?.content.runs.reduce(0) { $0 + $1.glyphs.count } ?? 0)
            return image
        }
        defer {
            cache.drawStrip = drawStrip
        }
        for text in ["One two", "One two three"] {
            hosted.document.update(text: text, isComplete: false)
            await layout.laidOut()
            hosted.surface.layoutIfNeeded()
            await strips.started(atLeast: 1)
        }
        strips.finishAll()
        await cache.rendersFinished()
        #expect(drawnGlyphs == [7, 13])
    }

    @Test("Strips that draw at the same time get different serials")
    func stripsDrawnTogetherHaveDifferentSerials() async throws {
        try await loadStripRenderer()
        let cache = StripCache()
        let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        let reply = document.layout
        let signature = StripSignature(
            units: [StripUnit(serial: 1, top: 0, heights: 0..<20)],
            height: 128
        )
        let keys = (0..<4).map { index in
            StripKey(
                reply: ObjectIdentifier(reply),
                width: 100,
                scale: 2,
                style: .light,
                contrast: .normal,
                level: .base,
                index: index
            )
        }
        for key in keys {
            requestShownStrip(
                key,
                of: reply,
                signature: signature,
                in: cache,
                drawing: { emptyStrip(width: 100, height: 128, scale: 2) }
            )
        }
        await cache.rendersFinished()
        let serials = try keys.map { key in
            try #require(cache.image(for: key, of: reply, signature: signature)).serial
        }
        #expect(Set(serials).count == keys.count)
    }

    @Test(
        "A reply that replaces a complete one shows the old reply whole until its strips are ready"
    )
    func replacedReplyShowsOldReplyUntilItsStripsAreReady() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(
            text: "# Plan\n\nFirst step",
            drawsTextWithMetal: true
        )
        let frames = hosted.surface.stripFrames
        let height = hosted.document.layout.height
        #expect(!frames.isEmpty)
        hosted.document.update(text: "Another reply\n\nWith a second paragraph", isComplete: true)
        hosted.surface.layoutIfNeeded()
        #expect(hosted.surface.stripFrames == frames)
        #expect(hosted.document.layout.shownHeight == height)
        #expect(hosted.surface.countStaleVisibleStrips() == 0)
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.surface.stripFrames != frames)
        #expect(hosted.document.layout.shownHeight == hosted.document.layout.height)
        #expect(hosted.surface.countStaleVisibleStrips() == 0)
    }

    @Test(
        "A surface whose visible strips outgrow the cache's budget still replaces its tiles with them"
    )
    func visibleStripsOverTheBudgetReplaceTheTiles() async throws {
        try await loadStripRenderer()
        let width = LayoutSample.width
        StripCache.shared.fitBudget(toScreen: CGSize(width: width, height: 2_000), scale: 3)
        let window = try makeWindow()
        window.isHidden = false
        let document = ReplyDocument(width: width, style: TextSize.standard.style)
        let text = Array(repeating: LayoutSamples.latin, count: 60).joined(separator: "\n\n")
        document.update(text: text, isComplete: true)
        await document.layout.laidOut()
        let stripCount = Int((document.layout.height / StripCache.stripHeight).rounded(.up))
        try #require(stripCount > 40)
        let surface = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: width, height: document.layout.height)
        )
        surface.drawsTextWithMetal = true
        surface.traitOverrides.displayScale = 3
        window.addSubview(surface)
        surface.reply = document.layout
        surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished(atMost: 2 * stripCount)
        surface.layoutIfNeeded()
        #expect(surface.stripFrames.count == stripCount)
        #expect(countTiles(of: surface) == 0)
    }

    @Test("Strips of a surface outside a scroll view end at the bottom of the surface")
    func stripsOutsideAScrollViewEndAtTheSurface() async throws {
        try await loadStripRenderer()
        let window = try makeWindow()
        window.isHidden = false
        let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        let text = Array(repeating: LayoutSamples.latin, count: 6).joined(separator: "\n\n")
        document.update(text: text, isComplete: true)
        await document.layout.laidOut()
        let surface = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 40)
        )
        surface.drawsTextWithMetal = true
        window.addSubview(surface)
        surface.reply = document.layout
        surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        surface.layoutIfNeeded()
        let strips = surface.stripFrames
        #expect(!strips.isEmpty)
        #expect(strips.values.allSatisfy { $0.maxY <= 40 })
    }

    @Test("Ready strips that wait hidden for the rest of the visible area stay out of a snapshot")
    func hiddenStripsStayOutOfASnapshot() async throws {
        try await loadStripRenderer()
        StripCache.shared.keepsHiddenStrips = true
        defer { StripCache.shared.keepsHiddenStrips = false }
        let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
        let tiles = try await HostedSurface(text: text, drawsTextWithMetal: false)
        let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
        let offset = hosted.scrollView.bounds.height
        try #require(!hosted.surface.stripFrames.isEmpty)
        try #require(hosted.surface.bounds.height > 3 * offset)
        hosted.surface.drawsTextWithMetal = false
        hosted.surface.drawsTextWithMetal = true
        hosted.scrollView.contentOffset.y = offset
        hosted.surface.layoutIfNeeded()
        tiles.scrollView.contentOffset.y = offset
        tiles.surface.layoutIfNeeded()
        CATransaction.flush()
        let hiddenStrips = (hosted.surface.layer.sublayers ?? []).count {
            $0 is StripLayer && $0.isHidden
        }
        #expect(hiddenStrips > 0)
        #expect(hosted.surface.stripFrames.isEmpty)
        let scale = hosted.surface.traitCollection.displayScale
        let rowBytes = Int(hosted.surface.bounds.width * scale) * 4
        let visibleBytes = Int(offset * scale) * rowBytes..<Int(2 * offset * scale) * rowBytes
        let expected = tiles.renderedPixels()[visibleBytes]
        let rendered = hosted.renderedPixels()[visibleBytes]
        let ink = stride(from: visibleBytes.lowerBound, to: visibleBytes.upperBound, by: 4).count {
            expected[$0 + 3] >= 24
        }
        #expect(ink > 10_000)
        #expect(rendered == expected)
    }

    @Test(
        "A change shows the earlier layout at its height until the strips of the new one are ready"
    )
    func changeShowsEarlierLayoutUntilItsStripsAreReady() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(
            text: "A first paragraph.\n\na",
            drawsTextWithMetal: true,
            isComplete: false
        )
        let layout = hosted.document.layout
        let frames = hosted.surface.stripFrames
        let height = layout.height
        try #require(!frames.isEmpty)
        try #require(hosted.tileCount == 0)
        var reportedHeights: [CGFloat] = []
        layout.onHeightChange = { reportedHeights.append($0) }
        await withHeldStrips {
            hosted.document.update(
                text: "A first paragraph.\n\na \u{2066}isolate\u{2069} b\n\nA third.",
                isComplete: false
            )
            await layout.laidOut()
            hosted.surface.layoutIfNeeded()
            #expect(layout.height > height)
            #expect(layout.shownHeight == height)
            #expect(reportedHeights.isEmpty)
            #expect(hosted.surface.stripFrames == frames)
            #expect(hosted.tileCount == 0)
            #expect(hosted.surface.countStaleVisibleStrips() == 0)
        }
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(layout.shownHeight == layout.height)
        #expect(reportedHeights == [height])
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.tileCount >= 1)
        #expect(hosted.surface.countStaleVisibleStrips() == 0)
    }

    @Test("A style change shows the earlier style until the strips of the new style are ready")
    func styleChangeShowsEarlierStyleUntilItsStripsAreReady() async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        let hosted = try await HostedSurface(
            text: "A first paragraph.\n\nA `code span`\u{200B} in a second one.",
            drawsTextWithMetal: true,
            style: style
        )
        let frames = hosted.surface.stripFrames
        let tiles = hosted.tileCount
        try #require(!frames.isEmpty)
        try #require(tiles >= 1)
        style.codeSpan.background = nil
        await withHeldStrips {
            hosted.document.layout.setStyle(style)
            await hosted.document.layout.laidOut()
            hosted.surface.layoutIfNeeded()
            #expect(hosted.surface.stripFrames == frames)
            #expect(hosted.tileCount == tiles)
        }
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.tileCount == 0)
    }

    @Test("A paragraph that strips take over from tiles keeps its tiles until its strip is ready")
    func paragraphLeavingTilesKeepsThemUntilItsStripIsReady() async throws {
        try await loadStripRenderer()
        let label = "\u{2066}x\u{2069}"
        let text = "Intro.\n\nRead [this][\(label)].\n\n"
        let hosted = try await HostedSurface(
            text: text,
            drawsTextWithMetal: true,
            isComplete: false
        )
        let frames = hosted.surface.stripFrames
        let tiles = hosted.tileCount
        try #require(!frames.isEmpty)
        try #require(tiles >= 1)
        await withHeldStrips {
            hosted.document.update(
                text: text + "[\(label)]: https://example.com\n",
                isComplete: true
            )
            await hosted.document.layout.laidOut()
            hosted.surface.layoutIfNeeded()
            #expect(hosted.surface.stripFrames == frames)
            #expect(hosted.tileCount == tiles)
        }
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.tileCount == 0)
    }

    @Test("A link tap while a view waits for strips finds only a link that the shown strips draw")
    func linkTapDuringAWaitFindsOnlyAShownLink() async throws {
        try await loadStripRenderer()
        let text = "A [link](https://one.example) in a paragraph.\n\nA second paragraph."
        let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
        let layout = hosted.document.layout
        let unit = try #require(
            layout.units(in: CGRect(x: 0, y: 0, width: LayoutSample.width, height: layout.height))
                .first { !$0.layout.links.isEmpty }
        )
        let frame = try #require(unit.layout.links.first?.frames.first)
        let point = CGPoint(x: frame.midX, y: unit.top + frame.midY)
        let frames = hosted.surface.stripFrames
        try #require(!frames.isEmpty)
        try #require(hosted.surface.link(at: point)?.destination == "https://one.example")
        var now: CFTimeInterval = 0
        hosted.surface.currentTime = { now }
        hosted.surface.stripWaitLimit = 1_000
        try await withHeldStrips {
            hosted.document.update(
                text: text.replacingOccurrences(of: "one.example", with: "two.example"),
                isComplete: true
            )
            await layout.laidOut()
            hosted.surface.layoutIfNeeded()
            try #require(hosted.surface.stripFrames == frames)
            #expect(layout.link(at: point)?.destination == "https://two.example")
            #expect(hosted.surface.link(at: point) == nil)
            now = 1_000
            hosted.scrollView.contentOffset.y = 1
            #expect(hosted.surface.stripFrames == frames)
            #expect(hosted.surface.link(at: point) == nil)
            hosted.surface.layoutIfNeeded()
            #expect(hosted.surface.link(at: point)?.destination == "https://two.example")
        }
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(hosted.surface.link(at: point)?.destination == "https://two.example")
    }

    @Test("A link tap while tiles wait for the strips of a change finds no link of the change")
    func linkTapDuringATileWaitFindsNoNewLink() async throws {
        try await loadStripRenderer()
        let text = "A [link](https://one.example) in a paragraph.\n\nA second paragraph."
        let hosted = try await HostedSurface(
            text: text,
            drawsTextWithMetal: true,
            waitsForStrips: false
        )
        let layout = hosted.document.layout
        let unit = try #require(
            layout.units(in: CGRect(x: 0, y: 0, width: LayoutSample.width, height: layout.height))
                .first { !$0.layout.links.isEmpty }
        )
        let frame = try #require(unit.layout.links.first?.frames.first)
        let point = CGPoint(x: frame.midX, y: unit.top + frame.midY)
        try #require(hosted.surface.stripFrames.isEmpty)
        hosted.document.update(
            text: text.replacingOccurrences(of: "one.example", with: "two.example"),
            isComplete: true
        )
        hosted.surface.layoutIfNeeded()
        try #require(layout.link(at: point)?.destination == "https://two.example")
        #expect(hosted.surface.link(at: point) == nil)
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(hosted.surface.link(at: point)?.destination == "https://two.example")
    }

    @Test(
        "A view that shows only a code card that keeps its tiles shows another such card without a wait"
    )
    func newCodeCardShowsWithoutAWait() async throws {
        try await loadStripRenderer()
        func card(firstLineLength: Int) -> String {
            let first = "let value = \"" + String(repeating: "a", count: firstLineLength) + "\""
            let isolate = "let c = \"\u{2066}d\u{2069}\""
            let lines = [first, isolate] + Array(repeating: "let b = 1", count: 8)
            return "```swift\n" + lines.joined(separator: "\n") + "\n```"
        }
        let hosted = try await HostedSurface(
            text: card(firstLineLength: 8),
            drawsTextWithMetal: true
        )
        var now: CFTimeInterval = 0
        hosted.surface.currentTime = { now }
        hosted.surface.stripWaitLimit = 1
        let layout = hosted.document.layout
        let limitEnds = StripCache.shared.statistics.stripWaitsEndedByLimit
        let longLine = ReplyLayout.largestSynchronousUnit
        hosted.document.update(text: card(firstLineLength: longLine), isComplete: true)
        hosted.surface.layoutIfNeeded()
        try #require(layout.needsLayout(in: 0..<hosted.scrollView.bounds.height))
        now = 2
        hosted.surface.setNeedsLayout()
        hosted.surface.layoutIfNeeded()

        #expect(StripCache.shared.statistics.stripWaitsEndedByLimit == limitEnds)
    }

    @Test("A view of only tiled code cards finds no link of a new layout before a pass shows it")
    func linkOfANewLayoutNeedsAPassAfterCodeCards() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(
            text: "```swift\nlet a = \"\u{2066}b\u{2069}\"\n```",
            drawsTextWithMetal: true
        )
        let layout = hosted.document.layout
        try #require(hosted.surface.stripFrames.isEmpty)
        hosted.document.update(
            text: "[Open the site](https://example.com) and read on.",
            isComplete: true
        )
        layout.ensureLayout(in: 0..<hosted.scrollView.bounds.height)
        let unit = try #require(layout.allUnits().first)
        let rect = try #require(unit.layout.selectionRects(in: 0..<4).first).rect
        let point = CGPoint(x: rect.midX, y: unit.top + rect.midY)
        try #require(layout.link(at: point) != nil)

        #expect(hosted.surface.link(at: point) == nil)
        hosted.surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(hosted.surface.link(at: point)?.destination == "https://example.com")
    }

    @Test("A reply cleared and filled again before the next layout pass reports no earlier height")
    func clearedAndRefilledReplyReportsNoEarlierHeight() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(
            text: "A first paragraph.\n\nA second paragraph.",
            drawsTextWithMetal: true,
            waitsForStrips: false
        )
        let layout = hosted.document.layout
        let shown = layout.shownHeight
        try #require(shown > 0)
        try #require(hosted.surface.stripFrames.isEmpty)
        hosted.document.update(text: "", isComplete: true)
        try #require(layout.shownHeight == 0)
        hosted.document.update(text: "Another reply.", isComplete: true)

        #expect(layout.shownHeight != shown)
    }

    @Test("A wait for strips ends at its limit, and tiles draw the text until the strips are ready")
    func stripWaitEndsAtItsLimit() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(
            text: "A first paragraph.\n\na",
            drawsTextWithMetal: true,
            isComplete: false
        )
        var now: CFTimeInterval = 0
        hosted.surface.currentTime = { now }
        hosted.surface.stripWaitLimit = 1_000
        let frames = hosted.surface.stripFrames
        let limitEnds = StripCache.shared.statistics.stripWaitsEndedByLimit
        try #require(!frames.isEmpty)
        try #require(hosted.tileCount == 0)
        await withHeldStrips {
            hosted.document.update(text: "A first paragraph.\n\nand more", isComplete: false)
            await hosted.document.layout.laidOut()
            hosted.surface.layoutIfNeeded()
            #expect(hosted.surface.stripFrames == frames)
            #expect(hosted.tileCount == 0)
            now = 1_000
            hosted.surface.setNeedsLayout()
            hosted.surface.layoutIfNeeded()
            #expect(StripCache.shared.statistics.stripWaitsEndedByLimit == limitEnds + 1)
            #expect(hosted.surface.stripFrames.isEmpty)
            #expect(hosted.tileCount >= 1)
        }
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.tileCount == 0)
    }

    @Test(
        "A narrower view shows its earlier strips cut off at its bounds until its own are ready"
    )
    func narrowerViewKeepsEarlierStripsUntilItsOwnAreReady() async throws {
        try await loadStripRenderer()
        let paragraphs = (1...12).map { "Paragraph \($0). " + LayoutSamples.latin }
        let hosted = try await HostedSurface(
            text: paragraphs.joined(separator: "\n\n"),
            drawsTextWithMetal: true
        )
        var now: CFTimeInterval = 0
        hosted.surface.currentTime = { now }
        hosted.surface.stripWaitLimit = 1_000
        let layout = hosted.document.layout
        let frames = hosted.surface.stripFrames
        let height = layout.height
        try #require(!frames.isEmpty)
        try #require(hosted.tileCount == 0)
        await withHeldStrips {
            hosted.surface.frame.size.width -= 40
            hosted.surface.layoutIfNeeded()
            now = 2_000
            hosted.surface.setNeedsLayout()
            hosted.surface.layoutIfNeeded()
            #expect(hosted.surface.stripFrames == frames)
            #expect(hosted.tileCount == 0)
            #expect(hosted.surface.clipsToBounds)
            #expect(layout.shownHeight == height)
            await layout.laidOut()
            hosted.surface.layoutIfNeeded()
            #expect(hosted.surface.stripFrames == frames)
            #expect(hosted.tileCount == 0)
        }
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(layout.shownHeight == layout.height)
        #expect(layout.height > height)
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.surface.stripFrames != frames)
        #expect(hosted.tileCount == 0)
        #expect(!hosted.surface.clipsToBounds)
        #expect(hosted.surface.countStaleVisibleStrips() == 0)
    }

    @Test(
        "A narrower view in a scroll view that gets shorter waits for all the strips on screen"
    )
    func narrowerViewInAShorterScrollViewWaitsForTheStripsOnScreen() async throws {
        try await loadStripRenderer()
        let paragraphs = (1...12).map { "Paragraph \($0). " + LayoutSamples.latin }
        let hosted = try await HostedSurface(
            text: paragraphs.joined(separator: "\n\n"),
            drawsTextWithMetal: true
        )
        let frames = hosted.surface.stripFrames
        let height = hosted.scrollView.frame.height
        try #require(!frames.isEmpty)
        await withHeldStrips {
            let animation = CABasicAnimation(keyPath: "bounds.size")
            animation.duration = 60
            hosted.scrollView.layer.add(animation, forKey: "resize")
            hosted.scrollView.frame.size.height = height / 4
            hosted.surface.frame.size.width -= 40
            hosted.surface.layoutIfNeeded()
            await hosted.document.layout.laidOut()
            hosted.surface.layoutIfNeeded()
            #expect(hosted.surface.stripFrames == frames)
            #expect(hosted.tileCount == 0)
        }
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(hosted.surface.stripFrames != frames)
        #expect(hosted.surface.stripFrames.values.map(\.maxY).max() ?? 0 >= height)
        #expect(hosted.tileCount == 0)
    }

    @Test("A view that turns Metal on while its text outruns the layout jobs draws strips")
    func viewDrawsStripsWhileItsTextWaitsForLayout() async throws {
        try await loadStripRenderer()
        let jobs = HeldJobs()
        jobs.isHolding = false
        let hosted = try await HostedSurface(
            text: LayoutSamples.latin,
            drawsTextWithMetal: false,
            isComplete: false,
            jobs: jobs
        )
        let layout = hosted.document.layout
        layout.synchronousBudget = .zero
        jobs.isHolding = true
        hosted.document.update(text: LayoutSamples.latin + " More", isComplete: false)
        try #require(jobs.isHoldingAJob)
        hosted.surface.drawsTextWithMetal = true
        hosted.surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(jobs.isHoldingAJob)
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.tileCount == 0)
        jobs.isHolding = false
        while jobs.isHoldingAJob {
            jobs.startNext()
        }
        await layout.laidOut()
    }

    @Test(
        "A narrower view whose text streams during the layout job shows its width",
        arguments: ["a b", "a\n\nA new paragraph"]
    )
    func narrowerViewShowsItsWidthWhileItsTextStreams(end: String) async throws {
        try await loadStripRenderer()
        let jobs = HeldJobs()
        jobs.isHolding = false
        let text = "A first paragraph.\n\n" + String(repeating: LayoutSamples.latin + " ", count: 3)
        let hosted = try await HostedSurface(
            text: text + "\n\na",
            drawsTextWithMetal: true,
            isComplete: false,
            jobs: jobs
        )
        var now: CFTimeInterval = 0
        hosted.surface.currentTime = { now }
        hosted.surface.stripWaitLimit = 1_000
        let layout = hosted.document.layout
        let frames = hosted.surface.stripFrames
        let height = layout.height
        let limitEnds = StripCache.shared.statistics.stripWaitsEndedByLimit
        try #require(!frames.isEmpty)
        jobs.isHolding = true
        hosted.surface.frame.size.width -= 40
        hosted.surface.layoutIfNeeded()
        await jobs.held()
        while jobs.isHoldingAJob {
            jobs.startNext()
        }
        try await withHeldStrips {
            hosted.document.update(text: text + "\n\n" + end, isComplete: false)
            let observer = UIView()
            await withCheckedContinuation { continuation in
                var isWaiting = true
                layout.addChangeObserver(observer) { _ in
                    if isWaiting {
                        isWaiting = false
                        continuation.resume()
                    }
                }
            }
            layout.removeChangeObserver(observer)
            try #require(jobs.isHoldingAJob)
            try #require(layout.shownHeight == height)
            now = 2_000
            hosted.surface.setNeedsLayout()
            hosted.surface.layoutIfNeeded()
            #expect(StripCache.shared.statistics.stripWaitsEndedByLimit == limitEnds + 1)
            #expect(layout.shownHeight == layout.height)
            #expect(layout.height > height)
            #expect(hosted.surface.stripFrames != frames)
            #expect(!hosted.surface.clipsToBounds)
        }
        jobs.isHolding = false
        while jobs.isHoldingAJob {
            jobs.startNext()
        }
        await layout.laidOut()
    }

    @Test("A scroll past the earlier strips of a narrower view draws the text it shows in tiles")
    func scrollPastEarlierStripsOfANarrowerViewDrawsTiles() async throws {
        try await loadStripRenderer()
        let paragraphs = (1...24).map { "Paragraph \($0). " + LayoutSamples.latin }
        let hosted = try await HostedSurface(
            text: paragraphs.joined(separator: "\n\n"),
            drawsTextWithMetal: true,
            viewportHeight: 300
        )
        let frames = hosted.surface.stripFrames
        let scrollEnds = StripCache.shared.statistics.stripWaitsEndedByScroll
        try #require(!frames.isEmpty)
        try #require(hosted.tileCount == 0)
        hosted.surface.frame.size.width -= 40
        hosted.surface.layoutIfNeeded()
        try #require(hosted.surface.stripFrames == frames)
        let offset: CGFloat = 900
        try #require(hosted.document.layout.height > offset + 300)
        hosted.scrollView.contentOffset.y = offset
        hosted.surface.layoutIfNeeded()
        #expect(StripCache.shared.statistics.stripWaitsEndedByScroll == scrollEnds + 1)
        #expect(hosted.tileCount >= 1)
        #expect(!hosted.surface.clipsToBounds)
        let scale = hosted.surface.traitCollection.displayScale
        let rowBytes = Int(hosted.surface.bounds.width * scale) * 4
        let pixels = hosted.renderedPixels()
        let visible = Int(offset * scale) * rowBytes..<Int((offset + 300) * scale) * rowBytes
        let ink = stride(from: visible.lowerBound, to: visible.upperBound, by: 4).count {
            pixels[$0 + 3] >= 24
        }
        #expect(ink > 10_000)
    }

    @Test("A change after a wait for strips ended and before the next layout pass starts no wait")
    func changeBeforeTheLayoutPassAfterAWaitStartsNoWait() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(
            text: "A first paragraph.\n\na",
            drawsTextWithMetal: true,
            isComplete: false
        )
        let layout = hosted.document.layout
        var now: CFTimeInterval = 0
        hosted.surface.currentTime = { now }
        hosted.surface.stripWaitLimit = 1_000
        let frames = hosted.surface.stripFrames
        let height = layout.height
        try #require(!frames.isEmpty)
        try await withHeldStrips {
            hosted.document.update(
                text: "A first paragraph.\n\nand a second one\n\nwith a third.",
                isComplete: false
            )
            await layout.laidOut()
            hosted.surface.layoutIfNeeded()
            try #require(hosted.surface.stripFrames == frames)
            try #require(layout.height > height)
            try #require(layout.shownHeight == height)
            now = 1_000
            hosted.scrollView.contentOffset.y = 1
            try #require(layout.shownHeight == layout.height)
            hosted.surface.traitOverrides.userInterfaceStyle = .dark
            hosted.surface.updateTraitsIfNeeded()
            #expect(layout.shownHeight == layout.height)
            #expect(hosted.surface.intrinsicContentSize.height >= layout.height)
            hosted.surface.layoutIfNeeded()
            #expect(hosted.surface.stripFrames != frames)
            #expect(hosted.tileCount >= 1)
        }
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(hosted.tileCount == 0)
    }

    @Test("Strips below a change above the visible area move with their text without drawing again")
    func stripsBelowAChangeMoveWithTheirText() async throws {
        try await loadStripRenderer()
        var now = CACurrentMediaTime()
        let hosted = try await ScrolledReply(clock: { now }, followsAnchor: true)
        let surface = hosted.surface
        let reply = hosted.reply
        let frames = surface.stripFrames
        let rendered = StripCache.shared.statistics.stripsRendered
        let fallbacks = StripCache.shared.statistics.tileFallbacks
        try #require(frames.count > 4)
        now += 0.01
        await hosted.lengthenOpening()
        let scale = surface.traitCollection.displayScale
        let shift = (reply.stripOrigin * scale).rounded() / scale
        #expect(shift > 0)
        #expect(StripCache.shared.statistics.tileFallbacks == fallbacks)
        #expect(countTiles(of: surface) == 0)
        let moved = surface.stripFrames
        let kept = Set(frames.keys).intersection(moved.keys)
        #expect(kept.count >= frames.count - 1)
        for index in kept {
            #expect(moved[index] == frames[index]?.offsetBy(dx: 0, dy: shift))
        }
        #expect(StripCache.shared.statistics.stripsRendered - rendered <= frames.count - kept.count)
    }

    @Test("A change above the visible area draws no scroll lead in a host that keeps its offset")
    func aChangeAboveDrawsNoLeadWhereTheHostKeepsItsOffset() async throws {
        try await loadStripRenderer()
        var now = CACurrentMediaTime()
        let hosted = try await ScrolledReply(clock: { now }, followsAnchor: false)
        let rendered = StripCache.shared.statistics.stripsRendered
        now += 0.01
        await hosted.lengthenOpening()
        hosted.surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        let shift = hosted.reply.stripOrigin
        try #require(shift > 0)
        try #require(hosted.scrollView.contentOffset.y == hosted.offset)
        let stripsBroughtIntoRange = Int((shift / StripCache.stripHeight).rounded(.up)) + 1
        #expect(StripCache.shared.statistics.stripsRendered - rendered <= stripsBroughtIntoRange)
    }

    @Test("Changes above the visible area keep no scroll lead after the scroll stops")
    func changesAboveKeepNoLeadAfterTheScrollStops() async throws {
        try await loadStripRenderer()
        var now = CACurrentMediaTime()
        let hosted = try await ScrolledReply(clock: { now }, followsAnchor: false)
        let surface = hosted.surface
        let scrollView = hosted.scrollView
        let trailing = StripCache.trailingDistance
        now += 0.02
        scrollView.contentOffset.y += 100
        surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        surface.layoutIfNeeded()
        try #require(
            surface.stripFrames.values.contains { $0.minY >= scrollView.bounds.maxY + trailing }
        )
        for step in 0..<6 {
            now += 0.05
            if step.isMultiple(of: 2) {
                await hosted.lengthenOpening()
            } else {
                await hosted.shortenOpening()
            }
            surface.layoutIfNeeded()
        }

        #expect(
            surface.stripFrames.values.allSatisfy { $0.minY < scrollView.bounds.maxY + trailing }
        )
    }

    @Test("A dark mode switch keeps code cards in light colors until the dark strips are ready")
    func darkModeSwitchKeepsCardColorsUntilItsStripsAreReady() async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.codeBlockBackground?.color = UIColor {
            $0.userInterfaceStyle == .dark ? .black : .white
        }
        let hosted = try await HostedSurface(
            text: "A paragraph.\n\n```swift\nlet x = 1\n```\n\nAnother paragraph.",
            drawsTextWithMetal: true,
            style: style
        )
        let card = try #require(cards(of: hosted.surface).first)
        let frames = hosted.surface.stripFrames
        let inside = CGPoint(x: card.frame.maxX - 32, y: card.frame.maxY - 12)
        try #require(hosted.surface.traitCollection.userInterfaceStyle == .light)
        try #require(!frames.isEmpty)
        try #require(card.layer.backgroundColor == nil)
        try #require(hosted.pixel(at: inside) == [255, 255, 255, 255])
        hosted.surface.traitOverrides.userInterfaceStyle = .dark
        hosted.surface.layoutIfNeeded()
        card.updateTraitsIfNeeded()
        #expect(hosted.surface.traitCollection.userInterfaceStyle == .dark)
        #expect(card.traitCollection.userInterfaceStyle == .light)
        #expect(hosted.pixel(at: inside) == [255, 255, 255, 255])
        #expect(hosted.surface.stripFrames == frames)
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        card.updateTraitsIfNeeded()
        #expect(card.traitCollection.userInterfaceStyle == .dark)
        #expect(card.layer.backgroundColor == nil)
        #expect(hosted.pixel(at: inside) == [0, 0, 0, 255])
        #expect(!hosted.surface.stripFrames.isEmpty)
    }

    @Test("A dark mode switch in the background shows dark colors before the dark strips are ready")
    func darkModeSwitchInTheBackgroundShowsDarkColorsAtOnce() async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.codeBlockBackground?.color = UIColor {
            $0.userInterfaceStyle == .dark ? .black : .white
        }
        let hosted = try await HostedSurface(
            text: "A paragraph.\n\n```swift\nlet x = 1\n```\n\nAnother paragraph.",
            drawsTextWithMetal: true,
            style: style
        )
        hosted.surface.stripWaitLimit = .infinity
        let card = try #require(cards(of: hosted.surface).first)
        let inside = CGPoint(x: card.frame.maxX - 32, y: card.frame.maxY - 12)
        try #require(!hosted.surface.stripFrames.isEmpty)
        try #require(hosted.pixel(at: inside) == [255, 255, 255, 255])
        await withHeldStrips {
            hosted.surface.isInBackground = { _ in true }
            hosted.surface.traitOverrides.userInterfaceStyle = .dark
            hosted.surface.layoutIfNeeded()
            card.updateTraitsIfNeeded()
            #expect(hosted.surface.stripFrames.isEmpty)
            #expect(hosted.tileCount >= 1)
            #expect(card.traitCollection.userInterfaceStyle == .dark)
            #expect(hosted.pixel(at: inside) == [0, 0, 0, 255])
        }
    }

    @Test(
        "A strip at a scale or size that no texture holds fails instead of trapping",
        arguments: [
            (100, 128, CGFloat.infinity),
            (100, CGFloat.greatestFiniteMagnitude, 1),
            (-CGFloat.infinity, 128, 3),
        ] as [(CGFloat, CGFloat, CGFloat)]
    )
    func stripThatNoTextureHoldsFails(width: CGFloat, height: CGFloat, scale: CGFloat) async throws
    {
        try await loadStripRenderer()
        let image = await StripRenderer.shared?.render(
            emptyStrip(width: width, height: height, scale: scale)
        )
        #expect(image == nil)
    }

    @Test("A strip with a glyph too large for the atlas fails instead of leaving the glyph out")
    func stripWithAGlyphTooLargeForTheAtlasFails() async throws {
        try await loadStripRenderer()
        let font = UIFont.systemFont(ofSize: 1_000)
        var character: UniChar = 87
        var glyph: CGGlyph = 0
        #expect(CTFontGetGlyphsForCharacters(font as CTFont, &character, &glyph, 1))
        let run = GlyphRun(
            font: font,
            glyphs: [glyph],
            positions: [CGPoint(x: 0, y: 100)],
            color: .black
        )
        let content = StripContent(
            runs: [run],
            rectangles: [],
            width: 600,
            height: 128,
            scale: 3,
            traits: UITraitCollection(userInterfaceStyle: .light)
        )
        let image = await StripRenderer.shared?.render(content)
        #expect(image == nil)
    }

    @Test("A unit with a glyph whose bitmap is wider than 1,024 pixels draws in strips at 3x")
    func glyphWiderThan1024PixelsDrawsInStrips() async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.headings[0].font = try #require(UIFont(name: "STIXTwoMath-Regular", size: 220))
        let strips = try await HostedSurface(
            text: "# \u{2A0C}\n\nA paragraph after the heading.",
            drawsTextWithMetal: true,
            style: style,
            scale: 3,
            preparesGlyphRuns: true
        )
        let heading = try #require(strips.document.layout.firstUnit?.layout.largestGlyphInk)
        #expect(heading.width * 3 > 1_024)
        #expect(!strips.surface.stripFrames.isEmpty)
        #expect(strips.tileCount == 0)
    }

    @Test("A unit with a glyph too large for the atlas at 3x draws in tiles beside units in strips")
    func unitWithAGlyphTooLargeForTheAtlasDrawsInTiles() async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.headings[0].font = UIFont.systemFont(ofSize: 360)
        let strips = try await HostedSurface(
            text: "# \u{1F600}\n\nA paragraph after the heading.",
            drawsTextWithMetal: true,
            style: style,
            scale: 3,
            preparesGlyphRuns: true
        )
        let heading = try #require(strips.document.layout.firstUnit?.layout.largestGlyphInk)
        #expect(!heading.fitsAtlas(atScale: 3))
        #expect(!strips.surface.stripFrames.isEmpty)
        #expect(strips.tileCount == 1)
    }

    @Test("Asking for the strips of every height of a reply asks for each of its strips once")
    func preparingStripsOfEveryHeightAsksForEachStrip() async throws {
        try await loadStripRenderer()
        let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
        let text = Array(repeating: LayoutSamples.latin, count: 6).joined(separator: "\n\n")
        document.update(text: text, isComplete: true)
        await document.layout.laidOut()
        let stripCount = Int((document.layout.height / StripCache.stripHeight).rounded(.up))
        let prepared = StripCache.shared.statistics.stripsPrepared
        MarkdownSurfaceView.drawsTextWithMetalByDefault = true
        MarkdownSurfaceView.prepareStrips(
            of: document.layout,
            in: 0...CGFloat.greatestFiniteMagnitude,
            width: LayoutSample.width,
            traits: UITraitCollection(displayScale: 3)
        )
        MarkdownSurfaceView.drawsTextWithMetalByDefault = false
        #expect(StripCache.shared.statistics.stripsPrepared - prepared == stripCount)
        await StripCache.shared.rendersFinished()
    }

    @Test("A change of size class draws the strips again in the colors that it resolves")
    func sizeClassChangeDrawsStripsAgain() async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.body.color = UIColor { $0.horizontalSizeClass == .regular ? .blue : .red }
        let hosted = try await HostedSurface(
            text: "A paragraph in a color that follows the size class.",
            drawsTextWithMetal: true,
            style: style
        )
        try #require(hosted.surface.traitCollection.horizontalSizeClass == .compact)
        try #require(!hosted.surface.stripFrames.isEmpty)
        func ink() -> (red: Int, blue: Int) {
            let pixels = hosted.renderedPixels()
            let starts = stride(from: 0, to: pixels.count, by: 4)
            return (
                starts.count { pixels[$0] > 64 && pixels[$0 + 2] < 16 },
                starts.count { pixels[$0 + 2] > 64 && pixels[$0] < 16 }
            )
        }
        try #require(ink().red > 100)
        hosted.surface.traitOverrides.horizontalSizeClass = .regular
        hosted.surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        hosted.surface.layoutIfNeeded()
        #expect(!hosted.surface.stripFrames.isEmpty)
        #expect(ink().red == 0)
        #expect(ink().blue > 100)
    }
}

/// Asks a cache for a strip and shows the strip once it draws, as a strip layer does.
///
/// The cache makes a strip that no layer shows purgeable, and the system can discard its pixels
/// at any moment when memory is short. A test that reads the cache after the strip draws holds it
/// this way, so a busy machine cannot empty the cache under the test.
///
/// - Parameters:
///   - key: The strip.
///   - reply: The reply that `key` names.
///   - signature: What the strip has to draw.
///   - cache: The cache to ask.
///   - drawing: Describes what the strip draws.
///   - completion: Called with the strip once it draws, or with `nil` if it fails.
@MainActor
private func requestShownStrip(
    _ key: StripKey,
    of reply: ReplyLayout,
    signature: StripSignature,
    in cache: StripCache,
    drawing: () -> StripDrawing,
    completion: @escaping (StripImage?) -> Void = { _ in }
) {
    cache.request(
        key,
        of: reply,
        signature: signature,
        drawing: drawing,
        owner: ObjectIdentifier(cache)
    ) { image, _ in
        if let image {
            cache.noteShowing(image)
        }
        completion(image)
    }
}

@MainActor
private func emptyStrip(width: CGFloat, height: CGFloat, scale: CGFloat) -> StripDrawing {
    var colors = ResolvedColors(traits: UITraitCollection(userInterfaceStyle: .light))
    return StripDrawing(units: [], width: width, height: height, scale: scale, colors: &colors)
}

/// Draws the strips of a test's cache with the shared renderer, each only once the test lets it
/// finish, and records the order in which the cache starts them.
@MainActor
private final class HeldStrips {
    /// The widths of the strips' content, in the order that the cache started them.
    private(set) var startedWidths: [CGFloat] = []

    private var held: [CheckedContinuation<Void, Never>] = []
    private var startWaiters: [(count: Int, continuation: CheckedContinuation<Void, Never>)] = []
    private var isFinishingAll = false

    /// Records a strip that the cache starts, waits until the test lets it finish, and draws it.
    ///
    /// - Parameter drawing: What the strip draws.
    /// - Returns: The strip, or `nil` if the renderer fails.
    func draw(_ drawing: StripDrawing) async -> StripImage? {
        startedWidths.append(drawing.width)
        let ready = startWaiters.filter { $0.count <= startedWidths.count }
        startWaiters.removeAll { $0.count <= startedWidths.count }
        for waiter in ready {
            waiter.continuation.resume()
        }
        if !isFinishingAll {
            await withCheckedContinuation { held.append($0) }
        }
        return await StripRenderer.shared?.render(drawing)
    }

    /// Returns once the cache has started at least a number of strips.
    ///
    /// - Parameter count: The number of strips.
    func started(atLeast count: Int) async {
        guard startedWidths.count < count else {
            return
        }
        await withCheckedContinuation { startWaiters.append((count, $0)) }
    }

    /// Lets the strip that started first among those still held finish.
    func finishFirstHeld() {
        held.removeFirst().resume()
    }

    /// Lets every held strip finish, and every strip that starts later finish at once.
    func finishAll() {
        isFinishingAll = true
        let all = held
        held = []
        for continuation in all {
            continuation.resume()
        }
    }
}

/// Runs a part of a test in which no strip of the shared cache finishes, so that a view waits for
/// its strips for as long as the test looks at it.
///
/// Without it, the strips can finish while the test waits for a layout job. The strips finish once
/// the part ends or throws.
///
/// - Parameter body: The part of the test.
@MainActor
func withHeldStrips(_ body: @MainActor () async throws -> Void) async rethrows {
    let cache = StripCache.shared
    let drawStrip = cache.drawStrip
    let strips = HeldStrips()
    cache.drawStrip = { await strips.draw($0) }
    defer {
        cache.drawStrip = drawStrip
        strips.finishAll()
    }
    try await body()
}

/// A surface in a scroll view as tall as a window, with all of its text laid out, so that no
/// layout job changes the surface while a test runs.
@MainActor
struct HostedSurface {
    let window: UIWindow
    let scrollView: UIScrollView
    let document: ReplyDocument
    let surface: MarkdownSurfaceView

    /// Shows a reply in a surface.
    ///
    /// - Parameters:
    ///   - text: The reply's Markdown.
    ///   - drawsTextWithMetal: The surface's ``MarkdownSurfaceView/drawsTextWithMetal``.
    ///   - waitsForStrips: Whether the surface draws its strips and shows them before the
    ///     initializer returns. Otherwise the strips are still drawing when it returns.
    ///   - style: The fonts, colors and spacing of the reply.
    ///   - isComplete: Whether the reply has all of its text, or more streams in later.
    ///   - scale: The display scale of the surface, or `nil` for the window's.
    ///   - preparesGlyphRuns: Whether each unit's layout calls
    ///     ``BlockLayout/prepareGlyphRuns()`` before the surface shows it, as the reply's layout
    ///     does while ``MarkdownSurfaceView/drawsTextWithMetalByDefault`` is on.
    ///   - laysOutTextWithCore: The reply's ``ReplyLayout/laysOutTextWithCore``.
    ///   - mathDelimiters: The TeX delimiters that the parser reads as math. Only the core typesets
    ///     formulas.
    ///   - viewportHeight: The height of the scroll view that shows the surface, or `nil` for the
    ///     window's height.
    ///   - userInterfaceStyle: The window's appearance.
    ///   - jobs: Starts the reply's layout jobs, or `nil` to start each one at once.
    /// - Throws: The error from `makeWindow()` if UIKit does not create a window.
    init(
        text: String,
        drawsTextWithMetal: Bool,
        waitsForStrips: Bool = true,
        style: LayoutStyle = TextSize.standard.style,
        isComplete: Bool = true,
        scale: CGFloat? = nil,
        preparesGlyphRuns: Bool = false,
        laysOutTextWithCore: Bool = false,
        mathDelimiters: MarkdownMathDelimiters = [],
        viewportHeight: CGFloat? = nil,
        userInterfaceStyle: UIUserInterfaceStyle = .light,
        jobs: HeldJobs? = nil
    ) async throws {
        window = try makeWindow()
        window.overrideUserInterfaceStyle = userInterfaceStyle
        var viewport = window.bounds
        viewport.size.height = viewportHeight ?? viewport.height
        scrollView = UIScrollView(frame: viewport)
        window.addSubview(scrollView)
        window.isHidden = false
        document =
            if let jobs {
                ReplyDocument(
                    width: LayoutSample.width,
                    style: style,
                    laysOutTextWithCore: laysOutTextWithCore,
                    mathDelimiters: mathDelimiters,
                    schedule: jobs.schedule
                )
            } else {
                ReplyDocument(
                    width: LayoutSample.width,
                    style: style,
                    laysOutTextWithCore: laysOutTextWithCore,
                    mathDelimiters: mathDelimiters
                )
            }
        document.update(text: text, isComplete: isComplete)
        await document.layout.laidOut()
        if preparesGlyphRuns {
            for unit in document.layout.allUnits() {
                (unit.layout as? BlockLayout)?.prepareGlyphRuns()
            }
        }
        surface = MarkdownSurfaceView(frame: scrollView.bounds)
        if let scale {
            surface.traitOverrides.displayScale = scale
        }
        surface.stripWaitLimit = .infinity
        surface.drawsTextWithMetal = drawsTextWithMetal
        surface.reply = document.layout
        scrollView.addSubview(surface)
        surface.layoutIfNeeded()
        surface.frame.size.height = document.layout.height
        scrollView.contentSize = surface.frame.size
        surface.layoutIfNeeded()
        if waitsForStrips {
            await StripCache.shared.rendersFinished()
            surface.layoutIfNeeded()
            await StripCache.shared.rendersFinished()
        }
        CATransaction.flush()
    }

    /// Returns the RGBA pixels, premultiplied and from the top row down, that `render(in:)` of
    /// the surface's layer draws at the display scale.
    func renderedPixels() -> [UInt8] {
        layerPixels(of: surface)
    }

    /// Returns the RGBA components, premultiplied, of the pixel that `render(in:)` of the
    /// surface's layer draws at a point.
    func pixel(at point: CGPoint) -> [UInt8] {
        let scale = surface.traitCollection.displayScale
        let width = Int(surface.bounds.width * scale)
        let start = (Int(point.y * scale) * width + Int(point.x * scale)) * 4
        return Array(renderedPixels()[start..<start + 4])
    }

    var tileCount: Int {
        countTiles(of: surface)
    }
}

/// A reply of a short opening paragraph and 59 longer ones in a scroll view, which shows it two
/// screens below its top.
@MainActor
private struct ScrolledReply {
    let window: UIWindow
    let scrollView: UIScrollView
    let reply: ReplyLayout
    let surface: MarkdownSurfaceView

    /// The content offset of the scroll view after the initializer returns.
    let offset: CGFloat

    private static let shortOpening = "Short opening."

    private let paragraphs: [TestBlock] = (2...60).map {
        .paragraph([.text("Paragraph \($0). " + LayoutSamples.latin)])
    }

    /// Shows the reply and waits until the surface shows the strips around the visible area.
    ///
    /// - Parameters:
    ///   - clock: The surface's ``MarkdownSurfaceView/currentTime``.
    ///   - followsAnchor: Whether the scroll view adds each distance that
    ///     ``MarkdownSurfaceView/onAnchorShift`` reports to its content offset.
    /// - Throws: The error from `makeWindow()` if UIKit does not create a window, or an issue if
    ///   the reply is not long enough to scroll two screens down.
    init(clock: @escaping () -> CFTimeInterval, followsAnchor: Bool) async throws {
        let short = TestDocument([.paragraph([.text(Self.shortOpening)])] + paragraphs)
        reply = ReplyLayout(width: LayoutSample.width, style: TextSize.standard.style)
        var replacement = PatchChanges()
        replacement.isFullReplacement = true
        reply.apply(replacement, blocks: short.blocks, source: short.source, plainTextFrom: nil)
        await reply.laidOut()
        window = try makeWindow()
        let scrollView = UIScrollView(frame: window.bounds)
        self.scrollView = scrollView
        window.addSubview(scrollView)
        window.isHidden = false
        surface = MarkdownSurfaceView(frame: scrollView.bounds)
        surface.currentTime = clock
        surface.stripWaitLimit = .infinity
        surface.drawsTextWithMetal = true
        if followsAnchor {
            surface.onAnchorShift = { scrollView.contentOffset.y += $0 }
        }
        surface.reply = reply
        scrollView.addSubview(surface)
        surface.frame.size.height = reply.height
        scrollView.contentSize = surface.frame.size
        offset = 2 * scrollView.bounds.height
        try #require(reply.height > offset + 2 * scrollView.bounds.height)
        scrollView.contentOffset.y = offset
        surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
        surface.layoutIfNeeded()
    }

    /// Replaces the opening with one that wraps onto more lines, which moves the paragraphs below
    /// it down, and waits until the strips that the next layout pass asks for are drawn.
    func lengthenOpening() async {
        await replaceOpening(with: String(repeating: "A longer opening that wraps. ", count: 8))
    }

    /// Replaces the opening with the one-line opening that the reply starts with, which moves the
    /// paragraphs below it up, and waits until the strips that the next layout pass asks for are
    /// drawn.
    func shortenOpening() async {
        await replaceOpening(with: Self.shortOpening)
    }

    private func replaceOpening(with text: String) async {
        let document = TestDocument([.paragraph([.text(text)])] + paragraphs)
        var changes = PatchChanges()
        changes.changedBlocks[1] = 1
        reply.apply(changes, blocks: document.blocks, source: document.source, plainTextFrom: nil)
        await reply.laidOut()
        surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
    }
}

/// Returns the number of pixels that differ by more than two levels in some channel.
func differentPixels(_ drawn: [UInt8], _ expected: [UInt8]) -> Int {
    stride(from: 0, to: min(drawn.count, expected.count), by: 4).count { start in
        (start..<start + 4).contains { abs(Int(drawn[$0]) - Int(expected[$0])) > 2 }
    }
}

/// Returns the RGBA pixels, premultiplied and from the top row down, that `render(in:)` of a
/// surface's layer draws at the display scale.
@MainActor
private func layerPixels(of surface: MarkdownSurfaceView) -> [UInt8] {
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

/// Returns the cards that a surface shows, which are the shown subviews of
/// its subviews in a reply without views of renderers.
@MainActor
func cards(of surface: MarkdownSurfaceView) -> [UIView] {
    surface.subviews.flatMap(\.subviews).filter { !$0.isHidden }
}

/// Returns the number of a surface's tiles, which are its own sublayers apart from the first,
/// which holds the block backgrounds, the strips and the layers of subviews.
@MainActor
private func countTiles(of surface: MarkdownSurfaceView) -> Int {
    (surface.layer.sublayers ?? []).dropFirst().count {
        !($0 is StripLayer) && !($0.delegate is UIView)
    }
}

@MainActor
func loadStripRenderer() async throws {
    try #require(MTLCreateSystemDefaultDevice() != nil)
    await withCheckedContinuation { continuation in
        StripCache.shared.loadRenderer {
            continuation.resume()
        }
    }
    await StripCache.shared.rendersFinished()
}
