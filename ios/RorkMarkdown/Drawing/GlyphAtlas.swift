package import Metal
import Synchronization

/// A frame that samples the atlas, from the start of its encoding until the GPU completes it.
///
/// Until ``noteCompleted()`` runs, every page that the frame sampled stays in the atlas.
/// ``GlyphAtlas/beginFrame(commandBuffer:turn:)`` calls it from the command buffer's completed
/// handler.
package final class GlyphAtlasFrame: Sendable {
    /// The frame's number, which grows by one with each frame.
    package let serial: Int

    /// The number of the rendered frame that the frame draws in, or `nil` if the frame only
    /// measures glyphs.
    fileprivate let renderedFrame: Int?

    private let completions: FrameCompletions

    fileprivate init(serial: Int, renderedFrame: Int?, completions: FrameCompletions) {
        self.serial = serial
        self.renderedFrame = renderedFrame
        self.completions = completions
    }

    /// Records that the GPU finished the frame.
    ///
    /// Call it once, from any thread.
    package func noteCompleted() {
        completions.serials.withLock { $0.append(serial) }
    }
}

/// The frames that completed since the atlas last looked, which completed handlers add to.
private final class FrameCompletions: Sendable {
    let serials = Mutex<[Int]>([])

    /// Whether an eviction waits for frames in flight, so the next completed command buffer
    /// schedules it on the render actor.
    let isEvictionWaiting = Mutex(false)
}

