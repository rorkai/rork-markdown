import CRorkMarkdown

/// The places in a text between the grapheme clusters that the core keeps whole, where its layouts
/// put carets and end selections and where it ends the style runs that it lays out.
///
/// The core segments text into the extended grapheme clusters of UAX #29 with ICU4X, which can
/// differ from Swift's `Character` and from the composed character sequences of `NSString`. On the
/// iOS 27.2 simulator (2026-12-20), Swift ends a character after U+1B44 in the Balinese conjunct
/// U+1B13 U+1B44 U+1B31, which the core keeps whole. The core also keeps a U+FFFC, which can stand
/// for a picture, apart from a combining mark after it.
package struct GraphemeClusterBoundaries: Sendable {
    /// The length of the text in UTF-16 code units.
    package let length: Int

    /// A bit for each UTF-16 offset from 0 through ``length``, set where a cluster starts or ends.
    private var bits: [UInt64]

    /// Finds the boundaries of a text as the core does.
    ///
    /// The core refuses only text of 2^32 or more UTF-16 code units, and otherwise fails only by
    /// a panic inside it. The boundaries are then those of Swift's `Character`.
    ///
    /// - Parameter text: The text, whose UTF-16 offsets the boundaries count.
    package init(of text: String) {
        var text = text
        let length = text.utf16.count
        self.length = length
        bits = [UInt64](repeating: 0, count: length / 64 + 1)
        var ends = [UInt32](repeating: 0, count: length)
        var count = 0
        let status = text.withUTF8 { bytes in
            ends.withUnsafeMutableBufferPointer { ends in
                rmd_grapheme_cluster_ends(
                    bytes.baseAddress,
                    bytes.count,
                    ends.baseAddress,
                    ends.count,
                    &count
                )
            }
        }
        insert(0)
        if status == RMD_OK, count <= length {
            for end in ends.prefix(count) {
                insert(Int(end))
            }
        } else {
            var offset = 0
            for character in text {
                offset += character.utf16.count
                insert(offset)
            }
        }
    }

    /// Returns whether a cluster starts or ends at a UTF-16 offset.
    ///
    /// Both 0 and ``length`` are boundaries, also for empty text, and an offset outside them is
    /// none.
    package func contains(_ offset: Int) -> Bool {
        (0...length).contains(offset) && bits[offset / 64] & (1 << UInt64(offset % 64)) != 0
    }

    /// Returns the cluster that holds a UTF-16 offset.
    ///
    /// - Parameter offset: A UTF-16 offset from 0 up to but not including ``length``.
    /// - Returns: The cluster's range in UTF-16 code units.
    package func cluster(containing offset: Int) -> Range<Int> {
        var start = min(max(offset, 0), length)
        while start > 0, !contains(start) {
            start -= 1
        }
        var end = start + 1
        while end < length, !contains(end) {
            end += 1
        }
        return start..<min(end, length)
    }

    private mutating func insert(_ offset: Int) {
        bits[offset / 64] |= 1 << UInt64(offset % 64)
    }
}
