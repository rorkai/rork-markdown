/// The parts of a block, or of a piece of one, that lay out on their own, so that a block that
/// grows at its end is laid out again only from the part that changed.
///
/// A list splits into its items, a table into its rows, and code and HTML into runs of whole lines,
/// as does a display formula that is too long to typeset. Every other block is one unit. Each unit
/// holds its own copy of the records and the source that it reads. A layout job can then read units
/// while the reply goes on changing, and the units hold no reference to the reply's records or
/// source.
package struct LayoutUnits: Sendable {
    /// The number of code, math or HTML lines in one unit.
    ///
    /// Laying out a run of this many lines takes a few milliseconds off the main thread, and a
    /// long block still splits into units that each fit on a screen.
    static let linesPerUnit = 32

    /// The most UTF-16 code units in the source of a formula that the core typesets.
    private static let maximumFormulaLength = 8_192

    /// The units in document order.
    ///
    /// A block always has at least one unit, even without records.
    private var units: [LayoutUnit] = []

    /// The sums of the text counts of the units before each unit.
    ///
    /// The last sum covers every unit. ``textCounts(ofUnits:)`` subtracts two of these, so that
    /// it takes the same time for any number of units.
    private var countSums: [UnitCounts] = [UnitCounts()]

    private struct UnitCounts: Sendable {
        var halfEms = 0
        var paragraphs = 0
        var lineBreaks = 0
        var unitsWithImages = 0
    }

    /// What the units of the block share, such as a list's numbering and spacing.
    ///
    /// If it changes, every unit lays out again.
    private var shared = Shared(root: nil, childCount: 0)

    private struct Shared: Equatable, Sendable {
        var kind: RecordKind?
        var flags: UInt16 = 0
        var values = RecordValues()
        var strings: [String] = []

        /// The number of digits in the largest number of an ordered list, which sets the width of
        /// its markers.
        var markerDigits = 0

        init(root: PatchRecord?, childCount: Int) {
            guard let root else {
                return
            }
            kind = root.kind
            flags = root.flags
            values = root.values
            strings = root.strings
            if root.kind == .list, root.isOrderedList {
                markerDigits = root.markerDigits(itemCount: childCount)
            }
        }
    }

    /// The piece of the block that the units belong to, or `nil` for a whole block.
    package private(set) var piece: BlockPiece?

    /// The list items and quotes around a card, outermost first, which set where the card starts.
    package private(set) var cardContainers: [CardContainer] = []

    /// Returns whether a list item around the card is inside a quote around the card, which the
    /// index of its record names.
    func holdsItem(inQuote quote: Int) -> Bool {
        let inner = cardContainers.drop { container in
            if case .quote(quote) = container { false } else { true }
        }
        return inner.contains { container in
            if case .item = container { true } else { false }
        }
    }

    /// The number of units, which is at least 1.
    package var count: Int {
        units.count
    }

    /// The kind of the block's root, or `nil` for a block without records.
    package var rootKind: RecordKind? {
        shared.kind
    }

    /// The level of the block's heading, or `nil` when the block is not a heading.
    package var headingLevel: Int? {
        shared.kind == .heading ? Int(shared.values.first ?? 1) : nil
    }

    /// The info string of a code block, or `nil` for another block or a code block without one.
    var codeInfoString: String? {
        shared.kind == .code ? shared.strings.first : nil
    }

    /// Returns a unit by its index in document order.
    package subscript(unit: Int) -> LayoutUnit {
        units[unit]
    }

    /// Splits a block into units.
    ///
    /// - Parameters:
    ///   - block: The block to split.
    ///   - piece: The piece of the block to split, or `nil` for the whole block.
    ///   - source: The reply's source as UTF-16 code units, which tells where each line of code
    ///     ends.
    package init(of block: PatchBlock, piece: BlockPiece? = nil, source: [UInt16]) {
        self.piece = piece
        build(block, source: source, fromUnit: 0)
        sumCounts(from: 0)
    }

    /// Splits a changed block into units again from the unit that holds the record before its
    /// first change.
    ///
    /// If a change starts at the first record of a unit, it can also add to the end of the unit
    /// before it, so that unit is built again too. The units before it stay as they are. The time
    /// this takes grows with the records from that unit to the end of the block, not with the
    /// records before it.
    ///
    /// - Parameters:
    ///   - block: The block after the change.
    ///   - piece: The piece of the block that the units belong to after the change, or `nil` for
    ///     the whole block.
    ///   - source: The reply's source as UTF-16 code units after the change.
    ///   - record: The index of the first record of the block from which the units change, as
    ///     ``BlockPiece/firstChange(in:since:changedFrom:)`` finds it for a piece.
    /// - Returns: The index of the first unit that changed, or 0 when every unit changed.
    package mutating func update(
        to block: PatchBlock,
        piece: BlockPiece? = nil,
        source: [UInt16],
        fromRecord record: Int
    ) -> Int {
        self.piece = piece
        var first = 0
        if record > 0, units.first?.children != nil {
            first = unit(holding: record - 1)
        }
        let changed = build(block, source: source, fromUnit: first)
        sumCounts(from: changed)
        return changed
    }

    /// Returns the units from an index to the end, in an array of their own.
    package func units(from first: Int) -> [LayoutUnit] {
        units(from: first, to: units.count)
    }

    /// Returns the units from one index up to another, in an array of their own.
    ///
    /// Indexes past the last unit stand for the end of the units.
    package func units(from first: Int, to end: Int) -> [LayoutUnit] {
        let slice = sharedUnits(from: first, to: end)
        var copy: [LayoutUnit] = []
        copy.reserveCapacity(slice.count)
        copy.append(contentsOf: slice)
        return copy
    }

    /// Returns the units from one index up to another without copying them.
    ///
    /// The slice shares the storage of the units, so a change to the units while it lives
    /// copies every unit. Use ``units(from:to:)`` for units that outlive the call, such as those
    /// of a layout job. Indexes past the last unit stand for the end of the units, and the slice
    /// keeps the indexes of the units.
    package func sharedUnits(from first: Int, to end: Int) -> ArraySlice<LayoutUnit> {
        let end = min(end, units.count)
        return units[min(first, end)..<end]
    }

    /// About how many bytes of memory the units keep in their copies of the source and the
    /// records, and in the sums of their text counts.
    package var retainedBytes: Int {
        units.reduce(MemoryLayout<UnitCounts>.stride * countSums.count) { $0 + $1.retainedBytes }
    }

    /// Returns the width of the text in a run of units in half ems, and the number of paragraphs,
    /// lines of code and line breaks in it.
    package func textCounts(
        ofUnits range: Range<Int>
    ) -> (halfEms: Int, paragraphs: Int, lineBreaks: Int) {
        let range = range.clamped(to: units.indices)
        let start = countSums[range.lowerBound]
        let end = countSums[range.upperBound]
        return (
            end.halfEms - start.halfEms, end.paragraphs - start.paragraphs,
            end.lineBreaks - start.lineBreaks
        )
    }

    /// Sums the text counts of the units from an index to the end, after those units changed.
    private mutating func sumCounts(from first: Int) {
        countSums.removeSubrange(min(first + 1, countSums.count)...)
        for unit in units[(countSums.count - 1)...] {
            var sum = countSums[countSums.count - 1]
            sum.halfEms += unit.halfEms
            sum.paragraphs += unit.paragraphs
            sum.lineBreaks += unit.lineBreaks
            sum.unitsWithImages += unit.hasImages ? 1 : 0
            countSums.append(sum)
        }
    }

    /// The index of the first unit that can give an image a box of its own, or `nil` without one.
    package var firstUnitWithImages: Int? {
        let first = countSums.partitioningIndex { $0.unitsWithImages > 0 }
        return first < countSums.count ? first - 1 : nil
    }

    /// Returns the units of a run that can give an image a box of their own.
    func unitsWithImages(in range: Range<Int>) -> [LayoutUnit] {
        let range = range.clamped(to: units.indices)
        guard
            countSums[range.upperBound].unitsWithImages
                > countSums[range.lowerBound].unitsWithImages
        else {
            return []
        }
        return units[range].filter(\.hasImages)
    }

    /// Returns where the search for code blocks and tables inside the block goes on after a change.
    ///
    /// The units before the one that holds the last unchanged record have no card among their
    /// records, or the block would have split there.
    ///
    /// - Parameter record: The index in the block of the last record that stayed as it was.
    /// - Returns: The start of the unit that holds the record.
    package func searchStart(holding record: Int) -> BlockPiece.SearchStart {
        let index = unit(holding: record)
        if index > 0, rootKind == .list, let children = units[index].children {
            return BlockPiece.SearchStart(
                record: units[index].firstRecord,
                containers: [
                    BlockPiece.Container(record: 0, position: children.positions.lowerBound)
                ]
            )
        }
        return piece.map {
            BlockPiece.SearchStart(record: $0.records.lowerBound, containers: $0.containers)
        } ?? BlockPiece.SearchStart()
    }

    /// Builds the units from an index to the end and returns the index of the first unit it
    /// built.
    ///
    /// The units before `first` keep their records, so none of the root's children before the
    /// first record of unit `first` may have changed. If what the units share changes, it builds
    /// every unit.
    @discardableResult
    private mutating func build(_ block: PatchBlock, source: [UInt16], fromUnit first: Int) -> Int {
        let rootIndex = piece?.content == .card ? piece?.records.lowerBound ?? 0 : 0
        guard block.records.indices.contains(rootIndex) else {
            shared = Shared(root: nil, childCount: 0)
            units = [LayoutUnit(of: block, records: 0..<0, sourceEnd: 0, source: source)]
            return 0
        }
        let root = block.records[rootIndex]
        let rootEnd = min(rootIndex + Int(root.size), block.records.count)
        let end = min(rootEnd, piece?.records.upperBound ?? rootEnd)
        let sourceEnd = end < rootEnd ? block.records[end].start : root.end
        let containers = piece?.content == .card ? [] : piece?.containers ?? []
        var keptChildren = containers.first?.position ?? 0
        var position = containers.isEmpty ? rootIndex + 1 : piece?.records.lowerBound ?? 1
        var childStart = containers.dropFirst().first?.record ?? position
        if first > 0 {
            keptChildren = units[first - 1].children?.positions.upperBound ?? 0
            position = units[first].firstRecord
            childStart = position
        }
        var childIndexes: [Int] = []
        while position < end {
            childIndexes.append(position)
            position = childStart + max(1, Int(block.records[childStart].size))
            childStart = position
        }
        let rootList = piece?.numberedLists.first { $0.record == rootIndex }
        let childCount = max(rootList?.itemCount ?? 0, keptChildren + childIndexes.count)
        let shared = Shared(root: root, childCount: childCount)
        if first > 0, shared != self.shared {
            return build(block, source: source, fromUnit: 0)
        }
        self.shared = shared
        cardContainers =
            piece.map {
                $0.content == .card ? CardContainer.containers(ofCard: $0, in: block.records) : []
            } ?? []
        let starts: [Int]
        switch root.kind {
        case .list where piece?.content == .marker:
            starts = []
        case .list, .table:
            starts = Array(childIndexes.indices)
        case .math where root.end - root.start <= Self.maximumFormulaLength:
            starts = []
        case .code, .math, .html:
            starts = Self.lineRunStarts(of: childIndexes, in: block, source: source)
        default:
            starts = []
        }
        guard !childIndexes.isEmpty, !starts.isEmpty else {
            if first > 0 {
                units.removeSubrange(first...)
                return first
            }
            units = [
                LayoutUnit(
                    of: block,
                    containers: containers,
                    records: piece?.records ?? block.records.indices,
                    sourceEnd: sourceEnd,
                    source: source,
                    piece: piece
                )
            ]
            return 0
        }
        units.removeSubrange(first...)
        for (index, start) in starts.enumerated() {
            let next = index + 1 < starts.count ? starts[index + 1] : childIndexes.count
            let isLast = next == childIndexes.count
            let startsInContainers = first == 0 && index == 0 && !containers.isEmpty
            units.append(
                LayoutUnit(
                    of: block,
                    containers: startsInContainers
                        ? containers
                        : [BlockPiece.Container(record: rootIndex, position: keptChildren + start)],
                    records: childIndexes[start]..<(isLast ? end : childIndexes[next]),
                    sourceEnd: isLast ? sourceEnd : block.records[childIndexes[next]].start,
                    source: source,
                    children: UnitChildren(
                        positions: (keptChildren + start)..<(keptChildren + next),
                        firstRecord: 1,
                        count: childCount
                    ),
                    piece: piece
                )
            )
        }
        return first
    }

    /// Returns the positions among the children that start each run of ``linesPerUnit`` lines.
    ///
    /// A line can hold more than one segment, such as a tab that indentation took only in part
    /// followed by the rest of the line, so a run ends only after a segment that ends a line.
    private static func lineRunStarts(
        of childIndexes: [Int],
        in block: PatchBlock,
        source: [UInt16]
    ) -> [Int] {
        var starts = [0]
        var lines = 0
        for (position, index) in childIndexes.enumerated() {
            if lines == linesPerUnit {
                starts.append(position)
                lines = 0
            }
            if endsLine(block.records[index], source: source) {
                lines += 1
            }
        }
        return starts
    }

    private static func endsLine(_ segment: PatchRecord, source: [UInt16]) -> Bool {
        let last: UInt16?
        switch segment.kind {
        case .text:
            let end = Int(segment.end)
            last = segment.end > segment.start && end <= source.count ? source[end - 1] : nil
        case .replaced:
            last = segment.strings.first?.utf16.last
        default:
            last = nil
        }
        return last == 0x0A || last == 0x0D
    }

    func unit(holding record: Int) -> Int {
        var low = 0
        var high = units.count
        while low < high {
            let middle = (low + high) / 2
            if units[middle].firstRecord > record {
                high = middle
            } else {
                low = middle + 1
            }
        }
        return max(0, low - 1)
    }
}

