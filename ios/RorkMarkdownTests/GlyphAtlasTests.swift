import CoreText
import Metal
import RorkMarkdown
import Testing
import UIKit

@TextRenderActor
@Test("A page stays in the atlas until every frame that sampled it completes")
func pagesStayWhileFramesSampleThem() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    let first = atlas.beginFrameInNextTurn()
    let early = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: first)
    #expect(atlas.atlas.grayAllocatedSize > atlas.pageBytes)
    try atlas.expectPixels(of: early, in: first)
    atlas.drawEmptyFrames(GlyphAtlas.unusedFrameLimit)
    #expect(atlas.atlas.evictionCount == 0)
    try atlas.expectPixels(of: early, in: first)
    first.noteCompleted()
    let later = atlas.beginFrameInNextTurn()
    #expect(atlas.atlas.evictionCount > 0)
    #expect(atlas.atlas.grayAllocatedSize <= atlas.pageBytes)
    let again = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: later)
    try atlas.expectPixels(of: again, in: later)
}

@TextRenderActor
@Test("A frame that completes early does not release a page that an older frame still samples")
func outOfOrderCompletionKeepsOlderFramesPages() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    let older = atlas.beginFrameInNextTurn()
    let sampled = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: older)
    atlas.beginFrameInNextTurn().noteCompleted()
    atlas.drawEmptyFrames(GlyphAtlas.unusedFrameLimit)
    #expect(atlas.atlas.evictionCount == 0)
    try atlas.expectPixels(of: sampled, in: older)
}

@TextRenderActor
@Test("A page that a newer frame drew from stays when an older frame draws from it afterwards")
func olderFramesKeepNewerFramesPages() throws {
    let atlas = try TestAtlas(pageBudget: 0)
    let older = atlas.beginFrameInNextTurn()
    let newer = atlas.beginFrameInNextTurn()
    let sampled = try atlas.entries(for: "a", in: newer)
    _ = try atlas.entries(for: "a", in: older)
    older.noteCompleted()
    newer.noteCompleted()
    atlas.drawEmptyFrames(GlyphAtlas.unusedFrameLimit - 1)
    #expect(atlas.atlas.evictionCount == 0)
    let page = try #require(sampled.first?.1.page)
    #expect(atlas.atlas.texture(forPage: page, in: newer) != nil)
}

@TextRenderActor
@Test("Eviction keeps the pages that frames drew from most recently")
func evictionKeepsRecentPages() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    let first = atlas.beginFrameInNextTurn()
    let early = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: first)
    let pages = Set(early.compactMap(\.1.page))
    let second = atlas.beginFrameInNextTurn()
    let recent = try atlas.entries(for: "a", in: second)
    first.noteCompleted()
    second.noteCompleted()
    atlas.drawEmptyFrames(GlyphAtlas.unusedFrameLimit - 1)
    #expect(pages.count > 1)
    #expect(atlas.atlas.evictionCount == pages.count - 1)
    let page = try #require(recent.first?.1.page)
    #expect(atlas.atlas.texture(forPage: page, in: second) != nil)
    try atlas.expectPixels(of: recent, in: second)
}

@TextRenderActor
@Test("A frame that draws reused vertices keeps the pages they sample recent")
func reusedVerticesKeepTheirPagesRecent() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    let first = atlas.beginFrameInNextTurn()
    let early = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: first)
    let pages = Set(early.compactMap(\.1.page))
    let second = atlas.beginFrameInNextTurn()
    let last = try #require(atlas.entries(for: "z", in: second).first?.1.page)
    let third = atlas.beginFrameInNextTurn()
    for page in pages where page != last {
        #expect(atlas.atlas.texture(forPage: page, in: third) != nil)
    }
    first.noteCompleted()
    second.noteCompleted()
    third.noteCompleted()
    atlas.drawEmptyFrames(GlyphAtlas.unusedFrameLimit - 2)
    let fourth = atlas.beginFrameInNextTurn()
    #expect(pages.count > 1)
    #expect(atlas.atlas.evictionCount == 1)
    #expect(atlas.atlas.texture(forPage: last, in: fourth) == nil)
    for page in pages where page != last {
        #expect(atlas.atlas.texture(forPage: page, in: fourth) != nil)
    }
}

@TextRenderActor
@Test("A frame still in flight does not keep pages that only completed frames sampled")
func completedFramesReleaseTheirOwnPages() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    _ = atlas.beginFrameInNextTurn()
    let frame = atlas.beginFrameInNextTurn()
    let sampled = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: frame)
    let pages = Set(sampled.compactMap(\.1.page))
    frame.noteCompleted()
    atlas.drawEmptyFrames(GlyphAtlas.unusedFrameLimit)
    #expect(pages.count > 1)
    #expect(atlas.atlas.evictionCount == pages.count - 1)
    #expect(atlas.atlas.grayAllocatedSize <= atlas.pageBytes)
}

