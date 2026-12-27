import CRorkMarkdown

/// Streams a document through the C ABI of the core and writes the transcript that the
/// `transcript` program of `crates/rork-markdown-benchmark` writes for the same document.
///
/// The document streams with math on in the appends that the Rust program's `appends` function
/// returns, and the document's content follows the parser after each of them. After the finish, the
/// document is reset to generation 2 with its whole text and finished again. A call that fails
/// writes its status, which no Rust transcript holds, and ends the document.
enum StreamTranscript {
    static func stream(name: String, text: [UInt8]) -> String {
        let host = Host()
        host.transcript += "document \(name)\n"
        do {
            try host.create()
            for (index, piece) in DocumentAppends.split(text).enumerated() {
                try host.parse { parser, buffer in
                    piece.withUnsafeBufferPointer { bytes in
                        rmd_parser_append(parser, bytes.baseAddress, bytes.count, &buffer)
                    }
                }
                host.transcript += "append \(index + 1)\n"
                try host.update()
            }
            try host.finish()
            host.writeUnits()
            try host.reset(text)
            try host.finish()
            host.writeUnits()
        } catch {
            host.transcript += "failed \(error.call) \(error.status)\n"
        }
        return host.transcript
    }
}

/// A call that did not succeed.
private struct Failure: Error {
    let call: String
    let status: RmdStatus
}

/// The parser and the content of one document, as a host app holds them.
private final class Host {
    var transcript = ""

    /// The id and the described units of each part, from top to bottom.
    ///
    /// Only the units that a change names are read again, as a host app does, so a change that
    /// names too few of them leaves a stale unit here.
    private var parts: [(id: UInt64, units: [String])] = []

    private var parser: OpaquePointer?
    private var content: OpaquePointer?

    deinit {
        _ = rmd_document_content_free(&content)
        _ = rmd_parser_free(&parser)
    }

    func create() throws(Failure) {
        let isSupported = rmd_abi_version() == RMD_ABI_VERSION
        try check("rmd_abi_version", isSupported ? RMD_OK : RMD_UNSUPPORTED)
        try check("rmd_parser_create", rmd_parser_create(RMD_PARSER_MATH_ALL, &parser))
        try check("rmd_document_content_create", rmd_document_content_create(&content))
    }

    /// Calls an export that changes the parser, and frees the patch that it can return.
    func parse(_ export: (OpaquePointer?, inout OpaquePointer?) -> RmdStatus) throws(Failure) {
        var buffer: OpaquePointer?
        let status = export(parser, &buffer)
        _ = rmd_buffer_free(&buffer)
        try check("The parser", status == RMD_NO_CHANGE ? RMD_OK : status)
    }

    func finish() throws(Failure) {
        try parse { rmd_parser_finish($0, &$1) }
        transcript += "finish\n"
        try update()
    }

    /// Replaces the text of the document under generation 2, whose parts are all new.
    func reset(_ text: [UInt8]) throws(Failure) {
        try parse { parser, buffer in
            text.withUnsafeBufferPointer { bytes in
                rmd_parser_reset(parser, 2, bytes.baseAddress, bytes.count, &buffer)
            }
        }
        transcript += "reset 2\n"
        parts = []
        try update()
    }

    /// Follows the parser and writes what changed.
    func update() throws(Failure) {
        var change = RmdDocumentContentChange()
        try check(
            "rmd_document_content_update",
            rmd_document_content_update(content, parser, &change)
        )
        let removed = Array(UnsafeBufferPointer(start: change.removed, count: change.removed_count))
        parts.removeAll { removed.contains($0.id) }
        for part in UnsafeBufferPointer(start: change.parts, count: change.part_count) {
            let change =
                switch part.change {
                case RMD_PART_NEW: "new"
                case RMD_PART_REPLACED: "replaced"
                case RMD_PART_UNITS_CHANGED: "units"
                default: "unknown"
                }
            if part.change == RMD_PART_NEW {
                parts.insert((part.id, []), at: part.index)
            }
            let first = Int(part.first_unit)
            let same = Int(part.same_unit_count)
            let earlierEnd = parts[part.index].units.count - same
            guard parts[part.index].id == part.id, first < part.unit_count - same,
                first <= earlierEnd
            else {
                throw Failure(call: "part \(part.id)", status: RMD_INVALID_ARGUMENT)
            }
            var changed: [String] = []
            for index in first..<(part.unit_count - same) {
                changed.append(try describeUnit(index, ofPart: part.index))
            }
            parts[part.index].units.replaceSubrange(first..<earlierEnd, with: changed)
            transcript +=
                "part \(part.id) at \(part.index) \(change) \(first)"
                + " record \(part.first_record) of \(part.unit_count)"
                + " same \(same)"
                + " \(fnv1a(changed.joined().utf8))\n"
        }
        for id in removed {
            transcript += "removed \(id)\n"
        }
        if change.waiting_start != RMD_NO_INDEX {
            transcript += "waiting \(change.waiting_start)\n"
        }
    }

