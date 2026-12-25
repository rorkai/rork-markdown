import CRorkMarkdown

/// The units of a block, or of a piece of one, in document order.
///
/// The core splits a list into its items, a table into its rows, and code and HTML into runs of
/// whole lines, as it does with a display formula that is too long to typeset. Every other block is
/// one unit. A block that grows at its end is then laid out again only from the unit that changed.
package struct LayoutUnits: Sendable {
    /// The number of code, math or HTML lines in one unit.
    static let linesPerUnit = Int(RMD_LINES_PER_UNIT)

    /// The units in document order, at least one.
    private var units: [LayoutUnit]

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

    /// The kind of the block's root, or of the card for a card inside a list or a quote.
    package private(set) var rootKind: RecordKind?

    /// The level of the block's heading, or `nil` when the block is not a heading.
    package private(set) var headingLevel: Int?

    /// The info string of a code block, or `nil` for another block or a code block without one.
    private(set) var codeInfoString: String?

    /// The list items and quotes around a card, outermost first, which set where the card starts.
    private(set) var cardContainers: [CardContainer] = []

    /// The number of units, which is at least 1.
    package var count: Int { units.count }

    /// What the part of the block holds.
    package var content: PartContent { units[0].content }

    /// Whether the text around a card runs right to left.
    var isRightToLeft: Bool { units[0].isRightToLeft }

    /// The index in the block of the record of the block's root, or of the card for a card inside a
    /// list or a quote.
    var rootRecord: Int {
        let first = units[0]
        let outer = first.contents.card_container_count
        return outer < first.containers.count
            ? Int(first.containers[outer].record) : first.firstRecord
    }

    /// The index in the block of the first record after the units.
    var recordEnd: Int {
        let last = units[units.count - 1]
        return last.firstRecord + last.ownRecordCount
    }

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

    /// Returns a unit by its index in document order.
    package subscript(unit: Int) -> LayoutUnit { units[unit] }

    /// Creates the units of a part from those that the core gave.
    ///
    /// - Parameter units: Every unit of the part, at least one.
    package init(_ units: [LayoutUnit]) {
        precondition(!units.isEmpty, "A part has at least one unit.")
        self.units = units
        readRoot()
        sumCounts(from: 0)
    }

    /// Replaces the units from an index to the end.
    ///
    /// - Parameters:
    ///   - first: The index of the first unit that changed.
    ///   - units: The units from that index on, at least one.
    mutating func replaceUnits(from first: Int, with units: [LayoutUnit]) {
        precondition(!units.isEmpty && first <= self.units.count, "The units follow each other.")
        self.units.replaceSubrange(first..., with: units)
        if first == 0 {
            readRoot()
        }
        sumCounts(from: first)
    }

    /// Reads what every unit shares from the first one.
    private mutating func readRoot() {
        let first = units[0]
        let records = first.records
        let root = records.first
        rootKind = root?.kind
        headingLevel = root?.kind == .heading ? root.map { Int($0.values[0]) } : nil
        codeInfoString = root?.kind == .code ? root.map(records.string) : nil
        cardContainers = CardContainer.containers(around: first)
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

    /// Returns the index of the unit that holds a record of the block.
    func unit(holding record: Int) -> Int {
        max(0, units.partitioningIndex { $0.firstRecord > record } - 1)
    }
}

/// A list item or a quote around a card, as far as it sets how far the card starts from the edge of
/// the reply.
enum CardContainer: Equatable, Sendable {
    /// A quote with the index of its record in the block.
    case quote(record: Int)

    /// An item with the numbers of its list, which are `nil` for a list without them.
    case item(numbers: ListNumbers?, isTask: Bool)

    /// Returns the items and quotes around a unit of a card, outermost first, where each item
    /// stands for its list too.
    static func containers(around unit: LayoutUnit) -> [CardContainer] {
        var numbers: ListNumbers?
        return zip(unit.cardContainers, unit.containers).compactMap { record, container in
            switch record.kind {
            case .quote:
                return .quote(record: Int(container.record))
            case .list:
                numbers =
                    record.isOrderedList
                    ? ListNumbers(
                        digits: Int(container.marker_digits),
                        delimiter: record.markerDelimiter
                    )
                    : nil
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
struct ListNumbers: Equatable, Sendable {
    /// The number of digits that the list keeps room for.
    var digits: Int

    /// The text that follows each number.
    var delimiter: String
}
