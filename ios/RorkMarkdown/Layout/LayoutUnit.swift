import CRorkMarkdown

/// One part of a block that lays out on its own, with its own copy of the records, the strings and
/// the text that it reads.
///
/// The core splits a block into units. A layout job can read a unit while the reply goes on
/// changing.
///
/// It is `Sendable`, with its pointers `nonisolated(unsafe)`, because the core never changes a unit
/// once it creates it, and every call on one except the free call may run on any thread at the same
/// time as others. Each read keeps the unit until it ends, so `deinit`, which frees it, runs only
/// after the last read.
package final class LayoutUnit: Sendable {
    /// What the core gives for the whole unit. ``records`` and the like read its arrays.
    nonisolated(unsafe) let contents: RmdLayoutUnitContents

    private nonisolated(unsafe) let pointer: OpaquePointer

    /// Takes ownership of a unit from `rmd_reply_layout_unit`.
    ///
    /// - Throws: ``CoreParser/Failure`` if the core does not give what it holds.
    init(taking unit: OpaquePointer) throws(CoreParser.Failure) {
        var contents = RmdLayoutUnitContents()
        let status = rmd_layout_unit_contents(unit, &contents)
        self.contents = contents
        pointer = unit
        guard status == RMD_OK else {
            throw CoreParser.Failure(status: status, message: "")
        }
    }

    deinit {
        var pointer: OpaquePointer? = pointer
        _ = rmd_layout_unit_free(&pointer)
    }

    /// Calls a function of the core with the unit, which stays alive until the call returns.
    func withPointer<Result>(_ body: (OpaquePointer) -> Result) -> Result {
        withExtendedLifetime(self) { body(pointer) }
    }

    /// The id of the block that holds the unit.
    package var block: UInt64 { contents.block }

    /// What the unit's part of the block holds.
    package var content: PartContent { PartContent(rawValue: contents.content) }

    /// The records around the unit's own ones, outermost first, and then those.
    ///
    /// Each record covers only the unit, so the unit stays the same when the block grows after it.
    package var records: UnitRecords { UnitRecords(of: self) }

    /// The records that hold the unit's own ones and that other units can share, outermost first.
    ///
    /// Those around a card come first, and ``records`` lacks them.
    var containers: CoreValues<LayoutUnit, RmdContainer> {
        CoreValues(owner: self, base: contents.containers, count: contents.container_count)
    }

    /// The records of the lists, items and quotes around a card, which cover only the unit.
    var cardContainers: [UnitRecord] {
        withExtendedLifetime(self) {
            UnsafeBufferPointer(
                start: contents.card_containers,
                count: contents.card_container_count
            ).map(UnitRecord.init)
        }
    }

    /// The positions of the unit's children among the children of the block's root, or `nil` when
    /// the unit does not start with the root of a block that splits into its children.
    var children: Range<Int>? {
        contents.first_child == RMD_NO_INDEX
            ? nil : Int(contents.first_child)..<Int(contents.end_child)
    }

    /// The index in the block of the unit's first record that no other unit has.
    var firstRecord: Int { Int(contents.first_record) }

    /// The number of ``records`` that no other unit has.
    var ownRecordCount: Int {
        contents.record_count + contents.card_container_count - contents.container_count
    }

    /// The length of the source that the unit covers, in UTF-16 code units.
    var sourceLength: Int { contents.text_length }

    /// The width of the unit's text in half ems.
    var halfEms: Int { Int(contents.half_ems) }

    /// The number of paragraphs, headings, table rows and lines of code in the unit.
    var paragraphs: Int { Int(contents.paragraph_count) }

    /// The number of line breaks in the unit's text, hard or soft, with a CRLF as one.
    var lineBreaks: Int { Int(contents.line_break_count) }

    /// Whether the unit holds an image outside the cells of a table.
    var hasImages: Bool { contents.has_images }

    /// Whether the unit holds only the markers of the items that start with the card beside it.
    var isMarker: Bool { content == .marker }

    /// Whether the text around a card runs right to left, so that the card leaves its right side
    /// free and its markers lie there.
    var isRightToLeft: Bool { contents.direction == RMD_WRITING_DIRECTION_RIGHT_TO_LEFT }

    /// About how many bytes of memory the unit keeps.
    var retainedBytes: Int {
        MemoryLayout<RmdLayoutUnitContents>.size
            + MemoryLayout<RmdRecord>.stride
            * (contents.record_count + contents.card_container_count)
            + MemoryLayout<UInt16>.stride * contents.text_length
            + contents.strings_length + MemoryLayout<UInt32>.stride * contents.string_count
            + MemoryLayout<RmdContainer>.stride * contents.container_count
            + MemoryLayout<RmdCutContainer>.stride * contents.cut_count
            + MemoryLayout<UInt32>.stride * contents.open_quote_count
    }

    /// Returns what the unit lacks of a list, an item or a quote.
    ///
    /// - Parameter record: The index of the container in ``records``.
    /// - Returns: The place of the first child that the unit holds, or `nil` when the unit holds all
    ///   of the container.
    func cut(ofRecord record: Int) -> RmdCutContainer? {
        withExtendedLifetime(self) {
            UnsafeBufferPointer(start: contents.cuts, count: contents.cut_count)
                .first { Int($0.record) == record }
        }
    }

    /// Returns whether a quote goes on below the unit.
    ///
    /// - Parameter record: The index of the quote in ``records``.
    /// - Returns: `true` if the rule beside the quote reaches the bottom of the unit.
    func isOpenQuote(_ record: Int) -> Bool {
        withExtendedLifetime(self) {
            UnsafeBufferPointer(start: contents.open_quotes, count: contents.open_quote_count)
                .contains { Int($0) == record }
        }
    }

    /// Returns a string of a record by the index that the record holds among its values, or an
    /// empty one when the unit has no string with the index.
    package func string(at index: UInt32) -> String {
        withExtendedLifetime(self) {
            let ends = UnsafeBufferPointer(
                start: contents.string_ends,
                count: contents.string_count
            )
            let index = Int(index)
            guard ends.indices.contains(index) else {
                return ""
            }
            let start = index == 0 ? 0 : Int(ends[index - 1])
            let bytes = UnsafeBufferPointer(start: contents.strings, count: contents.strings_length)
            return String(decoding: bytes[start..<Int(ends[index])], as: UTF8.self)
        }
    }

    /// Returns the text between two offsets of the reply, leaving out the part outside the unit.
    func text(from lower: UInt32, to upper: UInt32) -> String {
        withText(from: lower, to: upper) { String(decoding: $0, as: UTF16.self) }
    }

    /// Returns the UTF-16 code units between two offsets of the reply, leaving out the part outside
    /// the unit.
    func codeUnits(from lower: UInt32, to upper: UInt32) -> [UInt16] {
        withText(from: lower, to: upper) { Array($0) }
    }

    /// Returns the UTF-16 code unit just before an offset of the reply, or `nil` when the unit does
    /// not hold it.
    func codeUnit(before offset: UInt32) -> UInt16? {
        offset == 0 ? nil : withText(from: offset - 1, to: offset) { $0.first }
    }

    private func withText<Result>(
        from lower: UInt32,
        to upper: UInt32,
        _ body: (UnsafeBufferPointer<UInt16>) -> Result
    ) -> Result {
        withExtendedLifetime(self) {
            let text = UnsafeBufferPointer(start: contents.text, count: contents.text_length)
            let start = Int(contents.text_start)
            let lower = min(max(Int(lower) - start, 0), text.count)
            let upper = min(max(Int(upper) - start, lower), text.count)
            return body(UnsafeBufferPointer(rebasing: text[lower..<upper]))
        }
    }
}