@TextRenderActor
@Test("Low memory evicts down to the budget, except pages that a frame in flight samples")
func lowMemoryEvictsRecentPages() throws {
    let atlas = try TestAtlas(pageBudget: 0)
    let completed = atlas.beginFrameInNextTurn()
    let pages = Set(
        try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: completed).compactMap(\.1.page)
    )
    completed.noteCompleted()
    let inFlight = atlas.atlas.beginFrame(turn: atlas.turn)
    let pinned = try #require(atlas.entries(for: "z", in: inFlight).first?.1.page)
    atlas.atlas.evictToBudget()
    #expect(pages.count > 1)
    #expect(atlas.atlas.evictionCount == pages.count - 1)
    #expect(atlas.atlas.texture(forPage: pinned, in: inFlight) != nil)
    inFlight.noteCompleted()
    atlas.atlas.evictToBudget()
    #expect(atlas.atlas.grayAllocatedSize == 0)
}

@TextRenderActor
@Test("A frame's command buffer keeps the atlas alive until the GPU completes it")
func commandBuffersKeepTheAtlasAlive() throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let queue = try #require(device.makeCommandQueue())
    let commandBuffer = try #require(queue.makeCommandBufferWithUnretainedReferences())
    weak var released: GlyphAtlas?
    do {
        let atlas = try TestAtlas(pageBudget: 1)
        released = atlas.atlas
        _ = atlas.atlas.beginFrame(commandBuffer: commandBuffer, turn: 1)
    }
    #expect(released != nil)
    commandBuffer.commit()
    commandBuffer.waitUntilCompleted()
}

@TextRenderActor
@Test("Releasing one atlas does not return a glyph to prefetching while another atlas holds it")
func glyphsStayHeldWhileAnyAtlasHoldsThem() throws {
    let kept = try TestAtlas(pageBudget: 1)
    let keys: [GlyphKey]
    do {
        let released = try TestAtlas(pageBudget: 1, sharingCacheWith: kept)
        keys = try released.entries(for: "ab", in: released.atlas.beginFrame()).map(\.0)
        _ = try kept.entries(for: "ab", in: kept.atlas.beginFrame())
    }
    kept.cache.prefetch(keys)
    #expect(kept.cache.prefetchedCount == 0)
}

@TextRenderActor
@Test("A glyph taller than a page gets a page of exactly its own width and height")
func tallGlyphsGetPagesOfTheirOwnSize() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    let frame = atlas.atlas.beginFrame()
    let font = UIFont.systemFont(ofSize: 80)
    let identifier = atlas.fontInstances.identifier(for: font)
    var glyph = CGGlyph(0)
    var character = Array("|".utf16)
    CTFontGetGlyphsForCharacters(font as CTFont, &character, &glyph, 1)
    let key = GlyphKey(fontInstance: identifier, glyph: glyph, scale: UInt8(atlas.scale))
    let entry = try #require(atlas.atlas.entry(for: key, in: frame))
    let page = try #require(entry.page)
    let texture = try #require(atlas.atlas.texture(forPage: page, in: frame))
    #expect(entry.metrics.height > atlas.pageSide)
    #expect(entry.metrics.width < atlas.pageSide)
    #expect(texture.width == entry.metrics.width)
    #expect(texture.height == entry.metrics.height)
    #expect(atlas.atlas.grayAllocatedSize == entry.metrics.width * entry.metrics.height)
}

@TextRenderActor
@Test("Workers prefetch the glyphs of a released atlas again")
func releasedAtlasesReturnTheirGlyphsToPrefetching() throws {
    let cache: GlyphBitmapCache
    let keys: [GlyphKey]
    do {
        let atlas = try TestAtlas(pageBudget: 1)
        cache = atlas.cache
        keys = try atlas.entries(for: "ab", in: atlas.atlas.beginFrame()).map(\.0)
        cache.prefetch(keys)
        #expect(cache.prefetchedCount == 0)
    }
    cache.prefetch(keys)
    #expect(cache.prefetchedCount == keys.count)
}

