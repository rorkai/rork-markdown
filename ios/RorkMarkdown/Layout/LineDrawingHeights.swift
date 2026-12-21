package import CoreGraphics

/// The heights that each line of a unit draws over, which find the lines that draw into a band
/// without visiting every line.
///
/// The heights of a line need not grow with its index, because the ink of a line can reach above
/// the lines before it or below the lines after it. The search therefore keeps the lowest bottom of
/// the lines up to each index and the highest top of the lines from each index on, which do grow
/// with the index.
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
    /// - Parameter band: Heights in the coordinates of the lines.
    /// - Returns: The run of line indices, which is empty when no line draws into the band.
    package func lines(drawingIn band: Range<CGFloat>) -> Range<Int> {
        var first = lowestBottoms.partitioningIndex { $0 > band.lowerBound }
        var end = highestTops.partitioningIndex { $0 >= band.upperBound }
        while first < end, !draws(line: first, into: band) {
            first += 1
        }
        while end > first, !draws(line: end - 1, into: band) {
            end -= 1
        }
        return first..<max(first, end)
    }

    private func draws(line: Int, into band: Range<CGFloat>) -> Bool {
        bottoms[line] > band.lowerBound && tops[line] < band.upperBound
    }
}
