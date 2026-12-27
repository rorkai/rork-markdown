import CRorkMarkdown

/// The parts of a document that stack from top to bottom, each split into elements, as the core
/// follows them while the document grows.
///
/// The content is not thread-safe, so one owner calls it from one actor at a time, as it calls the
/// ``CoreParser`` that the content follows.
package final class CoreDocumentContent {
    private var content: OpaquePointer?

    /// Creates the content of an empty document.
    ///
    /// - Throws: ``CoreParser/Failure`` if the core was built for another version of the C ABI or
    ///   cannot create the content.
    package init() throws(CoreParser.Failure) {
        guard rmd_abi_version() == RMD_ABI_VERSION else {
            throw CoreParser.Failure(status: RMD_UNSUPPORTED, message: "")
        }
        let status = rmd_document_content_create(&content)
        guard status == RMD_OK, content != nil else {
            throw CoreParser.Failure(status: status, message: "")
        }
    }

    deinit {
        _ = rmd_document_content_free(&content)
    }

    /// Follows the blocks that a parser found.
    ///
    /// One call can follow several calls of the parser. The work grows with the end of the document
    /// that changed.
    ///
    /// - Parameter parser: The parser of the document. Content can move on to a new parser of the
    ///   same generation that no other content has followed yet, and then compares the whole
    ///   document with the one that it had.
    /// - Returns: What changed since the last call.
    /// - Throws: ``CoreParser/Failure`` if the core fails. The document needs a new
    ///   `CoreDocumentContent` then.
    package func update(to parser: CoreParser) throws(CoreParser.Failure) -> DocumentContentChange {
        try parser.withPointer { parser throws(CoreParser.Failure) in
            try change { rmd_document_content_update($0, parser, &$1) }
        }
    }

    /// Shows a whole document as plain text in place of its blocks, after its parser failed.
    ///
    /// - Parameter text: The whole text of the document so far, which starts with the text of the
    ///   last call. The call splits only the last part again.
    /// - Returns: What changed since the last call.
    /// - Throws: ``CoreParser/Failure`` if the core fails.
    package func showPlainText(_ text: String) throws(CoreParser.Failure) -> DocumentContentChange {
        var text = text
        let result = text.withUTF8 { bytes in
            Result { () throws(CoreParser.Failure) -> DocumentContentChange in
                try change {
                    rmd_document_content_show_plain_text($0, bytes.baseAddress, bytes.count, &$1)
                }
            }
        }
        return try result.get()
    }

    /// Shows the text that waits, because it can still turn out to be a formula, until the parser
    /// knows what it is.
    ///
    /// - Returns: What changed, which is nothing when no text waits.
    /// - Throws: ``CoreParser/Failure`` if the core fails.
    func showWaitingText() throws(CoreParser.Failure) -> DocumentContentChange {
        try change { rmd_document_content_show_waiting_text($0, &$1) }
    }

    private func change(
        _ export: (OpaquePointer?, inout RmdDocumentContentChange) -> RmdStatus
    ) throws(CoreParser.Failure) -> DocumentContentChange {
        var change = RmdDocumentContentChange()
        let status = export(content, &change)
        guard status == RMD_OK else {
            throw CoreParser.Failure(status: status, message: "")
        }
        var parts: [DocumentContentChange.Part] = []
        parts.reserveCapacity(change.part_count)
        for part in UnsafeBufferPointer(start: change.parts, count: change.part_count) {
            parts.append(try readPart(part))
        }
        return DocumentContentChange(
            parts: parts,
            removed: Array(
                UnsafeBufferPointer(start: change.removed, count: change.removed_count)
            ),
            waitingStart: change.waiting_start == RMD_NO_INDEX ? nil : change.waiting_start
        )
    }

    /// Takes the elements of a part that changed, but not those at its end that stayed the same.
    private func readPart(
        _ part: RmdChangedPart
    ) throws(CoreParser.Failure) -> DocumentContentChange.Part {
        let changed = Int(part.first_element)..<(part.element_count - Int(part.same_element_count))
        var elements: [TextElement] = []
        elements.reserveCapacity(changed.count)
        for index in changed {
            var element: OpaquePointer?
            let status = rmd_document_content_element(content, part.index, index, &element)
            guard status == RMD_OK, let element else {
                throw CoreParser.Failure(status: status, message: "")
            }
            elements.append(try TextElement(taking: element))
        }
        let change: DocumentContentChange.Part.Change =
            switch part.change {
            case RMD_PART_NEW: .new
            case RMD_PART_REPLACED: .replaced
            default: .elements(from: Int(part.first_element), record: Int(part.first_record))
            }
        return DocumentContentChange.Part(
            id: part.id,
            index: part.index,
            change: change,
            elements: elements,
            sameElementCount: Int(part.same_element_count)
        )
    }
}

/// Reads the ids that the core gives the parts of a document.
///
/// The first piece of a block has the id of its block. Another piece holds its position among the
/// pieces of the block in the bits above.
package enum PartID {
    /// Returns whether a part holds text that the parser did not read, and so belongs to no block.
    package static func isPlainText(_ part: UInt64) -> Bool {
        part & RMD_PLAIN_TEXT_PART != 0
    }

    /// Returns whether two parts are pieces of the same block.
    static func areInSameBlock(_ first: UInt64, _ second: UInt64) -> Bool {
        !isPlainText(first) && !isPlainText(second)
            && (first ^ second) & (1 << RMD_PART_BLOCK_BITS - 1) == 0
    }

    /// Returns whether a part is the piece right after another one in the same block.
    static func isPart(_ part: UInt64, rightAfter other: UInt64) -> Bool {
        part == other + 1 << RMD_PART_BLOCK_BITS
    }
}

/// What changed in the parts of a document.
package struct DocumentContentChange: Sendable {
    /// A part of the document that changed.
    package struct Part: Sendable {
        /// How a part changed.
        enum Change: Equatable, Sendable {
            /// The part is new.
            case new

            /// Another block or another piece took the place of the part under the same id.
            case replaced

            /// Elements changed, the first of them at an index and at a record of the block.
            case elements(from: Int, record: Int)
        }

        /// The id of the part, which ``PartID`` describes.
        package let id: UInt64

        /// The index of the part among all parts of the document after the change.
        let index: Int

        let change: Change

        /// The elements from the first one that changed to the last one that did, at least one.
        package let elements: [TextElement]

        /// The number of elements after ``elements``, which stayed the same at the same indexes.
        let sameElementCount: Int
    }

    /// The parts that changed, from top to bottom.
    ///
    /// The other parts keep their order.
    package var parts: [Part] = []

    /// The ids of the parts that are gone.
    private(set) var removed: [UInt64] = []

    /// The offset in UTF-16 code units where text starts that no part shows, because it can still
    /// turn out to be a formula, or `nil` when no text waits.
    private(set) var waitingStart: UInt32?
}
