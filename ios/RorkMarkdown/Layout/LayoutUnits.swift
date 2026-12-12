/// The parts of a block that lay out on their own, so that a block that grows at its end is laid
/// out again only from the part that changed.
///
/// A list splits into its items, a table into its rows, and code and math into runs of whole lines.
/// Every other block is one unit. Each unit covers a range of positions among the root's children
/// and the records of those children.
package struct LayoutUnits: Equatable, Sendable {
    /// The number of code or math lines in one unit.
    ///
    /// Laying out a run of this many lines takes a few milliseconds off the main thread, and a
    /// long block still splits into units that each fit on a screen.
    static let codeLinesPerUnit = 32

    /// The positions among the root's children that each unit covers, in document order.
    ///
    /// It is empty when the whole block is one unit.
    private let childRanges: [Range<Int>]

    /// The number of units, which is at least 1.
    package var count: Int {
        max(1, childRanges.count)
    }

    /// The index of each unit's first record.
    private let firstRecords: [Int]

    /// The number of the root's children.
    private let childCount: Int

    /// The index after the block's last record.
    private let recordEnd: Int

    /// What the units of the block share, such as a list's numbering and spacing.
    ///
    /// If it differs between two plans of a block, every unit lays out again.
    private let shared: Shared

    private struct Shared: Equatable, Sendable {
        var kind: RecordKind
        var flags: UInt16
        var values: [UInt32]
        var strings: [String]

        /// The number of digits in the largest number of an ordered list, which sets the width of
        /// its markers.
        var markerDigits: Int
    }

    /// Splits a block into units.
    ///
    /// - Parameters:
    ///   - block: The block to split.
    ///   - source: The reply's source as UTF-16 code units, which tells where each line of code
    ///     ends.
    package init(of block: PatchBlock, source: SourceSpan) {
        guard let root = block.records.first else {
            childRanges = []
            firstRecords = [0]
            childCount = 0
            recordEnd = 0
            shared = Shared(kind: .paragraph, flags: 0, values: [], strings: [], markerDigits: 0)
            return
        }
        var childIndexes: [Int] = []
        let end = min(Int(root.size), block.records.count)
        var position = 1
        while position < end {
            childIndexes.append(position)
            position += max(1, Int(block.records[position].size))
        }
        childCount = childIndexes.count
        recordEnd = end
        var markerDigits = 0
        if root.kind == .list, root.flags & 1 != 0 {
            let first = Int(root.values.first ?? 1)
            markerDigits = String(first + max(0, childIndexes.count - 1)).count
        }
        shared = Shared(
            kind: root.kind,
            flags: root.flags,
            values: root.values,
            strings: root.strings,
            markerDigits: markerDigits
        )
        let unitStarts: [Int]
        switch root.kind {
        case .list, .table:
            unitStarts = Array(childIndexes.indices)
        case .code, .math:
            unitStarts = Self.lineRunStarts(
                of: childIndexes.map { block.records[$0] },
                source: source
            )
        default:
            unitStarts = []
        }
        guard !childIndexes.isEmpty, !unitStarts.isEmpty else {
            childRanges = []
            firstRecords = [0]
            return
        }
        childRanges = zip(unitStarts, unitStarts.dropFirst() + [childIndexes.count]).map {
            $0..<$1
        }
        firstRecords = unitStarts.map { childIndexes[$0] }
    }

    /// Returns the positions of the segments that start each run of ``codeLinesPerUnit`` lines.
    ///
    /// A line can hold more than one segment, such as a tab that indentation took only in part
    /// followed by the rest of the line, so a run ends only after a segment that ends a line.
    private static func lineRunStarts(of segments: [PatchRecord], source: SourceSpan) -> [Int] {
        var starts = [0]
        var lines = 0
        for (position, segment) in segments.enumerated() {
            if lines == codeLinesPerUnit {
                starts.append(position)
                lines = 0
            }
            if endsLine(segment, source: source) {
                lines += 1
            }
        }
        return starts
    }

    private static func endsLine(_ segment: PatchRecord, source: SourceSpan) -> Bool {
        let last: UInt16?
        switch segment.kind {
        case .text:
            last = segment.end > segment.start ? source.unit(before: segment.end) : nil
        case .replaced:
            last = segment.strings.first?.utf16.last
        default:
            last = nil
        }
        return last == 0x0A || last == 0x0D
    }

    /// Returns the index of a unit's first record.
    package func firstRecord(ofUnit unit: Int) -> Int {
        firstRecords[unit]
    }

    /// Returns the root's children that a unit covers, or `nil` when the unit is the whole block.
    package func children(ofUnit unit: Int) -> UnitChildren? {
        guard childRanges.indices.contains(unit) else {
            return nil
        }
        return UnitChildren(
            positions: childRanges[unit],
            firstRecord: firstRecords[unit],
            count: childCount
        )
    }

    /// Returns the index of the first unit to lay out again after the block's records changed from
    /// an index on.
    ///
    /// - Parameters:
    ///   - record: The index of the block's first changed record.
    ///   - previous: The units of the block before the change.
    /// - Returns: The first unit whose records changed, or 0 when every unit lays out again.
    ///
    /// A change at the end of a unit can move the start of the next unit onto the changed record,
    /// so the unit that held the record before the change counts too.
    package func firstChangedUnit(fromRecord record: Int, previous: LayoutUnits) -> Int {
        guard record > 0, shared == previous.shared, !childRanges.isEmpty,
            !previous.childRanges.isEmpty
        else {
            return 0
        }
        let unit = Self.unit(holding: record, in: firstRecords)
        let previousUnit = Self.unit(holding: record, in: previous.firstRecords)
        let previousEnd =
            previousUnit + 1 < previous.firstRecords.count
            ? previous.firstRecords[previousUnit + 1] : previous.recordEnd
        return record < previousEnd ? min(unit, previousUnit) : unit
    }

    private static func unit(holding record: Int, in firstRecords: [Int]) -> Int {
        var low = 0
        var high = firstRecords.count
        while low < high {
            let middle = (low + high) / 2
            if firstRecords[middle] > record {
                high = middle
            } else {
                low = middle + 1
            }
        }
        return max(0, low - 1)
    }
}

/// The children of a block's root that one layout unit covers.
package struct UnitChildren: Equatable, Sendable {
    /// The positions of the unit's children among all of the root's children.
    package var positions: Range<Int>

    /// The index of the record of the unit's first child.
    package var firstRecord: Int

    /// The number of the root's children, which sets the width of an ordered list's markers.
    package var count: Int
}
