/// The header of a patch that passed the header checks.
package struct PatchHeader: Equatable, Sendable {
    /// The flag bits, which ``isFullReplacement`` and ``replacedInput`` read.
    ///
    /// A reader ignores every bit other than bits 0 and 1.
    package let flags: UInt32

    /// The generation of the source that the patch describes.
    package let generation: UInt64

    /// The revision that an ordinary patch applies on top of.
    package let baseRevision: UInt64

    /// The revision that the model has once the patch applies.
    package let newRevision: UInt64

    /// The length of the header in bytes, which is where the section table starts.
    let length: Int

    /// The number of entries in the section table.
    let sectionCount: Int

    /// Whether the patch builds a new reply from an empty model instead of changing the current one.
    package var isFullReplacement: Bool {
        flags & 1 != 0
    }

    /// Whether the core replaced malformed UTF-8 in its input with U+FFFD.
    package var replacedInput: Bool {
        flags & 2 != 0
    }
}

extension PatchRecord {
    /// The flag of a waiting record whose text shows, which no patch sets.
    private static let showsWaitingTextFlag: UInt16 = 1 << 15

    /// Whether the closing delimiter of a formula has not arrived.
    var isOpenFormula: Bool {
        flags & 1 != 0
    }

    /// Whether the record is the text from a single `$` on that may still turn out to be a formula
    /// or a price.
    var isWaitingFormula: Bool {
        kind == .inlineMath && flags & 2 != 0
    }

    /// Whether the text of a waiting record shows, because the wait took too long.
    var showsWaitingText: Bool {
        get { flags & Self.showsWaitingTextFlag != 0 }
        set {
            if newValue {
                flags |= Self.showsWaitingTextFlag
            } else {
                flags &= ~Self.showsWaitingTextFlag
            }
        }
    }
}

/// One record of a block, as a patch writes it.
///
/// A range counts UTF-16 code units of the reply's source, from `start` up to but not including
/// `end`.
package struct PatchRecord: Equatable, Sendable {
    package var kind: RecordKind

    /// Flags whose meaning depends on the kind.
    package var flags: UInt16

    /// The depth below the block's root, which is 0 for the root.
    package var depth: UInt16

    /// The number of records in the record's subtree, counting the record itself.
    package var size: UInt32

    package var start: UInt32

    package var end: UInt32

    /// The four values, whose meaning depends on the kind.
    package var values: RecordValues

    /// The strings that the values reference, in the order of the values.
    package var strings: [String]

    /// Creates a record.
    package init(
        kind: RecordKind,
        flags: UInt16,
        depth: UInt16,
        size: UInt32,
        start: UInt32,
        end: UInt32,
        values: RecordValues,
        strings: [String]
    ) {
        self.kind = kind
        self.flags = flags
        self.depth = depth
        self.size = size
        self.start = start
        self.end = end
        self.values = values
        self.strings = strings
    }
}

/// The four values of a record, whose meaning depends on the record's kind.
///
/// The values live inside the record, so a record allocates nothing for them when it is decoded,
/// copied or released. A reply can hold tens of thousands of records. An array literal with fewer
/// than four values leaves the rest at 0.
package struct RecordValues: RandomAccessCollection, MutableCollection, Hashable, Sendable,
    ExpressibleByArrayLiteral
{
    private var value0: UInt32 = 0
    private var value1: UInt32 = 0
    private var value2: UInt32 = 0
    private var value3: UInt32 = 0

    /// Creates four values that are all 0.
    package init() {}

    /// Creates the four values in order.
    package init(_ value0: UInt32, _ value1: UInt32, _ value2: UInt32, _ value3: UInt32) {
        self.value0 = value0
        self.value1 = value1
        self.value2 = value2
        self.value3 = value3
    }

    /// Creates the values from at most four elements, and leaves the rest at 0.
    package init(arrayLiteral elements: UInt32...) {
        precondition(elements.count <= 4, "A record holds four values.")
        for (index, element) in elements.enumerated() {
            self[index] = element
        }
    }

    /// The index of the first value, which is always 0.
    package var startIndex: Int {
        0
    }

    /// The index past the last value, which is always 4.
    package var endIndex: Int {
        4
    }

    /// Accesses a value by its index from 0 to 3.
    package subscript(position: Int) -> UInt32 {
        get {
            switch position {
            case 0: value0
            case 1: value1
            case 2: value2
            case 3: value3
            default: preconditionFailure("A record holds four values.")
            }
        }
        set {
            switch position {
            case 0: value0 = newValue
            case 1: value1 = newValue
            case 2: value2 = newValue
            case 3: value3 = newValue
            default: preconditionFailure("A record holds four values.")
            }
        }
    }
}