extension LayoutUnit: Equatable {
    /// Returns whether two units hold the same records, strings and text at the same offsets, so
    /// that they lay out the same.
    package static func == (first: LayoutUnit, second: LayoutUnit) -> Bool {
        var isEqual = false
        return first === second
            || withExtendedLifetime((first, second)) {
                rmd_layout_unit_is_equal(first.pointer, second.pointer, &isEqual) == RMD_OK
                    && isEqual
            }
    }
}

/// What a part of a block holds, as the core splits a list or a quote at each code block and each
/// table inside it.
package struct PartContent: RawRepresentable, Hashable, Sendable {
    package let rawValue: UInt32

    package init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    /// The text of lists and quotes, or a whole block.
    package static let text = Self(rawValue: RMD_PART_TEXT)

    /// The markers of the list items whose first content is the card in the next part.
    ///
    /// The reply places the markers beside the card instead of above it.
    package static let marker = Self(rawValue: RMD_PART_MARKER)

    /// A code block or a table that lies on a card inside a list or a quote.
    package static let card = Self(rawValue: RMD_PART_CARD)
}

/// One node of a unit's tree, as `docs/PatchFormat.md` describes a record.
///
/// The range from `start` up to but not including `end` counts UTF-16 code units of the reply's
/// source.
package struct UnitRecord: Equatable, Sendable {
    package let kind: RecordKind

    /// Flags whose meaning depends on the kind.
    package let flags: UInt16

    /// The depth below the block's root, which is 0 for the root.
    package let depth: UInt16

    /// The number of records in the record's subtree, counting the record itself.
    package var size: UInt32

    var start: UInt32
    var end: UInt32

    /// The four values, whose meaning depends on the kind.
    ///
    /// A kind with one string holds its index among the unit's strings at value 0, and a kind with
    /// two strings holds the other one at value 1.
    package let values: SIMD4<UInt32>

    init(_ record: RmdRecord) {
        kind = RecordKind(rawValue: record.kind)
        flags = record.flags
        depth = record.depth
        size = record.size
        start = record.start
        end = record.end
        values = SIMD4(
            record.values.0,
            record.values.1,
            record.values.2,
            record.values.3
        )
    }

    /// The number of records from this one to the next one that lies beside it or above it.
    var step: Int { max(1, Int(size)) }

    /// Whether the items of the list have numbers.
    var isOrderedList: Bool { flags & 1 != 0 }

    /// The text that follows each number of an ordered list.
    var markerDelimiter: String { values[1] == 0x29 ? ")" : "." }

    /// Whether the closing delimiter of a formula has not arrived.
    var isOpenFormula: Bool { flags & 1 != 0 }

    /// Whether the record is the text from a single `$` on that may still turn out to be a formula
    /// or a price.
    var isWaitingFormula: Bool { kind == .inlineMath && flags & 2 != 0 }

    /// Whether the text of a waiting record shows, because the wait took too long.
    var showsWaitingText: Bool { flags & UInt16(RMD_RECORD_SHOWS_WAITING_TEXT) != 0 }
}