/// The bitmaps of glyphs, task boxes and bullets in Metal textures, which the atlas evicts a page
/// at a time.
///
/// The gray and the color pages each have a budget, and the atlas goes over it for as long as
/// frames keep drawing from the extra pages. The atlas counts rendered frames, and all frames
/// that share a turn number count as one. A frame start evicts only pages that no frame has drawn from
/// for ``unusedFrameLimit`` rendered frames, least recently drawn first, and it stops once the
/// pages fit their budget. A screen that needs more pages than the budget therefore keeps all of
/// them. Rendered frames stop while the app is idle, so call ``evictToBudget()`` on a memory
/// warning and when the app moves to the background. It evicts regardless of age. No eviction
/// ever drops a page that a frame in flight still samples.
///
/// While a frame is encoded, ``entry(for:in:)`` copies the glyphs the atlas lacks into free space
/// of a page. A glyph goes only into space that no frame in flight samples, so writing it needs
/// no synchronization with the GPU. New glyphs go into the newest few pages that still have
/// space, so placing a glyph takes the same time however many pages the atlas holds.
@TextRenderActor
package final class GlyphAtlas {
    /// Where a glyph's bitmap lies in the atlas.
    package struct Entry: Sendable {
        /// The identifier of the page that holds the bitmap, or `nil` for a glyph without ink.
        ///
        /// The atlas never gives an identifier to a second page.
        package var page: Int?

        /// The column of the bitmap's left edge in its page, in pixels.
        package var x: Int

        /// The row of the bitmap's top edge in its page, in pixels.
        package var y: Int

        /// The bitmap's size and where it goes relative to the glyph's origin.
        package var metrics: GlyphMetrics
    }

    /// The number of rendered frames that a page over the budget stays unused before a frame
    /// start evicts it.
    package static let unusedFrameLimit = 120

    /// The number of pages the atlas has evicted since it was created.
    package private(set) var evictionCount = 0

    /// The number of glyphs, task boxes and bullets that ``entry(for:in:)`` returned `nil` for since
    /// the atlas was created, because they had no bitmap or Metal did not create a page for them.
    package private(set) var failedGlyphs = 0

    /// The bytes of the pages that hold coverage of outline glyphs.
    package private(set) var grayAllocatedSize = 0

    /// The bytes of the pages that hold color glyphs.
    package private(set) var colorAllocatedSize = 0

    private let device: any MTLDevice
    private let cache: GlyphBitmapCache
    private let grayBudget: Int
    private let colorBudget: Int
    private let pageSide: Int
    private let completions = FrameCompletions()
    private var pages: [Int: Page] = [:]
    private var openGrayPages: [Page] = []
    private var openColorPages: [Page] = []
    private var entries: [AtlasKey: Entry] = [:]
    private var nextPage = 0
    private var nextFrame = 0
    private var renderedFrameCount = 0
    private var lastRenderedTurn: UInt64?
    private var framesInFlight: Set<Int> = []

    /// The frames in flight that sampled pages ``evictToBudget()`` had to keep.
    private var framesBlockingEviction: Set<Int> = []
    private var pagesSampledByFrame: [Int: Set<Int>] = [:]
    private static let openPageLimit = 4

    /// Creates an empty atlas.
    ///
    /// - Parameters:
    ///   - device: The device that owns the textures.
    ///   - cache: The cache that hands over glyph bitmaps and learns which glyphs left the atlas,
    ///     including every glyph the atlas still holds when it is released.
    ///   - grayBudget: The bytes of gray pages above which the atlas evicts unused pages.
    ///   - colorBudget: The bytes of color pages above which the atlas evicts unused pages.
    ///   - pageSide: The width and height of a page in pixels. A glyph wider or taller than that
    ///     gets a page of exactly its own width and height.
    package init(
        device: any MTLDevice,
        cache: GlyphBitmapCache,
        grayBudget: Int = 4 << 20,
        colorBudget: Int = 8 << 20,
        pageSide: Int = 512
    ) {
        self.device = device
        self.cache = cache
        self.grayBudget = grayBudget
        self.colorBudget = colorBudget
        self.pageSide = pageSide
    }

    deinit {
        cache.noteEvicted(entries.keys.compactMap(\.glyph))
    }

    /// Starts a frame, and tells the atlas when the GPU finishes it through its command buffer.
    ///
    /// The command buffer keeps the atlas, and with it every page the frame samples, alive until
    /// the GPU completes the buffer. A buffer made with
    /// `makeCommandBufferWithUnretainedReferences()` therefore never samples a released texture.
    ///
    /// - Parameters:
    ///   - commandBuffer: The command buffer that the frame's drawing goes into. Commit it, or the
    ///     pages that the frame samples stay in the atlas for good.
    ///   - turn: The rendered frame that the frame belongs to. Frames with the same number count
    ///     as one rendered frame.
    /// - Returns: The frame to pass to ``entry(for:in:)``.
    package func beginFrame(commandBuffer: any MTLCommandBuffer, turn: UInt64) -> GlyphAtlasFrame {
        let frame = beginFrame(turn: turn)
        commandBuffer.addCompletedHandler { [self] _ in
            frame.noteCompleted()
            let schedulesEviction = completions.isEvictionWaiting.withLock { isWaiting in
                defer { isWaiting = false }
                return isWaiting
            }
            if schedulesEviction {
                Task { @TextRenderActor in
                    evictOnceBlockingFramesComplete()
                }
            }
        }
        return frame
    }

    /// Starts a frame, and first evicts pages that frames stopped drawing from.
    ///
    /// The first frame in a turn starts a new rendered frame, and later frames in the same turn
    /// belong to it. Every page that the frame samples counts as drawn in that rendered frame.
    ///
    /// Call ``GlyphAtlasFrame/noteCompleted()`` once the GPU finishes the frame. Until then, the
    /// pages that it sampled stay in the atlas. The frame does not keep the atlas or its textures
    /// alive, so keep a reference to the atlas until the GPU completes the frame. A page that no
    /// frame in flight sampled can be evicted, whatever order the frames complete in.
    ///
    /// - Parameter turn: The rendered frame that the frame belongs to. Frames with the same
    ///   number count as one rendered frame.
    /// - Returns: The frame to pass to ``entry(for:in:)``.
    package func beginFrame(turn: UInt64) -> GlyphAtlasFrame {
        if turn != lastRenderedTurn {
            renderedFrameCount += 1
            lastRenderedTurn = turn
        }
        return beginFrame(renderedFrame: renderedFrameCount)
    }

    /// Starts a frame that only measures glyphs, and first evicts pages that frames stopped
    /// drawing from.
    ///
    /// The frame copies the glyphs that the atlas lacks into pages as a drawing frame does, but
    /// sampling a page does not count as drawing from it. A page that holds only glyphs that no
    /// frame draws therefore leaves the atlas like any page that frames stopped drawing from.
    /// Call ``GlyphAtlasFrame/noteCompleted()`` once the measurement ends.
    package func beginFrame() -> GlyphAtlasFrame {
        beginFrame(renderedFrame: nil)
    }

    /// Evicts pages until the gray and the color pages fit their budgets, however recently frames
    /// drew from them.
    ///
    /// Call it when the system warns that memory is low and when the app moves to the background,
    /// because no rendered frames age the pages while the app is idle. Pages that a frame in
    /// flight samples stay until then. If they keep the atlas over a budget, the atlas evicts
    /// again on the render actor once the command buffers of all frames now in flight complete.
    package func evictToBudget() {
        noteCompletedFrames()
        evictToBudgetRegardlessOfAge()
        framesBlockingEviction = isOverBudget ? framesInFlight : []
        evictOnceBlockingFramesComplete()
    }

    private var isOverBudget: Bool {
        grayAllocatedSize > grayBudget || colorAllocatedSize > colorBudget
    }

    private func evictToBudgetRegardlessOfAge() {
        evict(isColor: false, toFit: grayBudget, unusedFor: 0)
        evict(isColor: true, toFit: colorBudget, unusedFor: 0)
    }

    /// Evicts down to the budgets if every frame that blocked ``evictToBudget()`` has completed,
    /// and otherwise waits for the next completed command buffer.
    ///
    /// The method marks the eviction as waiting before it reads the completed frames, so a frame
    /// that completes in between still schedules it.
    private func evictOnceBlockingFramesComplete() {
        guard !framesBlockingEviction.isEmpty else {
            return
        }
        completions.isEvictionWaiting.withLock { $0 = true }
        noteCompletedFrames()
        framesBlockingEviction.formIntersection(framesInFlight)
        guard framesBlockingEviction.isEmpty else {
            return
        }
        completions.isEvictionWaiting.withLock { $0 = false }
        evictToBudgetRegardlessOfAge()
    }

    private func beginFrame(renderedFrame: Int?) -> GlyphAtlasFrame {
        noteCompletedFrames()
        evict(isColor: false, toFit: grayBudget, unusedFor: Self.unusedFrameLimit)
        evict(isColor: true, toFit: colorBudget, unusedFor: Self.unusedFrameLimit)
        nextFrame += 1
        framesInFlight.insert(nextFrame)
        return GlyphAtlasFrame(
            serial: nextFrame,
            renderedFrame: renderedFrame,
            completions: completions
        )
    }

    private func noteCompletedFrames() {
        for serial in completions.serials.withLock({ serials in
            defer { serials.removeAll() }
            return serials
        }) {
            framesInFlight.remove(serial)
            pagesSampledByFrame[serial] = nil
        }
    }

    /// Returns where a glyph lies in the atlas, and copies its bitmap in if the atlas lacks it.
    ///
    /// The page that holds the glyph stays in the atlas until `frame` completes. Pass a frame that
    /// this atlas started, because the atlas tells its frames apart only by their serial numbers.
    ///
    /// - Returns: The entry, or `nil` if the glyph's font is unknown, its bitmap is too large, or
    ///   Core Graphics or Metal cannot allocate the memory it needs. After `nil`, a later call
    ///   tries again.
    package func entry(for key: GlyphKey, in frame: GlyphAtlasFrame) -> Entry? {
        entry(for: .glyph(key), in: frame) { cache.take(key) }
    }

    /// Returns where a task box, a check mark or a bullet lies in the atlas, and rasterizes its
    /// bitmap into a page if the atlas lacks it.
    ///
    /// The page that holds the bitmap stays in the atlas until `frame` completes. Pass a frame that
    /// this atlas started.
    ///
    /// - Returns: The entry, or `nil` if the bitmap is too large, or Core Graphics or Metal
    ///   cannot allocate the memory it needs. After `nil`, a later call tries again.
    package func entry(for key: ListMarkerKey, in frame: GlyphAtlasFrame) -> Entry? {
        entry(for: .listMarker(key), in: frame) { GlyphRasterizer.bitmap(for: key) }
    }

    private func entry(
        for key: AtlasKey,
        in frame: GlyphAtlasFrame,
        bitmap makeBitmap: () -> GlyphBitmap?
    ) -> Entry? {
        if let entry = entries[key] {
            if let identifier = entry.page, let page = pages[identifier] {
                noteSampled(page, by: frame)
            }
            return entry
        }
        guard let bitmap = makeBitmap() else {
            failedGlyphs += 1
            return nil
        }
        let metrics = bitmap.metrics
        guard metrics.width > 0, metrics.height > 0 else {
            let entry = Entry(page: nil, x: 0, y: 0, metrics: metrics)
            entries[key] = entry
            return entry
        }
        guard
            let (page, x, y) = space(
                width: metrics.width,
                height: metrics.height,
                isColor: metrics.isColor
            )
        else {
            if let glyph = key.glyph {
                cache.noteEvicted([glyph])
            }
            failedGlyphs += 1
            return nil
        }
        page.texture.replace(
            region: MTLRegionMake2D(x, y, metrics.width, metrics.height),
            mipmapLevel: 0,
            withBytes: bitmap.pixels,
            bytesPerRow: bitmap.bytesPerRow
        )
        page.keys.append(key)
        noteSampled(page, by: frame)
        let entry = Entry(page: page.identifier, x: x, y: y, metrics: metrics)
        entries[key] = entry
        return entry
    }

    /// Returns the texture of a page that a frame samples, or `nil` if the atlas evicted the page.
    ///
    /// Call it for each page that a frame's vertices sample, including vertices that the frame
    /// reuses from an earlier frame. The page then stays in the atlas until `frame` completes,
    /// and it counts as used by `frame` when the atlas picks pages to evict. Pass a frame that
    /// this atlas started.
    package func texture(
        forPage identifier: Int,
        in frame: GlyphAtlasFrame
    ) -> (any MTLTexture)? {
        guard let page = pages[identifier] else {
            return nil
        }
        noteSampled(page, by: frame)
        return page.texture
    }

    private func noteSampled(_ page: Page, by frame: GlyphAtlasFrame) {
        if let renderedFrame = frame.renderedFrame {
            page.noteDrawn(in: renderedFrame)
        }
        if framesInFlight.contains(frame.serial) {
            pagesSampledByFrame[frame.serial, default: []].insert(page.identifier)
        }
    }

    private func space(width: Int, height: Int, isColor: Bool) -> (Page, Int, Int)? {
        for page in (isColor ? openColorPages : openGrayPages).reversed() {
            if let (x, y) = page.allocate(width: width, height: height) {
                return (page, x, y)
            }
        }
        let isShared = width <= pageSide && height <= pageSide
        let pageWidth = isShared ? pageSide : width
        let pageHeight = isShared ? pageSide : height
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: isColor ? .bgra8Unorm : .r8Unorm,
            width: pageWidth,
            height: pageHeight,
            mipmapped: false
        )
        descriptor.usage = .shaderRead
        descriptor.storageMode = .shared
        guard let texture = device.makeTexture(descriptor: descriptor) else {
            return nil
        }
        nextPage += 1
        let page = Page(
            identifier: nextPage,
            texture: texture,
            isColor: isColor,
            width: pageWidth,
            height: pageHeight,
            renderedFrame: renderedFrameCount
        )
        pages[page.identifier] = page
        if isColor {
            colorAllocatedSize += page.bytes
        } else {
            grayAllocatedSize += page.bytes
        }
        if isShared {
            if isColor {
                openColorPages = Array((openColorPages + [page]).suffix(Self.openPageLimit))
            } else {
                openGrayPages = Array((openGrayPages + [page]).suffix(Self.openPageLimit))
            }
        }
        guard let (x, y) = page.allocate(width: width, height: height) else {
            return nil
        }
        return (page, x, y)
    }

    private func evict(isColor: Bool, toFit budget: Int, unusedFor frameCount: Int) {
        guard (isColor ? colorAllocatedSize : grayAllocatedSize) > budget else {
            return
        }
        let pinned = framesInFlight.reduce(into: Set<Int>()) { pinned, serial in
            pinned.formUnion(pagesSampledByFrame[serial] ?? [])
        }
        let candidates = pages.values
            .filter {
                $0.isColor == isColor && !pinned.contains($0.identifier)
                    && renderedFrameCount - $0.lastDrawnFrame >= frameCount
            }
            .sorted { ($0.lastDrawnFrame, $0.identifier) < ($1.lastDrawnFrame, $1.identifier) }
        for page in candidates where (isColor ? colorAllocatedSize : grayAllocatedSize) > budget {
            pages[page.identifier] = nil
            openGrayPages.removeAll { $0 === page }
            openColorPages.removeAll { $0 === page }
            for key in page.keys {
                entries[key] = nil
            }
            cache.noteEvicted(page.keys.compactMap(\.glyph))
            if isColor {
                colorAllocatedSize -= page.bytes
            } else {
                grayAllocatedSize -= page.bytes
            }
            evictionCount += 1
        }
    }
}

