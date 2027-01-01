package import UIKit

/// A laid-out fragment of a document and where it sits.
package struct PlacedFragment {
    /// A number that no other fragment of the document has, which changes each time the fragment
    /// lays out again.
    package let serial: UInt64

    /// Names the fragment across its layouts.
    package let id: LayoutFragmentID

    /// The fragment's layout.
    package let layout: any LayoutFragment

    /// Runs of the layout's lines, each at most ``DocumentLayout/maximumTileHeight`` tall.
    ///
    /// A table row has a single run whatever its height, because the lines of its cells lie side by
    /// side.
    package let lineRuns: [Range<Int>]

    /// The distance in points from the top of the document to the top of the fragment.
    package let top: CGFloat

    /// The distance in points from the top of the document to the bottom of the fragment.
    var bottom: CGFloat {
        top + layout.height
    }

    /// The level of the heading that the fragment belongs to, or `nil` for a fragment of another
    /// block.
    package let headingLevel: Int?

    /// Whether the fragment is only the markers of the list items that start with the card in the
    /// next fragment, which lies beside it.
    package let isMarker: Bool

    /// The card that holds the fragment, or `nil` for a fragment of a block without one.
    ///
    /// Code blocks and tables have one, and so do wide display formulas at the root of the
    /// document.
    ///
    /// Such a fragment can be wider than the document, and the view scrolls it sideways with the
    /// rest of the block. A fragment without such a card can hold wide parts of formulas, each on a
    /// card of its own, which ``LayoutFragment/formulaCards`` gives.
    package let card: CardID?

    /// The heights in points from the top of the document that the fragment's box and its ink span
    /// together.
    package var verticalExtent: ClosedRange<CGFloat> {
        let ink = layout.verticalInkExtent
        return
            (top + min(0, ink?.lowerBound ?? 0))...(top + max(layout.height, ink?.upperBound ?? 0))
    }

    /// Returns whether a height that both of two fragments reach belongs to the upper one.
    ///
    /// The ink of each fragment belongs to it, and the rest of the heights that both fragments
    /// reach go by their boxes. The ink of the two fragments can overlap by more than
    /// ``CoreBlockLayout/inkTolerance``, as that of box-drawing characters does. The heights of
    /// such an overlap go by the boxes too.
    ///
    /// - Parameters:
    ///   - y: The height in points from the top of the document.
    ///   - upper: The fragment above `lower`.
    ///   - lower: The fragment below `upper`.
    /// - Returns: `true` when the height belongs to `upper`.
    package static func upperFragmentHolds(
        _ y: CGFloat,
        upper: PlacedFragment,
        lower: PlacedFragment
    ) -> Bool {
        let boxBottom = upper.top + upper.layout.height
        let (upperInk, lowerInk) = inkEdges(upper: upper, lower: lower)
        let bottom =
            upperInk <= lowerInk + CoreBlockLayout.inkTolerance
            ? min(max(boxBottom, upperInk), lowerInk) : min(max(boxBottom, lowerInk), upperInk)
        return y < bottom
    }

    /// Returns the bottom of the upper fragment's ink and the top of the lower fragment's ink, in
    /// points from the top of the document.
    private static func inkEdges(
        upper: PlacedFragment,
        lower: PlacedFragment
    ) -> (upper: CGFloat, lower: CGFloat) {
        (
            upper.top + (upper.layout.verticalInkExtent?.upperBound ?? upper.layout.height),
            lower.top + (lower.layout.verticalInkExtent?.lowerBound ?? 0)
        )
    }
}

/// Names a fragment of a document across the layouts of its block, until the document removes or
/// replaces the block.
package struct LayoutFragmentID: Hashable, Sendable {
    let block: UInt64
    let version: UInt64

    /// The index of the fragment's element among the elements of its part of the block, laid out or
    /// not.
    package let index: Int

    /// The name of the fragment right after this one in the same part of its block.
    var next: Self {
        LayoutFragmentID(block: block, version: version, index: index + 1)
    }

    /// Returns whether two fragments belong to the same block, also when it splits at a card.
    package func isInSameBlock(as other: Self) -> Bool {
        version == other.version || PartID.areInSameBlock(block, other.block)
    }
}

/// The background of a block, or the rule of a quote beside a card, and the box it fills.
package struct PlacedBackground {
    /// Names a background.
    package struct ID: Hashable {
        /// The id of the block.
        package let block: UInt64

        /// The index in the block of the quote whose rule the background is, or `nil` for the
        /// background of the block.
        var quote: Int?
    }

    package let id: ID

    /// The block's text and padding across the document's width, or the rule, in points from the
    /// top-left corner of the document.
    package let frame: CGRect

    /// The color and corners of the box.
    package let background: BlockBackground
}

/// An image that a renderer of the app draws and where its box sits.
package struct PlacedImage {
    /// The offset of the image's `!` in the source text, which no other image of the document has.
    package let id: UInt32

    package let image: MarkdownImage

    /// The renderer that gave the box its size.
    package let renderer: ImageRenderer

    /// The box in points from the top-left corner of the document.
    package let frame: CGRect

    init(_ attachment: ImageAttachment, fragmentTop: CGFloat) {
        id = attachment.identity
        image = attachment.image
        renderer = attachment.renderer
        frame = attachment.frame.offsetBy(dx: 0, dy: fragmentTop)
    }
}

/// A link of a document and the fragment that holds it.
package struct PlacedLink {
    /// The link, with its rectangles in the coordinates of the fragment.
    package let link: LinkArea

    package let fragment: PlacedFragment

    /// The destination, with its backslash escapes and character references resolved.
    package var destination: String {
        link.destination
    }
}

/// The box of a task that a touch means, in points from the top-left corner of the document.
package struct PlacedTaskBox: Equatable {
    /// The shortest side of the area that a touch needs, as Apple's Human Interface Guidelines
    /// recommend it for a control on iOS (2026-12-26).
    package static let shortestTouchSide: CGFloat = 44

    /// How far in points a touch area can reach past the left or right edge of the document.
    ///
    /// Rows often have another view 8 points beside the text, such as an avatar. Such a view keeps
    /// all of its touches.
    package static let reachPastEdge: CGFloat = 8

    /// The UTF-16 offset in the source text where the task's marker starts, such as `[ ]`.
    package let markerStart: Int

    /// Whether the box has a check mark.
    package let isChecked: Bool

    /// Where the box lies.
    package let frame: CGRect

    /// The area in which a touch can mean the box.
    ///
    /// It ends where the text of the item starts. A touch there means something else on text, on a
    /// card and closer to another box.
    package let touchArea: CGRect
}
