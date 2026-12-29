import CRorkMarkdown

/// The elements of a block, or of a part of one, in document order.
///
/// The core splits a list into its items, a table into its rows, and code and HTML into runs of
/// whole lines, as it does with a display formula that is too long to typeset. Every other block is
/// one element. A block that grows at its end is then laid out again only from the element that
/// changed.
///
/// The elements stay in the document, which gives each one when something reads it. It gives none
/// after the core has failed, and the document then starts over.
package struct TextElements {
    /// The number of code, math or HTML lines in one element.
    static let linesPerElement = Int(RMD_LINES_PER_ELEMENT)

    /// The number of elements, which is at least 1.
    package let count: Int

    /// The kind of the block's root, or of the card for a card inside a list or a quote.
    package let rootKind: RecordKind?

    /// The info string of a code block, or `nil` for another block or a code block without one.
    let codeInfoString: String?

    private let element: (Int) -> TextElement?

    /// Creates the elements of a part.
    ///
    /// The result is `nil` if the part has no first element to read.
    ///
    /// - Parameters:
    ///   - count: The number of elements.
    ///   - element: Returns an element by its index, or `nil` if the document no longer has it.
    package init?(count: Int, element: @escaping (Int) -> TextElement?) {
        guard count > 0, let records = element(0)?.records else {
            return nil
        }
        self.count = count
        self.element = element
        let root = records.first
        rootKind = root?.kind
        codeInfoString = root?.kind == .code ? root.map(records.string) : nil
    }

    /// Returns an element by its index in document order, or `nil` if the document no longer has it.
    package subscript(index: Int) -> TextElement? { element(index) }

    /// Returns the elements from an index to the end.
    package func elements(from first: Int) -> [TextElement] {
        (min(first, count)..<count).compactMap(element)
    }
}
