/// A part of a list or a quote that the reply stacks as a block of its own.
///
/// A code block or a table inside a list or a quote sits on a card, as one at the root of the reply
/// does. The list or the quote therefore splits at each of them into the text above the card, the
/// card and the text below it. The pieces follow each other in document order, and the reply lays
/// out, estimates and scrolls each of them apart.
package struct BlockPiece: Sendable {
    /// What a piece holds.
    package enum Content: Equatable, Sendable {
        /// The text of lists and quotes, without any code block or table on a card.
        case text

        /// The markers of the list items whose first content is the card in the next piece.
        ///
        /// The reply places the markers beside the card instead of above it.
        case marker

        /// A code block or a table on a card.
        case card
    }

    /// A list, an item or a quote around the first record of a piece.
    package struct Container: Equatable, Sendable {
        /// The index of the container's record in the block.
        package var record: Int

        /// The position among the container's children of the child that holds the first record of
        /// the piece.
        package var position: Int
    }

    /// An ordered list that a piece holds only a part of.
    package struct NumberedList: Equatable, Sendable {
        /// The index of the list's record in the block.
        package var record: Int

        /// The number of items in the whole list, which sets the width of its markers.
        package var itemCount: Int

        /// The number of digits that the list keeps room for.
        var markerDigits: Int
    }

    package var content: Content

    /// The indexes in the block of the records that belong to this piece alone.
    package var records: Range<Int>

    /// The lists, items and quotes that start before the piece and hold its first record,
    /// outermost first.
    package var containers: [Container]

    /// The ordered lists among ``containers``, and those that start in the piece and go on after
    /// it.
    package var numberedLists: [NumberedList]

    /// The indexes in the block of the quotes that hold both the end of a piece of text and the
    /// card below it.
    package var openQuotes: [Int] = []

    /// Whether the text around a card runs right to left, which decides the side that the card
    /// leaves free and that its markers lie on.
    ///
    /// It is that of the nearest paragraph with a letter above the card in the block, or below it
    /// when none lies above. In a block without such a paragraph, it is that of the first header
    /// row with a letter. It is `nil` when no text gives a direction, and in a piece of text.
    package var isRightToLeft: Bool?

    /// Whether no paragraph with a letter lies above a card, so that text below it can still
    /// change its direction.
    fileprivate var followsTextBelow = false

    /// Returns the first record from which the units of a piece differ from those of the piece that
    /// stood at the same position before a change to the block.
    ///
    /// The number of items in a list counts only with its digits, because the markers need the same
    /// room until the largest number gains or loses a digit.
    ///
    /// - Parameters:
    ///   - piece: The piece now, or `nil` when the block is whole.
    ///   - earlier: The piece before the change, or `nil` when the block was whole.
    ///   - record: The index of the block's first changed record.
    /// - Returns: The index of the record, which is 0 when every unit differs, or `nil` when no
    ///   unit does.
    static func firstChange(
        in piece: BlockPiece?,
        since earlier: BlockPiece?,
        changedFrom record: Int
    ) -> Int? {
        guard let piece else {
            return earlier?.startsBlock ?? true ? record : 0
        }
        guard let earlier else {
            guard piece.startsBlock else {
                return 0
            }
            return piece.openQuotes.isEmpty ? record : min(record, piece.records.upperBound - 1)
        }
        guard piece.content == earlier.content,
            piece.records.lowerBound == earlier.records.lowerBound,
            piece.containers == earlier.containers,
            piece.isRightToLeft == earlier.isRightToLeft
        else {
            return 0
        }
        var first: Int?
        if piece.records != earlier.records || piece.records.upperBound > record {
            first = max(record, piece.records.lowerBound)
        }
        for list in piece.numberedLists {
            let digits = earlier.numberedLists.first { $0.record == list.record }?.markerDigits
            guard let digits, digits != list.markerDigits else {
                continue
            }
            guard list.record >= piece.records.lowerBound else {
                return 0
            }
            first = min(first ?? list.record, list.record)
        }
        if piece.openQuotes != earlier.openQuotes {
            let last = piece.records.upperBound - 1
            first = min(first ?? last, last)
        }
        return first
    }

    /// Whether the piece starts with the block, as the text of a whole block does.
    private var startsBlock: Bool {
        content == .text && records.lowerBound == 0
    }
}