/// An ancestor entry of a Replace, which gives the ancestor's subtree after the change.
package struct PatchAncestor: Equatable, Sendable {
    /// The index of the ancestor in its block.
    package var index: UInt32

    /// The size of the ancestor's subtree after the change.
    package var size: UInt32

    /// The end of the ancestor's range after the change.
    package var end: UInt32
}

/// The records that a Replace removes from a block, and the records it inserts in their place.
package struct PatchRun: Sendable {
    /// The index in the block of the first record to remove.
    ///
    /// If the run removes nothing, the inserted records go before the record at this index, or
    /// after the parent's last child when the index is one past the end of the parent's subtree.
    package var start: UInt32

    /// The number of records to remove.
    package var removed: UInt32

    /// The records to insert, which form whole subtrees.
    package var records: [PatchRecord]

    /// The ancestor entries from the block's root down to the parent of the run.
    package var ancestors: [PatchAncestor]
}

/// One operation of a patch.
package enum PatchOperation: Sendable {
    /// Adds a block after the block with the id `after`, or first when `after` is 0.
    case insert(block: UInt64, after: UInt64, records: [PatchRecord])

    /// Removes a run of records from a block and inserts new records in their place.
    case replace(block: UInt64, run: PatchRun)

    /// Changes the kind, flags and values of one record, and leaves the tree and every range as
    /// they are.
    case update(
        block: UInt64,
        index: UInt32,
        kind: RecordKind,
        flags: UInt16,
        values: RecordValues,
        strings: [String]
    )

    /// Deletes a block.
    case remove(block: UInt64)

    /// Shows the source as plain text from a UTF-16 offset on.
    case plainTextFromHere(offset: UInt32)
}

/// An entry of the diagnostics section, which tells the platform what the core did with its input.
package struct PatchDiagnostic: Equatable, Sendable {
    /// The code which says that the core replaced malformed UTF-8 in the range with U+FFFD.
    package static let replacedInputCode: UInt32 = 1

    /// The code, which a reader may not know.
    package var code: UInt32

    /// A value whose meaning depends on the code.
    package var value: UInt32

    /// The start of the range the entry is about, in UTF-16 code units of the source.
    package var start: UInt32

    /// The end of the range the entry is about, in UTF-16 code units of the source.
    package var end: UInt32
}

/// The operations and diagnostics of a patch that passed every decoding check.
package struct PatchBody: Sendable {
    /// The operations in the order they apply.
    package var operations: [PatchOperation]

    /// Every diagnostic in the patch, including those whose code the reader does not know.
    package var diagnostics: [PatchDiagnostic]
}