/// One part of a block that lays out on its own, with its own copy of the records and source that
/// it reads.
package struct LayoutUnit: Equatable, Sendable {
    /// The block's root followed by the records of the unit's children, or the whole block when the
    /// block is one unit.
    ///
    /// The root keeps its kind, flags and values, but its size and range cover only the unit, so
    /// the unit stays the same when the block grows after it.
    package let block: PatchBlock

    /// The source of the unit's records.
    package let source: SourceSpan

    /// The root's children that the unit covers, or `nil` when the unit is the whole block or a
    /// piece that does not split into its root's children.
    package let children: UnitChildren?

    /// What the unit lacks of the lists, items and quotes around it that a card splits.
    package let cuts: UnitCuts

    /// The index of the unit's first record in the whole block.
    let firstRecord: Int

    /// The records that hold the unit's own ones and that other units can share, outermost first.
    let containers: [BlockPiece.Container]

    /// The records of the lists, items and quotes around a card, which ``block`` lacks.
    ///
    /// Their sizes cover only the unit.
    let cardContainers: [PatchRecord]

    /// The length of the source that the unit covers, in UTF-16 code units.
    let sourceLength: Int

    /// About how many bytes of memory the unit keeps in its copies of the source and the records,
    /// with the strings of the records, such as link destinations.
    let retainedBytes: Int

    /// The width of the unit's text in half ems, which value 2 of each segment holds.
    let halfEms: Int

    /// The number of paragraphs, headings, table rows and lines of code in the unit.
    let paragraphs: Int

    /// The number of line breaks in the unit's text, hard or soft, with a CRLF as one.
    let lineBreaks: Int

    /// Whether the unit holds an image outside the cells of a table.
    let hasImages: Bool

    /// Copies the records of a unit and the source that they cover.
    ///
    /// - Parameters:
    ///   - block: The block that holds the unit.
    ///   - containers: The records around the unit's own records, outermost first, or none when the
    ///     unit's records start with the root.
    ///   - records: The indexes in the block of the unit's own records.
    ///   - sourceEnd: The offset in the source where the unit ends.
    ///   - source: The reply's source as UTF-16 code units.
    ///   - children: The root's children that the unit covers, or `nil` for all of them.
    ///   - piece: The piece of the block that holds the unit, or `nil` when the block is whole.
    init(
        of block: PatchBlock,
        containers: [BlockPiece.Container] = [],
        records: Range<Int>,
        sourceEnd: UInt32,
        source: [UInt16],
        children: UnitChildren? = nil,
        piece: BlockPiece? = nil
    ) {
        let start = records.isEmpty ? 0 : Int(block.records[records.lowerBound].start)
        let range = start..<max(start, Int(sourceEnd))
        var unitRecords: [PatchRecord] = []
        unitRecords.reserveCapacity(containers.count + records.count)
        for (position, container) in containers.enumerated() {
            var record = block.records[container.record]
            let end = min(container.record + Int(record.size), records.upperBound)
            record.size = UInt32(containers.count - position + end - records.lowerBound)
            record.start = UInt32(range.lowerBound)
            record.end = UInt32(range.upperBound)
            unitRecords.append(record)
        }
        unitRecords.append(contentsOf: block.records[records])
        let isPart = piece.map { $0.content != .card } ?? false
        var cuts: [Int: UnitChildren] = [:]
        if let piece, isPart {
            if records.lowerBound == piece.records.lowerBound {
                for (index, container) in containers.enumerated() {
                    let list = piece.numberedLists.first { $0.record == container.record }
                    cuts[index] = UnitChildren(
                        positions: container.position..<Int.max,
                        firstRecord: index + 1,
                        count: list?.itemCount ?? 0
                    )
                }
            }
            for list in piece.numberedLists where records.contains(list.record) {
                let index = containers.count + list.record - records.lowerBound
                cuts[index] = UnitChildren(
                    positions: 0..<Int.max,
                    firstRecord: index + 1,
                    count: list.itemCount
                )
            }
        }
        self.block = PatchBlock(id: block.id, records: unitRecords)
        self.source = SourceSpan(copying: range, of: source)
        self.children = children
        var openQuotes: Set<Int> = []
        if let piece, records.upperBound == piece.records.upperBound {
            for quote in piece.openQuotes {
                let container = containers.firstIndex { $0.record == quote }
                openQuotes.insert(container ?? containers.count + quote - records.lowerBound)
            }
        }
        self.cuts = UnitCuts(
            containers: cuts,
            openQuotes: openQuotes,
            isMarker: piece?.content == .marker,
            isRightToLeft: piece?.isRightToLeft ?? false
        )
        firstRecord = records.lowerBound
        let outer = piece?.content == .card ? piece?.containers ?? [] : []
        self.containers = outer + containers
        cardContainers = outer.enumerated().map { [count = unitRecords.count] depth, container in
            var record = block.records[container.record]
            record.size = UInt32(outer.count - depth + count)
            return record
        }
        sourceLength = range.count
        retainedBytes =
            2 * range.count + Self.byteCount(of: unitRecords) + Self.byteCount(of: cardContainers)
        (halfEms, paragraphs, lineBreaks) = Self.textCounts(
            of: block.records[records],
            rootKind: unitRecords.first?.kind
        )
        hasImages = Self.hasImages(unitRecords)
    }

    private static func hasImages(_ records: [PatchRecord]) -> Bool {
        records.first?.kind != .table && records.contains { $0.kind == .image }
    }

    private static func byteCount(of records: [PatchRecord]) -> Int {
        records.reduce(records.count * MemoryLayout<PatchRecord>.stride) { bytes, record in
            record.strings.reduce(bytes) { $0 + $1.utf8.count }
        }
    }

    /// Counts a line break at each line ending that a text segment keeps outside code, because the
    /// renderer starts a line there as it does at a hard line break.
    private static func textCounts(
        of records: ArraySlice<PatchRecord>,
        rootKind: RecordKind?
    ) -> (halfEms: Int, paragraphs: Int, lineBreaks: Int) {
        var halfEms = 0
        var paragraphs = 0
        var lineBreaks = 0
        for record in records {
            switch record.kind {
            case .text:
                halfEms += Int(record.values[2])
                if rootKind == .code {
                    paragraphs += 1
                } else {
                    lineBreaks += Int(record.values[3])
                }
            case .replaced:
                halfEms += Int(record.values[2])
                if record.strings.first == "\n" {
                    lineBreaks += 1
                }
            case .paragraph, .heading, .row:
                paragraphs += 1
            default:
                break
            }
        }
        return (halfEms, paragraphs, lineBreaks)
    }
}

