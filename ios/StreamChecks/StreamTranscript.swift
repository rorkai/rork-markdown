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
            host.writeElements()
            try host.reset(text)
            try host.finish()
            host.writeElements()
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

    /// The id and the described elements of each part, from top to bottom.
    ///
    /// Only the elements that a change names are read again, as a host app does, so a change that
    /// names too few of them leaves a stale element here.
    private var parts: [(id: UInt64, elements: [String])] = []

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
                case RMD_PART_ELEMENTS_CHANGED: "units"
                default: "unknown"
                }
            if part.change == RMD_PART_NEW {
                parts.insert((part.id, []), at: part.index)
            }
            let first = Int(part.first_element)
            let same = Int(part.same_element_count)
            let earlierEnd = parts[part.index].elements.count - same
            guard parts[part.index].id == part.id, first < part.element_count - same,
                first <= earlierEnd
            else {
                throw Failure(call: "part \(part.id)", status: RMD_INVALID_ARGUMENT)
            }
            var changed: [String] = []
            for index in first..<(part.element_count - same) {
                changed.append(try describeElement(index, ofPart: part.index))
            }
            parts[part.index].elements.replaceSubrange(first..<earlierEnd, with: changed)
            transcript +=
                "part \(part.id) at \(part.index) \(change) \(first)"
                + " record \(part.first_record) of \(part.element_count)"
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

    /// Writes the elements that the changes so far leave.
    func writeElements() {
        for part in parts {
            transcript += part.elements.joined()
        }
    }

    private func describeElement(_ index: Int, ofPart part: Int) throws(Failure) -> String {
        var element: OpaquePointer?
        try check(
            "rmd_document_content_element",
            rmd_document_content_element(content, part, index, &element)
        )
        defer { _ = rmd_text_element_free(&element) }
        var contents = RmdTextElementContents()
        try check("rmd_text_element_contents", rmd_text_element_contents(element, &contents))
        return describe(contents)
    }

    private func check(_ call: String, _ status: RmdStatus) throws(Failure) {
        guard status == RMD_OK else {
            throw Failure(call: call, status: status)
        }
    }
}

/// Returns everything that an element holds, with its text and its strings as digests.
private func describe(_ element: RmdTextElementContents) -> String {
    let content =
        switch element.content {
        case RMD_PART_TEXT: "text"
        case RMD_PART_MARKER: "marker"
        case RMD_PART_CARD: "card"
        default: "unknown"
        }
    let direction =
        switch element.direction {
        case RMD_WRITING_DIRECTION_LEFT_TO_RIGHT: "left-to-right"
        case RMD_WRITING_DIRECTION_RIGHT_TO_LEFT: "right-to-left"
        case RMD_WRITING_DIRECTION_NATURAL: "natural"
        default: "unknown"
        }
    let text = UnsafeBufferPointer(start: element.text, count: element.text_length)
    let hasChildren = element.first_child != RMD_NO_INDEX || element.end_child != RMD_NO_INDEX
    var lines = [
        "unit \(element.block) \(content) \(direction) first=\(element.first_record)"
            + " digits=\(element.marker_digits)"
            + " counts=\(element.half_ems),\(element.paragraph_count),\(element.line_break_count)"
            + " images=\(element.has_images)"
            + " strings=\(element.string_count),\(element.strings_length)"
            + (hasChildren ? " children=\(element.first_child)..\(element.end_child)" : ""),
        "  source \(element.text_start)+\(element.text_length) \(fnv1a(text))",
    ]
    for container in UnsafeBufferPointer(start: element.containers, count: element.container_count)
    {
        let digits = container.marker_digits
        lines.append("  container \(container.record) \(container.position) \(digits)")
    }
    for cut in UnsafeBufferPointer(start: element.cuts, count: element.cut_count) {
        lines.append("  cut \(cut.record) \(cut.first_position) \(cut.marker_digits)")
    }
    for quote in UnsafeBufferPointer(start: element.open_quotes, count: element.open_quote_count) {
        lines.append("  open-quote \(quote)")
    }
    let around = UnsafeBufferPointer(
        start: element.card_containers,
        count: element.card_container_count
    )
    lines += around.map { describe($0, as: "around") }
    let records = UnsafeBufferPointer(start: element.records, count: element.record_count)
    lines += records.map { describe($0, as: "record") }
    let strings = UnsafeBufferPointer(start: element.strings, count: element.strings_length)
    var start = 0
    for end in UnsafeBufferPointer(start: element.string_ends, count: element.string_count) {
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