/// The decoding stages of patch format 1.0, which turn the bytes of a patch into a header and a
/// body.
///
/// The decoder reads every integer as little-endian from any byte offset, so the bytes need no
/// alignment. Each operation takes time in proportion to the number of records it names. The
/// decoder checks only what the bytes alone can show, and ``PatchConsumer`` runs the checks that
/// need the model.
package enum PatchDecoder {
    /// Runs the header checks and returns the header.
    ///
    /// - Parameter patch: The bytes of the whole patch.
    /// - Returns: The header of a patch whose buffer holds a whole header of major version 1 and
    ///   whose patch length equals the length of the buffer.
    /// - Throws: The first of the checks `truncated`, `magic`, `major-version`, `header-length`
    ///   and `patch-length` that fails.
    package static func header(of patch: [UInt8]) throws(PatchFailure) -> PatchHeader {
        let bytes = PatchBytes(bytes: patch)
        guard patch.count >= PatchFormat.headerLength else {
            throw .truncated
        }
        guard patch.starts(with: PatchFormat.magic) else {
            throw .magic
        }
        guard bytes.load(UInt16.self, at: 4) == PatchFormat.majorVersion else {
            throw .majorVersion
        }
        let headerLength = Int(try bytes.load(UInt32.self, at: 8).unwrapped(or: .truncated))
        guard headerLength >= PatchFormat.headerLength, headerLength <= patch.count else {
            throw .headerLength
        }
        let patchLength = Int(try bytes.load(UInt32.self, at: 12).unwrapped(or: .truncated))
        guard patchLength == patch.count else {
            throw .patchLength
        }
        return PatchHeader(
            flags: try bytes.load(UInt32.self, at: 16).unwrapped(or: .truncated),
            generation: try bytes.load(UInt64.self, at: 24).unwrapped(or: .truncated),
            baseRevision: try bytes.load(UInt64.self, at: 32).unwrapped(or: .truncated),
            newRevision: try bytes.load(UInt64.self, at: 40).unwrapped(or: .truncated),
            length: headerLength,
            sectionCount: Int(try bytes.load(UInt32.self, at: 20).unwrapped(or: .truncated))
        )
    }

    /// Runs the section and operation checks on a patch whose header passed its checks.
    ///
    /// The operations come back decoded but not applied, so they can still fail the checks that
    /// ``PatchConsumer`` runs against its model.
    ///
    /// - Parameters:
    ///   - patch: The bytes of the whole patch.
    ///   - header: The header that ``header(of:)`` returned for the same bytes.
    /// - Returns: The operations in the order they apply, and every diagnostic.
    /// - Throws: The first section, operation or record check that fails, from `section-table`
    ///   through `utf8`.
    package static func body(
        of patch: [UInt8],
        header: PatchHeader
    ) throws(PatchFailure) -> PatchBody {
        let bytes = PatchBytes(bytes: patch)
        let sections = try sections(of: bytes, header: header)
        let diagnostics = stride(
            from: sections.diagnostics.offset,
            to: sections.diagnostics.end,
            by: PatchFormat.diagnosticLength
        ).compactMap { at -> PatchDiagnostic? in
            guard let code = bytes.load(UInt32.self, at: at),
                let value = bytes.load(UInt32.self, at: at + 4),
                let start = bytes.load(UInt32.self, at: at + 8),
                let end = bytes.load(UInt32.self, at: at + 12)
            else {
                return nil
            }
            return PatchDiagnostic(code: code, value: value, start: start, end: end)
        }
        var reader = OperationReader(
            bytes: bytes,
            sections: sections,
            isFullReplacement: header.isFullReplacement
        )
        return PatchBody(operations: try reader.operations(), diagnostics: diagnostics)
    }

    private static func sections(
        of bytes: PatchBytes,
        header: PatchHeader
    ) throws(PatchFailure) -> Sections {
        let tableStart = header.length
        let tableEnd = tableStart + header.sectionCount * PatchFormat.sectionEntryLength
        guard tableEnd <= bytes.count else {
            throw .sectionTable
        }
        var entries: [(kind: UInt32, section: Section)] = []
        for entry in 0..<header.sectionCount {
            let at = tableStart + entry * PatchFormat.sectionEntryLength
            let kind = try bytes.load(UInt32.self, at: at).unwrapped(or: .sectionTable)
            let offset = try bytes.load(UInt32.self, at: at + 8).unwrapped(or: .sectionTable)
            let length = try bytes.load(UInt32.self, at: at + 12).unwrapped(or: .sectionTable)
            let section = Section(offset: Int(offset), length: Int(length))
            guard section.offset >= tableEnd, section.end <= bytes.count else {
                throw .sectionBounds
            }
            entries.append((kind, section))
        }
        let ordered = entries.map(\.section).filter { $0.length > 0 }.sorted {
            $0.offset < $1.offset
        }
        if zip(ordered, ordered.dropFirst()).contains(where: { $0.end > $1.offset }) {
            throw .sectionOverlap
        }
        var found = Sections()
        var seen: Set<SectionKind> = []
        for (kind, section) in entries {
            guard let known = SectionKind(rawValue: kind) else {
                continue
            }
            guard seen.insert(known).inserted else {
                throw .duplicateSection
            }
            found[known] = section
        }
        guard found.records.length.isMultiple(of: PatchFormat.recordLength) else {
            throw .records
        }
        guard found.diagnostics.length.isMultiple(of: PatchFormat.diagnosticLength) else {
            throw .diagnostics
        }
        return found
    }
}

private struct PatchBytes {
    let bytes: [UInt8]

    var count: Int {
        bytes.count
    }

    func load<Value: FixedWidthInteger & UnsignedInteger>(
        _ type: Value.Type,
        at offset: Int
    ) -> Value? {
        let width = MemoryLayout<Value>.size
        guard offset >= 0, offset <= bytes.count - width else {
            return nil
        }
        let value = bytes.withUnsafeBytes {
            $0.loadUnaligned(fromByteOffset: offset, as: Value.self)
        }
        return Value(littleEndian: value)
    }

    func values(at offset: Int) -> RecordValues {
        RecordValues(
            load(UInt32.self, at: offset) ?? 0,
            load(UInt32.self, at: offset + 4) ?? 0,
            load(UInt32.self, at: offset + 8) ?? 0,
            load(UInt32.self, at: offset + 12) ?? 0
        )
    }
}