/// The children of a block's root that one layout unit covers.
package struct UnitChildren: Equatable, Sendable {
    /// The positions of the unit's children among all of the root's children.
    package var positions: Range<Int>

    /// The index of the record of the unit's first child.
    package var firstRecord: Int

    /// The number of the root's children when the unit was built.
    ///
    /// It sets the width of an ordered list's markers. When the largest marker gains or loses a
    /// digit, every unit is built again.
    package var count: Int
}

/// What a unit lacks of the lists, items and quotes that a card splits.
package struct UnitCuts: Equatable, Sendable {
    /// The children that the unit has of each container that it holds in part, by the index of the
    /// container's record in the unit.
    ///
    /// An item among them started above the card, so the unit draws no marker for it.
    var containers: [Int: UnitChildren] = [:]

    /// The quotes that go on below the end of the unit, by the indexes of their records in the
    /// unit.
    ///
    /// Their rules reach the bottom of the unit, where the rules beside the card start.
    var openQuotes: Set<Int> = []

    /// Whether the unit holds only the markers of the items that start with the card beside it.
    var isMarker = false

    /// Whether markers beside a card lie on its right, because the text around it runs right to
    /// left.
    var isRightToLeft = false

    /// Creates the cuts of a unit that holds every container whole.
    package init() {}

    init(
        containers: [Int: UnitChildren],
        openQuotes: Set<Int>,
        isMarker: Bool,
        isRightToLeft: Bool
    ) {
        self.containers = containers
        self.openQuotes = openQuotes
        self.isMarker = isMarker
        self.isRightToLeft = isRightToLeft
    }
}

