import CRorkMarkdown

/// The elements of a block, or of a part of one, in document order.
///
/// The core splits a list into its items, a table into its rows, and code and HTML into runs of
/// whole lines, as it does with a display formula that is too long to typeset. Every other block is
/// one element. A block that grows at its end is then laid out again only from the element that
/// changed.
///
/// The elements stay in the document, which gives each one when something reads it.
package struct TextElements {
    /// The number of code, math or HTML lines in one element.
    static let linesPerElement = Int(RMD_LINES_PER_ELEMENT)

    /// The number of elements, which is at least 1.
    package let count: Int

    private let element: (Int) -> TextElement

    /// The kind of the block's root, or of the card for a card inside a list or a quote.
    package let rootKind: RecordKind?

    /// The info string of a code block, or `nil` for another block or a code block without one.
    let codeInfoString: String?

    /// Creates the elements of a part.
    ///
    /// - Parameters:
    ///   - count: The number of elements, at least 1.
    ///   - element: Returns an element by its index.
    init(count: Int, element: @escaping (Int) -> TextElement) {
        precondition(count > 0, "A part has at least one element.")
        self.count = count
        self.element = element
        let records = element(0).records
        let root = records.first
        rootKind = root?.kind
        codeInfoString = root?.kind == .code ? root.map(records.string) : nil
    }

    /// Creates the elements of a part from those that the core gave.
    ///
    /// - Parameter elements: Every element of the part, at least one.
    package init(_ elements: [TextElement]) {
        self.init(count: elements.count) { elements[$0] }
    }

    /// Returns an element by its index in document order.
    package subscript(index: Int) -> TextElement { element(index) }

    /// Returns the elements from an index to the end.
    package func elements(from first: Int) -> [TextElement] {
        (min(first, count)..<count).map(element)
    }
}