private enum SectionKind: UInt32 {
    case operations = 1
    case records = 2
    case strings = 3
    case diagnostics = 4
}

private struct Section {
    var offset = 0
    var length = 0

    var end: Int {
        offset + length
    }
}

private struct Sections {
    var operations = Section()
    var records = Section()
    var strings = Section()
    var diagnostics = Section()

    subscript(kind: SectionKind) -> Section {
        get {
            switch kind {
            case .operations: operations
            case .records: records
            case .strings: strings
            case .diagnostics: diagnostics
            }
        }
        set {
            switch kind {
            case .operations: operations = newValue
            case .records: records = newValue
            case .strings: strings = newValue
            case .diagnostics: diagnostics = newValue
            }
        }
    }
}

private enum RunShape {
    case block
    case subtrees
}

private struct OpenRecord {
    var endIndex: Int
    var depth: Int
    var start: UInt32
    var end: UInt32
    var lastChildEnd: UInt32
}

private struct OperationReader {
    static let minimumPooledLength = 256

    let bytes: PatchBytes
    let sections: Sections
    let isFullReplacement: Bool
    var pooledStrings: [Range<Int>: String] = [:]

    mutating func operations() throws(PatchFailure) -> [PatchOperation] {
        let end = sections.operations.end
        var at = sections.operations.offset
        var operations: [PatchOperation] = []
        var followsPlainText = false
        while at < end {
            let code = try operationField(at: at)
            guard let opcode = PatchOpcode(rawValue: code),
                !isFullReplacement || opcode == .insert || opcode == .plainTextFromHere
            else {
                throw .opcode
            }
            guard !followsPlainText else {
                throw .plainTextPosition
            }
            var ancestorCount = 0
            if opcode == .replace {
                ancestorCount = Int(try operationField(at: at + 2))
                guard (1...PatchFormat.maximumAncestorCount).contains(ancestorCount) else {
                    throw .ancestorCount
                }
            }
            let length = opcode.length(ancestorCount: ancestorCount)
            guard at + length <= end else {
                throw .operationBounds
            }
            operations.append(try operation(opcode, at: at))
            followsPlainText = opcode == .plainTextFromHere
            at += length
        }
        return operations
    }

    private func operationField(at offset: Int) throws(PatchFailure) -> UInt16 {
        guard offset + 2 <= sections.operations.end, let value = bytes.load(UInt16.self, at: offset)
        else {
            throw .operationBounds
        }
        return value
    }

    private mutating func operation(_ opcode: PatchOpcode, at start: Int) throws(PatchFailure)
        -> PatchOperation
    {
        func u16(_ offset: Int) -> UInt16 {
            bytes.load(UInt16.self, at: start + offset) ?? 0
        }
        func u32(_ offset: Int) -> UInt32 {
            bytes.load(UInt32.self, at: start + offset) ?? 0
        }
        func u64(_ offset: Int) -> UInt64 {
            bytes.load(UInt64.self, at: start + offset) ?? 0
        }
        switch opcode {
        case .insert:
            let count = u32(4)
            guard count > 0 else {
                throw .recordReference
            }
            return .insert(
                block: u64(8),
                after: u64(16),
                records: try run(first: u32(24), count: count, shape: .block)
            )
        case .replace:
            let ancestors = (0..<Int(u16(2))).map { entry in
                let base = PatchFormat.replaceLength + entry * PatchFormat.ancestorEntryLength
                return PatchAncestor(index: u32(base), size: u32(base + 4), end: u32(base + 8))
            }
            let records = try run(first: u32(24), count: u32(20), shape: .subtrees)
            return .replace(
                block: u64(8),
                run: PatchRun(
                    start: u32(4),
                    removed: u32(16),
                    records: records,
                    ancestors: ancestors
                )
            )
        case .update:
            let kind = RecordKind(rawValue: u16(2))
            let values = bytes.values(at: start + 20)
            return .update(
                block: u64(8),
                index: u32(4),
                kind: kind,
                flags: u16(16),
                values: values,
                strings: try strings(kind: kind, values: values)
            )
        case .remove:
            return .remove(block: u64(8))
        case .plainTextFromHere:
            return .plainTextFromHere(offset: u32(4))
        }
    }

