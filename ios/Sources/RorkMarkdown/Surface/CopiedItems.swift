import CRorkMarkdown
package import Foundation
import Synchronization
import UIKit
import UniformTypeIdentifiers

/// The selected text of a document or of several items, which the core writes for the clipboard.
///
/// The copy keeps the text of its moment, also after the documents changed. To add an item costs
/// little beside reading the text, which the core builds when something first reads it. Any thread can
/// read it.
package final class CopiedItems: Sendable {
    /// The start of every copy as HTML, which sets its encoding and asks for the system's body
    /// font.
    ///
    /// iOS 27.2 turns HTML into styled text before a text view or a web page inserts it
    /// (2026-12-23). Text without a font becomes Times New Roman there, and outside tables it also
    /// grows. The style prevents both, and the document type makes tables take the style on. An app
    /// that does not know the font's keyword ignores it and uses its own font.
    static let openingOfHTML = """
        <!DOCTYPE html><meta charset="utf-8">\
        <body style="font: -apple-system-body; -webkit-text-size-adjust: none">
        """

    /// The copy in the core, which takes one call at a time.
    private nonisolated(unsafe) let copy: OpaquePointer?

    /// Keeps two calls on ``copy`` apart.
    private let lock = Mutex(())

    package init() {
        var copy: OpaquePointer?
        _ = rmd_copied_items_create(&copy)
        self.copy = copy
    }

    deinit {
        var copy = copy
        _ = rmd_copied_items_free(&copy)
    }

    /// Adds the part of a document between two places below the items that the copy has.
    ///
    /// - Parameters:
    ///   - start: The start of the part, or `nil` if the selection comes from the item above.
    ///   - end: The end of the part, or `nil` if the selection goes on in the item below.
    ///   - document: The document.
    @MainActor
    package func append(
        from start: DocumentTextPosition?,
        to end: DocumentTextPosition?,
        of document: DocumentLayout
    ) {
        var selection = RmdDocumentSelection(from: start, to: end)
        lock.withLock { _ in
            document.ask { rmd_copied_items_push_document(copy, $0, &selection) }
        }
    }

    /// Adds the text that the app gave for its view.
    package func append(_ text: String) {
        var text = text
        text.withUTF8 { text in
            lock.withLock { _ in
                _ = rmd_copied_items_push_view(copy, text.baseAddress, text.count)
            }
        }
    }

    /// Whether the copy has any text, which one of a thematic break or of empty code does not.
    ///
    /// The answer costs little, because the search ends at the first text.
    package var hasText: Bool {
        var hasText = false
        lock.withLock { _ in
            _ = rmd_copied_items_has_text(copy, &hasText)
        }
        return hasText
    }

    /// The text as the reader sees it, with an empty line between two items.
    package var plainText: String {
        written(as: RMD_EXPORT_PLAIN_TEXT)
    }

    package var markdown: String {
        written(as: RMD_EXPORT_MARKDOWN)
    }

    /// The text as HTML after the ``openingOfHTML``, or `nil` without any formatting.
    package var html: String? {
        let html = written(as: RMD_EXPORT_HTML)
        return html.isEmpty ? nil : Self.openingOfHTML + html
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

extension CopiedItems {
    /// The copy as HTML and as plain text, or `nil` when it has no text.
    ///
    /// The HTML comes first, so that an app that pastes formatted text finds it before the plain
    /// text. Text without any formatting has no HTML and takes on the look of the text around it.
    package var itemProvider: NSItemProvider? {
        guard hasText else {
            return nil
        }
        let provider = NSItemProvider()
        if let html {
            provider.registerDataRepresentation(for: .html) { completion in
                completion(Data(html.utf8), nil)
                return nil
            }
        }
        provider.registerObject(plainText as NSString, visibility: .all)
        return provider
    }

    /// Puts the copy on the general pasteboard, which stays as it is when the copy has no text.
    @MainActor
    package func putOnPasteboard() {
        if let itemProvider {
            UIPasteboard.general.setItemProviders(
                [itemProvider],
                localOnly: false,
                expirationDate: nil
            )
        }
    }
}

extension DocumentLayout {
    /// Copies the text between two positions.
    ///
    /// - Returns: The copy, which has no text if `end` does not come after `start`.
    package func copy(from start: DocumentTextPosition, to end: DocumentTextPosition) -> CopiedItems
    {
        let copy = CopiedItems()
        copy.append(from: start, to: end, of: self)
        return copy
    }
}
