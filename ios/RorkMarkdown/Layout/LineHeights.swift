package import CoreGraphics

/// Finds the lines of a unit that reach into a band of heights.
///
/// The heights of a line need not grow with its index, because the ink of a line can reach above
/// the lines before it or below the lines after it. A search therefore looks at every line that can
/// be the first or the last. In a unit with more than 32 lines it skips each stretch of 32 lines
/// that lies outside the band, and only the heights of the stretches take memory. The caller gives
/// the heights of a line whenever a search asks for them.
package struct LineHeights: Sendable {
    /// The number of lines in each stretch but the last.
    private static let stretchLength = 32

    private let lineCount: Int

    /// The heights that the lines of each stretch lie in, or nothing in a unit of one stretch.
    private let stretches: [Range<CGFloat>]

    /// Reads the heights of the lines of a unit with more than one stretch.
    ///
    /// - Parameters:
    ///   - lineCount: The number of lines.
    ///   - heights: Returns the heights of the line at an index.
    package init(lineCount: Int, heights: (Int) -> Range<CGFloat>) {
        self.lineCount = lineCount
        guard lineCount > Self.stretchLength else {
            stretches = []
            return
        }
        stretches = stride(from: 0, to: lineCount, by: Self.stretchLength).map { start in
            let end = min(start + Self.stretchLength, lineCount)
            return (start + 1..<end).reduce(heights(start)) { stretch, index in
                let line = heights(index)
                let top = min(stretch.lowerBound, line.lowerBound)
                return top..<max(stretch.upperBound, line.upperBound)
            }
        }
    }

    /// The bytes that the heights take.
    package var byteCount: Int {
        MemoryLayout<Range<CGFloat>>.stride * stretches.count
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
    ///   - top: The height of the top of the lines' unit.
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
        while first < lineCount {
            if let stretch = stretch(at: first), !reachesIntoBand(stretch) {
                first += Self.stretchLength
            } else if !reachesIntoBand(heights(first)) {
                first += 1
            } else {
                break
            }
        }
        var end = lineCount
        while end > first {
            if let stretch = stretch(at: end - Self.stretchLength), !reachesIntoBand(stretch) {
                end -= Self.stretchLength
            } else if !reachesIntoBand(heights(end - 1)) {
                end -= 1
            } else {
                break
            }
        }
        return min(first, end)..<end
    }

    /// Returns the heights of the stretch that starts at a line, or `nil` when none does or the
    /// unit keeps no stretches.
    private func stretch(at line: Int) -> Range<CGFloat>? {
        guard line >= 0, line.isMultiple(of: Self.stretchLength) else {
            return nil
        }
        return stretches[safe: line / Self.stretchLength]
    }
}