    private mutating func run(
        first: UInt32,
        count: UInt32,
        shape: RunShape
    ) throws(PatchFailure) -> [PatchRecord] {
        let first = Int(first)
        let count = Int(count)
        let available = sections.records.length / PatchFormat.recordLength
        if count > 0, first + count > available {
            throw .recordReference
        }
        var records: [PatchRecord] = []
        records.reserveCapacity(count)
        var open: [OpenRecord] = []
        var lastTopEnd: UInt32?
        for position in 0..<count {
            var record = self.record(
                at: sections.records.offset + (first + position) * PatchFormat.recordLength
            )
            while let parent = open.last, parent.endIndex <= position {
                open.removeLast()
            }
            try Self.checkSubtree(
                of: record,
                position: position,
                count: count,
                shape: shape,
                parent: open.last
            )
            try Self.checkDepth(
                of: record,
                position: position,
                shape: shape,
                parent: open.last,
                first: records.first
            )
            try Self.checkRange(of: record, open: &open, lastTopEnd: &lastTopEnd)
            record.strings = try strings(kind: record.kind, values: record.values)
            open.append(
                OpenRecord(
                    endIndex: position + Int(record.size),
                    depth: Int(record.depth),
                    start: record.start,
                    end: record.end,
                    lastChildEnd: record.start
                )
            )
            records.append(record)
        }
        return records
    }

    private func record(at offset: Int) -> PatchRecord {
        PatchRecord(
            kind: RecordKind(rawValue: bytes.load(UInt16.self, at: offset) ?? 0),
            flags: bytes.load(UInt16.self, at: offset + 2) ?? 0,
            depth: bytes.load(UInt16.self, at: offset + 4) ?? 0,
            size: bytes.load(UInt32.self, at: offset + 8) ?? 0,
            start: bytes.load(UInt32.self, at: offset + 12) ?? 0,
            end: bytes.load(UInt32.self, at: offset + 16) ?? 0,
            values: bytes.values(at: offset + 20),
            strings: []
        )
    }

    private mutating func strings(kind: RecordKind, values: RecordValues) throws(PatchFailure)
        -> [String]
    {
        let count = kind.referenceCount
        guard count > 0 else {
            return []
        }
        let pool = sections.strings
        func poolRange(of reference: Int) -> Range<Int> {
            let offset = Int(values[reference * 2])
            return pool.offset + offset..<pool.offset + offset + Int(values[reference * 2 + 1])
        }
        for reference in 0..<count where poolRange(of: reference).upperBound > pool.end {
            throw .stringReference
        }
        var strings: [String] = []
        strings.reserveCapacity(count)
        for reference in 0..<count {
            let range = poolRange(of: reference)
            let isPooled = range.count >= Self.minimumPooledLength
            if isPooled, let text = pooledStrings[range] {
                strings.append(text)
                continue
            }
            guard let text = String(validating: bytes.bytes[range], as: UTF8.self) else {
                throw .utf8
            }
            if isPooled {
                pooledStrings[range] = text
            }
            strings.append(text)
        }
        return strings
    }

    private static func checkSubtree(
        of record: PatchRecord,
        position: Int,
        count: Int,
        shape: RunShape,
        parent: OpenRecord?
    ) throws(PatchFailure) {
        let size = Int(record.size)
        let limit = parent?.endIndex ?? count
        let coversBlock = shape == .subtrees || position > 0 || size == count
        guard size > 0, position + size <= limit, !record.kind.isSegment || size == 1, coversBlock
        else {
            throw .subtree
        }
    }

    private static func checkDepth(
        of record: PatchRecord,
        position: Int,
        shape: RunShape,
        parent: OpenRecord?,
        first: PatchRecord?
    ) throws(PatchFailure) {
        let expected =
            switch (parent, shape, first) {
            case (let parent?, _, _): parent.depth + 1
            case (nil, .block, _): 0
            case (nil, .subtrees, let first?) where position > 0: Int(first.depth)
            case (nil, .subtrees, _): Int(record.depth)
            }
        guard Int(record.depth) == expected else {
            throw .depth
        }
    }

    private static func checkRange(
        of record: PatchRecord,
        open: inout [OpenRecord],
        lastTopEnd: inout UInt32?
    ) throws(PatchFailure) {
        guard record.start <= record.end else {
            throw .range
        }
        if let parent = open.indices.last {
            guard record.start >= open[parent].start, record.end <= open[parent].end,
                record.start >= open[parent].lastChildEnd
            else {
                throw .range
            }
            open[parent].lastChildEnd = record.end
        } else {
            if let previousEnd = lastTopEnd, record.start < previousEnd {
                throw .range
            }
            lastTopEnd = record.end
        }
    }
}

extension Optional {
    fileprivate func unwrapped(or failure: PatchFailure) throws(PatchFailure) -> Wrapped {
        guard let self else {
            throw failure
        }
        return self
    }
}
