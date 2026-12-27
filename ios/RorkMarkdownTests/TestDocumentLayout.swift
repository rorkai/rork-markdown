import UIKit

@testable import RorkMarkdown

extension TestDocument {
    /// The parts that a layout stacks for the document, from top to bottom.
    ///
    /// A list or a quote with code blocks or tables inside can give several parts, and every other
    /// block gives one.
    var parts: [TextElements] {
        change.parts.map { TextElements($0.elements) }
    }

    /// The elements of all parts, from top to bottom.
    var elements: [TextElement] {
        change.parts.flatMap(\.elements)
    }
}

extension CoreBlockLayout {
    /// Lays out an element that is not a table row in a style that nothing else shares.
    convenience init(
        records: ElementRecords,
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        inset: CGFloat = 0,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0,
        sourceFormulas: Set<UInt32> = [],
        imageRenderer: ImageRenderer? = nil,
        simplification: Simplification = .none
    ) throws(CoreFontState.Failure) {
        try self.init(
            records: records,
            style: CoreLayoutStyle(style),
            width: width,
            fonts: fonts,
            inset: inset,
            codeColors: codeColors,
            firstCodeLine: firstCodeLine,
            sourceFormulas: sourceFormulas,
            imageRenderer: imageRenderer,
            simplification: simplification
        )
    }

    /// Lays out an element.
    convenience init(
        element: TextElement,
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        sourceFormulas: Set<UInt32> = [],
        imageRenderer: ImageRenderer? = nil,
        simplification: Simplification = .none
    ) throws {
        try self.init(
            records: element.records,
            style: style,
            width: width,
            fonts: fonts,
            sourceFormulas: sourceFormulas,
            imageRenderer: imageRenderer,
            simplification: simplification
        )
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
