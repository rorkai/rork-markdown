package import Metal
import Synchronization

/// A frame that samples the atlas, from the start of its encoding until the GPU completes it.
///
/// Until ``noteCompleted()`` runs, every page that the frame sampled stays in the atlas.
/// ``GlyphAtlas/beginFrame(commandBuffer:)`` calls it from the command buffer's completed
/// handler.
package final class GlyphAtlasFrame: Sendable {
    /// The frame's number, which grows by one with each frame.
    package let serial: Int

    private let completions: FrameCompletions

    fileprivate init(serial: Int, completions: FrameCompletions) {
        self.serial = serial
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
}

/// Glyph bitmaps in Metal textures, which the atlas evicts a page at a time.
///
/// Every frame starts with ``beginFrame(commandBuffer:)``, and that is the only point where the
/// atlas evicts. It drops the pages used least recently until the gray and the color pages fit
/// their budgets, and it skips every page that a frame in flight still samples. While a frame is
/// encoded, ``entry(for:in:)`` copies the glyphs the atlas lacks into free space of a page. A
/// frame that needs more space than the budget allows gets new pages, and a later frame start
/// evicts back down. A glyph goes only into space that no frame in flight samples, so writing it
/// needs no synchronization with the GPU. New glyphs go into the newest few pages that still
/// have space, so placing a glyph takes the same time however many pages the atlas holds.
@MainActor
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

    /// The number of pages the atlas has evicted since it was created.
    package private(set) var evictionCount = 0

    /// The bytes of the pages that hold coverage of outline glyphs.
    package private(set) var grayAllocatedSize = 0

    /// The bytes of the pages that hold color glyphs.
    package private(set) var colorAllocatedSize = 0

    private let device: any MTLDevice
    private let cache: GlyphBitmapCache
    private let grayBudget: Int

    /// The bytes that color pages keep after a frame starts, a whole number of color pages.
    ///
    /// It starts at the value passed to the initializer, and ``beginFrame(commandBuffer:)``
    /// raises it from the sizes that ``noteDrawableSize(width:height:of:)`` records. It never
    /// shrinks.
    package private(set) var colorBudget: Int

    /// The pixels of one drawable of each layer that draws with the atlas, by the layer's identity.
    private var drawablePixels: [ObjectIdentifier: Int] = [:]
    private let pageSide: Int
    private let completions = FrameCompletions()
    private var pages: [Int: Page] = [:]
    private var openGrayPages: [Page] = []
    private var openColorPages: [Page] = []
    private var entries: [GlyphKey: Entry] = [:]
    private var nextPage = 0
    private var nextFrame = 0
    private var framesInFlight: Set<Int> = []
    private var pagesSampledByFrame: [Int: Set<Int>] = [:]
    private static let openPageLimit = 4

    /// Creates an empty atlas.
    ///
    /// - Parameters:
    ///   - device: The device that owns the textures.
    ///   - cache: The cache that hands over glyph bitmaps and learns which glyphs left the atlas,
    ///     including every glyph the atlas still holds when it is released.
    ///   - grayBudget: The bytes that gray pages keep after a frame starts.
    ///   - colorBudget: The fewest bytes that color pages keep after a frame starts, rounded up
    ///     to whole color pages. The drawables that ``noteDrawableSize(width:height:of:)``
    ///     records can raise it, and a few color glyphs of heading size fill a page well before
    ///     their bytes do.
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
        self.colorBudget = Self.wholePages(of: colorBudget, pageSide: pageSide)
        self.pageSide = pageSide
    }

    deinit {
        cache.noteEvicted(entries.keys)
    }

    /// Records the size of a layer's drawables, which the color budget counts from the next
    /// ``beginFrame(commandBuffer:)`` on.
    ///
    /// Layers that share the atlas draw in frames of their own, so the glyphs of all of them are
    /// the pages that their next frames sample again. A drawable full of distinct emoji at the
    /// largest text size needed 1.1 to 1.2 times its bytes in color pages, counted at 4 bytes a
    /// pixel as the pages store them. A frame start therefore raises the budget to 5 bytes for
    /// each pixel of one drawable of every recorded layer, rounded up to whole pages. The budget
    /// follows the drawables rather than the screen, so it also fits Split View, Stage Manager
    /// and an external display.
    ///
    /// - Parameters:
    ///   - width: The drawable's width in pixels.
    ///   - height: The drawable's height in pixels.
    ///   - layer: The identity of the layer. A later call for the same layer replaces its size,
    ///     and a size without pixels removes it.
    package func noteDrawableSize(width: Int, height: Int, of layer: ObjectIdentifier) {
        let (pixels, overflow) = width.multipliedReportingOverflow(by: height)
        guard width > 0, height > 0, !overflow else {
            drawablePixels[layer] = nil
            return
        }
        drawablePixels[layer] = pixels
    }

    /// Forgets the drawables of a layer that no longer draws with the atlas.
    ///
    /// The color budget stays as it is, and later frame starts no longer count the layer.
    ///
    /// - Parameter layer: The identity that the layer's sizes were recorded with.
    package func noteDrawablesRemoved(of layer: ObjectIdentifier) {
        drawablePixels[layer] = nil
    }

    /// Starts a frame whose command buffer tells the atlas when the GPU finishes it.
    ///
    /// The command buffer keeps the atlas, and with it every page the frame samples, alive until
    /// the GPU completes the buffer. A buffer made with
    /// `makeCommandBufferWithUnretainedReferences()` therefore never samples a released texture.
    ///
    /// Before it evicts, the frame start raises the color budget from the drawable sizes that
    /// ``noteDrawableSize(width:height:of:)`` recorded. Drawing starts after layout, so a layer
    /// that grows before another leaves in the same layout pass does not raise the budget to a
    /// sum that no frame draws.
    ///
    /// - Parameter commandBuffer: The command buffer that the frame's drawing goes into. Commit
    ///   it, or the pages that the frame samples stay in the atlas for good.
    /// - Returns: The frame to pass to ``entry(for:in:)``.
    package func beginFrame(commandBuffer: any MTLCommandBuffer) -> GlyphAtlasFrame {
        raiseColorBudget()
        let frame = beginFrame()
        commandBuffer.addCompletedHandler { [self] _ in
            withExtendedLifetime(self) {
                frame.noteCompleted()
            }
        }
        return frame
    }

    /// Starts a frame, and first evicts pages over the budget, least recently sampled first.
    ///
    /// Call ``GlyphAtlasFrame/noteCompleted()`` once the GPU finishes the frame. Until then, the
    /// pages that it sampled stay in the atlas. The frame does not keep the atlas or its textures
    /// alive, so keep a reference to the atlas until the GPU completes the frame. A page that no frame in flight sampled can be
    /// evicted, whatever order the frames complete in.
    package func beginFrame() -> GlyphAtlasFrame {
        for serial in completions.serials.withLock({ serials in
            defer { serials.removeAll() }
            return serials
        }) {
            framesInFlight.remove(serial)
            pagesSampledByFrame[serial] = nil
        }
        evict(isColor: false, toFit: grayBudget)
        evict(isColor: true, toFit: colorBudget)
        nextFrame += 1
        framesInFlight.insert(nextFrame)
        return GlyphAtlasFrame(serial: nextFrame, completions: completions)
    }

    private func raiseColorBudget() {
        var pixels = 0
        for value in drawablePixels.values {
            let (sum, overflow) = pixels.addingReportingOverflow(value)
            pixels = overflow ? Int.max : sum
        }
        let (bytes, overflow) = pixels.multipliedReportingOverflow(by: 5)
        colorBudget = max(
            colorBudget,
            Self.wholePages(of: overflow ? Int.max : bytes, pageSide: pageSide)
        )
    }

    private static func wholePages(of bytes: Int, pageSide: Int) -> Int {
        let pageBytes = pageSide * pageSide * 4
        guard bytes > 0, pageBytes > 0 else {
            return max(0, bytes)
        }
        let pages = bytes / pageBytes + (bytes % pageBytes == 0 ? 0 : 1)
        let (rounded, overflow) = pages.multipliedReportingOverflow(by: pageBytes)
        return overflow ? Int.max : rounded
    }

    /// Returns where a glyph lies in the atlas, and copies its bitmap in if the atlas lacks it.
    ///
    /// The page that holds the glyph stays in the atlas until `frame` completes. Pass a frame that
    /// this atlas's ``beginFrame()`` or ``beginFrame(commandBuffer:)`` returned, because the
    /// atlas tells its frames apart only by their serial numbers.
    ///
    /// - Returns: The entry, or `nil` if the glyph's font is unknown, its bitmap is too large, or
    ///   Core Graphics or Metal cannot allocate the memory it needs. After `nil`, a later call
    ///   tries again.
    package func entry(for key: GlyphKey, in frame: GlyphAtlasFrame) -> Entry? {
        if let entry = entries[key] {
            if let identifier = entry.page, let page = pages[identifier] {
                noteSampled(page, by: frame)
            }
            return entry
        }
        guard let bitmap = cache.take(key) else {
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
            cache.noteEvicted([key])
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
        page.noteSampled(by: frame)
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
            height: pageHeight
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

    private func evict(isColor: Bool, toFit budget: Int) {
        guard (isColor ? colorAllocatedSize : grayAllocatedSize) > budget else {
            return
        }
        let pinned = framesInFlight.reduce(into: Set<Int>()) { pinned, serial in
            pinned.formUnion(pagesSampledByFrame[serial] ?? [])
        }
        let candidates = pages.values
            .filter { $0.isColor == isColor && !pinned.contains($0.identifier) }
            .sorted { $0.lastFrame < $1.lastFrame }
        for page in candidates where (isColor ? colorAllocatedSize : grayAllocatedSize) > budget {
            pages[page.identifier] = nil
            openGrayPages.removeAll { $0 === page }
            openColorPages.removeAll { $0 === page }
            for key in page.keys {
                entries[key] = nil
            }
            cache.noteEvicted(page.keys)
            if isColor {
                colorAllocatedSize -= page.bytes
            } else {
                grayAllocatedSize -= page.bytes
            }
            evictionCount += 1
        }
    }
}

/// One texture of the atlas, filled in rows from the top.
@MainActor
private final class Page {
    let identifier: Int
    let texture: any MTLTexture
    let isColor: Bool
    let width: Int
    let height: Int
    var keys: [GlyphKey] = []
    private(set) var lastFrame = 0
    private var rows: [Row] = []
    private var nextRowY = 0

    /// A row of bitmaps with the same height bucket, filled from the left.
    private struct Row {
        var y: Int
        var height: Int
        var nextX: Int
    }

    init(identifier: Int, texture: any MTLTexture, isColor: Bool, width: Int, height: Int) {
        self.identifier = identifier
        self.texture = texture
        self.isColor = isColor
        self.width = width
        self.height = height
    }

    var bytes: Int {
        width * height * (isColor ? 4 : 1)
    }

    /// Records that a frame samples the page, without moving the page's last frame back when an
    /// older frame samples it after a newer one.
    func noteSampled(by frame: GlyphAtlasFrame) {
        lastFrame = max(lastFrame, frame.serial)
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