@TextRenderActor
@Test("After low memory, the atlas evicts the pages of frames in flight once they complete")
func lowMemoryEvictsPagesOfFramesInFlightLater() async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let queue = try #require(device.makeCommandQueue())
    let atlas = try TestAtlas(pageBudget: 0)
    let commandBuffer = try #require(queue.makeCommandBuffer())
    let frame = atlas.atlas.beginFrame(commandBuffer: commandBuffer, turn: 1)
    _ = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: frame)
    atlas.atlas.evictToBudget()
    #expect(atlas.atlas.evictionCount == 0)
    let (completed, continuation) = AsyncStream<Void>.makeStream()
    commandBuffer.addCompletedHandler { _ in continuation.finish() }
    commandBuffer.commit()
    for await _ in completed {}
    await runJobsEnqueuedOnRenderActor()
    #expect(atlas.atlas.grayAllocatedSize == 0)
}

/// Returns once the render actor has run every job that was enqueued on it before the call.
///
/// The render actor's executor is a serial dispatch queue, which runs jobs in the order they are
/// enqueued. A task that this function enqueues therefore runs after them.
@TextRenderActor
private func runJobsEnqueuedOnRenderActor() async {
    await Task { @TextRenderActor in }.value
}

@TextRenderActor
@Test("Two layers that draw in the same turns keep the color pages of both")
func layersDrawingInOneTurnKeepTheirPages() throws {
    let atlas = try TestAtlas(pageBudget: 0, colorBudgetOf: TestAtlas.upperEmoji)
    for _ in 0...GlyphAtlas.unusedFrameLimit {
        let first = atlas.beginFrameInNextTurn()
        _ = try atlas.emojiEntries(for: TestAtlas.upperEmoji, in: first)
        first.noteCompleted()
        let second = atlas.atlas.beginFrame(turn: atlas.turn)
        _ = try atlas.emojiEntries(for: TestAtlas.lowerEmoji, in: second)
        second.noteCompleted()
    }
    #expect(atlas.atlas.colorAllocatedSize > atlas.colorBudget)
    #expect(atlas.atlas.evictionCount == 0)
}

@TextRenderActor
@Test("A frame that needs more color pages than the budget keeps every page it draws from")
func framesOverTheBudgetKeepTheirPages() throws {
    let atlas = try TestAtlas(pageBudget: 0, colorBudgetOf: TestAtlas.upperEmoji)
    for _ in 0...GlyphAtlas.unusedFrameLimit {
        let frame = atlas.beginFrameInNextTurn()
        _ = try atlas.emojiEntries(for: TestAtlas.upperEmoji + TestAtlas.lowerEmoji, in: frame)
        frame.noteCompleted()
    }
    #expect(atlas.atlas.colorAllocatedSize > atlas.colorBudget)
    #expect(atlas.atlas.evictionCount == 0)
}

@TextRenderActor
@Test("Color pages that only measurement samples go back to the budget after the unused limit")
func unusedColorPagesGoBackToTheBudget() throws {
    let atlas = try TestAtlas(pageBudget: 0, colorBudgetOf: TestAtlas.upperEmoji)
    let first = atlas.beginFrameInNextTurn()
    let upperPages = Set(
        try atlas.emojiEntries(for: TestAtlas.upperEmoji, in: first).compactMap(\.1.page)
    )
    first.noteCompleted()
    let second = atlas.atlas.beginFrame(turn: atlas.turn)
    _ = try atlas.emojiEntries(for: TestAtlas.lowerEmoji, in: second)
    second.noteCompleted()
    #expect(atlas.atlas.colorAllocatedSize > atlas.colorBudget)
    for frameCount in 2...(GlyphAtlas.unusedFrameLimit + 1) {
        let frame = atlas.beginFrameInNextTurn()
        let isUnused = frameCount > GlyphAtlas.unusedFrameLimit
        #expect((atlas.atlas.evictionCount > 0) == isUnused)
        #expect((atlas.atlas.colorAllocatedSize <= atlas.colorBudget) == isUnused)
        for page in upperPages {
            #expect(atlas.atlas.texture(forPage: page, in: frame) != nil)
        }
        frame.noteCompleted()
        let measurement = atlas.atlas.beginFrame()
        _ = try atlas.emojiEntries(for: TestAtlas.lowerEmoji, in: measurement)
        measurement.noteCompleted()
    }
}

@TextRenderActor
private final class TestAtlas {
    static let upperEmoji = "😀😁😂😃😄😅😆😇😈😉😊😋😌😍😎😏"
    static let lowerEmoji = "🐶🐱🐭🐹🐰🦊🐻🐼🐨🐯🦁🐮🐷🐸🐵🐔"

