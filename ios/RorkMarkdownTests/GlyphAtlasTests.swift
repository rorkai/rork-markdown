import CoreText
import Metal
import RorkMarkdown
import Testing
import UIKit

@MainActor
@Test("A page stays in the atlas until every frame that sampled it completes")
func pagesStayWhileFramesSampleThem() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    let first = atlas.atlas.beginFrame()
    let early = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: first)
    #expect(atlas.atlas.grayAllocatedSize > atlas.pageBytes)
    try atlas.expectPixels(of: early, in: first)
    let second = atlas.atlas.beginFrame()
    #expect(atlas.atlas.evictionCount == 0)
    try atlas.expectPixels(of: early, in: first)
    first.noteCompleted()
    second.noteCompleted()
    let third = atlas.atlas.beginFrame()
    #expect(atlas.atlas.evictionCount > 0)
    #expect(atlas.atlas.grayAllocatedSize <= atlas.pageBytes)
    let again = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: third)
    try atlas.expectPixels(of: again, in: third)
}

@MainActor
@Test("A frame that completes early does not release a page that an older frame still samples")
func outOfOrderCompletionKeepsOlderFramesPages() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    let older = atlas.atlas.beginFrame()
    let sampled = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: older)
    let newer = atlas.atlas.beginFrame()
    newer.noteCompleted()
    _ = atlas.atlas.beginFrame()
    #expect(atlas.atlas.evictionCount == 0)
    try atlas.expectPixels(of: sampled, in: older)
}

@MainActor
@Test("A page that a newer frame sampled stays when an older frame samples it afterwards")
func olderFramesKeepNewerFramesPages() throws {
    let atlas = try TestAtlas(pageBudget: 0)
    let older = atlas.atlas.beginFrame()
    let newer = atlas.atlas.beginFrame()
    let sampled = try atlas.entries(for: "a", in: newer)
    _ = try atlas.entries(for: "a", in: older)
    older.noteCompleted()
    _ = atlas.atlas.beginFrame()
    #expect(atlas.atlas.evictionCount == 0)
    try atlas.expectPixels(of: sampled, in: newer)
}

@MainActor
@Test("Eviction keeps the pages that frames sampled most recently")
func evictionKeepsRecentPages() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    let first = atlas.atlas.beginFrame()
    let early = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: first)
    let pages = Set(early.compactMap(\.1.page))
    let second = atlas.atlas.beginFrame()
    let recent = try atlas.entries(for: "a", in: second)
    first.noteCompleted()
    second.noteCompleted()
    _ = atlas.atlas.beginFrame()
    #expect(pages.count > 1)
    #expect(atlas.atlas.evictionCount == pages.count - 1)
    let page = try #require(recent.first?.1.page)
    #expect(atlas.atlas.texture(forPage: page, in: second) != nil)
    try atlas.expectPixels(of: recent, in: second)
}

@MainActor
@Test("A frame that draws reused vertices keeps the pages they sample recent")
func reusedVerticesKeepTheirPagesRecent() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    let first = atlas.atlas.beginFrame()
    let early = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: first)
    let pages = Set(early.compactMap(\.1.page))
    let second = atlas.atlas.beginFrame()
    let last = try #require(atlas.entries(for: "z", in: second).first?.1.page)
    let third = atlas.atlas.beginFrame()
    for page in pages where page != last {
        #expect(atlas.atlas.texture(forPage: page, in: third) != nil)
    }
    first.noteCompleted()
    second.noteCompleted()
    third.noteCompleted()
    let fourth = atlas.atlas.beginFrame()
    #expect(pages.count > 1)
    #expect(atlas.atlas.evictionCount == pages.count - 1)
    #expect(atlas.atlas.texture(forPage: last, in: fourth) == nil)
}

@MainActor
@Test("A frame still in flight does not keep pages that only completed frames sampled")
func completedFramesReleaseTheirOwnPages() throws {
    let atlas = try TestAtlas(pageBudget: 1)
    _ = atlas.atlas.beginFrame()
    let frame = atlas.atlas.beginFrame()
    let sampled = try atlas.entries(for: "abcdefghijklmnopqrstuvwxyz", in: frame)
    let pages = Set(sampled.compactMap(\.1.page))
    frame.noteCompleted()
    _ = atlas.atlas.beginFrame()
    #expect(pages.count > 1)
    #expect(atlas.atlas.evictionCount == pages.count - 1)
    #expect(atlas.atlas.grayAllocatedSize <= atlas.pageBytes)
}

@MainActor
@Test("A frame's command buffer keeps the atlas alive until the GPU completes it")
func commandBuffersKeepTheAtlasAlive() throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let queue = try #require(device.makeCommandQueue())
    let commandBuffer = try #require(queue.makeCommandBufferWithUnretainedReferences())
    weak var released: GlyphAtlas?
    do {
        let atlas = try TestAtlas(pageBudget: 1)
        released = atlas.atlas
        _ = atlas.atlas.beginFrame(commandBuffer: commandBuffer)
    }
    #expect(released != nil)
    commandBuffer.commit()
    commandBuffer.waitUntilCompleted()
}