extension BlockPiece {
    /// The place in a block from which a search for its cards goes on.
    package struct SearchStart {
        /// The index of the first record to look at.
        var record = 0

        /// The lists, items and quotes that hold the record.
        var containers: [Container] = []
    }

    /// Splits a block at the code blocks and tables inside its lists and quotes.
    ///
    /// The time this takes grows with the lists, items, quotes, paragraphs and other blocks in the
    /// block, but not with the text in them or the rows of a table.
    ///
    /// - Parameters:
    ///   - block: The block to split.
    ///   - source: The reply's source as UTF-16 code units.
    /// - Returns: The pieces in document order, or `nil` when the block stays whole.
    package static func pieces(of block: PatchBlock, source: [UInt16]) -> [BlockPiece]? {
        guard splits(block) else {
            return nil
        }
        var search = CardSearch(
            block: block,
            source: source,
            keeping: [],
            first: SearchStart(),
            from: SearchStart()
        )
        return search.pieces()
    }

    /// Splits a block again after a change, and looks only at the part of it that can have changed.
    ///
    /// - Parameters:
    ///   - block: The block after the change.
    ///   - source: The reply's source as UTF-16 code units after the change.
    ///   - earlier: The pieces before the change, or `nil` when the block was whole.
    ///   - record: The index of the block's first changed record.
    ///   - searchStart: Returns where the search goes on in the piece at an index among the
    ///     earlier ones, given the last record that stayed as it was.
    /// - Returns: The pieces in document order, or `nil` when the block is whole now.
    package static func pieces(
        of block: PatchBlock,
        source: [UInt16],
        after earlier: [BlockPiece]?,
        fromRecord record: Int,
        searchStart: (_ piece: Int, _ unchangedRecord: Int) -> SearchStart
    ) -> [BlockPiece]? {
        let unchanged = record - 1
        guard splits(block), unchanged >= earlier?.first?.records.lowerBound ?? 0 else {
            return pieces(of: block, source: source)
        }
        let index = earlier?.lastIndex { $0.records.lowerBound <= unchanged } ?? 0
        let first =
            earlier.map {
                SearchStart(record: $0[index].records.lowerBound, containers: $0[index].containers)
            } ?? SearchStart()
        var search = CardSearch(
            block: block,
            source: source,
            keeping: earlier?[..<index] ?? [],
            first: first,
            from: searchStart(index, unchanged)
        )
        return search.pieces()
    }

    private static func splits(_ block: PatchBlock) -> Bool {
        let kind = block.records.first?.kind
        return kind == .list || kind == .quote
    }
}

/// Finds the code blocks and tables inside the lists and quotes of a block and splits the block at
/// them.
private struct CardSearch {
    /// A list, an item or a quote whose children the search looks at.
    private struct OpenContainer {
        var record: Int

        /// The index of the first record after the container.
        var end: Int

        /// The position of the child that the search looks at, or -1 before the first one.
        var position: Int
    }

    private let records: [PatchRecord]
    private let source: [UInt16]
    private let end: Int
    private var found: [BlockPiece]
    private var open: [OpenContainer]
    private var index: Int

    /// The first record of the piece that the search collects, with the containers around it.
    private var start: BlockPiece.SearchStart

    /// The number of children of each container that ended during the search, by its record.
    private var childCounts: [Int: Int] = [:]

    init(
        block: PatchBlock,
        source: [UInt16],
        keeping kept: ArraySlice<BlockPiece>,
        first: BlockPiece.SearchStart,
        from start: BlockPiece.SearchStart
    ) {
        records = block.records
        self.source = source
        end = block.records.first.map { min(Int($0.size), block.records.count) } ?? 0
        found = Array(kept)
        self.start = first
        index = start.record
        open = start.containers.map { [records] container in
            OpenContainer(
                record: container.record,
                end: container.record + Int(records[container.record].size),
                position: container.position
            )
        }
        if !open.isEmpty {
            open[open.count - 1].position -= 1
        }
    }

