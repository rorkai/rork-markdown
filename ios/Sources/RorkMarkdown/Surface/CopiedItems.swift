import CRorkMarkdown
import Synchronization

/// The selected text of several items, which the core joins for the clipboard.
///
/// The copy keeps the text of its moment, also after the documents changed. To add an item costs
/// little beside reading the text, which the core builds when something first reads it. Any thread can
/// read it.
final class CopiedItems: Sendable {
    /// The copy in the core, which takes one call at a time.
    private nonisolated(unsafe) let copy: OpaquePointer?

    /// Keeps two calls on ``copy`` apart.
    private let lock = Mutex(())

    init() {
        var copy: OpaquePointer?
        _ = rmd_copied_items_create(&copy)
        self.copy = copy
    }

    deinit {
        var copy = copy
        _ = rmd_copied_items_free(&copy)
    }

    /// Adds the selected part of a document below the items that the copy has.
    @MainActor
    func append(_ selection: CoreCollectionLayout.SelectedItem, of document: DocumentLayout) {
        var selection = RmdDocumentSelection(selection)
        lock.withLock { _ in
            document.ask { rmd_copied_items_push_document(copy, $0, &selection) }
        }
    }

    /// Adds the text that the app gave for its view.
    func append(_ text: String) {
        var text = text
        text.withUTF8 { text in
            lock.withLock { _ in
                _ = rmd_copied_items_push_view(copy, text.baseAddress, text.count)
            }
        }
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
        guard lock.withLock({ _ in rmd_copied_items_export(copy, format, &buffer) }) == RMD_OK,
            rmd_buffer_bytes(buffer, &bytes, &count) == RMD_OK
        else {
            return ""
        }
        return String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
    }
}
