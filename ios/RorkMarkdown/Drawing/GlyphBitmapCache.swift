import CoreText
import Synchronization
package import UIKit

/// The font instances that glyph keys identify by number, so that a key stays small.
package final class FontInstances: Sendable {
    private struct State {
        var identifiers: [SharedFont: UInt32] = [:]
        var fonts: [UIFont] = []
    }

    private let state = Mutex(State())

    /// Creates an empty table.
    package init() {}

    /// Returns a font's identifier, and gives the font the next free one the first time.
    package func identifier(for font: UIFont) -> UInt32 {
        let shared = SharedFont(font)
        return state.withLock { state in
            if let identifier = state.identifiers[shared] {
                return identifier
            }
            let identifier = UInt32(state.fonts.count)
            state.identifiers[shared] = identifier
            state.fonts.append(font)
            return identifier
        }
    }

    /// Returns the font with an identifier, or `nil` if this table never gave the identifier out.
    package func font(for identifier: UInt32) -> UIFont? {
        state.withLock { state in
            Int(identifier) < state.fonts.count ? state.fonts[Int(identifier)] : nil
        }
    }
}

/// Glyph bitmaps that layout workers rasterize ahead of time, so the main thread only copies them.
///
/// A worker calls ``prefetch(_:)`` with the glyphs it laid out. The main thread calls ``take(_:)``
/// when a frame needs a glyph that the atlas lacks, and ``noteEvicted(_:)`` when the atlas
/// drops glyphs. A prefetched bitmap stays in the cache until the main thread takes it. If the
/// prefetched bitmaps hold more bytes than the limit, the cache discards the oldest. A bitmap
/// larger than the whole limit is not kept, so it never pushes out the others. The main thread
/// then rasterizes such a glyph itself if a frame needs it.
package final class GlyphBitmapCache: Sendable {
    /// A prefetched bitmap and its neighbors in the order the bitmaps arrived.
    private struct Entry {
        var bitmap: GlyphBitmap
        var older: GlyphKey?
        var newer: GlyphKey?
    }

    private struct State {
        var prefetched: [GlyphKey: Entry] = [:]
        var oldest: GlyphKey?
        var newest: GlyphKey?
        var totalCost = 0
        var rasterizing: Set<GlyphKey> = []
        var atlasCounts: [GlyphKey: Int] = [:]
        var rasterizedOnMainThreadCount = 0

        mutating func insert(_ bitmap: GlyphBitmap, for key: GlyphKey) {
            prefetched[key] = Entry(bitmap: bitmap, older: newest, newer: nil)
            if let newest {
                prefetched[newest]?.newer = key
            } else {
                oldest = key
            }
            newest = key
            totalCost += bitmap.pixels.count
        }

        mutating func remove(_ key: GlyphKey) -> GlyphBitmap? {
            guard let entry = prefetched.removeValue(forKey: key) else {
                return nil
            }
            if let older = entry.older {
                prefetched[older]?.newer = entry.newer
            } else {
                oldest = entry.newer
            }
            if let newer = entry.newer {
                prefetched[newer]?.older = entry.older
            } else {
                newest = entry.older
            }
            totalCost -= entry.bitmap.pixels.count
            return entry.bitmap
        }

        mutating func releaseFromAtlas(_ key: GlyphKey) {
            guard let count = atlasCounts[key] else {
                return
            }
            atlasCounts[key] = count > 1 ? count - 1 : nil
        }
    }

    private let state = Mutex(State())
    private let fontInstances: FontInstances
    private let totalCostLimit: Int

    /// Creates an empty cache.
    ///
    /// - Parameters:
    ///   - fontInstances: The fonts that the keys identify.
    ///   - totalCostLimit: The most bytes of prefetched bitmaps the cache holds. The empty
    ///     bitmap of a glyph without ink counts as zero bytes. While a call to ``prefetch(_:)``
    ///     discards older bitmaps to make room, the cache also holds the bitmap it just added.
    package init(fontInstances: FontInstances, totalCostLimit: Int) {
        self.fontInstances = fontInstances
        self.totalCostLimit = totalCostLimit
    }

    /// The number of bitmaps that ``take(_:)`` rasterized because no worker had prefetched them.
    package var rasterizedOnMainThreadCount: Int {
        state.withLock { $0.rasterizedOnMainThreadCount }
    }

    /// The number of prefetched bitmaps that the main thread has not taken yet.
    package var prefetchedCount: Int {
        state.withLock { $0.prefetched.count }
    }

    /// The most older bitmaps that ``prefetch(_:)`` discards each time it holds the lock.
    private static let discardsPerLock = 64

    /// Rasterizes the glyphs that are neither prefetched nor in the atlas.
    ///
    /// Call it off the main thread. Two concurrent calls never rasterize the same glyph at the
    /// same time, but they can one after the other if the cache cannot keep its bitmap. Each
    /// bitmap becomes available to ``take(_:)`` as soon as it is rasterized. The cache adds it
    /// first and then discards the oldest bitmaps until the total is back within the limit,
    /// at most 64 each time the call holds the cache's lock, so ``take(_:)`` never waits for a
    /// long list of bitmaps. The call rasterizes each glyph at most once, however often its key
    /// repeats, even if the cache discards its bitmap or cannot keep it. A later call
    /// rasterizes it again.
    package func prefetch(_ keys: some Sequence<GlyphKey>) {
        var attempted: Set<GlyphKey> = []
        for key in keys where !attempted.contains(key) {
            let isClaimed = state.withLock { state in
                guard
                    state.prefetched[key] == nil, state.atlasCounts[key] == nil,
                    !state.rasterizing.contains(key)
                else {
                    return false
                }
                state.rasterizing.insert(key)
                return true
            }
            guard isClaimed else {
                continue
            }
            attempted.insert(key)
            let bitmap = rasterize(key)
            let isAdded = state.withLock { state in
                state.rasterizing.remove(key)
                guard
                    let bitmap, bitmap.pixels.count <= totalCostLimit,
                    state.atlasCounts[key] == nil, state.prefetched[key] == nil
                else {
                    return false
                }
                state.insert(bitmap, for: key)
                return true
            }
            var isWithinLimit = !isAdded
            while !isWithinLimit {
                isWithinLimit = state.withLock { state in
                    var discarded = 0
                    while state.totalCost > totalCostLimit, discarded < Self.discardsPerLock,
                        let oldest = state.oldest, oldest != key
                    {
                        _ = state.remove(oldest)
                        discarded += 1
                    }
                    return state.totalCost <= totalCostLimit || state.oldest == key
                }
            }
        }
    }

    /// Removes and returns a glyph's bitmap for the atlas, and rasterizes it now if no worker did.
    ///
    /// From this call on, the cache treats the glyph as in an atlas and does not prefetch it
    /// again until ``noteEvicted(_:)`` names it once for each call that returned a bitmap.
    ///
    /// - Returns: The bitmap, or `nil` if the key's font is unknown or
    ///   ``GlyphRasterizer/bitmap(of:in:subpixelPosition:imageSubpixelPosition:scale:)`` returns
    ///   `nil` for the glyph. That covers a bitmap that is too large and a graphics context that
    ///   Core Graphics cannot create. After `nil`, the cache drops only the claim that this call
    ///   made, so a later call tries again. A glyph that another atlas took stays out of
    ///   prefetching.
    package func take(_ key: GlyphKey) -> GlyphBitmap? {
        let prefetched = state.withLock { state -> GlyphBitmap? in
            state.atlasCounts[key, default: 0] += 1
            return state.remove(key)
        }
        if let prefetched {
            return prefetched
        }
        let bitmap = rasterize(key)
        state.withLock { state in
            if bitmap == nil {
                state.releaseFromAtlas(key)
            } else {
                state.rasterizedOnMainThreadCount += 1
            }
        }
        return bitmap
    }

    /// Records that an atlas dropped glyphs, so that workers can prefetch them again.
    ///
    /// Each key undoes one call to ``take(_:)`` that returned a bitmap. A glyph that two atlases
    /// took stays out of prefetching until both drop it.
    package func noteEvicted(_ keys: some Sequence<GlyphKey>) {
        let keys = Array(keys)
        state.withLock { state in
            for key in keys {
                state.releaseFromAtlas(key)
            }
        }
    }

    private func rasterize(_ key: GlyphKey) -> GlyphBitmap? {
        guard let font = fontInstances.font(for: key.fontInstance) else {
            return nil
        }
        return GlyphRasterizer.bitmap(
            of: key.glyph,
            in: font as CTFont,
            subpixelPosition: key.subpixelPosition,
            imageSubpixelPosition: key.imageSubpixelPosition,
            scale: CGFloat(key.scale)
        )
    }
}