    mutating func pieces() -> [BlockPiece]? {
        let keptCount = found.count
        while index < end {
            while let last = open.last, last.end <= index {
                closeContainer()
            }
            if !open.isEmpty {
                open[open.count - 1].position += 1
            }
            if index == start.record {
                start.containers = containers
            }
            let size = max(1, Int(records[index].size))
            let holdsCards = !open.isEmpty && records[index].depth < BlockText.maximumDepth
            switch records[index].kind {
            case .list, .item, .quote:
                open.append(OpenContainer(record: index, end: index + size, position: -1))
                index += 1
            case .code where holdsCards, .table where holdsCards:
                appendCard(index..<min(index + size, end))
                index += size
                start = BlockPiece.SearchStart(record: index)
            default:
                index += size
            }
        }
        while !open.isEmpty {
            closeContainer()
        }
        guard !found.isEmpty else {
            return nil
        }
        if start.record < end {
            append(.text, records: start.record..<end, containers: start.containers)
        }
        numberLists()
        directCards(after: keptCount)
        return found
    }

    private var containers: [BlockPiece.Container] {
        open.map { BlockPiece.Container(record: $0.record, position: $0.position) }
    }

    /// Appends the text above a code block or a table, the markers beside it and its card.
    ///
    /// The markers are those of the containers that start right before the card, with nothing
    /// between them. Such containers have no text above the card.
    private mutating func appendCard(_ card: Range<Int>) {
        var outerCount = open.count
        while outerCount > 0 {
            let container = open[outerCount - 1].record
            guard container >= start.record,
                container == card.lowerBound - (open.count - outerCount + 1)
            else {
                break
            }
            outerCount -= 1
        }
        let firstMarker = outerCount < open.count ? open[outerCount].record : card.lowerBound
        if start.record < firstMarker {
            append(
                .text,
                records: start.record..<firstMarker,
                containers: start.containers,
                openQuotes: open[..<outerCount].map(\.record).filter {
                    records[$0].kind == .quote
                }
            )
        }
        if open[outerCount...].contains(where: { records[$0.record].kind == .item }) {
            append(
                .marker,
                records: firstMarker..<card.lowerBound,
                containers: Array(containers[..<outerCount])
            )
        }
        append(.card, records: card, containers: containers)
    }

    private mutating func append(
        _ content: BlockPiece.Content,
        records range: Range<Int>,
        containers: [BlockPiece.Container],
        openQuotes: [Int] = []
    ) {
        let cut = containers.map(\.record) + open.map(\.record).filter(range.contains)
        found.append(
            BlockPiece(
                content: content,
                records: range,
                containers: containers,
                numberedLists: cut.filter { records[$0].kind == .list && records[$0].isOrderedList }
                    .map { BlockPiece.NumberedList(record: $0, itemCount: 0, markerDigits: 0) },
                openQuotes: openQuotes
            )
        )
    }

    /// Ends the innermost list, item or quote, whose children the search has all seen.
    private mutating func closeContainer() {
        let container = open.removeLast()
        childCounts[container.record] = container.position + 1
    }

    /// Gives the pieces the number of items in their ordered lists.
    ///
    /// A list that ended before the search began keeps its number, which a piece below takes from
    /// the piece above it. The lists that hold the start of the search can have changed below it,
    /// so the pieces above it get their new number too.
    private mutating func numberLists() {
        for index in found.indices {
            for position in found[index].numberedLists.indices {
                let record = found[index].numberedLists[position].record
                if let count = childCounts[record] {
                    found[index].numberedLists[position].itemCount = count
                    found[index].numberedLists[position].markerDigits =
                        records[record].markerDigits(itemCount: count)
                } else if index > 0,
                    let list = found[index - 1].numberedLists.first(where: { $0.record == record })
                {
                    found[index].numberedLists[position] = list
                }
            }
        }
    }

