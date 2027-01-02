import UIKit

@testable import RorkMarkdown

extension TestDocument {
    /// The elements of all parts, from top to bottom.
    var elements: [TextElement] {
        parts.flatMap { $0.elements(from: 0) }
    }

    /// Lays out the document as a view does, and returns its fragments from top to bottom with the
    /// document that placed them.
    ///
    /// - Parameters:
    ///   - style: The style of the document.
    ///   - width: The width of the document in points.
    ///   - fonts: The font state of every text.
    ///   - imageRenderer: The renderer that gives the boxes of images their sizes.
    ///   - simplification: How much of its style the text gives up.
    /// - Returns: The document and its fragments, one for each of ``elements``.
    /// - Throws: ``RefusedText`` when the core leaves out an element.
    func laidOut(
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        imageRenderer: ImageRenderer? = nil,
        simplification: CoreBlockLayout.Simplification = .none
    ) throws -> (document: CoreDocumentLayout, fragments: [PlacedFragment]) {
        let callbacks = LayoutCallbacks { $0 == simplification ? fonts : nil }
        callbacks.documentImageRenderer = imageRenderer
        let layout = CoreDocumentLayout(
            width: width,
            style: CoreDocumentStyle(style),
            callbacks: callbacks
        )
        _ = layout.apply(change, startsOver: true, isComplete: true)
        while let job = layout.takeJob(isFirstScreen: false) {
            job.runNow()
            _ = layout.install(job)
        }
        let fragments = layout.fragments(in: -.infinity ... .infinity)
        guard fragments.count == elements.count else {
            throw RefusedText()
        }
        return (layout, fragments)
    }

    /// Lays out the document as ``laidOut(style:width:fonts:imageRenderer:simplification:)`` does, and
    /// returns its fragments alone.
    func fragments(
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        imageRenderer: ImageRenderer? = nil,
        simplification: CoreBlockLayout.Simplification = .none
    ) throws -> [PlacedFragment] {
        try laidOut(
            style: style,
            width: width,
            fonts: fonts,
            imageRenderer: imageRenderer,
            simplification: simplification
        ).fragments
    }

    /// Lays out the document as ``laidOut(style:width:fonts:imageRenderer:simplification:)`` does, and
    /// returns its texts from top to bottom.
    @MainActor
    func texts(
        style: LayoutStyle = TextSize.standard.style,
        width: CGFloat = LayoutSample.width,
        fonts: CoreFontState,
        imageRenderer: ImageRenderer? = nil,
        simplification: CoreBlockLayout.Simplification = .none
    ) throws -> [PlacedText] {
        let (layout, fragments) = try laidOut(
            style: style,
            width: width,
            fonts: fonts,
            imageRenderer: imageRenderer,
            simplification: simplification
        )
        return fragments.map { PlacedText($0, of: layout) }
    }
}

/// The core refused a text.
struct RefusedText: Error {}

extension CoreBlockLayout {
    /// Lays out every element of a document without tables, from top to bottom.
    ///
    /// ``TestDocument/laidOut(style:width:fonts:imageRenderer:simplification:)`` describes the
    /// parameters.
    static func layouts(
        of document: TestDocument,
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        imageRenderer: ImageRenderer? = nil,
        simplification: Simplification = .none
    ) throws -> [CoreBlockLayout] {
        let fragments = try document.fragments(
            style: style,
            width: width,
            fonts: fonts,
            imageRenderer: imageRenderer,
            simplification: simplification
        )
        return try fragments.map { fragment in
            guard let layout = fragment.layout as? CoreBlockLayout,
                layout.simplification == simplification, !layout.lines.isEmpty
            else {
                throw RefusedText()
            }
            return layout
        }
    }

    /// Lays out the first element of a document without tables.
    static func layout(
        of document: TestDocument,
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        imageRenderer: ImageRenderer? = nil,
        simplification: Simplification = .none
    ) throws -> CoreBlockLayout {
        let layouts = try layouts(
            of: document,
            style: style,
            width: width,
            fonts: fonts,
            imageRenderer: imageRenderer,
            simplification: simplification
        )
        return layouts[0]
    }
}

extension CoreBlockLayout {
    /// Returns the range of the text on the lines whose heights overlap a band of heights, which is
    /// empty when no line does.
    func textRange(onLinesIn heights: Range<CGFloat>) -> Range<Int> {
        let held = lines.indices.filter { self.heights(ofLine: $0).overlaps(heights) }
        guard let first = held.first, let last = held.last else {
            return 0..<0
        }
        let end = last + 1 < lines.count ? start(ofLine: last + 1) : textLength
        return start(ofLine: first)..<end
    }
}

extension DocumentLayout {
    /// Shows a document in a layout without blocks.
    func show(_ document: TestDocument, isComplete: Bool = false) {
        precondition(height == 0, "The document shows blocks already.")
        apply(document.change, startsOver: false, isComplete: isComplete)
    }

    /// Starts the layout over with a document, as new text that does not continue the old text
    /// does.
    func restart(with document: TestDocument) {
        apply(document.change, startsOver: true)
    }

    /// Shows a document in which some blocks differ from those of the document that the layout
    /// shows, and changes only these blocks.
    func update(
        from earlier: TestDocument,
        to document: TestDocument,
        isComplete: Bool = false
    ) {
        apply(document.change(since: earlier), startsOver: false, isComplete: isComplete)
    }

    /// Reveals a streamed document up to an offset, and shows what that changes.
    func show(_ stream: StreamedDocument, upTo offset: Int) {
        apply(stream.reveal(upTo: offset), startsOver: false)
    }

    /// Shows text that the core could not parse.
    func showPlainText(_ text: String) throws {
        apply(try CoreDocumentContent().showPlainText(text), startsOver: true)
    }
}
