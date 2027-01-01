package import CoreGraphics

/// Names a part of a formula that never breaks across lines, in every layout of its block.
///
/// The name stays the same while text streams in after the part and when the width changes.
package struct FormulaPieceID: Hashable, Sendable {
    /// The UTF-16 offset of the formula's opening delimiter in the source text.
    package let formula: Int

    /// The UTF-16 offset of the part in the text of its formula.
    package let offset: Int

    /// Creates a name.
    ///
    /// - Parameters:
    ///   - formula: The UTF-16 offset of the formula's opening delimiter in the source text.
    ///   - offset: The UTF-16 offset of the part in the text of its formula.
    package init(formula: Int, offset: Int) {
        self.formula = formula
        self.offset = offset
    }
}

/// A part of a formula that is wider than its line and scrolls sideways on a card of its own.
///
/// The card has the line to itself. It takes the line's glyphs, the rules of the formula, and the
/// strikethroughs and underlines with it, while quote bars stay with the fragment.
package struct FormulaCard: Equatable, Sendable {
    /// Names the part.
    package let id: FormulaPieceID

    /// The index of the line in ``LayoutFragment/lines``.
    package let line: Int

    /// The area that shows the formula, in the fragment's coordinates.
    package let frame: CGRect

    /// Where the formula lies before the reader scrolls it, in points from the left edge of the
    /// fragment.
    ///
    /// It starts at the left edge of ``frame`` and goes on past its right edge.
    package let content: Range<CGFloat>

    /// The part of the card inside the document, in points from the left edge of the fragment.
    var columns: Range<CGFloat> {
        max(0, frame.minX)..<frame.maxX
    }
}

extension [FormulaCard] {
    /// Returns the card on a line, or `nil` when the line has none, among cards in the order of
    /// their lines.
    func card(onLine line: Int) -> FormulaCard? {
        let index = partitioningIndex { $0.line >= line }
        return index < count && self[index].line == line ? self[index] : nil
    }
}