    /// Gives the cards and their markers the direction of the text around them, as
    /// ``BlockPiece/isRightToLeft`` describes.
    ///
    /// The pieces that stayed as they were keep theirs, unless it comes from text below them. The
    /// search looks at each record at most once, so its time grows with the block even when many
    /// cards have no text between them.
    ///
    /// - Parameter keptCount: The number of pieces that stayed as they were.
    private mutating func directCards(after keptCount: Int) {
        var first = 0
        var searched = 0
        var above: Bool?
        if let kept = found[..<keptCount].last(where: { $0.content != .text }),
            !kept.followsTextBelow
        {
            first = keptCount
            searched = kept.records.upperBound
            above = kept.isRightToLeft
        }
        var undirected = 0
        for index in first..<found.count where found[index].content != .text {
            let piece = found[index].records
            above = direction(ofTextIn: (searched..<piece.lowerBound).reversed()) ?? above
            searched = piece.upperBound
            found[index].isRightToLeft = above
            found[index].followsTextBelow = above == nil
            if above == nil {
                undirected = index + 1
            }
        }
        guard undirected > 0 else {
            return
        }
        let below =
            direction(ofTextIn: found[undirected - 1].records.upperBound..<end)
            ?? directionOfHeaderRows(in: found[..<undirected])
        for index in 0..<undirected where found[index].followsTextBelow {
            found[index].isRightToLeft = below
        }
    }

    /// Returns whether the first of some paragraphs and headings with a letter runs right to left,
    /// or `nil` when none has a letter.
    private func direction(ofTextIn records: some Sequence<Int>) -> Bool? {
        for index in records
        where self.records[index].kind == .paragraph || self.records[index].kind == .heading {
            if let direction = direction(ofTextUnder: index) {
                return direction
            }
        }
        return nil
    }

    /// Returns whether the first header row with a letter in some tables runs right to left, or
    /// `nil` when none has a letter.
    private func directionOfHeaderRows(in pieces: ArraySlice<BlockPiece>) -> Bool? {
        for table in pieces.lazy.map(\.records)
        where records[table.lowerBound].kind == .table && table.count > 1 {
            if let direction = direction(ofTextUnder: table.lowerBound + 1) {
                return direction
            }
        }
        return nil
    }

    /// Returns whether the first letter of the text under a record belongs to right-to-left text,
    /// or `nil` without a letter.
    ///
    /// A `<br>` in a row of a table breaks the line there, so its letters do not count. Each cell
    /// of a row is a paragraph of its own, so an isolate that a cell leaves open ends with the
    /// cell.
    private func direction(ofTextUnder index: Int) -> Bool? {
        let end = min(index + Int(records[index].size), records.count)
        var openIsolates = 0
        var position = index
        while position < end {
            let record = records[position]
            position += 1
            var text = ""
            switch record.kind {
            case .inlineHTML where records[index].kind == .row && isLineBreak(record):
                position += max(1, Int(record.size)) - 1
                continue
            case .cell:
                openIsolates = 0
                continue
            case .text:
                let end = min(Int(record.end), source.count)
                text = String(decoding: source[min(Int(record.start), end)..<end], as: UTF16.self)
            case .replaced:
                text = record.strings.first ?? ""
            default:
                continue
            }
            if let direction = BlockText.runsRightToLeft(text, openIsolates: &openIsolates) {
                return direction
            }
        }
        return nil
    }

    /// Returns whether inline HTML is a `<br>` tag.
    private func isLineBreak(_ html: PatchRecord) -> Bool {
        let range = Int(html.start)..<Int(html.end)
        return BlockText.isLineBreak(html, in: SourceSpan(copying: range, of: source))
    }
}

extension PatchRecord {
    /// Whether the items of the list have numbers.
    var isOrderedList: Bool {
        flags & 1 != 0
    }

    /// Returns the number of the last item of an ordered list with a number of items.
    func lastNumber(itemCount: Int) -> Int {
        Int(values.first ?? 1) + max(0, itemCount - 1)
    }

    /// Returns the number of digits that an ordered list with a number of items keeps room for,
    /// which are those of its largest number and at least ``ListMarkers/minimumDigits``.
    func markerDigits(itemCount: Int) -> Int {
        max(ListMarkers.minimumDigits, String(lastNumber(itemCount: itemCount)).count)
    }

    /// The text that follows each number of an ordered list.
    var markerDelimiter: String {
        values.count > 1 && values[1] == 0x29 ? ")" : "."
    }
}
