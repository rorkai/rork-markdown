import CRorkMarkdown

/// The selected text of several items, which the core joins for the clipboard.
///
/// The copy keeps the text of its moment, also after the documents changed.
@MainActor
final class CopiedItems {
    private var copy: OpaquePointer?

    init() {
        _ = rmd_copied_items_create(&copy)
    }

    isolated deinit {
        _ = rmd_copied_items_free(&copy)
    }

    /// Adds the selected part of a document below the items that the copy has.
    func append(_ selection: CoreCollectionLayout.SelectedItem, of document: DocumentLayout) {
        var selection = RmdDocumentSelection(selection)
        document.ask { rmd_copied_items_push_document(copy, $0, &selection) }
    }

    /// Adds the text that the app gave for its view.
    func append(_ text: String) {
        var text = text
        text.withUTF8 { _ = rmd_copied_items_push_view(copy, $0.baseAddress, $0.count) }
    }

    /// The text as the reader sees it, with an empty line between two items.
    var plainText: String {
        written(as: RMD_EXPORT_PLAIN_TEXT)
    }

    var markdown: String {
        written(as: RMD_EXPORT_MARKDOWN)
    }

    /// The text as HTML after the ``DocumentExcerpt/opening``, or `nil` without any formatting.
    var html: String? {
        let html = written(as: RMD_EXPORT_HTML)
        return html.isEmpty ? nil : DocumentExcerpt.opening + html
    }

    private func written(as format: RmdExportFormat) -> String {
        var buffer: OpaquePointer?
        defer {
            _ = rmd_buffer_free(&buffer)
        }
        var bytes: UnsafePointer<UInt8>?
        var count = 0
        guard rmd_copied_items_export(copy, format, &buffer) == RMD_OK,
            rmd_buffer_bytes(buffer, &bytes, &count) == RMD_OK
        else {
            return ""
        }
        return String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
    }
}