    /// Writes the units that the changes so far leave.
    func writeUnits() {
        for part in parts {
            transcript += part.units.joined()
        }
    }

    private func describeUnit(_ index: Int, ofPart part: Int) throws(Failure) -> String {
        var unit: OpaquePointer?
        try check(
            "rmd_document_content_element",
            rmd_document_content_element(content, part, index, &unit)
        )
        defer { _ = rmd_layout_unit_free(&unit) }
        var contents = RmdLayoutUnitContents()
        try check("rmd_layout_unit_contents", rmd_layout_unit_contents(unit, &contents))
        return describe(contents)
    }

    private func check(_ call: String, _ status: RmdStatus) throws(Failure) {
        guard status == RMD_OK else {
            throw Failure(call: call, status: status)
        }
    }
}

/// Returns everything that a unit holds, with its text and its strings as digests.
private func describe(_ unit: RmdLayoutUnitContents) -> String {
    let content =
        switch unit.content {
        case RMD_PART_TEXT: "text"
        case RMD_PART_MARKER: "marker"
        case RMD_PART_CARD: "card"
        default: "unknown"
        }
    let direction =
        switch unit.direction {
        case RMD_WRITING_DIRECTION_LEFT_TO_RIGHT: "left-to-right"
        case RMD_WRITING_DIRECTION_RIGHT_TO_LEFT: "right-to-left"
        case RMD_WRITING_DIRECTION_NATURAL: "natural"
        default: "unknown"
        }
    let text = UnsafeBufferPointer(start: unit.text, count: unit.text_length)
    let hasChildren = unit.first_child != RMD_NO_INDEX || unit.end_child != RMD_NO_INDEX
    var lines = [
        "unit \(unit.block) \(content) \(direction) first=\(unit.first_record)"
            + " digits=\(unit.marker_digits)"
            + " counts=\(unit.half_ems),\(unit.paragraph_count),\(unit.line_break_count)"
            + " images=\(unit.has_images)"
            + " strings=\(unit.string_count),\(unit.strings_length)"
            + (hasChildren ? " children=\(unit.first_child)..\(unit.end_child)" : ""),
        "  source \(unit.text_start)+\(unit.text_length) \(fnv1a(text))",
    ]
    for container in UnsafeBufferPointer(start: unit.containers, count: unit.container_count) {
        let digits = container.marker_digits
        lines.append("  container \(container.record) \(container.position) \(digits)")
    }
    for cut in UnsafeBufferPointer(start: unit.cuts, count: unit.cut_count) {
        lines.append("  cut \(cut.record) \(cut.first_position) \(cut.marker_digits)")
    }
    for quote in UnsafeBufferPointer(start: unit.open_quotes, count: unit.open_quote_count) {
        lines.append("  open-quote \(quote)")
    }
    let around = UnsafeBufferPointer(start: unit.card_containers, count: unit.card_container_count)
    lines += around.map { describe($0, as: "around") }
    let records = UnsafeBufferPointer(start: unit.records, count: unit.record_count)
    lines += records.map { describe($0, as: "record") }
    let strings = UnsafeBufferPointer(start: unit.strings, count: unit.strings_length)
    var start = 0
    for end in UnsafeBufferPointer(start: unit.string_ends, count: unit.string_count) {
        let string = strings[start..<Int(end)]
        lines.append("  string \(string.count) \(fnv1a(string))")
        start = Int(end)
    }
    return lines.joined(separator: "\n") + "\n"
}

private func describe(_ record: RmdRecord, as label: String) -> String {
    let (first, second, third, fourth) = record.values
    return "  \(label) \(record.kind) flags=\(record.flags) depth=\(record.depth)"
        + " size=\(record.size) \(record.start)..\(record.end)"
        + " values=\(first),\(second),\(third),\(fourth)"
}

/// Returns the 64-bit FNV-1a hash of numbers, each taken as one step.
private func fnv1a(_ numbers: some Sequence<some UnsignedInteger>) -> String {
    let hash = numbers.reduce(0xCBF2_9CE4_8422_2325 as UInt64) { hash, number in
        (hash ^ UInt64(number)) &* 0x0000_0100_0000_01B3
    }
    let digits = String(hash, radix: 16)
    return "fnv1a=\(String(repeating: "0", count: 16 - digits.count))\(digits)"
}