/// A list item or a quote around a card, as far as it sets how far the card starts from the edge of
/// the reply.
package enum CardContainer: Equatable, Sendable {
    /// A quote with the index of its record in the block.
    case quote(record: Int)

    /// An item with the numbers of its list, which are `nil` for a list without them.
    case item(numbers: ListNumbers?, isTask: Bool)

    /// Returns the items and quotes around a card, outermost first.
    ///
    /// - Parameters:
    ///   - piece: The card.
    ///   - records: The records of the block that holds the card.
    /// - Returns: The containers, where each item stands for its list too.
    static func containers(
        ofCard piece: BlockPiece,
        in records: [PatchRecord]
    ) -> [CardContainer] {
        var numbers: ListNumbers?
        return piece.containers.compactMap { container in
            let record = records[container.record]
            switch record.kind {
            case .quote:
                return .quote(record: container.record)
            case .list:
                let list = piece.numberedLists.first { $0.record == container.record }
                numbers =
                    record.isOrderedList
                    ? ListNumbers(of: record, itemCount: list?.itemCount ?? 0) : nil
                return nil
            case .item:
                return .item(numbers: numbers, isTask: record.flags & 1 != 0)
            default:
                return nil
            }
        }
    }
}

/// The numbers of an ordered list, as far as they set how far the list moves its text.
package struct ListNumbers: Equatable, Sendable {
    /// The number of the last item.
    var last: String

    /// The text that follows each number.
    var delimiter: String

    /// Creates the numbers of an ordered list with a number of items.
    init(of list: PatchRecord, itemCount: Int) {
        last = String(list.lastNumber(itemCount: itemCount))
        delimiter = list.markerDelimiter
    }
}
