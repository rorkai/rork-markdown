import CRorkMarkdown

/// One part of a block that lays out on its own, with its own copy of the records, the strings and
/// the text that it reads.
///
/// The core splits a block into elements. A layout job can read an element while the document goes
/// on changing.
///
/// It is `Sendable`, with its pointers `nonisolated(unsafe)`, because the core never changes an
/// element once it creates it, and every call on one except the free call may run on any thread at
/// the same time as others. Each read keeps the element until it ends, so `deinit`, which frees it,
/// runs only after the last read.
package final class TextElement: Sendable {
    /// What the core gives for the whole element. ``records`` and the like read its arrays.
    nonisolated(unsafe) let contents: RmdTextElementContents

    private nonisolated(unsafe) let pointer: OpaquePointer

    /// Takes ownership of an element from `rmd_document_content_element`.
    ///
    /// - Throws: ``CoreParser/Failure`` if the core does not give what it holds.
    init(taking element: OpaquePointer) throws(CoreParser.Failure) {
        var contents = RmdTextElementContents()
        let status = rmd_text_element_contents(element, &contents)
        self.contents = contents
        pointer = element
        guard status == RMD_OK else {
            throw CoreParser.Failure(status: status, message: "")
        }
    }

    deinit {
        var pointer: OpaquePointer? = pointer
        _ = rmd_text_element_free(&pointer)
    }

    /// Calls a function of the core with the element, which stays alive until the call returns.
    func withPointer<Result>(_ body: (OpaquePointer) -> Result) -> Result {
        withExtendedLifetime(self) { body(pointer) }
    }

    /// Calls a function of the core with several elements, which stay alive until the call returns.
    static func withPointers<Result>(
        to elements: some Collection<TextElement>,
        _ body: ([OpaquePointer?]) -> Result
    ) -> Result {
        withExtendedLifetime(elements) { body(elements.map(\.pointer)) }
    }

    /// The id of the block that holds the element.
    package var block: UInt64 { contents.block }

    /// What the element's part of the block holds.
    package var content: PartContent { PartContent(rawValue: contents.content) }

    /// The records around the element's own ones, outermost first, and then those.
    ///
    /// Each record covers only the element, so the element stays the same when the block grows
    /// after it.
    package var records: ElementRecords { ElementRecords(of: self) }

    /// The records that hold the element's own ones and that other elements can share, outermost
    /// first.
    ///
    /// Those around a card come first, and ``records`` lacks them.
    var containers: CoreValues<TextElement, RmdContainer> {
        CoreValues(owner: self, base: contents.containers, count: contents.container_count)
    }

    /// The records of the lists, items and quotes around a card, which cover only the element.
    var cardContainers: [ElementRecord] {
        withExtendedLifetime(self) {
            UnsafeBufferPointer(
                start: contents.card_containers,
                count: contents.card_container_count
            ).map(ElementRecord.init)
        }
    }

    /// The positions of the element's children among the children of the block's root, or `nil`
    /// when the element does not start with the root of a block that splits into its children.
    var children: Range<Int>? {
        contents.first_child == RMD_NO_INDEX
            ? nil : Int(contents.first_child)..<Int(contents.end_child)
    }

    /// The index in the block of the element's first record that no other element has.
    var firstRecord: Int { Int(contents.first_record) }

    /// The number of ``records`` that no other element has.
    var ownRecordCount: Int {
        contents.record_count + contents.card_container_count - contents.container_count
    }

    /// The length of the source that the element covers, in UTF-16 code units.
    var sourceLength: Int { contents.text_length }

    /// The width of the element's text in half ems.
    var halfEms: Int { Int(contents.half_ems) }

    /// The number of paragraphs, headings, table rows and lines of code in the element.
    var paragraphs: Int { Int(contents.paragraph_count) }

    /// The number of line breaks in the element's text, hard or soft, with a CRLF as one.
    var lineBreaks: Int { Int(contents.line_break_count) }

    /// Whether the element holds an image outside the cells of a table.
    var hasImages: Bool { contents.has_images }

    /// Whether the element holds only the markers of the items that start with the card beside it.
    var isMarker: Bool { content == .marker }

    /// Whether the text around a card runs right to left, so that the card leaves its right side
    /// free and its markers lie there.
    var isRightToLeft: Bool { contents.direction == RMD_WRITING_DIRECTION_RIGHT_TO_LEFT }

    /// About how many bytes of memory the element keeps.
    var retainedBytes: Int {
        MemoryLayout<RmdTextElementContents>.size
            + MemoryLayout<RmdRecord>.stride
            * (contents.record_count + contents.card_container_count)
            + MemoryLayout<UInt16>.stride * contents.text_length
            + contents.strings_length + MemoryLayout<UInt32>.stride * contents.string_count
            + MemoryLayout<RmdContainer>.stride * contents.container_count
            + MemoryLayout<RmdCutContainer>.stride * contents.cut_count
            + MemoryLayout<UInt32>.stride * contents.open_quote_count
    }

    /// Returns a string of a record by the index that the record holds among its values, or an
    /// empty one when the element has no string with the index.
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

    /// Returns the text between two offsets of the document, leaving out the part outside the
    /// element.
    func text(from lower: UInt32, to upper: UInt32) -> String {
        withText(from: lower, to: upper) { String(decoding: $0, as: UTF16.self) }
    }

    /// Returns the UTF-16 code units between two offsets of the document, leaving out the part
    /// outside the element.
    func codeUnits(from lower: UInt32, to upper: UInt32) -> [UInt16] {
        withText(from: lower, to: upper) { Array($0) }
    }

    /// Returns the UTF-16 code unit just before an offset of the document, or `nil` when the
    /// element does not hold it.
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

extension TextElement: Equatable {
    /// Returns whether two elements hold the same records, strings and text at the same offsets, so
    /// that they lay out the same.
    package static func == (first: TextElement, second: TextElement) -> Bool {
        var isEqual = false
        return first === second
            || withExtendedLifetime((first, second)) {
                rmd_text_element_is_equal(first.pointer, second.pointer, &isEqual) == RMD_OK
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
    /// The layout places the markers beside the card instead of above it.
    package static let marker = Self(rawValue: RMD_PART_MARKER)

    /// A code block or a table that lies on a card inside a list or a quote.
    package static let card = Self(rawValue: RMD_PART_CARD)
}

/// One node of an element's tree, as `docs/PatchFormat.md` describes a record.
///
/// The range from `start` up to but not including `end` counts UTF-16 code units of the source
/// text.
package struct ElementRecord: Equatable, Sendable {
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
    /// A kind with one string holds its index among the element's strings at value 0, and a kind
    /// with two strings holds the other one at value 1.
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

    /// The UTF-16 offset in the source where the marker of a task starts, such as `[ ]`, or `nil`
    /// for a record that is no task.
    var taskMarkerStart: Int? { kind == .item && flags & 1 != 0 ? Int(values[0]) : nil }

    /// Whether the record is the text from a single `$` on that may still turn out to be a formula
    /// or a price.
    var isWaitingFormula: Bool { kind == .inlineMath && flags & 2 != 0 }
}

/// The records of an element, or a row of a table with only one of its cells, in document order.
package struct ElementRecords: RandomAccessCollection, Sendable {
    /// The element whose text and strings the records read.
    let element: TextElement

    /// The row that stands before the records of a cell, or `nil` for all records of the element.
    private let row: ElementRecord?

    /// The index in the element of the record that would stand before the second one.
    private let offset: Int

    package let count: Int
    package var startIndex: Int { 0 }
    package var endIndex: Int { count }

    /// Returns all records of an element.
    init(of element: TextElement) {
        self.element = element
        row = nil
        offset = 0
        count = element.contents.record_count
    }

    /// Returns a row with only one of its cells.
    ///
    /// - Parameters:
    ///   - cell: The index of the cell among the records of the element.
    ///   - row: The index of its row.
    ///   - element: The element of a table that holds the row.
    init(cell: Int, ofRow row: Int, in element: TextElement) {
        let records = element.records
        let first = records[cell]
        var root = records[row]
        count = 1 + Swift.min(first.step, records.count - cell)
        root.size = UInt32(count)
        root.start = first.start
        root.end = first.end
        self.element = element
        self.row = root
        offset = cell - 1
    }

    /// Whether these are the records of one cell of a row.
    var isCell: Bool { row != nil }

    /// The index in the element of the cell that these records are, or `nil` for all records.
    var cell: Int? { isCell ? offset + 1 : nil }

    package subscript(position: Int) -> ElementRecord {
        precondition(position >= 0 && position < count)
        if position == 0, let row {
            return row
        }
        return withExtendedLifetime(element) {
            ElementRecord(
                UnsafeBufferPointer(
                    start: element.contents.records,
                    count: element.contents.record_count
                )[offset + position]
            )
        }
    }

    /// Returns the first string of a record, which is the text of a replaced segment, the info
    /// string of a code block or the address of a link or an image.
    func string(of record: ElementRecord) -> String {
        element.string(at: record.values[0])
    }

    /// Returns the text of a segment, or an empty one for a record that is not a segment.
    func text(of record: ElementRecord) -> String {
        switch record.kind {
        case .text: element.text(from: record.start, to: record.end)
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
}
