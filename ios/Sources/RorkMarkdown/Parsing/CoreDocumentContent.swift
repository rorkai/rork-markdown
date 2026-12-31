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

    /// Follows a new parser that read the text so far with more at its end.
    ///
    /// - Parameter parser: The parser, which no other content has followed yet.
    /// - Returns: What changed since the last call, or `nil` if a block above the last one is gone or
    ///   new. The document needs a new `CoreDocumentContent` then.
    /// - Throws: ``CoreParser/Failure`` if the core fails, as in ``update(to:)``.
    func followGrowth(to parser: CoreParser) throws(CoreParser.Failure) -> DocumentContentChange? {
        var stays = false
        let news: DocumentContentChange = try parser.withPointer {
            parser throws(CoreParser.Failure) in
            try change { rmd_document_content_follow_growth($0, parser, &$1, &stays) }
        }
        return stays ? news : nil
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
        var update: OpaquePointer?
        let updateStatus = rmd_document_update_create(content, &update)
        guard updateStatus == RMD_OK, let update else {
            throw CoreParser.Failure(status: updateStatus, message: "")
        }
        return DocumentContentChange(
            changedParts: UnsafeBufferPointer(start: change.parts, count: change.part_count)
                .map(\.id),
            removedParts: Array(
                UnsafeBufferPointer(start: change.removed, count: change.removed_count)
            ),
            waitingStart: change.waiting_start == RMD_NO_INDEX ? nil : change.waiting_start,
            update: DocumentUpdate(taking: update)
        )
    }

    /// Returns the elements of a part of the latest text.
    ///
    /// - Parameter part: The index of the part among all parts of the document.
    /// - Returns: The elements in document order, or none when the document has no such part.
    package func elements(ofPartAt part: Int) -> [TextElement] {
        var elements: [TextElement] = []
        while true {
            var element: OpaquePointer?
            guard
                rmd_document_content_element(content, part, elements.count, &element) == RMD_OK,
                let element, let taken = try? TextElement(taking: element)
            else {
                return elements
            }
            elements.append(taken)
        }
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
///
/// Several layouts can apply one change, because it holds the elements of the parts.
package struct DocumentContentChange: Sendable {
    /// The ids of the parts that changed and of the new ones, from top to bottom.
    ///
    /// The other parts keep their order.
    package let changedParts: [UInt64]

    /// The ids of the parts that are gone.
    let removedParts: [UInt64]

    /// The offset in UTF-16 code units where text starts that no part shows, because it can still
    /// turn out to be a formula, or `nil` when no text waits.
    let waitingStart: UInt32?

    /// What the layout of a document applies.
    let update: DocumentUpdate
}

/// A change with the elements that it gave the parts of a document, as the core keeps it for the
/// layout.
///
/// It is `Sendable`, with its pointer `nonisolated(unsafe)`, because the core never changes an
/// update once it creates it, and every call on one except the free call may run on any thread at
/// the same time as others.
final class DocumentUpdate: Sendable {
    nonisolated(unsafe) let pointer: OpaquePointer

    /// Takes ownership of an update from `rmd_document_update_create`.
    init(taking update: OpaquePointer) {
        pointer = update
    }

    deinit {
        var pointer: OpaquePointer? = pointer
        _ = rmd_document_update_free(&pointer)
    }
}
