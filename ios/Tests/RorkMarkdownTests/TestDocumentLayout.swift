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

/// The core refused a text.
struct RefusedText: Error {}

extension CoreBlockLayout {
    /// Lays out an element that is not a table row, as a document does.
    ///
    /// - Parameters:
    ///   - element: The element.
    ///   - style: The style of the document.
    ///   - width: The width of the document in points.
    ///   - fonts: The font state of the text.
    ///   - sourceFormulas: The formulas that show their source, by the offsets of their opening
    ///     delimiters in the source text.
    ///   - imageRenderer: The renderer that gives the boxes of images their sizes.
    ///   - simplification: How much of its style the text gives up.
    /// - Returns: The layout.
    /// - Throws: ``RefusedText`` when the core refuses the text.
    static func layout(
        element: TextElement,
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        sourceFormulas: Set<UInt32> = [],
        imageRenderer: ImageRenderer? = nil,
        simplification: Simplification = .none
    ) throws -> CoreBlockLayout {
        let work = DocumentLayout.Work(
            [element],
            sourceFormulas: sourceFormulas,
            imageRenderer: imageRenderer
        )
        let job = CoreLayoutJob(
            [(work, DocumentLayout.Placement())],
            width: width,
            style: CoreLayoutStyle(style),
            fonts: { $0 == simplification ? fonts : nil },
            while: { true }
        )
        guard let layout = job.run().first?.fragments.first?.layout as? CoreBlockLayout,
            layout.simplification == simplification, !layout.lines.isEmpty
        else {
            throw RefusedText()
        }
        return layout
    }
}

extension DocumentLayout.Work {
    /// Creates the work of laying out every element of a block that no document holds.
    init(
        _ elements: ArraySlice<TextElement>,
        codeColors: CodeColors = CodeColors(),
        sourceFormulas: Set<UInt32> = [],
        imageRenderer: ImageRenderer? = nil,
        table: DocumentLayout.TableWork? = nil,
        measuring tableMeasuring: DocumentLayout.TableMeasuring = .everyRow
    ) {
        self.init(
            key: DocumentLayout.Key(id: 0),
            version: 0,
            revision: 0,
            previousRevision: nil,
            elementCount: elements.count,
            firstElement: 0,
            elements: elements,
            codeColors: codeColors,
            cardInsets: CardInsets(),
            preparesDrawing: false,
            sourceFormulas: sourceFormulas,
            imageRenderer: imageRenderer,
            table: table,
            tableMeasuring: tableMeasuring,
            keepsFragmentsAfter: false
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