@MainActor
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

@MainActor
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

@MainActor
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

@MainActor
@Test("Two layers that share the atlas keep the color pages that both of their frames sample")
func colorBudgetCoversEveryLayer() throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let queue = try #require(device.makeCommandQueue())
    let fontInstances = FontInstances()
    let font = try #require(UIFont(name: "AppleColorEmoji", size: 12))
    let identifier = fontInstances.identifier(for: font)
    func keys(_ text: String) -> [GlyphKey] {
        text.map { character in
            let units = Array(String(character).utf16)
            var glyphs = [CGGlyph](repeating: 0, count: units.count)
            CTFontGetGlyphsForCharacters(font as CTFont, units, &glyphs, units.count)
            return GlyphKey(fontInstance: identifier, glyph: glyphs[0], scale: 2)
        }
    }
    let upper = keys("😀😁😂😃😄😅😆😇😈😉😊😋😌😍😎😏")
    let lower = keys("🐶🐱🐭🐹🐰🦊🐻🐼🐨🐯🦁🐮🐷🐸🐵🐔")
    let layers = [NSObject(), NSObject(), NSObject()]
    let firstLayer = ObjectIdentifier(layers[0])
    let secondLayer = ObjectIdentifier(layers[1])
    let thirdLayer = ObjectIdentifier(layers[2])
    let pageSide = 64
    let pageBytes = pageSide * pageSide * 4
    func wholePages(_ bytes: Int) -> Int {
        (bytes + pageBytes - 1) / pageBytes * pageBytes
    }
    func makeAtlas() -> GlyphAtlas {
        GlyphAtlas(
            device: device,
            cache: GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 1 << 20),
            grayBudget: 0,
            colorBudget: 0,
            pageSide: pageSide
        )
    }
    func draw(_ keys: [GlyphKey], in atlas: GlyphAtlas) throws {
        let commandBuffer = try #require(queue.makeCommandBuffer())
        let frame = atlas.beginFrame(commandBuffer: commandBuffer)
        for key in keys {
            _ = try #require(atlas.entry(for: key, in: frame))
        }
        let completed = DispatchSemaphore(value: 0)
        commandBuffer.addCompletedHandler { _ in completed.signal() }
        commandBuffer.commit()
        completed.wait()
    }
    let sizing = makeAtlas()
    sizing.noteDrawableSize(width: 1 << 20, height: 1, of: firstLayer)
    try draw(upper, in: sizing)
    let upperBytes = sizing.colorAllocatedSize
    try draw(lower, in: sizing)
    let bothBytes = sizing.colorAllocatedSize
    #expect(upperBytes < bothBytes)
    let pixelsPerLayer = (bothBytes + 7) / 8

    let shared = makeAtlas()
    shared.noteDrawableSize(width: 1, height: 1, of: firstLayer)
    shared.noteDrawableSize(width: pixelsPerLayer, height: 1, of: firstLayer)
    shared.noteDrawableSize(width: pixelsPerLayer, height: 1, of: secondLayer)
    try draw(upper, in: shared)
    #expect(shared.colorBudget == wholePages(10 * pixelsPerLayer))
    try draw(lower, in: shared)
    try draw(upper, in: shared)
    #expect(shared.evictionCount == 0)

    let largestOnly = makeAtlas()
    largestOnly.noteDrawableSize(width: pixelsPerLayer, height: 1, of: firstLayer)
    try draw(upper, in: largestOnly)
    try draw(lower, in: largestOnly)
    try draw(upper, in: largestOnly)
    #expect(largestOnly.evictionCount > 0)

    shared.noteDrawableSize(width: 2 * pixelsPerLayer, height: 1, of: firstLayer)
    shared.noteDrawablesRemoved(of: secondLayer)
    shared.noteDrawableSize(width: pixelsPerLayer, height: 1, of: thirdLayer)
    shared.noteDrawablesRemoved(of: thirdLayer)
    try draw([], in: shared)
    #expect(shared.colorBudget == wholePages(10 * pixelsPerLayer))
}

@MainActor
private struct TestAtlas {
    let atlas: GlyphAtlas
    let cache: GlyphBitmapCache
    let fontInstances: FontInstances
    let font = UIFont.systemFont(ofSize: 17)
    let scale = 2
    let pageSide = 96

    var pageBytes: Int {
        pageSide * pageSide
    }

    init(pageBudget: Int, sharingCacheWith other: TestAtlas? = nil) throws {
        let device = try #require(MTLCreateSystemDefaultDevice())
        fontInstances = other?.fontInstances ?? FontInstances()
        cache =
            other?.cache
            ?? GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 1 << 20)
        atlas = GlyphAtlas(
            device: device,
            cache: cache,
            grayBudget: pageBudget * pageSide * pageSide,
            colorBudget: 0,
            pageSide: pageSide
        )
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
