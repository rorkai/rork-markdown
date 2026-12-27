import CRorkMarkdown
import UIKit

/// Where a card inside lists and quotes lies, and where the rules of the quotes around it do.
struct CardInsets: Equatable, Sendable {
    /// The distance in points to the card from the edge of the document where the lines of its
    /// lists and quotes start.
    var leading: CGFloat = 0

    /// The distances in points from that edge to the rule of each quote, by the index of the
    /// quote's record in the block.
    var quoteRules: [Int: CGFloat] = [:]

    /// Whether that edge is the right one, because the text around the card runs right to left.
    var isRightToLeft = false

    /// The space in points between the left edge of the document and the card.
    var left: CGFloat { isRightToLeft ? 0 : leading }

    /// The space in points between the card and the right edge of the document.
    var right: CGFloat { isRightToLeft ? leading : 0 }
}

extension CardInsets {
    /// Finds where a card starts, which is where the text of the innermost list item or quote
    /// around it starts.
    ///
    /// - Parameters:
    ///   - element: Any element of the card.
    ///   - style: The spacing of the lists and quotes.
    ///   - width: The width of the document in points. The card takes at least two fifths of it.
    init(ofCardIn element: TextElement, style: CoreLayoutStyle, width: CGFloat) {
        self.init(isRightToLeft: element.isRightToLeft)
        let containers = zip(element.cardContainers, element.containers)
        let distances = CoreFontState.simplifyingOnFailure { fonts, simplification in
            try fonts.cardInsets(
                in: element,
                style: style.simplified(by: simplification),
                width: width
            )
        }
        for ((record, container), distance) in zip(containers, distances ?? []) {
            if record.kind == .quote {
                quoteRules[Int(container.record)] = leading
            }
            leading = distance
        }
    }
}
