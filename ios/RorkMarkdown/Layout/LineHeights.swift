package import CoreGraphics

/// Finds the lines of a fragment that reach into a band of heights.
///
/// The heights of a line need not grow with its index, because the ink of a line can reach above
/// the lines before it or below the lines after it. A fragment with more than 32 lines therefore
/// keeps the lowest bottom of the lines up to the end of each stretch of 32 lines, and the highest
/// top of the lines from its start on, which do grow. Two binary searches find the stretches where
/// a search begins, and it then asks the caller for the heights of single lines. It visits the
/// lines near the band, and also those that the ink of another line reaches across into the band.
package struct LineHeights: Sendable {
    /// The number of lines in each stretch but the last.
    private static let stretchLength = 32

    private let lineCount: Int

    /// The lowest bottom up to the end of each stretch, or nothing in a fragment of one stretch.
    private let lowestBottoms: [CGFloat]

    /// The highest top from the start of each stretch on, or nothing in a fragment of one stretch.
    private let highestTops: [CGFloat]

    /// Reads the heights of the lines of a fragment with more than one stretch.
    ///
    /// - Parameters:
    ///   - lineCount: The number of lines.
    ///   - heights: Returns the heights of the line at an index.
    package init(lineCount: Int, heights: (Int) -> Range<CGFloat>) {
        self.lineCount = lineCount
        let stretchCount = (lineCount + Self.stretchLength - 1) / Self.stretchLength
        guard stretchCount > 1 else {
            lowestBottoms = []
            highestTops = []
            return
        }
        var bottoms = [CGFloat](repeating: -.infinity, count: stretchCount)
        var tops = [CGFloat](repeating: .infinity, count: stretchCount)
        for line in 0..<lineCount {
            let heights = heights(line)
            let stretch = line / Self.stretchLength
            bottoms[stretch] = max(bottoms[stretch], heights.upperBound)
            tops[stretch] = min(tops[stretch], heights.lowerBound)
        }
        for stretch in 1..<stretchCount {
            bottoms[stretch] = max(bottoms[stretch], bottoms[stretch - 1])
            let opposite = stretchCount - 1 - stretch
            tops[opposite] = min(tops[opposite], tops[opposite + 1])
        }
        lowestBottoms = bottoms
        highestTops = tops
    }

    /// The bytes that the heights take.
    package var byteCount: Int {
        2 * MemoryLayout<CGFloat>.stride * lowestBottoms.count
    }

    /// Returns the run of lines from the first to the last that reaches into a band, where a line
    /// reaches into the band if its bottom lies below the band's top and its top above the band's
    /// bottom.
    ///
    /// The heights of each line add to `top` before they meet the band, so a line lies on the
    /// same side of each edge as when the caller adds them itself.
    ///
    /// - Parameters:
    ///   - band: Heights in the coordinates that `top` is in.
    ///   - top: The height of the top of the lines' fragment.
    ///   - heights: Returns the heights of the line at an index, as in ``init(lineCount:heights:)``.
    /// - Returns: The run of line indices, which is empty when no line reaches into the band.
    package func lines(
        in band: Range<CGFloat>,
        placedAt top: CGFloat = 0,
        heights: (Int) -> Range<CGFloat>
    ) -> Range<Int> {
        func reachesIntoBand(_ heights: Range<CGFloat>) -> Bool {
            top + heights.upperBound > band.lowerBound && top + heights.lowerBound < band.upperBound
        }
        var first = 0
        var end = lineCount
        if !lowestBottoms.isEmpty {
            first = lowestBottoms.partitioningIndex { top + $0 > band.lowerBound }
            end = highestTops.partitioningIndex { top + $0 >= band.upperBound }
            first = min(first * Self.stretchLength, lineCount)
            end = min(end * Self.stretchLength, lineCount)
        }
        while first < end, !reachesIntoBand(heights(first)) {
            first += 1
        }
        while first < end, !reachesIntoBand(heights(end - 1)) {
            end -= 1
        }
        return first..<max(first, end)
    }
}
