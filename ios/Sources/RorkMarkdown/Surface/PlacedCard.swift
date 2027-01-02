import CRorkMarkdown
package import UIKit

/// Names a card of a document across its layouts.
package struct CardID: Hashable, Sendable {
    /// The id of the block that lies on the card or holds it.
    ///
    /// A code block or a table inside a list or a quote has an id of its own.
    package let block: UInt64

    /// The part of a formula that lies on the card, or `nil` for the card of the whole block.
    package let formulaPiece: FormulaPieceID?

    /// Names a card.
    ///
    /// - Parameters:
    ///   - block: The id of the block that lies on the card or holds it.
    ///   - formulaPiece: The part of a formula that lies on the card, or `nil` for the card of the
    ///     whole block.
    package init(block: UInt64, formulaPiece: FormulaPieceID? = nil) {
        self.block = block
        self.formulaPiece = formulaPiece
    }
}

/// What lies on a card.
package enum CardKind: Sendable {
    /// A code block.
    case code

    /// A table.
    case table

    /// A display formula at the root of the document that is wider than the document.
    case displayFormula

    /// A part of a formula in a paragraph, a list or a quote that is wider than its line.
    case formulaPiece

    /// Creates the kind of a block's card, or `nil` for a block without a card.
    init?(_ kind: RmdCardKind) {
        switch kind {
        case RMD_CARD_CODE: self = .code
        case RMD_CARD_TABLE: self = .table
        case RMD_CARD_FORMULA: self = .displayFormula
        default: return nil
        }
    }

    /// Returns the color, the corners and the border that a style gives the card, or `nil` for a
    /// card without them.
    func background(in style: LayoutStyle) -> BlockBackground? {
        switch self {
        case .code: style.codeBlockBackground
        case .table: style.table.card
        case .displayFormula: style.mathBlockBackground
        case .formulaPiece: nil
        }
    }

    /// Returns the part of a card that shows its content.
    ///
    /// - Parameters:
    ///   - extent: Where the card lies, in points from the left edge of the document.
    ///   - style: The style that gives the card its borders.
    /// - Returns: The part between the left and the right border that lies in the document.
    func columns(of extent: Range<CGFloat>, in style: LayoutStyle) -> Range<CGFloat> {
        let background = background(in: style)
        let left = max(0, extent.lowerBound + (background?.borderWidth(on: .left) ?? 0))
        let right = extent.upperBound - (background?.borderWidth(on: .right) ?? 0)
        return left..<max(left, right)
    }
}

/// A card and the columns that a caret or a selection on it can cover.
struct CardInterior: Equatable {
    /// Names the card.
    let id: CardID

    /// The part of the card inside its border and inside the document, in points from the left edge
    /// of the document.
    let columns: Range<CGFloat>
}

/// A part of a document on a card, which scrolls sideways when it is wider than the card.
package struct PlacedCard {
    /// Names the card.
    package let id: CardID

    /// What lies on the card.
    package let kind: CardKind

    /// The part of the document that the card covers, in points from the top-left corner of the
    /// document.
    ///
    /// The card of a code block or a display formula is as wide as the document. The card of a
    /// table is as wide as its columns, and at most as wide as the document. Inside a list or a
    /// quote, the card of a code block or a table starts where the text around it does and has only
    /// the width that is left there. The card of a part of a formula is as wide as the line that
    /// holds it. Where a formula has no background, its card starts left of its line to hold the
    /// ink of a glyph that reaches past the line's edge.
    package let frame: CGRect

    /// Where the content lies before the reader scrolls it sideways, in points from the left edge
    /// of the document.
    ///
    /// It covers at least the card. Content that is wider than the card goes on past its right
    /// edge, or past its left edge in a right-to-left table.
    package let content: Range<CGFloat>

    /// The columns of a table, or `nil` for another card and for a table without a row that has its
    /// lines.
    package let tableColumns: TableColumns?

    /// The language that the info string of a code block names, or `nil` if it names none.
    package let language: String?

    /// Whether the card shows code.
    ///
    /// It is `false` until the first line of the code is laid out.
    package let hasCode: Bool

    /// Whether the card lacks lines that the document discarded, so that ``content`` can be too
    /// narrow until they are back.
    ///
    /// One row of a table is enough, because each row knows all of the columns.
    package let lacksLines: Bool

    /// The style of the block's layout, which the card's header and colors take.
    package let style: LayoutStyle

    /// The color, the corners and the border of the card, or `nil` for a card without them.
    ///
    /// Its corner radius is at most half the width and half the height of the card.
    package var background: BlockBackground? {
        kind.background(in: style)?.limitingCornerRadius(to: frame.size)
    }

    /// The look of the row with the language and the copy button, which only code blocks have.
    package var header: CodeHeaderStyle? {
        kind == .code ? style.codeHeader : nil
    }

    /// The name to show for the ``language``, as ``CodeLanguageName`` gives it.
    package var languageName: String? {
        language.map(CodeLanguageName.name(for:))
    }
}
