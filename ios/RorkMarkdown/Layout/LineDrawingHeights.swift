package import CoreGraphics

/// The heights that each line of a unit draws over, which find the lines that draw into a band
/// with two binary searches.
///
/// The heights of a line need not grow with its index, because the ink of a line can reach above
/// the lines before it or below the lines after it. The search therefore keeps the lowest bottom of
/// the lines up to each index and the highest top of the lines from each index on, which do grow
/// with the index. The searches visit the lines near the band, and also the lines that the ink of
/// another line reaches across into the band.
package struct LineDrawingHeights: Sendable {
    private let tops: [CGFloat]
    private let bottoms: [CGFloat]
    private let lowestBottoms: [CGFloat]
    private let highestTops: [CGFloat]

    /// Keeps the heights of each line.
    ///
    /// - Parameters:
    ///   - tops: Where each line starts to draw, in the order of the lines.
    ///   - bottoms: Where each line stops drawing, as many as `tops`.
    package init(tops: [CGFloat], bottoms: [CGFloat]) {
        precondition(tops.count == bottoms.count)
        self.tops = tops
        self.bottoms = bottoms
        var lowest = -CGFloat.infinity
        lowestBottoms = bottoms.map { bottom in
            lowest = max(lowest, bottom)
            return lowest
        }
        var highest = CGFloat.infinity
        highestTops = tops.reversed().map { top in
            highest = min(highest, top)
            return highest
        }.reversed()
    }

    /// The bytes that the heights take, 32 for each line.
    package var byteCount: Int {
        32 * tops.count
    }

    /// Returns the run of lines from the first to the last that draws into a band, where a line
    /// draws into the band if its bottom lies below the band's top and its top above the band's
    /// bottom.
    ///
    /// The heights of each line add to `top` before they meet the band, so a line lies on the
    /// same side of each edge as when the caller adds them itself.
    ///
    /// - Parameters:
    ///   - band: Heights in the coordinates that `top` is in.
    ///   - top: The height of the top of the lines' unit.
    /// - Returns: The run of line indices, which is empty when no line draws into the band.
    package func lines(drawingIn band: Range<CGFloat>, placedAt top: CGFloat) -> Range<Int> {
        var first = lowestBottoms.partitioningIndex { top + $0 > band.lowerBound }
        var end = highestTops.partitioningIndex { top + $0 >= band.upperBound }
        while first < end, !draws(line: first, into: band, placedAt: top) {
            first += 1
        }
        while end > first, !draws(line: end - 1, into: band, placedAt: top) {
            end -= 1
        }
        return first..<max(first, end)
    }

    private func draws(line: Int, into band: Range<CGFloat>, placedAt top: CGFloat) -> Bool {
        top + bottoms[line] > band.lowerBound && top + tops[line] < band.upperBound
    }
}
