import CRorkMarkdown

/// The elements of a block, or of a piece of one, in document order.
///
/// The core splits a list into its items, a table into its rows, and code and HTML into runs of
/// whole lines, as it does with a display formula that is too long to typeset. Every other block is
/// one element. A block that grows at its end is then laid out again only from the element that
/// changed.
package struct TextElements: Sendable {
    /// The number of code, math or HTML lines in one element.
    static let linesPerElement = Int(RMD_LINES_PER_ELEMENT)

    /// The elements in document order, at least one.
    private var elements: [TextElement]

    /// The sums of the text counts of the elements before each element.
    ///
    /// The last sum covers every element. ``textCounts(ofElements:)`` subtracts two of these, so
    /// that it takes the same time for any number of elements.
    private var countSums: [ElementCounts] = [ElementCounts()]

    private struct ElementCounts: Sendable {
        var halfEms = 0
        var paragraphs = 0
        var lineBreaks = 0
        var elementsWithImages = 0
    }

    /// The kind of the block's root, or of the card for a card inside a list or a quote.
    package private(set) var rootKind: RecordKind?

    /// The level of the block's heading, or `nil` when the block is not a heading.
    package private(set) var headingLevel: Int?

    /// The info string of a code block, or `nil` for another block or a code block without one.
    private(set) var codeInfoString: String?

    /// The list items and quotes around a card, outermost first.
    private(set) var cardContainers: [CardContainer] = []

    /// The number of elements, which is at least 1.
    package var count: Int { elements.count }

    /// What the part of the block holds.
    package var content: PartContent { elements[0].content }

    /// Whether the text around a card runs right to left.
    var isRightToLeft: Bool { elements[0].isRightToLeft }

    /// The index in the block of the record of the block's root, or of the card for a card inside a
    /// list or a quote.
    var rootRecord: Int {
        let first = elements[0]
        let outer = first.contents.card_container_count
        return outer < first.containers.count
            ? Int(first.containers[outer].record) : first.firstRecord
    }

    /// The index in the block of the first record after the elements.
    var recordEnd: Int {
        let last = elements[elements.count - 1]
        return last.firstRecord + last.ownRecordCount
    }

    /// Returns whether a list item around the card is inside a quote around the card, which the
    /// index of its record names.
    func holdsItem(inQuote quote: Int) -> Bool {
        let inner = cardContainers.drop { container in
            container != .quote(record: quote)
        }
        return inner.contains(.item)
    }

    /// Returns an element by its index in document order.
    package subscript(element: Int) -> TextElement { elements[element] }

    /// Creates the elements of a part from those that the core gave.
    ///
    /// - Parameter elements: Every element of the part, at least one.
    package init(_ elements: [TextElement]) {
        precondition(!elements.isEmpty, "A part has at least one element.")
        self.elements = elements
        readRoot()
        sumCounts(from: 0)
    }

    /// Replaces the elements from an index to the end, or to elements at the end that stay.
    ///
    /// - Parameters:
    ///   - first: The index of the first element that changed.
    ///   - elements: The elements from that index on, at least one.
    ///   - sameCount: The number of elements at the end that stay after `elements`.
    mutating func replaceElements(
        from first: Int,
        with elements: [TextElement],
        keepingLast sameCount: Int = 0
    ) {
        precondition(
            !elements.isEmpty && first <= self.elements.count - sameCount,
            "The elements follow each other."
        )
        self.elements.replaceSubrange(first..<(self.elements.count - sameCount), with: elements)
        if first == 0 {
            readRoot()
        }
        sumCounts(from: first)
    }

    /// Reads what every element shares from the first one.
    private mutating func readRoot() {
        let first = elements[0]
        let records = first.records
        let root = records.first
        rootKind = root?.kind
        headingLevel = root?.kind == .heading ? root.map { Int($0.values[0]) } : nil
        codeInfoString = root?.kind == .code ? root.map(records.string) : nil
        cardContainers = CardContainer.containers(around: first)
    }

    /// Returns the elements from an index to the end, in an array of their own.
    package func elements(from first: Int) -> [TextElement] {
        elements(from: first, to: elements.count)
    }

    /// Returns the elements from one index up to another, in an array of their own.
    ///
    /// Indexes past the last element stand for the end of the elements.
    package func elements(from first: Int, to end: Int) -> [TextElement] {
        let slice = sharedElements(from: first, to: end)
        var copy: [TextElement] = []
        copy.reserveCapacity(slice.count)
        copy.append(contentsOf: slice)
        return copy
    }

    /// Returns the elements from one index up to another without copying them.
    ///
    /// The slice shares the storage of the elements, so a change to the elements while it lives
    /// copies every element. Use ``elements(from:to:)`` for elements that outlive the call, such as
    /// those of a layout job. Indexes past the last element stand for the end of the elements, and
    /// the slice keeps the indexes of the elements.
    package func sharedElements(from first: Int, to end: Int) -> ArraySlice<TextElement> {
        let end = min(end, elements.count)
        return elements[min(first, end)..<end]
    }

    /// About how many bytes of memory the elements keep in their copies of the source and the
    /// records, and in the sums of their text counts.
    package var retainedBytes: Int {
        elements.reduce(MemoryLayout<ElementCounts>.stride * countSums.count) {
            $0 + $1.retainedBytes
        }
    }

    /// Returns the width of the text in a run of elements in half ems, and the number of
    /// paragraphs, lines of code and line breaks in it.
    package func textCounts(
        ofElements range: Range<Int>
    ) -> (halfEms: Int, paragraphs: Int, lineBreaks: Int) {
        let range = range.clamped(to: elements.indices)
        let start = countSums[range.lowerBound]
        let end = countSums[range.upperBound]
        return (
            end.halfEms - start.halfEms, end.paragraphs - start.paragraphs,
            end.lineBreaks - start.lineBreaks
        )
    }

    /// Sums the text counts of the elements from an index to the end, after those elements changed.
    private mutating func sumCounts(from first: Int) {
        countSums.removeSubrange(min(first + 1, countSums.count)...)
        for element in elements[(countSums.count - 1)...] {
            var sum = countSums[countSums.count - 1]
            sum.halfEms += element.halfEms
            sum.paragraphs += element.paragraphs
            sum.lineBreaks += element.lineBreaks
            sum.elementsWithImages += element.hasImages ? 1 : 0
            countSums.append(sum)
        }
    }

    /// The index of the first element that can give an image a box of its own, or `nil` without
    /// one.
    package var firstElementWithImages: Int? {
        let first = countSums.partitioningIndex { $0.elementsWithImages > 0 }
        return first < countSums.count ? first - 1 : nil
    }

    /// Returns the elements of a run that can give an image a box of their own.
    func elementsWithImages(in range: Range<Int>) -> [TextElement] {
        let range = range.clamped(to: elements.indices)
        guard
            countSums[range.upperBound].elementsWithImages
                > countSums[range.lowerBound].elementsWithImages
        else {
            return []
        }
        return elements[range].filter(\.hasImages)
    }

    /// Returns the index of the element that holds a record of the block.
    func element(holding record: Int) -> Int {
        max(0, elements.partitioningIndex { $0.firstRecord > record } - 1)
    }
}

/// A list item or a quote around a card.
enum CardContainer: Equatable, Sendable {
    /// A quote with the index of its record in the block.
    case quote(record: Int)

    case item

    /// Returns the items and quotes around an element of a card, outermost first.
    static func containers(around element: TextElement) -> [CardContainer] {
        zip(element.cardContainers, element.containers).compactMap { record, container in
            switch record.kind {
            case .quote: .quote(record: Int(container.record))
            case .item: .item
            default: nil
            }
        }
    }
}
