import CRorkMarkdown

/// The selected part of a document, which the core writes as Markdown or as HTML.
///
/// The excerpt keeps the elements that it was made from. It gives the same text after the document
/// changes, and any thread can write it.
struct DocumentExcerpt: Sendable {
    /// The elements that hold the part, in document order.
    ///
    /// The first element of a table or a code block always comes with the others of its block,
    /// because only that element holds the header row or the language.
    let elements: [TextElement]

    /// The UTF-16 offsets that the part covers in the source text.
    ///
    /// The part holds the marker of a list item if the range holds the start of the item.
    let range: Range<UInt32>

    /// The start of every copy as HTML, which sets its encoding and asks for the system's body
    /// font.
    ///
    /// iOS 27.2 turns HTML into styled text before a text view or a web page inserts it
    /// (2026-12-23). Text without a font becomes Times New Roman there, and outside tables it also
    /// grows. The style prevents both, and the document type makes tables take the style on. An app
    /// that does not know the font's keyword ignores it and uses its own font.
    static let opening = """
        <!DOCTYPE html><meta charset="utf-8">\
        <body style="font: -apple-system-body; -webkit-text-size-adjust: none">
        """

    /// Writes the part as Markdown, as `rmd_text_elements_export` describes.
    ///
    /// - Returns: The Markdown, or `nil` if the core fails.
    func markdown() -> String? {
        written(as: RMD_EXPORT_MARKDOWN)
    }

    /// Writes the part as HTML, for apps that paste text with its formatting.
    ///
    /// - Returns: The HTML after the ``opening``, or `nil` when the text has no formatting and if the
    ///   core fails.
    func html() -> String? {
        guard let html = written(as: RMD_EXPORT_HTML), !html.isEmpty else {
            return nil
        }
        return Self.opening + html
    }

    private func written(as format: RmdExportFormat) -> String? {
        var buffer: OpaquePointer?
        defer {
            _ = rmd_buffer_free(&buffer)
        }
        let status = TextElement.withPointers(to: elements) { elements in
            rmd_text_elements_export(
                elements,
                elements.count,
                range.lowerBound,
                range.upperBound,
                format,
                &buffer
            )
        }
        var bytes: UnsafePointer<UInt8>?
        var count = 0
        guard status == RMD_OK, rmd_buffer_bytes(buffer, &bytes, &count) == RMD_OK else {
            return nil
        }
        return String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
    }
}

extension DocumentLayout {
    /// Returns the text between two positions for the app's menu, or `nil` if there is none to copy.
    func markdownSelection(
        from start: DocumentTextPosition,
        to end: DocumentTextPosition
    ) -> MarkdownSelection? {
        let text = copiedText(from: start, to: end)
        guard !text.isEmpty else {
            return nil
        }
        return excerpt(from: start, to: end).map { MarkdownSelection(text: text, excerpt: $0) }
            ?? MarkdownSelection(text: text, markdown: text)
    }
}