    let atlas: GlyphAtlas
    let cache: GlyphBitmapCache
    let fontInstances: FontInstances
    let font = UIFont.systemFont(ofSize: 17)
    let emojiFont: UIFont
    let scale = 2
    let pageSide = 96
    let colorBudget: Int

    /// The main run loop turn of the latest frame that ``beginFrameInNextTurn()`` started.
    private(set) var turn: UInt64 = 0

    var pageBytes: Int {
        pageSide * pageSide
    }

    /// Creates an atlas with a gray budget of whole pages and a color budget of exactly the
    /// color pages that one frame of `colorBudgetText` fills in an atlas of its own.
    init(
        pageBudget: Int,
        colorBudgetOf colorBudgetText: String? = nil,
        sharingCacheWith other: TestAtlas? = nil
    ) throws {
        let device = try #require(MTLCreateSystemDefaultDevice())
        fontInstances = other?.fontInstances ?? FontInstances()
        cache =
            other?.cache
            ?? GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 1 << 20)
        emojiFont = try #require(UIFont(name: "AppleColorEmoji", size: 12))
        var colorBudget = 0
        if let colorBudgetText {
            let sizing = GlyphAtlas(
                device: device,
                cache: GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 1 << 20),
                pageSide: pageSide
            )
            let frame = sizing.beginFrame(turn: 1)
            for key in Self.keys(for: colorBudgetText, in: emojiFont, fontInstances, scale) {
                _ = try #require(sizing.entry(for: key, in: frame))
            }
            colorBudget = sizing.colorAllocatedSize
        }
        self.colorBudget = colorBudget
        atlas = GlyphAtlas(
            device: device,
            cache: cache,
            grayBudget: pageBudget * pageSide * pageSide,
            colorBudget: colorBudget,
            pageSide: pageSide
        )
    }

    /// Starts a frame that draws in the turn after the latest one.
    func beginFrameInNextTurn() -> GlyphAtlasFrame {
        turn += 1
        return atlas.beginFrame(turn: turn)
    }

    /// Starts and completes frames that sample nothing, each in a turn of its own.
    func drawEmptyFrames(_ count: Int) {
        for _ in 0..<count {
            beginFrameInNextTurn().noteCompleted()
        }
    }

    func emojiEntries(for text: String, in frame: GlyphAtlasFrame) throws -> [(
        GlyphKey, GlyphAtlas.Entry
    )] {
        try Self.keys(for: text, in: emojiFont, fontInstances, scale).map { key in
            (key, try #require(atlas.entry(for: key, in: frame)))
        }
    }

    private static func keys(
        for text: String,
        in font: UIFont,
        _ fontInstances: FontInstances,
        _ scale: Int
    ) -> [GlyphKey] {
        let identifier = fontInstances.identifier(for: font)
        return text.map { character in
            let units = Array(String(character).utf16)
            var glyphs = [CGGlyph](repeating: 0, count: units.count)
            CTFontGetGlyphsForCharacters(font as CTFont, units, &glyphs, units.count)
            return GlyphKey(fontInstance: identifier, glyph: glyphs[0], scale: UInt8(scale))
        }
    }

    func entries(for text: String, in frame: GlyphAtlasFrame) throws -> [(
        GlyphKey, GlyphAtlas.Entry
    )] {
        let identifier = fontInstances.identifier(for: font)
        let characters = Array(text.utf16)
        var glyphs = [CGGlyph](repeating: 0, count: characters.count)
        CTFontGetGlyphsForCharacters(font as CTFont, characters, &glyphs, characters.count)
        return try glyphs.map { glyph in
            let key = GlyphKey(fontInstance: identifier, glyph: glyph, scale: UInt8(scale))
            return (key, try #require(atlas.entry(for: key, in: frame)))
        }
    }

    func expectPixels(
        of entries: [(GlyphKey, GlyphAtlas.Entry)],
        in frame: GlyphAtlasFrame
    ) throws {
        for (key, entry) in entries {
            let bitmap = try #require(
                GlyphRasterizer.bitmap(
                    of: key.glyph,
                    in: font as CTFont,
                    subpixelPosition: 0,
                    scale: CGFloat(scale)
                )
            )
            let page = try #require(entry.page)
            let texture = try #require(atlas.texture(forPage: page, in: frame))
            var pixels = [UInt8](repeating: 0, count: bitmap.pixels.count)
            texture.getBytes(
                &pixels,
                bytesPerRow: bitmap.bytesPerRow,
                from: MTLRegionMake2D(entry.x, entry.y, entry.metrics.width, entry.metrics.height),
                mipmapLevel: 0
            )
            #expect(pixels == bitmap.pixels, "glyph \(key.glyph)")
        }
    }
}
