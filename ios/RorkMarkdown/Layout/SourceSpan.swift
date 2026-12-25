/// Part of a reply's source as UTF-16 code units, read by the offsets of the whole reply.
///
/// A layout reads only the source of its own block. While a layout runs, more text can stream
/// into the reply, so the layout holds a copy of its block's part of the source. Appending to the
/// reply then copies nothing.
package struct SourceSpan: Equatable, Sendable {
    private let units: [UInt16]
    private let start: Int

    /// Wraps a whole source without copying it.
    ///
    /// - Parameter source: The reply's source as UTF-16 code units.
    package init(_ source: [UInt16]) {
        units = source
        start = 0
    }

    /// Copies the part of a source that a range covers.
    ///
    /// - Parameters:
    ///   - range: The UTF-16 offsets to copy. The part of the range outside the source is left out.
    ///   - source: The reply's source as UTF-16 code units.
    package init(copying range: Range<Int>, of source: [UInt16]) {
        let range = range.clamped(to: 0..<source.count)
        var units: [UInt16] = []
        units.reserveCapacity(range.count)
        units.append(contentsOf: source[range])
        self.units = units
        start = range.lowerBound
    }

    /// Returns the text between two offsets of the reply, leaving out the part outside the span.
    func text(from lower: UInt32, to upper: UInt32) -> String {
        let lower = min(max(Int(lower) - start, 0), units.count)
        let upper = min(max(Int(upper) - start, lower), units.count)
        return String(decoding: units[lower..<upper], as: UTF16.self)
    }

    /// Returns the code units between two offsets of the reply, leaving out the part outside the
    /// span.
    func units(from lower: UInt32, to upper: UInt32) -> [UInt16] {
        let lower = min(max(Int(lower) - start, 0), units.count)
        let upper = min(max(Int(upper) - start, lower), units.count)
        return Array(units[lower..<upper])
    }

    /// Returns the text of the segments among some records, in order.
    func text(of records: ArraySlice<PatchRecord>) -> String {
        records.reduce(into: "") { text, record in
            switch record.kind {
            case .text:
                text += self.text(from: record.start, to: record.end)
            case .replaced:
                text += record.strings.first ?? ""
            default:
                break
            }
        }
    }

    /// Returns the code unit just before an offset of the reply, or `nil` when the span does not
    /// hold it.
    func unit(before offset: UInt32) -> UInt16? {
        let index = Int(offset) - start - 1
        return units.indices.contains(index) ? units[index] : nil
    }
}