/// The records of a unit, or a row of a table with only one of its cells, in document order.
package struct UnitRecords: RandomAccessCollection, Sendable {
    /// The unit whose text and strings the records read.
    let unit: LayoutUnit

    /// The row that stands before the records of a cell, or `nil` for all records of the unit.
    private let row: UnitRecord?

    /// The index in the unit of the record that would stand before the second one.
    private let offset: Int

    package let count: Int
    package var startIndex: Int { 0 }
    package var endIndex: Int { count }

    /// Returns all records of a unit.
    init(of unit: LayoutUnit) {
        self.unit = unit
        row = nil
        offset = 0
        count = unit.contents.record_count
    }

    /// Returns a row with only one of its cells.
    ///
    /// - Parameters:
    ///   - cell: The index of the cell among the records of the unit.
    ///   - row: The index of its row.
    ///   - unit: The unit of a table that holds the row.
    init(cell: Int, ofRow row: Int, in unit: LayoutUnit) {
        let records = unit.records
        let first = records[cell]
        var root = records[row]
        count = 1 + Swift.min(first.step, records.count - cell)
        root.size = UInt32(count)
        root.start = first.start
        root.end = first.end
        self.unit = unit
        self.row = root
        offset = cell - 1
    }

    /// Whether these are the records of one cell of a row.
    var isCell: Bool { row != nil }

    /// The index in the unit of the cell that these records are, or `nil` for all records.
    var cell: Int? { isCell ? offset + 1 : nil }

    package subscript(position: Int) -> UnitRecord {
        precondition(position >= 0 && position < count)
        if position == 0, let row {
            return row
        }
        return withExtendedLifetime(unit) {
            UnitRecord(
                UnsafeBufferPointer(
                    start: unit.contents.records,
                    count: unit.contents.record_count
                )[offset + position]
            )
        }
    }

    /// Returns the first string of a record, which is the text of a replaced segment, the info
    /// string of a code block or the address of a link or an image.
    func string(of record: UnitRecord) -> String {
        unit.string(at: record.values[0])
    }

    /// Returns the text of a segment, or an empty one for a record that is not a segment.
    func text(of record: UnitRecord) -> String {
        switch record.kind {
        case .text: unit.text(from: record.start, to: record.end)
        case .replaced: string(of: record)
        default: ""
        }
    }

    /// Returns the text of the segments in a range of the records, in order.
    package func text(in range: Range<Int>) -> String {
        range.clamped(to: indices).reduce(into: "") { text, index in
            text += self.text(of: self[index])
        }
    }

    /// Returns the indexes of the children of a record.
    func children(of index: Int) -> [Int] {
        var children: [Int] = []
        let end = Swift.min(index + Int(self[index].size), count)
        var child = index + 1
        while child < end {
            children.append(child)
            child += self[child].step
        }
        return children
    }

    /// Returns what the unit lacks of a list, an item or a quote, or `nil` when it holds all of it.
    func cut(ofRecord record: Int) -> RmdCutContainer? {
        isCell ? nil : unit.cut(ofRecord: record)
    }
}