/// Identifies a bitmap in the atlas, which the glyph bitmap cache hands over for a glyph and the
/// atlas rasterizes itself for a task box or a bullet.
private enum AtlasKey: Hashable {
    case glyph(GlyphKey)
    case listMarker(ListMarkerKey)

    var glyph: GlyphKey? {
        guard case .glyph(let key) = self else {
            return nil
        }
        return key
    }
}

/// One texture of the atlas, filled in rows from the top.
@TextRenderActor
private final class Page {
    let identifier: Int
    let texture: any MTLTexture
    let isColor: Bool
    let width: Int
    let height: Int
    var keys: [AtlasKey] = []

    /// The last rendered frame that drew from the page, or the one in which the atlas created it.
    private(set) var lastDrawnFrame: Int
    private var rows: [Row] = []
    private var nextRowY = 0

    /// A row of bitmaps with the same height bucket, filled from the left.
    private struct Row {
        var y: Int
        var height: Int
        var nextX: Int
    }

    init(
        identifier: Int,
        texture: any MTLTexture,
        isColor: Bool,
        width: Int,
        height: Int,
        renderedFrame: Int
    ) {
        self.identifier = identifier
        self.texture = texture
        self.isColor = isColor
        self.width = width
        self.height = height
        lastDrawnFrame = renderedFrame
    }

    var bytes: Int {
        width * height * (isColor ? 4 : 1)
    }

    /// Records that a rendered frame draws from the page, without moving the page's last drawn
    /// frame back when an older frame draws from it after a newer one.
    func noteDrawn(in renderedFrame: Int) {
        lastDrawnFrame = max(lastDrawnFrame, renderedFrame)
    }

    func allocate(width: Int, height: Int) -> (Int, Int)? {
        for index in rows.indices
        where rows[index].height >= height && rows[index].height * 3 <= height * 4
            && rows[index].nextX + width <= self.width
        {
            let x = rows[index].nextX
            rows[index].nextX += width
            return (x, rows[index].y)
        }
        guard nextRowY + height <= self.height, width <= self.width else {
            return nil
        }
        let row = Row(y: nextRowY, height: height, nextX: width)
        rows.append(row)
        nextRowY += height
        return (0, row.y)
    }
}
