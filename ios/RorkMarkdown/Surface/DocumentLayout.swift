import CRorkMarkdown
import SwiftUI
package import UIKit

/// A laid-out unit of a document and where it sits.
package struct PlacedUnit {
    /// A number that no other unit of the document has, which changes each time the unit lays out
    /// again.
    package let serial: UInt64

    /// Names the unit across its layouts.
    package let id: LayoutFragmentID

    /// The unit's layout.
    package let layout: any UnitLayout

    /// Runs of the layout's lines, each at most ``DocumentLayout/maximumTileHeight`` tall.
    ///
    /// A table row has a single run whatever its height, because the lines of its cells lie side by
    /// side.
    package let lineRuns: [Range<Int>]

    /// The distance in points from the top of the document to the top of the unit.
    package let top: CGFloat

    /// The level of the heading that the unit belongs to, or `nil` for a unit of another block.
    package let headingLevel: Int?

    /// Whether the unit is only the markers of the list items that start with the card in the next
    /// unit, which lies beside it.
    package let isMarker: Bool

    /// The card that holds the unit, or `nil` for a unit of a block without one.
    ///
    /// Code blocks and tables have one, and so do wide display formulas at the root of the
    /// document.
    ///
    /// Such a unit can be wider than the document, and the view scrolls it sideways with the rest
    /// of the block. A unit without such a card can hold wide parts of formulas, each on a card of
    /// its own, which ``UnitLayout/formulaCards`` gives.
    package let card: CardID?

    /// The heights in points from the top of the document that the unit's box and its ink span
    /// together.
    package var verticalExtent: ClosedRange<CGFloat> {
        let ink = layout.verticalInkExtent
        return
            (top + min(0, ink?.lowerBound ?? 0))...(top + max(layout.height, ink?.upperBound ?? 0))
    }

    /// Returns whether a height that both of two units reach belongs to the upper one.
    ///
    /// The ink of each unit belongs to it, and the rest of the heights that both units reach go by
    /// their boxes. The ink of the two units can overlap by more than
    /// ``CoreBlockLayout/inkTolerance``, as that of box-drawing characters does. The heights of
    /// such an overlap go by the boxes too.
    ///
    /// - Parameters:
    ///   - y: The height in points from the top of the document.
    ///   - upper: The unit above `lower`.
    ///   - lower: The unit below `upper`.
    /// - Returns: `true` when the height belongs to `upper`.
    package static func upperUnitHolds(
        _ y: CGFloat,
        upper: PlacedUnit,
        lower: PlacedUnit
    ) -> Bool {
        let boxBottom = upper.top + upper.layout.height
        let (upperInk, lowerInk) = inkEdges(upper: upper, lower: lower)
        let bottom =
            upperInk <= lowerInk + CoreBlockLayout.inkTolerance
            ? min(max(boxBottom, upperInk), lowerInk) : min(max(boxBottom, lowerInk), upperInk)
        return y < bottom
    }

    /// Returns whether the ink of two units overlaps by more than
    /// ``CoreBlockLayout/inkTolerance``.
    ///
    /// - Parameters:
    ///   - upper: The unit above `lower`.
    ///   - lower: The unit below `upper`.
    /// - Returns: `true` when the bottom of the upper unit's ink lies lower than the top of the
    ///   lower unit's ink by more than the tolerance.
    package static func inksOverlap(upper: PlacedUnit, lower: PlacedUnit) -> Bool {
        let (upperInk, lowerInk) = inkEdges(upper: upper, lower: lower)
        return upperInk - lowerInk > CoreBlockLayout.inkTolerance
    }

    /// Returns the bottom of the upper unit's ink and the top of the lower unit's ink, in points
    /// from the top of the document.
    private static func inkEdges(
        upper: PlacedUnit,
        lower: PlacedUnit
    ) -> (upper: CGFloat, lower: CGFloat) {
        (
            upper.top + (upper.layout.verticalInkExtent?.upperBound ?? upper.layout.height),
            lower.top + (lower.layout.verticalInkExtent?.lowerBound ?? 0)
        )
    }
}

/// Names a unit of a document across the layouts of its block, until the document removes or
/// replaces the block.
package struct LayoutFragmentID: Hashable, Sendable {
    let block: UInt64
    fileprivate let version: UInt64

    /// The unit's index among the units of its block.
    package let index: Int

    /// The name of the unit right after this one in the same part of its block.
    var next: Self {
        LayoutFragmentID(block: block, version: version, index: index + 1)
    }

    /// Returns whether two units belong to the same block, also when it splits at a card.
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

    init(_ laidOut: LaidOutImage, unitTop: CGFloat) {
        id = laidOut.identity
        image = laidOut.image
        renderer = laidOut.renderer
        frame = laidOut.frame.offsetBy(dx: 0, dy: unitTop)
    }
}

/// A link of a document and the unit that holds it.
package struct PlacedLink {
    /// The link, with its rectangles in the coordinates of the unit.
    package let link: LinkArea

    package let unit: PlacedUnit

    /// The destination, with its backslash escapes and character references resolved.
    package var destination: String {
        link.destination
    }
}

/// The box of a task and where it sits in the document.
package struct PlacedTaskBox {
    /// How far in points a touch area can reach past the left or right edge of the document.
    ///
    /// Rows often have another view 8 points beside the text, such as an avatar. Such a view keeps
    /// all of its touches.
    package static let reachPastEdge: CGFloat = 8

    /// The box, with its place in the coordinates of its unit.
    package let box: TaskBox

    /// The distance in points from the top of the document to the top of the box's unit.
    package let unitTop: CGFloat

    /// The width of the document in points.
    package let documentWidth: CGFloat

    /// The frame of the box, in points from the top-left corner of the document.
    package var frame: CGRect {
        box.frame.offsetBy(dx: 0, dy: unitTop)
    }

    /// The area in which a touch can mean the box, in points from the top-left corner of the
    /// document.
    ///
    /// It is the ``TaskBox/touchArea`` of the box, cut off where it reaches more than
    /// ``reachPastEdge`` past the document.
    package var touchArea: CGRect {
        let area = box.touchArea
        let left = max(area.minX, -Self.reachPastEdge)
        let right = min(area.maxX, documentWidth + Self.reachPastEdge)
        return CGRect(
            x: left,
            y: unitTop + area.minY,
            width: max(0, right - left),
            height: area.height
        )
    }

    /// Returns the distance from a point of the document to the closest point of the box.
    fileprivate func distance(to point: CGPoint) -> CGFloat {
        box.distance(to: CGPoint(x: point.x, y: point.y - unitTop))
    }
}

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

    /// The language that the info string of a code block names, or `nil` if it names none.
    package let language: String?

    /// Whether the card shows code.
    ///
    /// It is `false` until the first line of the code is laid out.
    package let hasCode: Bool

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

/// The layout of one document, kept up to date as its blocks change.
///
/// The core splits each block into units, as ``LayoutUnits`` describes, and the document stacks the
/// units from top to bottom. After a change, only the units from the first changed one to the end
/// of each changed block lay out again. The core copies the records and the text of only those
/// units, so the time that an update at the end of a block takes does not grow with the block. The
/// layout runs off the main actor, one job at a time. Each job takes the waiting blocks near the
/// visible area, and then the others nearest to it until their text reaches a budget, so that a new
/// width or style shows on screen before the rest of the document lays out. Changes that arrive
/// while a job runs wait for a later job, and a unit keeps its earlier layout until its new one is
/// ready.
///
/// Until a document is first laid out, its blocks have heights estimated from the width of their
/// text, its paragraphs and its line breaks. A view that is about to show the document calls
/// ``ensureLayout(in:followsAnchor:)``, which lays out the units in the visible area on the main
/// actor, so the first frame already shows text. While ``synchronousBudget`` lasts, it lays out
/// more units from the top. Jobs lay out the rest, and each swaps in the exact heights of its
/// blocks at once. A view that takes its height from the document calls ``layoutFromTop()`` before
/// it reports its size, so that a short document needs no estimate. A scroll can show blocks with
/// estimated heights before the job reaches them, and the view then lays out their visible units
/// the same way. If changes start a new generation, the document drops every layout and starts over
/// this way, so it never shows the lines of the text that a reset replaced.
///
/// Every change reports how far it moved the content at ``anchor``, so that a scroll view can keep
/// the content the reader is looking at where it is.
@MainActor
package final class DocumentLayout {
    /// The largest height in points of a run of lines that draws as one tile.
    package nonisolated static let maximumTileHeight: CGFloat = 512

    /// The most UTF-16 code units of source in a unit that a first layout lays out on the main
    /// actor.
    ///
    /// A longer unit, such as a paragraph several screens long, waits for the next job, so that
    /// one unit cannot stall a frame.
    package nonisolated static let largestSynchronousUnit = 2_048

    /// The most rows of a long table that an estimate of its columns measures because they show.
    ///
    /// Rows with one line of text at the standard size fill the tallest iPad in portrait
    /// orientation with that many. A theme with smaller rows can show more of them.
    private nonisolated static let largestSampledScreen = 40

    /// The width in points that the text wraps at.
    package private(set) var width: CGFloat

    /// The fonts, colors and spacing that the document lays out text in.
    ///
    /// After ``setStyle(_:)``, a built-in block with laid-out text keeps the style of that layout
    /// until a layout job lays it out again. Its padding, background and code card keep that style
    /// too.
    package private(set) var style: LayoutStyle

    /// A reference to ``style`` that blocks keep while their layouts are in it.
    private var styleReference: StyleReference

    /// A style that several blocks can share without a copy each.
    ///
    /// Placement and estimates read the spacing, paddings and line heights that it keeps apart from
    /// ``style``, because a call to a method of the style copies the whole style.
    private final class StyleReference {
        /// The style with the core's copy of it.
        let core: CoreLayoutStyle

        var style: LayoutStyle { core.style }

        /// The space in points below each kind of block.
        let spacingBelow: BlockValues<CGFloat>

        /// The padding of each kind of block.
        let blockPadding: BlockValues<BlockPadding>
        private let estimator: HeightEstimator
        private let quotedTableEstimator: HeightEstimator

        init(_ style: LayoutStyle) {
            core = CoreLayoutStyle(style)
            spacingBelow = style.spacingBelow
            blockPadding = style.blockPadding
            estimator = HeightEstimator(style)
            quotedTableEstimator = HeightEstimator(style.quotingTables())
        }

        /// Returns what estimates the heights of a block, which for a table in a quote has the font
        /// of the quote.
        func estimator(of plan: LayoutUnits) -> HeightEstimator {
            let isQuoted = plan.cardContainers.contains { container in
                if case .quote = container { true } else { false }
            }
            return isQuoted ? quotedTableEstimator : estimator
        }
    }

    /// The line heights and spacing of a style that estimates of block heights read.
    private struct HeightEstimator: Equatable {
        private let body: TextMetrics
        private let table: TextMetrics
        private let code: TextMetrics

        /// The height in points that a box can have without making a line of letters higher.
        private let letterHeight: CGFloat

        private let dynamicTypeSize: DynamicTypeSize
        private let thematicBreakHeight: CGFloat

        init(_ style: LayoutStyle) {
            body = TextMetrics(
                pointSize: style.body.font.pointSize,
                lineHeight: style.body.font.lineHeight,
                paragraphSpacing: style.paragraphSpacing
            )
            table = TextMetrics(
                pointSize: style.tableText.font.pointSize,
                lineHeight: style.tableText.lineDistance,
                paragraphSpacing: style.table.cellPadding.top + style.table.cellPadding.bottom
            )
            code = TextMetrics(
                pointSize: style.code.font.pointSize,
                lineHeight: style.code.lineDistance,
                paragraphSpacing: 0
            )
            let font = style.body.font
            letterHeight = font.ascender.rounded(.down) + (-font.descender).rounded(.down)
            dynamicTypeSize = style.dynamicTypeSize
            thematicBreakHeight = style.thematicBreakHeight
        }

        /// Estimates the height of some units of a block in the style.
        ///
        /// An image that shares its line with no text counts with the height of its box.
        ///
        /// - Parameters:
        ///   - plan: The units of the block.
        ///   - units: The indices of the units in `plan` to estimate.
        ///   - width: The width of the document in points.
        ///   - imageRenderer: The renderer that gives the boxes of images their sizes, or `nil` when
        ///     images show their alternative text.
        /// - Returns: The height in points, rounded up, or 0 for no units.
        func height(
            of plan: LayoutUnits,
            units: Range<Int>,
            width: CGFloat,
            imageRenderer: ImageRenderer?
        ) -> CGFloat {
            guard !units.isEmpty else {
                return 0
            }
            if plan.rootKind == .thematicBreak {
                return thematicBreakHeight.rounded(.up)
            }
            let (halfEms, paragraphs, lineBreaks) = plan.textCounts(ofUnits: units)
            if plan.rootKind == .code {
                return TextCounts(halfEms: halfEms, lines: max(1, paragraphs), paragraphs: 0)
                    .estimatedHeight(in: code, width: .infinity)
            }
            let images = imageRenderer.map {
                imageHeight(of: plan.unitsWithImages(in: units), width: width, renderer: $0)
            }
            return TextCounts(
                halfEms: halfEms,
                lines: max(1, paragraphs + lineBreaks),
                paragraphs: paragraphs
            )
            .estimatedHeight(
                in: plan.rootKind == .table ? table : body,
                width: width,
                imageHeight: images ?? 0
            )
        }

        /// Returns how much higher than a line of text the images are that share their lines with no
        /// text.
        private func imageHeight(
            of units: [LayoutUnit],
            width: CGFloat,
            renderer: ImageRenderer
        ) -> CGFloat {
            let context = MarkdownImageContext(
                maximumWidth: max(1, width),
                lineHeight: letterHeight,
                dynamicTypeSize: dynamicTypeSize
            )
            var height: CGFloat = 0
            for unit in units {
                let records = unit.records
                for index in records.indices
                where records[index].kind == .paragraph || records[index].kind == .heading {
                    let images = ParagraphImages(under: index, in: records)
                    for image in images.withoutText {
                        let box = renderer.size(of: image, in: context)
                        height += max(0, (box?.height ?? 0) - body.lineHeight)
                    }
                }
            }
            return height
        }
    }

    /// The estimated heights of a block's units, summed from the first unit.
    ///
    /// The estimated places of units without a layout follow these sums. The sums hold for one
    /// width and one estimator. After a change to the block's units, the entry discards the sums
    /// from the first changed unit, and ``sum(_:width:estimator:imageRenderer:)`` adds them again.
    private struct EstimatedUnitHeights {
        private var width: CGFloat?
        private var estimator: HeightEstimator?
        private var sums: [CGFloat] = [0]

        /// The sum of the estimated heights of the units before a unit.
        ///
        /// Read it only after ``sum(_:width:estimator:imageRenderer:)`` for the block's current
        /// units. The number of units stands for the sum of all of them.
        subscript(unit: Int) -> CGFloat {
            sums[unit]
        }

        /// Sums the estimated heights of the units that have no sum yet.
        ///
        /// If the width or the estimator differs from that of the sums, every unit gets a new
        /// sum. If every unit already has a sum, the call writes nothing. A copy of the entry
        /// that shares the sums then does not make them copy their storage.
        ///
        /// - Parameters:
        ///   - plan: The block's current units.
        ///   - width: The width of the document in points.
        ///   - estimator: The estimator of the block's style.
        ///   - imageRenderer: The renderer of the document's images. After it changes, the entry
        ///     discards the sums.
        mutating func sum(
            _ plan: LayoutUnits,
            width: CGFloat,
            estimator: HeightEstimator,
            imageRenderer: ImageRenderer?
        ) {
            if self.width != width || self.estimator != estimator {
                self.width = width
                self.estimator = estimator
                sums.removeSubrange(1...)
            }
            guard sums.count <= plan.count else {
                return
            }
            for unit in (sums.count - 1)..<plan.count {
                let height = estimator.height(
                    of: plan,
                    units: unit..<(unit + 1),
                    width: width,
                    imageRenderer: imageRenderer
                )
                sums.append(sums[unit] + height)
            }
        }

        /// Discards the sums that include a unit or any unit after it.
        mutating func discard(from unit: Int) {
            sums.removeSubrange(min(unit + 1, sums.count)...)
        }
    }

    /// The height in points of the whole document, with estimated heights for blocks that are not
    /// laid out yet.
    package private(set) var height: CGFloat = 0

    /// Whether a new width gives every block an estimated height at once, also after a view has
    /// drawn the document.
    ///
    /// Turn it on for a document in a collection view or a table view. Both ask each row for its
    /// height as soon as the row's width changes, and place the reader by the answer. Without it,
    /// the document keeps its height and its layouts at the old width until a layout job has laid
    /// it out at the new one.
    package var estimatesNewWidths = false

    /// Whether the blocks outside the visible area keep their heights at a new width until
    /// ``updateHeightsOffScreen()``.
    package var keepsHeightsOffScreen: Bool {
        earlierVisibleHeight != nil
    }

    /// The height of the visible area when the blocks outside it began to keep their heights, or
    /// `nil` if they do not.
    ///
    /// A list can measure the document before it reports the visible height at the new width.
    /// Without this height, more blocks would keep their heights once the document takes the width
    /// than when the list measured it.
    private var earlierVisibleHeight: CGFloat?

    /// How long the first layout may run on the main actor beyond the visible units.
    ///
    /// Documents that first appear within a frame of each other share this time, so that a
    /// collection view showing several of them at once stalls for about one budget.
    package var synchronousBudget: Duration = .milliseconds(4)

    /// The distance in points from the top of the document to the content that should stay in
    /// place, such as the top of the visible area.
    ///
    /// Each change that moves this content also moves the anchor with it. Several changes before
    /// the view sets the anchor again then report the distance of the same content.
    package var anchor: CGFloat = 0

    /// The first and the last unit of the text that the reader selected, or `nil` without a
    /// selection.
    ///
    /// Their blocks and those in between keep their layouts at a new width until the new ones are
    /// ready, so the selection stays and a copy meanwhile has all of its text.
    package var selectedUnits: (first: LayoutFragmentID, last: LayoutFragmentID)?

    /// Where the anchor is in a unit that has no layout at the document's width yet, or `nil`.
    ///
    /// It keeps the anchor at the same part of the unit from the estimated height to the exact one.
    private var anchorInUnitPart: AnchorLocation?

    /// The height in points of the area that a view shows, from ``anchor`` down.
    ///
    /// Layout jobs lay out the blocks in this area and a screen above and below it ahead of the
    /// rest of the document. A document that no view has shown keeps 0, and a job then takes every
    /// block that waits.
    package var visibleHeight: CGFloat = 0

    /// The heights in points from the top of the document that a view shows when its scroll view
    /// shows the end of its content, or `nil` when the view then shows none of the document.
    ///
    /// A scroll view that keeps its end in view, such as one anchored at the bottom, can move there
    /// in the frame that gives the document its exact height. Layout jobs lay out this area
    /// together with the visible one, so that the move does not show blocks that still have
    /// estimated heights or an earlier width.
    package var scrollEndArea: Range<CGFloat>?

    /// Called after the layout changes, with the distance in points that the content at
    /// ``anchor`` moved down.
    ///
    /// The document calls it before the handlers that ``addChangeObserver(_:handler:)`` added.
    package var onChange: ((_ anchorShift: CGFloat) -> Void)?

    /// The views that show the document, by the identities of their owners, and the handlers they
    /// added.
    private var changeObservers: [ObjectIdentifier: ChangeObserver] = [:]

    /// The owner of ``anchor``, which alone receives the distance that the content at the anchor
    /// moved.
    ///
    /// The view that sets ``anchor`` from its visible area sets this too. It is `nil` before a view
    /// sets the anchor and after that view stops showing the document. Until another view sets the
    /// anchor, every handler then receives zero.
    package weak var anchorOwner: AnyObject?

    /// Called after a change of ``height``, with the height before it.
    ///
    /// The call comes in the run-loop turn that commits the change, after ``onChange``, so a host
    /// that resizes its row here never shows the row at a height other than the one that the
    /// document's views show.
    package var onHeightChange: ((_ oldHeight: CGFloat) -> Void)?

    /// The height that ``onHeightChange`` last reported.
    private var reportedHeight: CGFloat = 0

    /// Counts the changes that the document reported to its views, so a view can tell whether it
    /// shows the latest layout.
    package private(set) var revision: UInt64 = 0

    /// The height that the views round the places of the content from, in points from the top of
    /// the document.
    ///
    /// The document moves it with the content at ``anchor``. A change above that content then moves
    /// everything below by the same number of whole pixels.
    package private(set) var pixelOrigin: CGFloat = 0

    /// Adds a handler that the document calls after each change of its layout, until the owner
    /// removes it or goes away.
    ///
    /// Each view that shows the document adds one, so every view updates after a change even when
    /// two views show the document at once. The handler of ``anchorOwner`` receives the distance
    /// that the content at ``anchor`` moved. The others receive zero, because the anchor follows
    /// another view's visible area.
    ///
    /// - Parameters:
    ///   - owner: The view that shows the document. The document keeps a weak reference to it, and
    ///     a second call for the same owner replaces its handler.
    ///   - handler: Called with the distance in points that the content at the anchor moved
    ///     down.
    package func addChangeObserver(
        _ owner: UIView,
        handler: @escaping (_ anchorShift: CGFloat) -> Void
    ) {
        changeObservers[ObjectIdentifier(owner)] = ChangeObserver(owner: owner, handler: handler)
    }

    /// Removes the handler that a view added with ``addChangeObserver(_:handler:)``.
    ///
    /// - Parameter owner: The view that stops showing the document.
    package func removeChangeObserver(_ owner: UIView) {
        changeObservers[ObjectIdentifier(owner)] = nil
        if anchorOwner === owner {
            anchorOwner = nil
        }
    }

    /// Whether more than one view in a window shows the document.
    ///
    /// A view outside a window draws nothing, such as a view that SwiftUI only measures.
    private var showsInSeveralViews: Bool {
        changeObservers.values.lazy.filter { $0.owner?.window != nil }.prefix(2).count > 1
    }

    /// Calls ``onChange`` and the handler of every view that shows the document.
    private func notifyChange(_ anchorShift: CGFloat) {
        revision += 1
        onChange?(anchorShift)
        for (id, observer) in changeObservers {
            guard let owner = observer.owner else {
                changeObservers[id] = nil
                continue
            }
            observer.handler(anchorOwner === owner ? anchorShift : 0)
        }
    }

    /// Whether ``height`` can still change without a new change to the document.
    ///
    /// The height holds estimates while the text waits for a parse off the main actor and while a
    /// block has units that are not laid out. A parse that ``waitForEdit()`` announced, layout work
    /// that waits or runs, and views that a renderer still builds for code blocks can change it as
    /// well. So can a renderer's view that has no measurement at the current width, or new lines
    /// that wait for the next frame to reach it.
    package var isHeightEstimated: Bool {
        awaitedText != nil || awaitsEdit || isRunningJobWithWork || !pending.isEmpty
            || runningCustomBuilds > 0 || firstScreenGeneration != nil || !changedLiveBlocks.isEmpty
            || entries.contains {
                $0.hasEstimatedHeight(atWidth: $0.custom == nil ? width : cardColumnWidth(of: $0))
            }
    }

    /// The highlighter that colors code blocks, or `nil` to show code in the code style's color.
    ///
    /// The document calls the highlighter off the main actor each time a line of a code block ends,
    /// and once more for a block whose last line has no line break when ``isComplete`` turns
    /// `true`. Each block has at most one call at a time, and lines that end during a call wait for
    /// it to return, so a block gets one more call with its newest lines and not one for each line.
    /// After each call, the block waits as long as the call took before it calls again, so the
    /// calls for one block take at most half of one core however slow the highlighter is. A block
    /// lays out again from the first unit whose colors changed. Another highlighter clears every
    /// block's colors and calls the new one. If a change gives a block another language or alters
    /// lines that a call received, the block clears its colors too, and a call that started before
    /// colors nothing.
    package var codeHighlighter: CodeHighlighter? {
        didSet {
            guard codeHighlighter != oldValue else {
                return
            }
            for index in entries.indices where entries[index].plan.rootKind == .code {
                if entries[index].dropCodeColors() {
                    colorsDidChange(at: index, fromLine: 0)
                }
                highlightIfNeeded(at: index)
            }
            startJob()
        }
    }

    /// Whether the highlighter also colors code that is too long for ``recentCodeColors``.
    ///
    /// A document that is laid out before a view shows it leaves such code alone, because the view
    /// would not find the colors and so not take the block.
    package var highlightsLongCode = true

    /// The colors of finished code that this document shares with other views, or `nil` to always
    /// call the highlighter.
    ///
    /// A finished block that gets its first colors takes them from here in the same turn of the
    /// main actor if another view had the same code. The colors of a block that is still
    /// streaming never go in.
    package var recentCodeColors: RecentCodeColors?

    /// The blocks that this document shares with the other views of a frame before it first shows,
    /// or `nil` to lay out every block itself.
    package var recentBlockLayouts: RecentBlockLayouts?

    /// The text of ``recentBlockLayouts`` that this document shows, or `nil` once it was on screen.
    ///
    /// The layouts of the text stay in the store alone, so that a document that never comes on
    /// screen does not keep them.
    var preparedText: (text: String, mathDelimiters: MarkdownMathDelimiters)?

    /// The renderers of the app that draw code blocks in place of the built-in block, the first one
    /// to try first.
    ///
    /// The first renderer that draws a block's language draws the block. A renderer of closed
    /// blocks takes a block once a later block starts or the document is complete, and the built-in
    /// block draws it until then. A streaming renderer takes a block when it appears. Other
    /// renderers drop every block's view and take the blocks again.
    package var codeBlockRenderers: [CodeBlockRenderer] = [] {
        didSet {
            guard !codeBlockRenderers.elementsEqual(oldValue, by: { $0.isSame(as: $1) }) else {
                return
            }
            let anchorLocation = locateAnchor()
            var firstChange = entries.count
            for index in 0..<blockCount {
                let dropped = dropCustomBlock(at: index)
                if updateCustomBlock(at: index) || dropped {
                    firstChange = min(firstChange, index)
                }
                highlightIfNeeded(at: index)
            }
            restack(from: firstChange)
            report(anchorLocation)
            startJob()
        }
    }

    /// The renderer of the app that draws images, or `nil` to show the alternative text of every
    /// image.
    package private(set) var imageRenderer: ImageRenderer?

    /// Draws the images with another renderer.
    ///
    /// The blocks with images lay out again in a layout job from their first unit with one. Until
    /// then they keep the boxes that they show. The parts of blocks that are not laid out get new
    /// estimated heights at once, and the document reports how far they moved the text at the
    /// anchor. A renderer of the same type that is equal to the current one changes nothing.
    package func setImageRenderer(_ renderer: ImageRenderer?) {
        guard !ImageRenderer.isSame(renderer, imageRenderer) else {
            return
        }
        let anchorLocation = locateAnchor()
        imageRenderer = renderer
        var firstChange = entries.count
        for index in 0..<blockCount where !entries[index].isCustom {
            guard let unit = entries[index].plan.firstUnitWithImages else {
                continue
            }
            entries[index].discardEstimatedHeights(from: unit)
            let unitCount = entries[index].plan.count
            let laidOutEnd = entries[index].firstUnitIndex + entries[index].units.count
            if entries[index].estimate > 0 {
                entries[index].estimate = estimateHeight(
                    of: entries[index],
                    units: min(laidOutEnd, unitCount)..<unitCount
                )
                firstChange = min(firstChange, index)
            }
            invalidateLayout(at: index, fromUnit: unit)
        }
        restack(from: firstChange)
        report(anchorLocation)
        startJob()
    }

    /// Whether the text of the latest changes is final, so that the last line of each code block
    /// counts as ended even without a line break.
    package private(set) var isComplete = false

    /// How many times the document has got more text or has ended since its first text, as a
    /// document that streams does.
    ///
    /// A new layout of the same text does not count. Checked or unchecked task boxes, or text that
    /// replaces the text before it, as in a cell that a list uses again, count only if they end the
    /// document.
    package private(set) var updateCount: UInt64 = 0

    /// Whether the document has got any text.
    private var hasText = false

    private var entries: [Entry] = []
    private var positions: [Key: Int] = [:]

    /// The number of ``entries`` that belong to blocks and not to the plain text tail.
    private var blockCount = 0
    private var pending: [Key: Int] = [:]
    private var isLayingOut = false

    /// The number of rows of each table that the current ``ensureLayout(in:followsAnchor:)`` laid
    /// out.
    ///
    /// The call can come back to a table, such as for the rows above the anchor and then for those
    /// below it, and together these visits lay out no more rows than one frame has time for.
    private var frameRowCounts: [Key: Int] = [:]

    /// The task of the layout job that runs off the main actor, or `nil` while none runs.
    ///
    /// A new ``layoutGeneration`` cancels it, and the job then stops after the unit that it lays
    /// out, because the document drops its results.
    private var job: Task<Void, Never>?

    /// Whether a layout job runs off the main actor with blocks to lay out.
    ///
    /// A job that starts after the main actor laid out all of its blocks has nothing to change.
    private var isRunningJobWithWork = false
    private var hasLaidOut = false
    private var hasLaidOutFirstScreen = false

    /// Whether ``layoutFromTop()`` ran out of time before it laid out the whole document.
    private var leftBlocksForFirstScreen = false

    /// The counts of the text whose blocks the document waits for, or `nil` when it waits for none.
    private var awaitedText: TextCounts?

    /// Whether the next change comes from checked or unchecked task boxes, as ``waitForEdit()``
    /// announced.
    private var awaitsEdit = false

    /// Whether the blocks came from a parse off the main actor after the document waited for them.
    ///
    /// Until a view draws such a document, it keeps the estimated heights that match the height it
    /// had while it waited. Its first layout then lays out only the visible units.
    private var arrivedWithEstimates = false

    /// The layout generation of the job that lays out the visible blocks ahead of the rest, or
    /// `nil` when no such job runs.
    private var firstScreenGeneration: UInt64?

    /// Whether a job lays out the visible blocks of a document that a parse off the main actor
    /// gave.
    ///
    /// A view draws nothing of the document until the job ends, because the blocks still have
    /// estimated heights and places.
    package var waitsForFirstScreen: Bool {
        firstScreenGeneration == layoutGeneration
    }

    /// Whether the job for the first screen has ended and its results wait for the next frame,
    /// which installs them.
    package var firstScreenIsReady: Bool {
        waitsForFirstScreen && readyFirstScreenGeneration == layoutGeneration
    }

    /// The layout generation of the first screen whose job ended and whose results wait for the
    /// next frame, or `nil` when none wait.
    private var readyFirstScreenGeneration: UInt64?

    /// The layout generation whose blocks a parse off the main actor gave, until a frame after
    /// the job for their first screen ends, or `nil` after that.
    ///
    /// Until then, ``ensureLayout(in:followsAnchor:)`` lays out the visible area in another such
    /// job instead of on the main actor, because no frame has shown the document yet and a scroll
    /// view can move to blocks with estimated heights in the frame that installs the job's results.
    private var firstScreenFollowsGeneration: UInt64?

    /// Whether a view has drawn the document, after which a new width keeps the old layouts on
    /// screen until the new ones are ready.
    private var hasBeenDrawn = false
    private var layoutGeneration: UInt64 = 0
    private var nextSerial: UInt64 = 1
    private var nextVersion: UInt64 = 1

    /// How far the ink of any unit laid out so far reaches above its top and below its height,
    /// which ``units(drawingIn:)`` searches beyond an area.
    ///
    /// It only grows until the document drops every unit, so a search may look at more units than
    /// reach the area, but never misses one.
    private var inkReach = InkReach()

    /// The formulas that showed their source while they were open, by the offsets of their opening
    /// delimiters in the source text.
    ///
    /// They keep their source for as long as the source stays the same but for its task boxes and
    /// text at its end, so that no formula turns from its source into its typeset form.
    private var formulasShownAsSource: Set<UInt32> = []

    /// The number of resets that made a block id name a different block.
    ///
    /// A view that keeps state for a block by its id drops that state when the count changes.
    package private(set) var resets: UInt64 = 0

    /// Whether the last reset removed the text at ``anchor``.
    ///
    /// It is `false` if the anchor lay above or below the document, because the reset then only
    /// moved the text at the anchor. It is also `false` if the document had no blocks, as while it
    /// waits for the blocks of a parse off the main actor.
    package private(set) var lastResetRemovedTextAtAnchor = false

    /// The calls of ``laidOut()`` that wait, from the first to the last, with a number each.
    private var idleWaiters: [(number: Int, continuation: CheckedContinuation<Void, Never>)] = []
    private var idleWaiterCount = 0

    /// The number of highlighter calls that have not returned yet.
    private var runningHighlights = 0

    /// The number of blocks whose code or lines are being built off the main actor for a
    /// renderer of the app.
    private var runningCustomBuilds = 0

    /// The blocks that a renderer's view shows while they stream and whose code changed since
    /// the last frame.
    private var changedLiveBlocks: Set<Key> = []

    /// Whether the next frame shows the changes of ``changedLiveBlocks``.
    private var isLiveFrameScheduled = false

    /// The end of the time that first layouts share, or `nil` before the first one.
    ///
    /// Tests set it to `nil` to give a layout all of its own time.
    static var sharedFirstLayoutDeadline: ContinuousClock.Instant?

    /// Names a part of the document by the id that the core gives it.
    private struct Key: Hashable {
        var id: UInt64

        /// Whether the part holds text that the parser did not read.
        var isPlainText: Bool { PartID.isPlainText(id) }
    }

    private struct Entry {
        let key: Key

        /// Tells this entry apart from an earlier one with the same block id.
        let version: UInt64

        /// Counts the changes after which the block needs new units, such as new records, new code
        /// colors or a new width.
        ///
        /// The units are current while ``laidOutRevision`` equals this count. A new style does not
        /// count. The units keep the style that ``unitsStyle`` records until a layout job replaces
        /// them.
        var revision: UInt64 = 0

        /// The revision whose layout the units show, or `nil` before the first layout.
        var laidOutRevision: UInt64?

        /// The first revision whose layout the block can show, because some of its text before that
        /// is now in other parts of the same list or quote, or because a job for the first screen
        /// has this revision.
        var firstShownRevision: UInt64 = 0

        /// The part of the same list or quote whose text can go on in this one, which a change split
        /// off, or `nil` for another block.
        var partAbove: Key?

        /// The style that ``units`` were laid out in.
        var unitsStyle: StyleReference?

        /// The width in points that ``units`` were laid out at, or `nil` before the first layout.
        var unitsWidth: CGFloat?

        /// Where the card that ``units`` were laid out for lies.
        var unitsCardInsets = CardInsets()

        /// The units that a change gave the block, with units after them that stayed the same.
        struct ChangedUnits {
            /// The revision that the change made.
            let revision: UInt64

            /// The indexes of the units in ``plan``.
            let range: Range<Int>
        }

        /// The units of the last change that left units after them alone, or `nil` if the last
        /// change of the units reached their end.
        var changedUnits: ChangedUnits?

        /// The units of the block's latest revision.
        ///
        /// The layout that the document shows can be from an older revision. Change the units only
        /// through ``replacePlan(from:with:keepingLast:)``, which keeps ``estimatedHeights`` in
        /// step with them.
        private(set) var plan: LayoutUnits

        private var estimatedHeights = EstimatedUnitHeights()
        var units: [Unit] = []

        /// The columns that ``units`` lie in and the measures behind them, for a table whose rows
        /// were laid out in ``tableStyle``.
        private(set) var table: MeasuredTable?

        /// The style that ``table`` was measured in.
        private(set) var tableStyle: StyleReference?

        /// The width in points of the widest of ``units``.
        ///
        /// A code block reads the width on every frame, so ``measureContentWidth()`` stores it
        /// after the units change rather than reading each unit's layout every time.
        private(set) var contentWidth: CGFloat = 0

        /// The index in ``plan`` of the first of ``units``, which is more than 0 while the units
        /// above it have only an estimated height.
        var firstUnitIndex = 0

        /// Whether the block has units that are not laid out.
        var isPartial = false

        /// The estimated height in points of the part of the block below its units, or of the whole
        /// block before it has units.
        ///
        /// A block with units estimates in their style.
        var estimate: CGFloat = 0 {
            didSet {
                earlierWidth = nil
            }
        }

        /// The earlier width of the document that the height of the block belongs to while the
        /// block waits for ``DocumentLayout/updateHeightsOffScreen()``, or `nil` if it does not
        /// wait.
        ///
        /// A new ``estimate`` ends the wait.
        var earlierWidth: CGFloat?
        var top: CGFloat = 0

        /// The distance in points from the top of the card to the end of the markers beside it, or
        /// 0 for a block without them.
        var markerHeight: CGFloat = 0

        /// The colors that the code highlighter gave the lines of a code block.
        var codeColors = CodeColors()

        /// The number of lines that the latest highlighter call received, or `nil` before the
        /// first call.
        var highlightedLines: Int?

        /// The code that the latest highlighter call received, once ``codeColors`` holds its colors
        /// and until the finished block shares them.
        var coloredCode: RecentCodeColors.Code?

        /// Whether a highlighter call for the block has not returned yet.
        var isHighlighting = false

        /// Whether lines of the block ended during that call, so that it needs another one.
        var needsHighlight = false

        /// Counts the times that the block dropped its colors, so that a highlighter call that
        /// started before the latest drop colors nothing.
        var colorGeneration: UInt64 = 0

        /// Whether the block is a code block that a later block or the end of the document closed.
        ///
        /// It stays `true` until the block's records change.
        var isClosed = false

        /// What a renderer of the app draws for the block, or `nil` if the built-in block draws it.
        var custom: CustomBlock?

        /// Counts the frames that changed the code of a block that a renderer's view shows while
        /// it streams.
        var liveRevision: UInt64 = 0

        init(key: Key, version: UInt64, plan: LayoutUnits) {
            self.key = key
            self.version = version
            self.plan = plan
        }

        /// The columns of the table that the block shows, or `nil` for another block and for a
        /// table that waits for its first layout.
        var columns: TableColumns? {
            (units.first?.layout as? TableRowLayout)?.columns
        }

        /// What lies on the card that the units of the block draw on, or `nil` for a block without
        /// a card.
        var cardKind: CardKind? {
            guard !key.isPlainText, !isCustom else {
                return nil
            }
            if plan.rootKind == .code {
                return .code
            }
            if columns != nil {
                return .table
            }
            return wideFormula == nil ? nil : .displayFormula
        }

        /// The layout of the display formula that the block is, or `nil` for another block and for
        /// a formula that fits the width.
        var wideFormula: CoreBlockLayout? {
            guard plan.rootKind == .math, let layout = units.first?.layout as? CoreBlockLayout,
                layout.contentWidth > layout.width
            else {
                return nil
            }
            return layout
        }

        /// Names the card that the units of the block draw on, or `nil` for a block without a card.
        var card: CardID? {
            cardKind.map { _ in CardID(block: key.id) }
        }

        /// Whether the block is placed in the style of its laid-out units, which a new style of the
        /// document leaves as they are.
        var keepsItsStyle: Bool {
            !isCustom && !units.isEmpty && unitsStyle != nil
        }

        /// Whether the block is only the markers of the list items that start with the card in the
        /// next block.
        var isMarker: Bool {
            plan.content == .marker
        }

        /// Whether a renderer's view shows the block in place of its laid-out units, which the
        /// block then lacks.
        var isCustom: Bool {
            custom.map { $0.height != nil || $0.isLive } ?? false
        }

        /// Whether what shows the block takes the colors of the code highlighter, which every
        /// view does except a renderer's view that receives no colors.
        var showsCodeColors: Bool {
            guard isCustom, let custom else {
                return true
            }
            if case .streaming = custom.content {
                return true
            }
            return false
        }

        var height: CGFloat {
            if isCustom, let height = custom?.height {
                return height
            }
            return unitsHeight
        }

        /// The height of the laid-out units and the estimated height of the units below them.
        var unitsHeight: CGFloat {
            (units.last.map { $0.offset + $0.layout.height } ?? 0) + estimate
        }

        /// Returns whether the block's height can change once a layout job or a measurement of a
        /// renderer's view reaches it.
        ///
        /// A block with a renderer's view takes the view's height once the view is measured at
        /// the width. Until then it shows an estimate or its laid-out units.
        func hasEstimatedHeight(atWidth width: CGFloat) -> Bool {
            if let custom, custom.hostedContent != nil {
                return custom.heights[width] == nil
            }
            return estimate > 0
        }

        /// Returns the language of a code block and its lines from the one that holds a record to
        /// the last one that the latest highlighter call received, or `nil` before the first call.
        func highlightedCode(from record: Int) -> CodeExcerpt? {
            guard let lines = highlightedLines else {
                return nil
            }
            return CodeExcerpt(of: plan, lines: min(plan.codeLine(holding: record), lines)..<lines)
        }

        /// Drops the block's colors, so that the next highlighter call receives every line again
        /// and a call that started before colors nothing.
        ///
        /// - Returns: Whether the block had colors to drop.
        @discardableResult
        mutating func dropCodeColors() -> Bool {
            colorGeneration += 1
            highlightedLines = nil
            coloredCode = nil
            guard codeColors != CodeColors() else {
                return false
            }
            codeColors = CodeColors()
            return true
        }

        /// Drops the block's colors unless it is still code with the language and the lines of
        /// an excerpt taken before a change.
        ///
        /// - Returns: Whether the block had colors to drop.
        @discardableResult
        mutating func dropCodeColors(unlessMatching excerpt: CodeExcerpt?) -> Bool {
            guard let excerpt, !excerpt.matches(plan) else {
                return false
            }
            return dropCodeColors()
        }

        /// Sets ``contentWidth`` from the units that the block has now.
        mutating func measureContentWidth() {
            contentWidth = units.reduce(0) { max($0, $1.layout.contentWidth) }
        }

        /// Moves each unit from a position on to just below the unit before it, and further down
        /// where the ink of the two would overlap.
        mutating func stackUnits(from start: Int) {
            guard start > 0, start < units.count else {
                return
            }
            for position in start..<units.count {
                let previous = units[position - 1]
                units[position].offset =
                    previous.offset
                    + DocumentLayout.distance(from: previous.layout, to: units[position].layout)
            }
        }

        /// Updates ``contentWidth`` after the block took new units.
        ///
        /// A block can have hundreds of units, so this looks at the others only if the widest one
        /// is gone and no new unit is as wide.
        ///
        /// - Parameters:
        ///   - addedUnits: The new units.
        ///   - removedLayouts: The layouts of the units that the new ones replace.
        mutating func measureContentWidth(
            adding addedUnits: some Sequence<Unit>,
            removing removedLayouts: [any UnitLayout]
        ) {
            let widestAdded = addedUnits.reduce(0) { max($0, $1.layout.contentWidth) }
            if widestAdded < contentWidth,
                removedLayouts.contains(where: { $0.contentWidth >= contentWidth })
            {
                measureContentWidth()
            } else {
                contentWidth = max(contentWidth, widestAdded)
            }
        }

        /// Replaces the units from an index on, but not those at the end that stay, and discards the
        /// estimated heights and the measures of table rows from there.
        mutating func replacePlan(
            from first: Int,
            with units: [LayoutUnit],
            keepingLast sameCount: Int
        ) {
            plan.replaceUnits(from: first, with: units, keepingLast: sameCount)
            estimatedHeights.discard(from: first)
            table?.discardRows(from: first)
        }

        /// Keeps the columns of a table whose rows the block now shows.
        ///
        /// - Parameters:
        ///   - table: The columns with the measures of the rows.
        ///   - style: The style that the rows are laid out in.
        ///   - row: The first row that can have changed since they were measured, or `nil` when none
        ///     has. A row changes while a job lays out its table.
        mutating func keepTable(
            _ table: MeasuredTable?,
            style: StyleReference,
            changedFrom row: Int? = nil
        ) {
            self.table = table
            if let row {
                self.table?.discardRows(from: row)
            }
            tableStyle = style
        }

        /// Sums the estimated heights of the units that have no sum yet. ``unitTop(_:)`` reads
        /// these sums.
        mutating func sumEstimatedHeights(
            width: CGFloat,
            estimator: HeightEstimator,
            imageRenderer: ImageRenderer?
        ) {
            estimatedHeights.sum(
                plan,
                width: width,
                estimator: estimator,
                imageRenderer: imageRenderer
            )
        }

        /// Discards the estimated heights from a unit on, after the renderer of images changed.
        mutating func discardEstimatedHeights(from unit: Int) {
            estimatedHeights.discard(from: unit)
        }

        /// Returns the distance in points from the top of the block to the top of one of its
        /// units, or to the bottom of the last unit for the number of units.
        ///
        /// A unit laid out from the block's current plan is at its exact place. The units above
        /// the first such unit share the height above it in proportion to their estimated
        /// heights, and the units below the last one share the rest of the block's height in the
        /// same way. If the block's units belong to an older plan, every place is estimated.
        ///
        /// The shares follow the block's height rather than the sum of the units' estimates,
        /// because a block that arrived from a parse off the main actor has an estimate scaled to
        /// the height that the document kept meanwhile. Call
        /// ``sumEstimatedHeights(width:estimator:imageRenderer:)`` first.
        func unitTop(_ unit: Int) -> CGFloat {
            let count = plan.count
            guard laidOutRevision == revision, let first = units.first, let last = units.last
            else {
                let scale = max(0, height) / max(1, estimatedHeights[count])
                return estimatedHeights[unit] * scale
            }
            if unit < firstUnitIndex {
                let scale = max(0, first.offset) / max(1, estimatedHeights[firstUnitIndex])
                return estimatedHeights[unit] * scale
            }
            let end = firstUnitIndex + units.count
            if unit < end {
                return units[unit - firstUnitIndex].offset
            }
            let bottom = last.offset + last.layout.height
            let scale =
                max(0, height - bottom) / max(1, estimatedHeights[count] - estimatedHeights[end])
            return bottom + (estimatedHeights[unit] - estimatedHeights[end]) * scale
        }
    }

    /// How far ink reaches past the boxes of units, in points.
    ///
    /// The reach below a unit of the core counts ``drawingShift`` too.
    private struct InkReach {
        var above: CGFloat = 0
        var below: CGFloat = 0

        /// How far ink reaches below the advance of its unit, which can be more than ``below``
        /// where a unit's box reaches past its advance.
        var belowAdvance: CGFloat = 0

        /// Widens the reach to the ink of a unit.
        mutating func include(_ layout: any UnitLayout) {
            guard let ink = layout.verticalInkExtent else {
                return
            }
            let shift = layout.inkCanLeaveItsLine ? DocumentLayout.drawingShift : 0
            above = max(above, -ink.lowerBound)
            below = max(below, ink.upperBound + shift - layout.height)
            belowAdvance = max(belowAdvance, ink.upperBound - layout.advance)
        }
    }

    /// The highest or the lowest ink of a block at one of its edges.
    private struct InkEdge {
        /// The height of the ink, in points from the top of the document.
        var y: CGFloat

        /// Whether a unit whose ink can leave its line draws the ink.
        var isCore: Bool
    }

    private struct Unit {
        let serial: UInt64

        /// The records and the source that the layout shows, which the block's plan can be ahead of.
        let shown: LayoutUnit
        let layout: any UnitLayout
        let lineRuns: [Range<Int>]

        /// The distance in points from the top of the block.
        var offset: CGFloat = 0
    }

    private struct Work: Sendable {
        let key: Key
        let version: UInt64
        let revision: UInt64
        let previousRevision: UInt64?
        let unitCount: Int
        let firstUnit: Int

        /// The units of the block to lay out, from ``firstUnit`` to the end or to a unit that
        /// the work stops before.
        ///
        /// Work for a layout on the main actor shares the storage of the block's units. Work for
        /// a layout job holds a copy, because the block's units can change while the job runs.
        let units: ArraySlice<LayoutUnit>

        /// The colors of the lines of a code block.
        let codeColors: CodeColors

        /// Where the card of a code block or a table inside lists and quotes lies.
        let cardInsets: CardInsets

        /// Whether the layout calls ``CoreBlockLayout/prepareForDrawing()`` on each unit.
        let preparesDrawing: Bool

        /// The formulas that keep their source, as ``DocumentLayout/formulasShownAsSource`` holds
        /// them.
        let sourceFormulas: Set<UInt32>

        /// The renderer that gives the boxes of images their sizes, or `nil` to show the
        /// alternative text of every image.
        let imageRenderer: ImageRenderer?

        /// What the rows of a table need besides their own units, or `nil` for another block.
        let table: TableWork?

        /// How much of a long table the layout may measure.
        let tableMeasuring: TableMeasuring

        /// Whether the block keeps the layouts of the units after ``units``, which did not change.
        let keepsUnitsAfter: Bool

        /// The index in the block after the last of ``units``.
        var endUnit: Int { firstUnit + units.count }

        /// Returns the unit at an index in the block, which is one of ``units`` or any row of a
        /// table.
        func unit(_ index: Int) -> LayoutUnit {
            if let table {
                return table.rows[table.rows.startIndex + index]
            }
            return units[units.startIndex + index - firstUnit]
        }
    }

    /// How a layout finds the columns of a table with more changed rows than a frame has time to
    /// measure.
    private enum TableMeasuring: Equatable {
        /// It measures every changed row.
        case everyRow

        /// It estimates the columns from some rows, because a frame waits for the rows that fill a
        /// height in points.
        case rows(height: CGFloat)

        /// It leaves the table to a later layout.
        case none
    }

    /// What laying out some rows of a table needs, because the text of every row sets the widths
    /// of the columns.
    private struct TableWork: Sendable {
        /// Every row of the table.
        let rows: ArraySlice<LayoutUnit>

        /// The part of the document's width that the table can take.
        let room: TableRoom

        /// The measures from the table's latest layout, or `nil` without one in the same style.
        let measured: MeasuredTable?

        /// The columns of the rows that stay above the work's first unit, or `nil` when the work
        /// always starts at its first unit.
        ///
        /// When the table gets other columns, the work starts over from the first row.
        let shownColumns: TableColumns?

        /// The heights of the rows that the table shows from ``firstShownRow`` on.
        ///
        /// While a document streams, a row keeps at least this height, so that the text below it
        /// never moves up.
        let shownHeights: [CGFloat]
        let firstShownRow: Int

        /// Returns the least height of a row in new columns.
        ///
        /// It is 0 when the table starts to scroll. Its columns then widen once and the cells need
        /// fewer lines, so the earlier heights would leave blank space below them.
        func minimumHeight(ofRow row: Int, in columns: TableColumns) -> CGFloat {
            if let measured, columns.scrolls, !measured.columns.scrolls {
                return 0
            }
            let position = row - firstShownRow
            return shownHeights.indices.contains(position) ? shownHeights[position] : 0
        }
    }

    /// The lines of a code block that a highlighter call colors.
    private struct HighlightRequest: Sendable {
        /// Every unit of the block.
        let units: [LayoutUnit]

        /// The number of lines from the top of the block to color.
        let lineCount: Int
        let language: String?

        /// The colors that the block shows when the call starts.
        let previous: CodeColors
    }

    private struct HighlightResult: Sendable {
        /// The code that the highlighter colored, or `nil` if its colors are not shared.
        let code: RecentCodeColors.Code?
        let colors: CodeColors

        /// The first line whose colors changed, or `nil` if none did.
        let firstChange: Int?

        /// The time that the call took, from joining the lines to comparing the colors.
        let duration: Duration
    }

    /// A unit with its layout and the runs of lines that its tiles draw.
    typealias LaidOutUnit = (
        shown: LayoutUnit, layout: any UnitLayout, lineRuns: [Range<Int>]
    )

    private struct LaidOutBlock {
        let key: Key
        let version: UInt64
        let revision: UInt64
        let previousRevision: UInt64?
        let unitCount: Int
        let firstUnit: Int
        let units: [LaidOutUnit]

        /// The columns that the rows of a table lie in.
        let table: MeasuredTable?

        /// Where the card of a code block or a table inside lists and quotes lies.
        let cardInsets: CardInsets

        /// Whether the block keeps the layouts of the units after ``units``, which did not change.
        let keepsUnitsAfter: Bool

        init(
            _ work: Work,
            firstUnit: Int,
            units: [LaidOutUnit],
            table: TableLayout?
        ) {
            key = work.key
            version = work.version
            revision = work.revision
            previousRevision = work.previousRevision
            unitCount = work.unitCount
            self.firstUnit = firstUnit
            self.units = units
            self.table = table?.measured
            cardInsets = work.cardInsets
            keepsUnitsAfter = work.keepsUnitsAfter
            let end = work.keepsUnitsAfter ? work.endUnit : work.unitCount
            isComplete = firstUnit + units.count == end && table?.fitsEveryRow ?? true
        }

        /// Gives a block of the document the layout that another document made for the same work.
        init(_ work: Work, _ block: RecentBlockLayouts.Block) {
            key = work.key
            version = work.version
            revision = work.revision
            previousRevision = work.previousRevision
            unitCount = work.unitCount
            firstUnit = work.firstUnit
            units = zip(work.units, block.units).map { unit, laidOut in
                (shown: unit, layout: laidOut.layout, lineRuns: laidOut.lineRuns)
            }
            table = block.table
            cardInsets = work.cardInsets
            keepsUnitsAfter = work.keepsUnitsAfter
            isComplete = true
        }

        /// Whether the block needs no other layout, because every unit is laid out or stays and the
        /// columns of a table fit every row.
        let isComplete: Bool
    }

    private enum AnchorLocation {
        /// The anchor is inside a block, at a distance below the top of the block.
        ///
        /// If a laid-out unit ends below the anchor, `unit` is the index of the first such unit in
        /// the block's plan. A unit also counts when the anchor lies in the ink above or below its
        /// box and that ink holds it. The distance below the unit's top is then `distanceBelowUnit`,
        /// and it is negative if the anchor is above the unit. The anchor can also lie above the
        /// block, in blocks without laid-out units or in ink that rises from the unit, and both
        /// distances are then negative. `isInInk` tells whether the anchor lies in the unit's ink
        /// outside its box, which keeps the anchor within the ink or the box of a unit that
        /// replaces it.
        case inside(
            y: CGFloat,
            key: Key,
            version: UInt64,
            unit: Int?,
            distanceBelowUnit: CGFloat,
            distanceBelowBlock: CGFloat,
            isInInk: Bool
        )

        /// The anchor is inside a laid-out unit whose estimated height takes its place, at a part
        /// of the unit's height from 0 to 1.
        ///
        /// The text moves within the unit about as the unit's height changes, so the anchor stays
        /// close to its text while only the estimate is known.
        case insidePart(y: CGFloat, key: Key, version: UInt64, unit: Int, part: CGFloat)

        /// The anchor is above the text of a block, at a distance below the top of the block's
        /// padding.
        ///
        /// The distance is negative if the anchor is in the space above the padding. The anchor
        /// then stays in place when the block's padding changes, as it does when a renderer's
        /// view starts to show the block.
        case aboveText(y: CGFloat, key: Key, version: UInt64, distanceBelowPadding: CGFloat)

        /// The anchor is below the document, so it moves with the document's height.
        case below(height: CGFloat)

        /// Whether the anchor lies at text, which then moves by the distance that the anchor
        /// moves.
        var isInText: Bool {
            switch self {
            case .inside, .insidePart, .aboveText: true
            case .below: false
            }
        }

        /// The block whose place the anchor follows, or `nil` if the anchor is below the document.
        var key: Key? {
            switch self {
            case let .inside(_, key, _, _, _, _, _), let .insidePart(_, key, _, _, _),
                let .aboveText(_, key, _, _):
                key
            case .below: nil
            }
        }

        /// Returns whether the anchor keeps its distance to the laid-out units of a block when
        /// units above them change.
        func followsUnits(of key: Key, version: UInt64) -> Bool {
            guard case let .inside(_, anchorKey, anchorVersion, unit, _, _, _) = self else {
                return false
            }
            return anchorKey == key && anchorVersion == version && unit != nil
        }
    }

    /// Starts each layout job on the main actor some time after the document asks for it.
    private let schedule: JobScheduler

    /// Waits after each highlighter call before the block may call the highlighter again.
    private let pause: HighlightPause

    /// Runs work at the start of the next frame, such as the update of the views that show
    /// blocks while they stream.
    ///
    /// A view that shows the document schedules its own work for the next frame here too, so that a
    /// test that chooses when a frame starts also chooses when that work runs.
    package let nextFrame: FrameScheduler

    /// A function that runs the start of a layout job on the main actor later, such as in a new
    /// task.
    package typealias JobScheduler =
        @MainActor (
            _ start: @escaping @MainActor @Sendable () -> Void
        ) -> Void

    /// A function that returns once a duration has passed, such as by sleeping.
    package typealias HighlightPause = @MainActor (_ duration: Duration) async -> Void

    /// A function that runs work on the main actor at the start of the next frame.
    package typealias FrameScheduler = @MainActor (_ work: @escaping @MainActor () -> Void) -> Void

    /// Creates an empty document.
    ///
    /// - Parameters:
    ///   - width: The width in points that the text wraps at. A negative width counts as 0.
    ///   - style: The fonts, colors and spacing of the document.
    ///   - schedule: Runs the start of each layout job later. A job takes the blocks that wait
    ///     for layout when it starts, so blocks that a first layout lays out before then stay out
    ///     of it. Tests pass their own function to choose that moment.
    ///   - pause: Waits as long as a highlighter call took before the block calls the highlighter
    ///     again. Tests pass their own function to see each wait without waiting.
    ///   - nextFrame: Runs work at the start of the next frame, when the views that show blocks
    ///     while they stream take the changes of their blocks. Tests pass their own function to
    ///     choose when a frame starts.
    package init(
        width: CGFloat,
        style: LayoutStyle,
        schedule: @escaping JobScheduler = { start in Task { start() } },
        pause: @escaping HighlightPause = { duration in try? await Task.sleep(for: duration) },
        nextFrame: @escaping FrameScheduler = { NextFrame.main.schedule($0) }
    ) {
        self.width = max(0, width)
        self.style = style
        styleReference = StyleReference(style)
        self.schedule = schedule
        self.pause = pause
        self.nextFrame = nextFrame
    }

    isolated deinit {
        job?.cancel()
        let dropped = entries
        entries = []
        Self.release(consume dropped)
    }

    /// Hands blocks that the document dropped to ``BackgroundRelease``.
    ///
    /// The views of the app's renderers are released first, on the main actor, because only the
    /// laid-out text may be freed on another thread.
    private static func release(_ dropped: consuming [Entry]) {
        for index in dropped.indices {
            dropped[index].custom = nil
        }
        BackgroundRelease.shared.release(consume dropped) { entry in
            entry.units.reduce(entry.plan.retainedBytes) { $0 + $1.layout.retainedBytes }
        }
    }

    /// Hands laid-out units that the document dropped to ``BackgroundRelease``.
    private static func release(_ dropped: consuming [Unit]) {
        BackgroundRelease.shared.release(consume dropped) { $0.layout.retainedBytes }
    }

    /// Hands layouts that the document dropped to ``BackgroundRelease``.
    static func release(_ dropped: consuming [any UnitLayout]) {
        BackgroundRelease.shared.release(consume dropped) { $0.retainedBytes }
    }

    /// Hands the results of a layout job that the document does not show to ``BackgroundRelease``.
    private static func release(_ results: consuming [LaidOutBlock]) {
        BackgroundRelease.shared.release(consume results) { result in
            result.units.reduce(0) { $0 + $1.layout.retainedBytes }
        }
    }

    /// Applies what changed in the parts of the document.
    ///
    /// - Parameters:
    ///   - change: The change that the core's layout made to its parts after the last change that
    ///     this document applied.
    ///   - startsOver: Whether the change comes from a new layout of the core, whose every part is
    ///     new. The document then drops the blocks that it has.
    ///   - isComplete: Whether the text after the change is final.
    package func apply(_ change: DocumentContentChange, startsOver: Bool, isComplete: Bool = false)
    {
        let awaitedHeight = awaitedText.map { estimateHeight(of: $0) }
        awaitedText = nil
        let isEdit = awaitsEdit && !startsOver
        awaitsEdit = false
        let completes = isComplete && !self.isComplete
        self.isComplete = isComplete
        if hasText, completes || !startsOver && !isEdit {
            updateCount += 1
        }
        hasText = true
        let anchorLocation = locateAnchor()
        let lastBlock = blockCount > 0 ? entries[blockCount - 1].key : nil
        let earlierHeight = height
        if startsOver {
            forgetBlocks()
            startLayoutGeneration()
        }
        var firstMoved = min(removeParts(change.removed), insertParts(of: change))
        firstMoved = min(firstMoved, updateParts(of: change, isEdit: isEdit))
        let changedParts = change.parts.map(\.id).filter { !PartID.isPlainText($0) }
        firstMoved = min(
            firstMoved,
            updateCustomBlocks(
                changed: changedParts,
                lastBlock: lastBlock,
                all: startsOver || completes
            )
        )
        restack(from: firstMoved)
        if height < earlierHeight, !startsOver {
            estimateHeights(ofNewParts: change)
        }
        if let awaitedHeight {
            keepHeight(awaitedHeight)
            arrivedWithEstimates = !entries.isEmpty
        }
        report(anchorLocation)
        if codeHighlighter != nil {
            if startsOver || completes {
                for index in 0..<blockCount {
                    highlightIfNeeded(at: index)
                    shareColorsIfFinished(at: index)
                }
            } else {
                for id in changedParts {
                    if let index = positions[Key(id: id)] {
                        highlightIfNeeded(at: index)
                    }
                }
                if let index = lastBlock.flatMap({ positions[$0] }) {
                    shareColorsIfFinished(at: index)
                }
            }
        }
        if awaitedHeight != nil, arrivedWithEstimates,
            startFirstScreenJob(in: anchor..<(anchor + visibleHeight))
        {
            firstScreenFollowsGeneration = layoutGeneration
        }
        startJob()
        resumeIdleWaiters()
    }

    /// Gives new parts of the document estimated heights after a change made the document shorter.
    ///
    /// Otherwise a new part has no height until a job lays it out. A part that takes the place of
    /// text on the screen, as a table does once the line below its header row arrives, would then
    /// leave a gap for a frame. With an estimate, the frame that shows the change lays the part
    /// out.
    private func estimateHeights(ofNewParts change: DocumentContentChange) {
        let indexes = change.parts.filter { $0.change == .new || $0.change == .replaced }
            .map(\.index)
        for index in indexes where entries[index].units.isEmpty && !entries[index].isCustom {
            entries[index].estimate = estimateHeight(
                of: entries[index],
                units: 0..<entries[index].plan.count
            )
        }
        if let first = indexes.first {
            restack(from: first)
        }
    }

    /// Drops every block, and keeps a height estimated from the new text until its blocks arrive.
    ///
    /// A parse off the main actor calls this when it starts, so that a view keeps a place for the
    /// document while it parses and shows none of the text that it replaces. The next
    /// ``apply(_:startsOver:isComplete:)`` gives the blocks estimated heights that add up to the
    /// same height, so that the content around the document stays where it is when they arrive.
    /// ``laidOut()`` waits for the blocks too.
    ///
    /// - Parameter text: The text whose blocks the document waits for.
    package func waitForBlocks(of text: String) {
        let anchorLocation = locateAnchor()
        forgetBlocks()
        startLayoutGeneration()
        awaitedText = TextCounts(of: text)
        awaitsEdit = false
        restack(from: 0)
        report(anchorLocation)
    }

    /// Announces that the next change comes from checked or unchecked task boxes and not from more
    /// text at the end.
    ///
    /// The document keeps its blocks until ``apply(_:startsOver:isComplete:)`` changes the ones
    /// with those boxes, and counts the change in ``updateCount`` only if it ends the document.
    /// ``laidOut()`` waits for the change too, and the height counts as estimated until then.
    package func waitForEdit() {
        awaitsEdit = true
    }

    /// Returns the height of a document estimated the way the height of its blocks is estimated, as
    /// if each run of lines between blank lines were one block.
    private func estimateHeight(of counts: TextCounts, width: CGFloat? = nil) -> CGFloat {
        let metrics = TextMetrics(
            pointSize: style.body.font.pointSize,
            lineHeight: style.body.font.lineHeight,
            paragraphSpacing: style.paragraphSpacing,
            blockSpacing: style.blockSpacing
        )
        return counts.estimatedHeight(in: metrics, width: width ?? self.width)
    }

    /// Scales the estimated heights of the blocks so that the document's height becomes `target`.
    ///
    /// Heights of laid-out units, padding and spacing stay as they are, so a target that they
    /// alone reach leaves every estimate alone. Markers beside a card take no room of their own.
    private func keepHeight(_ target: CGFloat) {
        let estimated = entries.reduce(0) { $1.isMarker ? $0 : $0 + $1.estimate }
        let fixed = height - estimated
        guard estimated > 0, target > fixed else {
            return
        }
        let scale = (target - fixed) / estimated
        for index in entries.indices where entries[index].estimate > 0 {
            entries[index].estimate *= scale
        }
        restack(from: 0)
    }

    /// Returns once every change applied so far is laid out, with the colors of every
    /// highlighter call that started before then, or once the task is canceled.
    ///
    /// It checks again after each wait, because a document can be idle for a moment between two
    /// changes that one call on the main actor applies.
    package func laidOut() async {
        while !isIdle, !Task.isCancelled {
            idleWaiterCount += 1
            let number = idleWaiterCount
            await withTaskCancellationHandler {
                await withCheckedContinuation { idleWaiters.append((number, $0)) }
            } onCancel: {
                Task { @MainActor [weak self] in
                    self?.resumeIdleWaiter(number)
                }
            }
        }
    }

    private func resumeIdleWaiter(_ number: Int) {
        if let index = idleWaiters.firstIndex(where: { $0.number == number }) {
            idleWaiters.remove(at: index).continuation.resume()
        }
    }

    /// Returns the laid-out blocks for a view that shows the same text.
    ///
    /// Call it once ``laidOut()`` has returned. A block with colors that have no runs goes without
    /// colors, as the view has none when it asks for the block.
    func finishedBlocks() -> RecentBlockLayouts.Blocks {
        let blocks = entries.indices.compactMap { index -> RecentBlockLayouts.Block? in
            let entry = entries[index]
            guard !entry.isCustom, !entry.isPartial, entry.laidOutRevision == entry.revision else {
                return nil
            }
            return RecentBlockLayouts.Block(
                units: entry.units.map { ($0.shown, $0.layout, $0.lineRuns) },
                table: entry.table,
                tableRoom: work(at: index, fromUnit: 0, sharesUnits: true).table?.room,
                codeColors: entry.codeColors.hasRuns ? entry.codeColors : CodeColors(),
                cardInsets: entry.unitsCardInsets
            )
        }
        return RecentBlockLayouts.Blocks(blocks, under: layoutConditions)
    }

    /// Tells ``recentBlockLayouts`` that the document is on screen, so that a layout made ahead
    /// need not wait any longer.
    package func viewDidShow() {
        if let preparedText {
            self.preparedText = nil
            recentBlockLayouts?.viewDidShow(
                preparedText.text,
                mathDelimiters: preparedText.mathDelimiters,
                under: layoutConditions
            )
        }
    }

    private var layoutConditions: RecentBlockLayouts.Conditions {
        RecentBlockLayouts.Conditions(
            width: width,
            style: style,
            sourceFormulas: formulasShownAsSource,
            imageRenderer: imageRenderer
        )
    }

    /// Whether no layout job, highlighter call or build for a renderer runs or waits.
    private var isIdle: Bool {
        !isLayingOut && pending.isEmpty && runningHighlights == 0 && runningCustomBuilds == 0
            && awaitedText == nil && !awaitsEdit && firstScreenGeneration == nil
    }

    private func resumeIdleWaiters() {
        guard isIdle else {
            return
        }
        let waiters = idleWaiters
        idleWaiters.removeAll()
        for waiter in waiters {
            waiter.continuation.resume()
        }
    }

    /// Lays out the whole document again at a new width.
    ///
    /// Until a view has drawn the document, the call also drops the layouts at the old width and
    /// estimates each block's height at the new one. A view that measures the document at several
    /// widths before it shows it, as a SwiftUI stack does, then gets the first layout at the width
    /// it shows. If ``estimatesNewWidths`` is on, the call does so for a document that a view has
    /// drawn too, with the heights that ``height(forProposedWidth:)`` gave for the width. The call
    /// reports how far the new heights moved the text at the anchor. A negative width counts as 0.
    package func setWidth(_ width: CGFloat) {
        let width = max(0, width)
        guard width != self.width else {
            return
        }
        let shown = blocksOnScreen(atNewWidth: width)
        let estimates =
            hasBeenDrawn && estimatesNewWidths
            ? entries.indices.map { index in
                shown?.contains(index) == false
                    ? entries[index].unitsHeight
                    : estimateHeight(of: entries[index], atNewWidth: width)
            } : nil
        let earlierWidths = entries.indices.map { index in
            estimates != nil && shown?.contains(index) == false
                ? entries[index].earlierWidth ?? self.width : nil
        }
        let dropsLayouts = !hasBeenDrawn || estimates != nil
        let anchorLocation = estimates == nil ? locateAnchor() : locateAnchorInUnitPart()
        self.width = width
        var firstResized = entries.count
        for index in entries.indices {
            guard let custom = entries[index].custom else {
                continue
            }
            if let measured = custom.heights[cardColumnWidth(of: entries[index])] {
                guard measured != custom.height else {
                    continue
                }
                let wasCustom = entries[index].isCustom
                entries[index].custom?.height = measured
                if !wasCustom {
                    dropUnits(at: index)
                }
                firstResized = min(firstResized, index)
            } else if forgetEmptyMeasurement(at: index) {
                firstResized = min(firstResized, index)
            }
        }
        if firstResized < entries.count {
            restack(from: firstResized)
        }
        if dropsLayouts {
            var dropped: [Unit] = []
            inkReach = InkReach()
            for index in entries.indices where !entries[index].isCustom {
                if estimates != nil, keepsUnitsAtNewWidth(entries[index]) {
                    measureUnits(at: index)
                    entries[index].earlierWidth = earlierWidths[index]
                    continue
                }
                dropped.append(contentsOf: entries[index].units)
                entries[index].units = []
                measureUnits(at: index)
                entries[index].firstUnitIndex = 0
                entries[index].laidOutRevision = nil
                entries[index].unitsWidth = nil
                entries[index].isPartial = false
                entries[index].estimate =
                    estimates?[index]
                    ?? estimateHeight(of: entries[index], units: 0..<entries[index].plan.count)
                entries[index].earlierWidth = earlierWidths[index]
            }
            Self.release(consume dropped)
            if !hasBeenDrawn {
                hasLaidOut = false
                hasLaidOutFirstScreen = false
                leftBlocksForFirstScreen = false
            }
            restack(from: 0)
        }
        if firstResized < entries.count || dropsLayouts {
            report(anchorLocation)
        }
        for index in entries.indices where !entries[index].isCustom {
            entries[index].revision += 1
        }
        invalidateLayout()
        reportHeightChange()
    }

    /// Returns the document's height at a width that a view's parent proposes.
    ///
    /// Until a view draws the document, it takes the proposed width and lays out what it can with
    /// ``layoutFromTop()``, so that the first frame has exact heights. After that, a proposal of
    /// another width keeps the layout, because a parent can measure a view at several widths before
    /// it chooses one. It returns the height at the current width, or an estimate for the proposed
    /// one if ``estimatesNewWidths`` is on. The view then sets the width it is drawn at with
    /// ``setWidth(_:)``.
    package func height(forProposedWidth proposedWidth: CGFloat) -> CGFloat {
        if !hasBeenDrawn || proposedWidth == width {
            setWidth(proposedWidth)
            layoutFromTop()
        } else if estimatesNewWidths {
            return estimateHeight(atNewWidth: max(0, proposedWidth))
        }
        return height
    }

    /// Estimates the height of the document at another width from its height at the current one.
    private func estimateHeight(atNewWidth newWidth: CGFloat) -> CGFloat {
        if entries.isEmpty, let awaitedText {
            return estimateHeight(of: awaitedText, width: newWidth)
        }
        return entries[blocksOnScreen(atNewWidth: newWidth) ?? entries.indices]
            .reduce(height) { $0 + growth(of: $1, atNewWidth: newWidth) }
    }

    /// Estimates the height of a block's units at another width.
    ///
    /// The estimate is off by about as much at one width as at another. The height at the current
    /// width therefore scales it, so that the text moves little when its exact height arrives. A
    /// block that ``keepsUnitsAtNewWidth(_:)`` keeps its height with its units.
    private func estimateHeight(of entry: Entry, atNewWidth newWidth: CGFloat) -> CGFloat {
        let units = 0..<entry.plan.count
        let estimate = estimateHeight(of: entry, units: units, width: entry.earlierWidth)
        guard estimate > 0, !keepsUnitsAtNewWidth(entry) else {
            return entry.unitsHeight
        }
        let newEstimate = estimateHeight(of: entry, units: units, width: newWidth)
        return entry.unitsHeight * newEstimate / estimate
    }

    /// Returns the height that a block gains at a new width, with the estimate for its units there.
    private func growth(of entry: Entry, atNewWidth newWidth: CGFloat) -> CGFloat {
        entry.isCustom || entry.isMarker
            ? 0 : estimateHeight(of: entry, atNewWidth: newWidth) - entry.unitsHeight
    }

    /// Returns the blocks in the visible area at a new width while the others keep their heights, or
    /// `nil` if no block does.
    ///
    /// They include the blocks that come into the area because the text around them gets shorter.
    /// The row of the document then takes almost its whole new height in one step. UIKit animates a
    /// second step on another curve than the content of the row, so a large one would draw the text
    /// over the row above (iOS 27.2 simulator, 2026-12-26). A document that begins in the visible
    /// area can move up to its top, because the rows above it get shorter too.
    private func blocksOnScreen(atNewWidth newWidth: CGFloat) -> Range<Int>? {
        guard let earlierVisibleHeight else {
            return nil
        }
        var first = entries.partitioningIndex { contentBottom(of: $0) >= anchor }
        var end = first
        var shrinkage: CGFloat = 0
        let bottom = max(0, anchor) + max(visibleHeight, earlierVisibleHeight)
        while end < entries.count, entries[end].top - shrinkage <= bottom {
            shrinkage += max(0, -growth(of: entries[end], atNewWidth: newWidth))
            end += 1
        }
        guard let scrollEndArea, anchor > scrollEndArea.lowerBound - 1 else {
            return first..<end
        }
        while first > 0, contentBottom(of: entries[first - 1]) + shrinkage >= anchor {
            first -= 1
            shrinkage += max(0, -growth(of: entries[first], atNewWidth: newWidth))
        }
        return first..<end
    }

    /// Makes the blocks outside the visible area keep their heights at a new width until
    /// ``updateHeightsOffScreen()``.
    ///
    /// The blocks in the visible area, and those that come into it, still take their new heights at
    /// once. The others wait for layout until then. Text that the visible area gets meanwhile and new
    /// blocks do not wait.
    package func keepHeightsOffScreen() {
        earlierVisibleHeight = earlierVisibleHeight ?? visibleHeight
    }

    /// Gives the blocks that kept the height of an earlier width an estimate for the current one,
    /// and lays them out in layout jobs.
    package func updateHeightsOffScreen() {
        guard keepsHeightsOffScreen else {
            return
        }
        earlierVisibleHeight = nil
        let anchorLocation = locateAnchor()
        var firstChange = entries.count
        for index in entries.indices where entries[index].earlierWidth != nil {
            if entries[index].units.isEmpty {
                entries[index].estimate = estimateHeight(of: entries[index], atNewWidth: width)
                firstChange = min(firstChange, index)
            } else {
                entries[index].earlierWidth = nil
            }
        }
        if firstChange < entries.count {
            restack(from: firstChange)
            report(anchorLocation)
        }
        startJob()
    }

    /// Returns whether a drawn block keeps its units at a new width until a job has laid it out.
    ///
    /// A block with a unit too long for the main actor does, because nothing would show in its
    /// place until the job ends. So does a selected block, because a copy reads its units.
    private func keepsUnitsAtNewWidth(_ entry: Entry) -> Bool {
        isSelected(entry)
            || entry.units.contains { $0.shown.sourceLength > Self.largestSynchronousUnit }
    }

    /// Returns whether a block holds a part of the selection.
    private func isSelected(_ entry: Entry) -> Bool {
        guard let selectedUnits, let index = positions[entry.key],
            let first = entryIndex(of: selectedUnits.first),
            let last = entryIndex(of: selectedUnits.last)
        else {
            return false
        }
        return first <= index && index <= last
    }

    /// Records that a view drew the document.
    ///
    /// From then on, a new width keeps the layouts on screen until the new ones are ready.
    package func didDraw() {
        hasBeenDrawn = true
    }

    /// Lays out the whole document again with new fonts, colors or spacing.
    ///
    /// A built-in block with laid-out text keeps that layout and its style until a layout job lays
    /// it out again. Until then, the block keeps the places of its text, and a view that shows more
    /// of the block lays out the new part in that style. A block without laid-out text takes the
    /// new padding and spacing at once, so the document places the blocks again from the first such
    /// block and reports how far the text at the anchor moved. The blocks above it keep their
    /// places, so a document whose blocks all show laid-out text places none of them again. The
    /// views that renderers of the app draw for code blocks do not wait for the layout job. They
    /// need a new measurement, and the lines of a streaming block are built again in the new code
    /// style.
    package func setStyle(_ style: LayoutStyle) {
        let anchorLocation = locateAnchor()
        self.style = style
        styleReference = StyleReference(style)
        for index in entries.indices where entries[index].custom != nil {
            entries[index].custom?.heights = [:]
            entries[index].custom?.heightsAhead = [:]
            forgetEmptyMeasurement(at: index)
            markLinesStale(at: index, from: 0)
        }
        if let first = entries.firstIndex(where: { !$0.keepsItsStyle }) {
            restack(from: first)
        } else if entries.isEmpty {
            restack(from: 0)
        }
        report(anchorLocation)
        invalidateLayout()
    }

    /// Finds the laid-out units that overlap an area of the document.
    ///
    /// - Parameter rect: The area to look in, in points from the top of the document.
    /// - Returns: The units from top to bottom. Blocks that wait for their first layout have none.
    package func units(in rect: CGRect) -> [PlacedUnit] {
        var placed: [PlacedUnit] = []
        var index = entries.partitioningIndex { contentBottom(of: $0) > rect.minY }
        while index < entries.count, entries[index].top < rect.maxY {
            let entry = entries[index]
            var unit = entry.units.partitioningIndex {
                entry.top + $0.offset + $0.layout.height > rect.minY
            }
            while unit < entry.units.count, entry.top + entry.units[unit].offset < rect.maxY {
                placed.append(place(unit, of: entry))
                unit += 1
            }
            index += 1
        }
        return placed
    }

    /// Finds the units whose drawing overlaps an area of the document.
    ///
    /// These are the units that ``units(in:)`` finds and those whose ink reaches into the area
    /// from above or below it, as marks stacked on a letter can.
    ///
    /// - Parameter rect: The area to look in, in points from the top of the document.
    /// - Returns: The units from top to bottom.
    package func units(drawingIn rect: CGRect) -> [PlacedUnit] {
        guard inkReach.above > 0 || inkReach.below > 0 else {
            return units(in: rect)
        }
        let searched = CGRect(
            x: rect.minX,
            y: rect.minY - inkReach.below,
            width: rect.width,
            height: rect.height + inkReach.below + inkReach.above
        )
        return units(in: searched).filter { unit in
            let extent = unit.verticalExtent
            return extent.upperBound > rect.minY && extent.lowerBound < rect.maxY
        }
    }

    /// Returns the images whose boxes overlap an area of the document, from top to bottom.
    ///
    /// An image that shows its alternative text has no box.
    package func images(in rect: CGRect) -> [PlacedImage] {
        units(in: rect).flatMap { unit in
            unit.layout.images.lazy.map { PlacedImage($0, unitTop: unit.top) }.filter {
                $0.frame.maxY > rect.minY && $0.frame.minY < rect.maxY
            }
        }
    }

    /// Finds the block backgrounds that overlap an area of the document.
    ///
    /// A background fills the block's text and its padding across the whole width. A block that
    /// waits for its first layout fills its estimated height. Code blocks, tables and wide display
    /// formulas at the root draw their own card, so ``cards(in:limit:)`` finds them instead. Beside
    /// a card inside a quote, the rule of the quote is a background, because the units of the card
    /// do not draw it.
    ///
    /// - Parameter rect: The area to look in, in points from the top of the document.
    /// - Returns: The backgrounds from top to bottom.
    package func backgrounds(in rect: CGRect) -> [PlacedBackground] {
        var placed: [PlacedBackground] = []
        var index = max(0, entries.partitioningIndex { bottom(of: $0) > rect.minY } - 1)
        while index < entries.count {
            let entry = entries[index]
            let padding = padding(of: entry)
            let top = entry.top - padding.top
            let rules = quoteRules(besideCardAt: index)
            placed += rules.filter { $0.frame.minY < rect.maxY && $0.frame.maxY > rect.minY }
            guard bottom(of: entry) > rect.minY else {
                index += 1
                continue
            }
            guard top < rect.maxY else {
                break
            }
            if entry.height > 0, !entry.key.isPlainText, entry.plan.rootKind != .code,
                entry.cardKind == nil,
                let background = styleReference(of: entry).style.blockBackground.value(
                    of: entry.plan
                )
            {
                let frame = CGRect(
                    x: 0,
                    y: top,
                    width: width,
                    height: padding.top + entry.height + padding.bottom
                )
                placed.append(
                    PlacedBackground(
                        id: PlacedBackground.ID(block: entry.key.id),
                        frame: frame,
                        background: background.limitingCornerRadius(to: frame.size)
                    )
                )
            }
            index += 1
        }
        return placed
    }

    /// Returns the rules of the quotes that hold a card, beside the card.
    ///
    /// The text above and below the card draws the rules beside itself. A rule beside the card
    /// therefore starts at the bottom of the block above when that belongs to the quote too, and
    /// goes on to the text below. A card below draws the space between the two. Without such a
    /// block above, the rule starts at the markers beside the card if they are inside the quote and
    /// start higher than the card.
    private func quoteRules(besideCardAt index: Int) -> [PlacedBackground] {
        let entry = entries[index]
        guard entry.height > 0, entry.plan.content == .card else {
            return []
        }
        let insets = shownCardInsets(of: entry)
        let style = styleReference(of: entry).style
        guard style.quoteRuleWidth > 0 else {
            return []
        }
        let width = entry.units.isEmpty ? width : entry.unitsWidth ?? width
        let above = indexAbove(index).map { entries[$0] }
        let below = entries[(index + 1)...].first { !$0.isMarker }
        return insets.quoteRules.map { quote, distance in
            var top = entry.top - padding(of: entry).top
            if let above, PartID.areInSameBlock(above.key.id, entry.key.id),
                quote < above.plan.recordEnd
            {
                top = bottom(of: above)
            } else if index > 0, entries[index - 1].isMarker, entry.plan.holdsItem(inQuote: quote) {
                top = min(top, entries[index - 1].top)
            }
            var bottom = bottom(of: entry)
            if let below, PartID.areInSameBlock(below.key.id, entry.key.id),
                below.plan.content == .text,
                below.plan[0].containers.contains(where: { $0.record == quote })
            {
                bottom = max(bottom, below.top)
            }
            return PlacedBackground(
                id: PlacedBackground.ID(block: entry.key.id, quote: quote),
                frame: CGRect(
                    x: insets.isRightToLeft
                        ? width - distance - style.quoteRuleWidth : distance,
                    y: top,
                    width: style.quoteRuleWidth,
                    height: bottom - top
                ),
                background: BlockBackground(color: style.quoteRuleColor, cornerRadius: 0)
            )
        }
    }

    /// Finds the cards that overlap an area of the document.
    ///
    /// A code block that waits for its first layout fills its estimated height, and a table or a
    /// formula has no card until then. A block whose view a renderer of the app shows in place of
    /// the built-in block has none.
    ///
    /// - Parameters:
    ///   - rect: The area to look in, in points from the top of the document.
    ///   - limit: The largest number of cards to return.
    /// - Returns: The cards from top to bottom, the topmost `limit` of them.
    package func cards(in rect: CGRect, limit: Int = .max) -> [PlacedCard] {
        var placed: [PlacedCard] = []
        var index = entries.partitioningIndex { bottom(of: $0) > rect.minY }
        while index < entries.count, placed.count < limit {
            let entry = entries[index]
            let padding = padding(of: entry)
            let top = entry.top - padding.top
            guard top < rect.maxY else {
                break
            }
            if entry.height > 0, let kind = entry.cardKind {
                let columns = cardExtent(of: entry)
                placed.append(
                    PlacedCard(
                        id: CardID(block: entry.key.id),
                        kind: kind,
                        frame: CGRect(
                            x: columns.lowerBound,
                            y: top,
                            width: columns.upperBound - columns.lowerBound,
                            height: padding.top + entry.height + padding.bottom
                        ),
                        content: content(of: entry),
                        language: entry.plan.codeLanguage,
                        hasCode: kind == .code && entry.firstUnitIndex == 0
                            && (entry.units.first?.shown.records.count ?? 0) > 1,
                        style: styleReference(of: entry).style
                    )
                )
            } else {
                placed += formulaCards(of: entry, in: rect).prefix(limit - placed.count)
            }
            index += 1
        }
        return placed
    }

    /// Finds the cards of the wide parts of formulas in a block that overlap an area of the
    /// document.
    private func formulaCards(of entry: Entry, in rect: CGRect) -> [PlacedCard] {
        let first = entry.units.partitioningIndex {
            entry.top + $0.offset + $0.layout.height > rect.minY
        }
        var placed: [PlacedCard] = []
        for unit in entry.units[first...] {
            let top = entry.top + unit.offset
            guard top < rect.maxY else {
                break
            }
            for card in unit.layout.formulaCards
            where top + card.frame.maxY > rect.minY && top + card.frame.minY < rect.maxY {
                placed.append(
                    PlacedCard(
                        id: CardID(block: entry.key.id, formulaPiece: card.id),
                        kind: .formulaPiece,
                        frame: card.frame.offsetBy(dx: 0, dy: top),
                        content: card.content,
                        language: nil,
                        hasCode: false,
                        style: styleReference(of: entry).style
                    )
                )
            }
        }
        return placed
    }

    /// Returns where the content of a block with a card lies before the reader scrolls it, in
    /// points from the left edge of the document.
    private func content(of entry: Entry) -> Range<CGFloat> {
        let columns = cardColumns(of: entry)
        let left = entry.wideFormula?.drawingBounds.minX ?? columns.lowerBound
        return entry.columns?.extent ?? left..<max(columns.upperBound, entry.contentWidth)
    }

    /// Returns the part of the document's width that the card of a block can take, in points from
    /// the left edge of the document.
    ///
    /// It is the whole width at the root of the document. Inside lists and quotes, it goes from
    /// where their text starts to the opposite edge of the document.
    private func cardColumns(of entry: Entry) -> Range<CGFloat> {
        let insets = shownCardInsets(of: entry)
        let width = cardWidth(of: entry)
        let left = min(insets.left, width)
        return left..<max(left, width - insets.right)
    }

    /// Returns the width in points of the part that ``cardColumns(of:)`` returns.
    private func cardColumnWidth(of entry: Entry) -> CGFloat {
        let columns = cardColumns(of: entry)
        return columns.upperBound - columns.lowerBound
    }

    /// Returns where the card lies that a block's units were laid out for, or where the card of a
    /// block without units will lie.
    private func shownCardInsets(of entry: Entry) -> CardInsets {
        entry.units.isEmpty
            ? cardInsets(of: entry.plan, in: styleReference) : entry.unitsCardInsets
    }

    /// Returns where the card of a code block or a table lies in a style, which is across the whole
    /// width for a block at the root of the document.
    private func cardInsets(
        of plan: LayoutUnits,
        in reference: StyleReference
    ) -> CardInsets {
        plan.cardContainers.isEmpty
            ? CardInsets() : CardInsets(ofCardIn: plan[0], style: reference.core, width: width)
    }

    /// Returns the width that the card of a block fits.
    ///
    /// After the document gets another width, the card of a table or a formula keeps the width that
    /// its units fit until a job lays them out again. A card of the new width around the earlier
    /// units could lose how far the reader scrolled it, or leave some of a table out.
    private func cardWidth(of entry: Entry) -> CGFloat {
        entry.columns == nil && entry.wideFormula == nil ? width : entry.unitsWidth ?? width
    }

    /// Returns where the card of a block lies, in points from the left edge of the document.
    private func cardExtent(of entry: Entry) -> Range<CGFloat> {
        let content = content(of: entry)
        let showsInkBesideDocument =
            entry.wideFormula != nil
            && styleReference(of: entry).style.mathBlockBackground == nil
        let columns = cardColumns(of: entry)
        let left = showsInkBesideDocument ? content.lowerBound : columns.lowerBound
        return content.clamped(to: left..<columns.upperBound)
    }

    /// Checks whether a horizontal place beside some markers belongs to the card there and not to
    /// the markers.
    ///
    /// - Parameters:
    ///   - marker: The unit of the markers.
    ///   - x: The distance in points from the left edge of the document.
    /// - Returns: Whether the card spans `x`.
    func isOnCard(beside marker: PlacedUnit, at x: CGFloat) -> Bool {
        guard marker.isMarker, let index = entryIndex(of: marker.id),
            let card = entries[safe: index + 1]
        else {
            return false
        }
        return cardColumns(of: card).contains(x)
    }

    /// Finds the code blocks that a renderer of the app draws and that overlap an area of the
    /// document.
    ///
    /// A closed block is one of them once the renderer has made its view, also while the document
    /// still shows the built-in block until the view has a height.
    ///
    /// - Parameter rect: The area to look in, in points from the top of the document.
    /// - Returns: The blocks from top to bottom.
    package func customBlocks(in rect: CGRect) -> [PlacedCustomBlock] {
        var placed: [PlacedCustomBlock] = []
        var index = entries.partitioningIndex { bottom(of: $0) > rect.minY }
        while index < entries.count {
            let entry = entries[index]
            guard entry.top - padding(of: entry).top < rect.maxY else {
                break
            }
            if let block = customBlock(of: entry) {
                placed.append(block)
            }
            index += 1
        }
        return placed
    }

    /// Returns the block of an entry with its frame, or `nil` if no renderer of the app draws it.
    private func customBlock(of entry: Entry) -> PlacedCustomBlock? {
        guard let custom = entry.custom, let content = custom.hostedContent else {
            return nil
        }
        let padding = padding(of: entry)
        let columns = cardColumns(of: entry)
        return PlacedCustomBlock(
            id: entry.key.id,
            serial: custom.serial,
            frame: CGRect(
                x: columns.lowerBound,
                y: entry.top - padding.top,
                width: columns.upperBound - columns.lowerBound,
                height: padding.top + entry.height + padding.bottom
            ),
            content: content,
            needsHeight: custom.heights[columns.upperBound - columns.lowerBound] == nil,
            isShown: entry.isCustom,
            isLive: custom.isLive,
            revision: entry.liveRevision,
            heightAhead: custom.heightsAhead[columns.upperBound - columns.lowerBound]
        )
    }

    /// Records the height that a renderer's view asks for at the width of its block, and shows the
    /// view in place of the built-in block from then on.
    ///
    /// The block keeps the height at this width until its code changes, the style changes or
    /// another renderer takes it.
    ///
    /// - Parameters:
    ///   - height: The height in points.
    ///   - id: The id of the block.
    package func setHeight(_ height: CGFloat, ofCustomBlock id: UInt64) {
        setHeights([id: height])
    }

    /// Records the height that a renderer's view asks for at the width of its block, without
    /// showing the view or moving any block.
    ///
    /// A later ``setHeights(_:)`` call applies the height. Until then, ``customBlocks(in:)`` passes
    /// it on as ``PlacedCustomBlock/heightAhead``, so the view is not measured again at this width.
    ///
    /// - Parameters:
    ///   - height: The height in points.
    ///   - id: The id of the block.
    package func setHeightAhead(_ height: CGFloat, ofCustomBlock id: UInt64) {
        guard let index = positions[Key(id: id)], entries[index].custom != nil else {
            return
        }
        let width = cardColumnWidth(of: entries[index])
        entries[index].custom?.heightsAhead[width] = height.isFinite ? max(0, height) : 0
    }

    /// Records the heights that renderers' views ask for at the width of their blocks, and shows
    /// each view in place of its built-in block from then on.
    ///
    /// The blocks below the views move once for all of them. The time this takes therefore grows
    /// with the number of blocks in the document plus the number of heights, not with their
    /// product.
    ///
    /// - Parameter heights: The heights in points, by the ids of their blocks.
    package func setHeights(_ heights: [UInt64: CGFloat]) {
        var anchorLocation: AnchorLocation?
        var firstChange: Int?
        for (id, height) in heights {
            guard let index = positions[Key(id: id)], entries[index].custom != nil else {
                continue
            }
            let height = height.isFinite ? max(0, height) : 0
            let width = cardColumnWidth(of: entries[index])
            entries[index].custom?.heights[width] = height
            let wasCustom = entries[index].isCustom
            guard !wasCustom || entries[index].custom?.height != height else {
                continue
            }
            if firstChange == nil {
                anchorLocation = locateAnchor()
            }
            entries[index].custom?.height = height
            if !wasCustom {
                dropUnits(at: index)
            }
            firstChange = min(firstChange ?? index, index)
        }
        guard let firstChange else {
            return
        }
        restack(from: firstChange)
        report(anchorLocation)
    }

    /// Returns the code of a code block after a place in it, as a renderer's view receives it.
    ///
    /// The time this takes grows with the code it returns, not with the block.
    ///
    /// - Parameters:
    ///   - id: The id of the block.
    ///   - place: The end of the code that the view already has, or ``CodePlace/start``.
    /// - Returns: The code after the place with its line endings as the source writes them, and the
    ///   place where it ends. Returns `nil` if the document has no code block with the id, or if
    ///   the code before the place changed.
    package func code(ofBlock id: UInt64, after place: CodePlace) -> (text: String, end: CodePlace)?
    {
        guard let index = positions[Key(id: id)], entries[index].plan.rootKind == .code else {
            return nil
        }
        return entries[index].plan.code(after: place)
    }

    /// Returns the code of a code block as a reader copies it, with its lines joined by line
    /// feeds.
    ///
    /// The time this takes grows with the length of the block.
    ///
    /// - Parameter id: The id of the block.
    /// - Returns: Every line of the block that has arrived, or `nil` if the document has no code
    ///   block with the id.
    package func code(ofBlock id: UInt64) -> String? {
        guard let index = positions[Key(id: id)], entries[index].plan.rootKind == .code else {
            return nil
        }
        let plan = entries[index].plan
        return plan.codeLines(0..<plan.codeLineCounts.all).joined(separator: "\n")
    }

    /// Returns every laid-out unit from top to bottom.
    package func allUnits() -> [PlacedUnit] {
        entries.flatMap { entry in entry.units.indices.map { place($0, of: entry) } }
    }

    /// The first laid-out unit of the document.
    package var firstUnit: PlacedUnit? {
        entries.firstIndex { !$0.units.isEmpty }.map { place(0, of: entries[$0]) }
    }

    /// The last laid-out unit of the document.
    package var lastUnit: PlacedUnit? {
        entries.lastIndex { !$0.units.isEmpty }.map {
            place(entries[$0].units.count - 1, of: entries[$0])
        }
    }

    /// Returns a laid-out unit by its id.
    ///
    /// - Parameter id: The unit's id.
    /// - Returns: The unit's latest layout, or `nil` if the document removed or replaced its block
    ///   or the unit is not laid out.
    package func unit(_ id: LayoutFragmentID) -> PlacedUnit? {
        guard let index = entryIndex(of: id) else {
            return nil
        }
        let entry = entries[index]
        let unit = id.index - entry.firstUnitIndex
        return entry.units.indices.contains(unit) ? place(unit, of: entry) : nil
    }

    /// Returns the records and the source that the layout of a unit shows, with their style.
    ///
    /// The latest records of the document can be ahead of them while a layout job runs.
    ///
    /// - Parameter id: The unit's id.
    /// - Returns: `nil` if the document removed or replaced the unit's block or the unit is not
    ///   laid out.
    func shownUnit(_ id: LayoutFragmentID) -> (unit: LayoutUnit, style: CoreLayoutStyle)? {
        guard let index = entryIndex(of: id) else {
            return nil
        }
        let entry = entries[index]
        let unit = id.index - entry.firstUnitIndex
        guard entry.units.indices.contains(unit) else {
            return nil
        }
        return (entry.units[unit].shown, (entry.unitsStyle ?? styleReference).core)
    }

    /// Returns the first unit of the part of a block that holds a unit, whether it is laid out or
    /// not.
    ///
    /// Only this unit holds the header row of a table and the language of a code block.
    ///
    /// - Parameter id: The unit's id.
    /// - Returns: `nil` if the document removed or replaced the unit's block.
    func firstUnit(besides id: LayoutFragmentID) -> LayoutUnit? {
        guard let index = entryIndex(of: id) else {
            return nil
        }
        let entry = entries[index]
        return entry.firstUnitIndex == 0 ? entry.units.first?.shown : entry.plan[0]
    }

    /// Returns the text that the reader sees as one with a paragraph, which is the paragraph itself or
    /// the whole block of code, math or HTML that holds it.
    ///
    /// A long block of these kinds is laid out in several units.
    ///
    /// - Parameters:
    ///   - paragraph: The UTF-16 offsets of the paragraph in the text of the unit.
    ///   - id: The unit.
    /// - Returns: The text, or `nil` when the block is gone and while a block of code, math or HTML is
    ///   not laid out from its start to its end.
    func wholeText(around paragraph: Range<Int>, in id: LayoutFragmentID) -> DocumentTextRange? {
        guard let index = entryIndex(of: id) else {
            return nil
        }
        let entry = entries[index]
        guard [.code, .math, .html].contains(entry.plan.rootKind) else {
            return (
                DocumentTextPosition(unit: id, offset: paragraph.lowerBound),
                DocumentTextPosition(unit: id, offset: paragraph.upperBound)
            )
        }
        guard !entry.units.isEmpty, entry.firstUnitIndex == 0,
            entry.units.count >= entry.plan.count
        else {
            return nil
        }
        let first = place(0, of: entry)
        let last = place(entry.units.count - 1, of: entry)
        return (
            DocumentTextPosition(unit: first.id, offset: 0),
            DocumentTextPosition(unit: last.id, offset: last.layout.textLength)
        )
    }

    /// The UTF-16 offset in the source where the last block ends.
    var sourceEnd: Int {
        entries.last.map { sourceRange(of: $0).upperBound } ?? 0
    }

    /// Returns where the first block starts in the source whose latest text waits for its layout.
    ///
    /// A code block that a renderer of the app draws can show its latest text before the blocks
    /// above it do.
    ///
    /// - Parameter visible: The heights to look at, in points from the top of the document.
    /// - Returns: A UTF-16 offset in the source, or `nil` when every block shows its latest text.
    func firstWaitingOffset(in visible: Range<CGFloat>) -> Int? {
        var index = entries.partitioningIndex { contentBottom(of: $0) > visible.lowerBound }
        while index < entries.count, entries[index].top < visible.upperBound {
            let entry = entries[index]
            if !entry.isCustom, entry.laidOutRevision != entry.revision || entry.isPartial {
                return sourceRange(of: entry).lowerBound
            }
            index += 1
        }
        return nil
    }

    /// Returns the part of the source that a block covers.
    ///
    /// - Parameter id: The id of a block that a view of the app draws, or that lies on a card or on
    ///   a background.
    /// - Returns: UTF-16 offsets in the source, or `nil` if the document has no such block.
    func sourceRange(ofBlock id: UInt64) -> Range<Int>? {
        positions[Key(id: id)].map { sourceRange(of: entries[$0]) }
    }

    private func sourceRange(of entry: Entry) -> Range<Int> {
        guard let first = entry.plan[0].records.first,
            let last = entry.plan[entry.plan.count - 1].records.first
        else {
            return 0..<0
        }
        return Int(first.start)..<Int(max(first.start, last.end))
    }

    /// Returns the laid-out unit that comes after a unit in the text.
    ///
    /// - Parameter id: The unit's id.
    /// - Returns: The next laid-out unit, which can be in a later block, or `nil` if there is none
    ///   or the document removed or replaced the unit's block.
    package func unit(after id: LayoutFragmentID) -> PlacedUnit? {
        guard let index = entryIndex(of: id) else {
            return nil
        }
        let next = id.index - entries[index].firstUnitIndex + 1
        if next >= 0, next < entries[index].units.count {
            return place(next, of: entries[index])
        }
        return entries[(index + 1)...].first { !$0.units.isEmpty }.map { place(0, of: $0) }
    }

    /// Returns the laid-out unit that comes before a unit in the text.
    ///
    /// - Parameter id: The unit's id.
    /// - Returns: The previous laid-out unit, which can be in an earlier block, or `nil` if there
    ///   is none or the document removed or replaced the unit's block.
    package func unit(before id: LayoutFragmentID) -> PlacedUnit? {
        guard let index = entryIndex(of: id) else {
            return nil
        }
        let previous = id.index - entries[index].firstUnitIndex - 1
        if previous >= 0, previous < entries[index].units.count {
            return place(previous, of: entries[index])
        }
        return entries[..<index].last { !$0.units.isEmpty }.map {
            place($0.units.count - 1, of: $0)
        }
    }

    /// Returns the order of two units in the text.
    ///
    /// - Returns: The order, or `nil` if the document removed or replaced the block of either unit.
    package func compare(_ first: LayoutFragmentID, _ second: LayoutFragmentID) -> ComparisonResult?
    {
        guard let firstIndex = entryIndex(of: first), let secondIndex = entryIndex(of: second)
        else {
            return nil
        }
        let order = (firstIndex, first.index)
        let otherOrder = (secondIndex, second.index)
        if order < otherOrder {
            return .orderedAscending
        }
        return order > otherOrder ? .orderedDescending : .orderedSame
    }

    private func entryIndex(of id: LayoutFragmentID) -> Int? {
        guard let index = positions[Key(id: id.block)],
            entries[index].version == id.version
        else {
            return nil
        }
        return index
    }

    /// Finds the link at a point.
    ///
    /// The point belongs to the shown unit whose box or ink reaches it. Of two units that both
    /// reach it, as they can where the ink of one unit reaches into the box of the other, it
    /// belongs to the one that ``PlacedUnit/upperUnitHolds(_:upper:lower:)`` gives it to, and
    /// only that unit's links count. Where the ink of the two units overlaps, as
    /// ``PlacedUnit/inksOverlap(upper:lower:)`` finds it, the links of both count, the upper
    /// unit's first. A link that a card hides outside its border does not count.
    ///
    /// - Parameters:
    ///   - point: The point in points from the top-left corner of the document.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id. A missing card has an offset of 0.
    /// - Returns: The link whose text covers the point and the link's unit, or `nil` when no link
    ///   does.
    package func link(
        at point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> PlacedLink? {
        var owners: [PlacedUnit] = []
        for unit in units(drawingIn: CGRect(x: point.x, y: point.y, width: 0, height: 0)) {
            if let upper = owners.last {
                if PlacedUnit.inksOverlap(upper: upper, lower: unit) {
                    owners.append(unit)
                    continue
                }
                if PlacedUnit.upperUnitHolds(point.y, upper: upper, lower: unit) {
                    continue
                }
            }
            owners = [unit]
        }
        for owner in owners {
            let y = point.y - owner.top
            let card = card(of: owner, formulaCard: owner.layout.formulaCard(at: y))
            if let card, !card.columns.contains(point.x) {
                continue
            }
            let local = CGPoint(x: point.x + offset(of: card?.id, in: offsets), y: y)
            if let link = owner.layout.links.first(where: { link in
                link.frames.contains { $0.contains(local) }
            }) {
                return PlacedLink(link: link, unit: owner)
            }
        }
        return nil
    }

    /// Finds the task box that a touch at a point means.
    ///
    /// It is the closest of the boxes whose ``TaskBox/touchArea`` holds the point. A point on text,
    /// a card or the view of a renderer belongs to no box, because the reader sees something else
    /// there.
    ///
    /// - Parameter point: The point in points from the top-left corner of the document. It can lie
    ///   left or right of the document, as far as ``PlacedTaskBox/reachPastEdge``.
    /// - Returns: The box, or `nil` when the touch means none.
    package func taskBox(at point: CGPoint) -> PlacedTaskBox? {
        let reach = TaskBox.shortestTouchSide / 2
        let nearby = units(
            in: CGRect(x: point.x, y: point.y - reach, width: 0, height: 2 * reach)
        )
        let closest = nearby.flatMap { unit in
            unit.layout.taskBoxes.map {
                PlacedTaskBox(box: $0, unitTop: unit.top, documentWidth: width)
            }
        }
        .filter { $0.touchArea.contains(point) }
        .min { $0.distance(to: point) < $1.distance(to: point) }
        guard let closest else {
            return nil
        }
        let place = CGRect(origin: point, size: .zero)
        let isCovered =
            nearby.contains {
                $0.card == nil && $0.layout.hasText(at: CGPoint(x: point.x, y: point.y - $0.top))
            }
            || link(at: point) != nil
            || cards(in: place).contains { $0.frame.contains(point) }
            || customBlocks(in: place).contains { $0.frame.contains(point) }
        return isCovered ? nil : closest
    }

    /// Returns whether the source has a task whose marker starts at an offset.
    ///
    /// - Parameter markerStart: The offset in UTF-16 code units.
    /// - Returns: `true` if the parser found the task in the latest text, even if the task is not
    ///   laid out yet.
    func hasTask(markedAt markerStart: Int) -> Bool {
        entries.contains { entry in
            sourceRange(of: entry).contains(markerStart)
                && entry.plan.units(from: 0).contains { unit in
                    unit.records.contains { $0.taskMarkerStart == markerStart }
                }
        }
    }

    /// Returns a unit and where it sits.
    ///
    /// - Parameters:
    ///   - index: The unit's index in the entry's ``Entry/units``.
    ///   - entry: The entry that holds the unit.
    /// - Returns: The unit with its id and its distance from the top of the document.
    private func place(_ index: Int, of entry: Entry) -> PlacedUnit {
        let unit = entry.units[index]
        return PlacedUnit(
            serial: unit.serial,
            id: LayoutFragmentID(
                block: entry.key.id,
                version: entry.version,
                index: entry.firstUnitIndex + index
            ),
            layout: unit.layout,
            lineRuns: unit.lineRuns,
            top: entry.top + unit.offset,
            headingLevel: entry.plan.headingLevel,
            isMarker: entry.isMarker,
            card: entry.card
        )
    }

    /// Removes parts and returns the first index that moved.
    private func removeParts(_ ids: [UInt64]) -> Int {
        let indexes = ids.compactMap { positions[Key(id: $0)] }.sorted(by: >)
        for index in indexes {
            let key = entries[index].key
            positions[key] = nil
            pending[key] = nil
            entries.remove(at: index)
            blockCount -= key.isPlainText ? 0 : 1
        }
        guard let first = indexes.last else {
            return entries.count
        }
        reindex(from: first)
        return first
    }

    /// Inserts the new parts of a change and returns the first index that moved.
    ///
    /// A new part can go on with the text of a changed part above it in the same block, when a card
    /// split that part.
    private func insertParts(of change: DocumentContentChange) -> Int {
        var firstMoved = entries.count
        var above: (id: UInt64, index: Int)?
        for part in change.parts {
            if let last = above, last.index + 1 == part.index,
                PartID.areInSameBlock(last.id, part.id)
            {
                above?.index = part.index
            } else {
                above = nil
            }
            switch part.change {
            case .new:
                let key = Key(id: part.id)
                var entry = makeEntry(key: key, plan: LayoutUnits(part.units))
                entry.partAbove = above.map { Key(id: $0.id) }
                entries.insert(entry, at: part.index)
                blockCount += key.isPlainText ? 0 : 1
                pending[key] = 0
                firstMoved = min(firstMoved, part.index)
            case .replaced:
                above = nil
            case .units:
                above = (part.id, part.index)
            }
        }
        reindex(from: firstMoved)
        return firstMoved
    }

    /// Replaces the changed units of the parts that the document already had, and returns the first
    /// index whose place can have changed.
    ///
    /// A piece that turns from text into the markers beside a card, or into a card, loses its
    /// layout. Its earlier text would otherwise still show beside the new card for a frame.
    ///
    /// A renderer's view keeps the start of its code, because a stream changes code only at its
    /// end. After an edit of the code, the block gets a new view. A block inside a list item whose
    /// box was checked has the same code as before, so it keeps its view.
    private func updateParts(of change: DocumentContentChange, isEdit: Bool) -> Int {
        var firstMoved = entries.count
        var shorterParts: Set<Int> = []
        for part in change.parts {
            let framedInk = framesInk(entries[part.index])
            let customCode =
                isEdit && entries[part.index].custom != nil
                ? CodeExcerpt(of: entries[part.index].plan) : nil
            switch part.change {
            case .new:
                if let above = entries[part.index].partAbove, let index = positions[above] {
                    shorterParts.insert(index)
                }
                continue
            case .replaced:
                dropUnits(at: part.index)
                firstMoved = min(firstMoved, part.index)
                shorterParts.insert(part.index)
                update(part, fromUnit: 0, record: 0)
            case let .units(from: unit, record: record):
                update(part, fromUnit: unit, record: record)
            }
            if let customCode, !customCode.isAll(of: entries[part.index].plan) {
                entries[part.index].isClosed = false
                if dropCustomBlock(at: part.index) {
                    firstMoved = min(firstMoved, part.index)
                }
            }
            if framesInk(entries[part.index]) != framedInk {
                firstMoved = min(firstMoved, part.index)
            }
        }
        for index in shorterParts where entries[index].laidOutRevision == nil {
            entries[index].firstShownRevision = entries[index].revision
        }
        return firstMoved
    }

    private func update(_ part: DocumentContentChange.Part, fromUnit unit: Int, record: Int) {
        let index = part.index
        let highlighted = entries[index].highlightedCode(from: record)
        let shownCode =
            record <= entries[index].plan.rootRecord ? shownCode(of: entries[index]) : nil
        entries[index].replacePlan(from: unit, with: part.units, keepingLast: part.sameUnitCount)
        entries[index].revision += 1
        entries[index].changedUnits =
            part.sameUnitCount == 0
            ? nil
            : Entry.ChangedUnits(
                revision: entries[index].revision,
                range: unit..<(unit + part.units.count)
            )
        let key = entries[index].key
        if !entries[index].isCustom {
            pending[key] = min(pending[key] ?? unit, unit)
        }
        if entries[index].dropCodeColors(unlessMatching: highlighted) {
            colorsDidChange(at: index, fromLine: 0)
        }
        if entries[index].custom != nil, shownCode?.matches(entries[index].plan) != true {
            customBlockDidChange(at: index, fromRecord: record)
        }
    }

    /// Returns the code that a renderer's view shows for a closed block, or `nil` for another
    /// block.
    private func shownCode(of entry: Entry) -> CodeExcerpt? {
        entry.custom.flatMap { custom in
            custom.isLive ? nil : CodeExcerpt(of: entry.plan)
        }
    }

    /// Forgets every block and its layout, so that the next blocks have estimated heights and lay
    /// out their first screen again, as the blocks of a new document do.
    ///
    /// A view that already drew the document keeps it marked as drawn, so a measurement at another
    /// width still leaves the layout alone.
    private func forgetBlocks() {
        resets += 1
        lastResetRemovedTextAtAnchor = !entries.isEmpty && anchor >= 0 && anchor < height
        pixelOrigin = 0
        let dropped = entries
        entries = []
        Self.release(consume dropped)
        inkReach = InkReach()
        formulasShownAsSource = []
        positions = [:]
        pending = [:]
        changedLiveBlocks = []
        blockCount = 0
        hasLaidOut = false
        hasLaidOutFirstScreen = false
        leftBlocksForFirstScreen = false
        arrivedWithEstimates = false
    }

    /// Makes the entry of a new block, which has an estimated height until a view first shows the
    /// document, and no height after that until it is laid out.
    private func makeEntry(key: Key, plan: LayoutUnits) -> Entry {
        defer { nextVersion += 1 }
        var entry = Entry(key: key, version: nextVersion, plan: plan)
        if !hasLaidOut {
            entry.estimate = estimateHeight(of: entry, units: 0..<entry.plan.count)
        }
        return entry
    }

    private func reindex(from start: Int) {
        for index in start..<entries.count {
            positions[entries[index].key] = index
        }
    }

    private func restack(from first: Int) {
        let start = first > 0 && entries[safe: first - 1]?.isMarker == true ? first - 1 : first
        for index in start..<max(start, entries.count) {
            place(at: index)
        }
        if let last = entries.last {
            height = bottom(of: last)
            if let ink = lowestCoreInk(before: entries.count, reachingBelow: height) {
                height += Self.clearance(overlap: ink + Self.drawingShift - height)
            }
        } else {
            height = awaitedText.map { estimateHeight(of: $0) } ?? 0
        }
    }

    /// Returns the lowest ink of the laid-out units whose ink can leave its line, in the blocks
    /// before an index, if it can reach below a height, or `nil` when no such unit reaches below it.
    ///
    /// The units that it looks at are those whose boxes end within ``inkReach`` of the height. A
    /// block that waits for its layout below such a unit leaves the unit's ink where it lies, so
    /// the ink can reach past that block and past the bottom of the last block.
    ///
    /// The search stops at the nearest block that has height and ink at its top, such as a frame or
    /// a first laid-out unit with ink, because the document placed that block clear of every ink
    /// above it. Placing every block of a document thus looks at each block a bounded number of
    /// times.
    private func lowestCoreInk(before end: Int, reachingBelow height: CGFloat) -> CGFloat? {
        guard inkReach.below > 0 else {
            return nil
        }
        var lowest: CGFloat?
        for entry in entries[..<end].reversed() {
            guard bottom(of: entry) + inkReach.below > height else {
                break
            }
            for unit in entry.units.reversed() {
                let top = entry.top + unit.offset
                guard top + unit.layout.height + inkReach.below > height else {
                    break
                }
                if unit.layout.inkCanLeaveItsLine, let ink = unit.layout.verticalInkExtent {
                    lowest = max(lowest ?? ink.upperBound + top, ink.upperBound + top)
                }
            }
            if entry.height > 0, topInk(of: entry, at: entry.top) != nil {
                break
            }
        }
        return lowest
    }

    /// Sets a block's content width from its units, and widens ``inkReach`` to their ink.
    private func measureUnits(at index: Int) {
        entries[index].measureContentWidth()
        for unit in entries[index].units {
            include(unit.layout)
        }
    }

    /// Updates a block's content width and widens ``inkReach`` after the block took new units, in
    /// place of those with `removedLayouts`.
    private func measureUnits(
        at index: Int,
        adding addedUnits: some Sequence<Unit>,
        removing removedLayouts: [any UnitLayout] = []
    ) {
        entries[index].measureContentWidth(adding: addedUnits, removing: removedLayouts)
        for unit in addedUnits {
            include(unit.layout)
        }
    }

    /// Widens ``inkReach`` to a unit and records its open formulas that show their source.
    private func include(_ layout: any UnitLayout) {
        inkReach.include(layout)
        formulasShownAsSource.formUnion(layout.openFormulasShownAsSource)
    }

    /// Moves a block to follow the block above it in the style of its layout.
    ///
    /// Markers that are higher than the first line of their card start above the card.
    private func place(at index: Int) {
        entries[index].top = placedTop(at: index)
        if entries[index].isMarker, !entries[index].units.isEmpty {
            let offset = markerOffset(at: index)
            entries[index].top += min(0, offset)
            entries[index].units[0].offset = max(0, offset)
        }
        let hasMarker = index > 0 && entries[index - 1].isMarker
        entries[index].markerHeight =
            hasMarker ? entries[index - 1].height + min(0, markerOffset(at: index - 1)) : 0
    }

    /// Returns the index of the block below which a block goes, or `nil` for the first block.
    ///
    /// Markers beside a card take no room of their own, so the card goes below the block above
    /// them.
    private func indexAbove(_ index: Int) -> Int? {
        let above = index > 0 && entries[index - 1].isMarker ? index - 2 : index - 1
        return above >= 0 ? above : nil
    }

    /// Returns how far the markers beside a card lie below the top of the card, so that their
    /// baseline is that of the card's first line.
    ///
    /// That line is the name of the language, or the first line of code when the card has no row
    /// with the language. Beside a table, it is the first line of the header row. Beside a
    /// renderer's view, the markers start at the top of the view.
    private func markerOffset(at index: Int) -> CGFloat {
        guard let marker = entries[index].units.first?.layout.lines.first,
            let card = entries[safe: index + 1], !card.isCustom
        else {
            return 0
        }
        let style = styleReference(of: card).style
        let baseline: CGFloat
        if let header = style.codeHeader, card.plan.rootKind == .code {
            baseline = header.baseline
        } else if let line = card.units.first?.layout.lines.first {
            baseline = padding(of: card).top + line.baseline
        } else {
            return 0
        }
        return (baseline - marker.baseline).rounded()
    }

    /// Returns the top of a block that follows the block above it in the style of its layout.
    ///
    /// The block moves down by whole points where ink would reach into the ink above it, as
    /// ``inkClearance(above:at:)`` describes. Markers beside a card start at the top of the card.
    /// If their baseline puts them above it, the card moves down to leave room for them.
    private func placedTop(at index: Int) -> CGFloat {
        if entries[index].isMarker, index + 1 < entries.count {
            let card = entries[index + 1]
            return placedTop(at: index + 1) - (card.height > 0 ? padding(of: card).top : 0)
        }
        var top = indexAbove(index).map { bottom(of: $0) } ?? 0
        if entries[index].height > 0 {
            if top > 0,
                let above = entries[..<index].last(where: { $0.height > 0 && !$0.isMarker })
            {
                top += spacing(below: above, in: styleReference(of: entries[index]))
            }
            if index > 0, entries[index - 1].isMarker {
                top += max(0, -markerOffset(at: index - 1))
            }
            top += padding(of: entries[index]).top
            top += inkClearance(above: index, at: top)
        }
        return top
    }

    /// Returns the space below a block in a style, which for a block that a renderer's view shows
    /// is the one between any two blocks.
    private func spacing(below entry: Entry, in reference: StyleReference) -> CGFloat {
        entry.isCustom || entry.key.isPlainText
            ? reference.spacingBelow.other : reference.spacingBelow.value(of: entry.plan)
    }

    /// Returns the whole points that a block moves down by so that ink stays clear of the ink above
    /// it, if the block were placed at a height.
    ///
    /// The ink of a block of text is the ink of its first or its last unit, once that unit is laid
    /// out. A card, a renderer's view and a block with a background count as ink across their
    /// frames, and so does a block above whose last unit is not laid out yet. The ink of a unit in
    /// an earlier block counts too where it reaches past the blocks in between, as it can while
    /// they wait for their layout. The top of the document counts as ink above the first block. The
    /// block moves only when the ink of a unit on one side can leave its line, as
    /// ``distance(from:to:)`` keeps the units of a block apart.
    private func inkClearance(above index: Int, at top: CGFloat) -> CGFloat {
        guard let lower = topInk(of: entries[index], at: top) else {
            return 0
        }
        let above = indexAbove(index)
        var upper =
            above.map { above in
                bottomInk(of: entries[above]) ?? InkEdge(y: bottom(of: above), isCore: false)
            } ?? InkEdge(y: 0, isCore: false)
        if let ink = lowestCoreInk(before: above.map { $0 + 1 } ?? 0, reachingBelow: lower.y),
            ink > upper.y
        {
            upper = InkEdge(y: ink, isCore: true)
        }
        guard upper.isCore || lower.isCore else {
            return 0
        }
        return Self.clearance(overlap: upper.y - lower.y)
    }

    /// Returns the highest ink of a block if it were placed at a height, or `nil` when the block
    /// has no laid-out unit.
    ///
    /// The ink is that of the first laid-out unit, also when units before it wait for their layout,
    /// because ink from above can reach past the space that the document keeps for them.
    private func topInk(of entry: Entry, at top: CGFloat) -> InkEdge? {
        if framesInk(entry) {
            return InkEdge(y: top - padding(of: entry).top, isCore: false)
        }
        return entry.units.first.flatMap { first in
            first.layout.verticalInkExtent.map { ink in
                InkEdge(
                    y: top + first.offset + ink.lowerBound,
                    isCore: first.layout.inkCanLeaveItsLine
                )
            }
        }
    }

    /// Returns the lowest ink of a block, or `nil` when its last unit is not laid out.
    private func bottomInk(of entry: Entry) -> InkEdge? {
        if framesInk(entry) {
            return InkEdge(y: bottom(of: entry), isCore: false)
        }
        guard entry.firstUnitIndex + entry.units.count == entry.plan.count,
            let last = entry.units.last, let ink = last.layout.verticalInkExtent
        else {
            return nil
        }
        return InkEdge(
            y: entry.top + last.offset + ink.upperBound,
            isCore: last.layout.inkCanLeaveItsLine
        )
    }

    /// Returns whether a block counts as ink across its frame, as a card, a renderer's view
    /// and a block with a background do.
    ///
    /// A block that a change turns into one or out of one moves, so that its frame stays clear of
    /// the ink above it.
    private func framesInk(_ entry: Entry) -> Bool {
        entry.isCustom || entry.cardKind != nil
            || hasBackground(entry, in: styleReference(of: entry))
    }

    /// Returns whether a block draws a background behind its text and its padding in a style, as
    /// ``backgrounds(in:)`` finds it.
    private func hasBackground(_ entry: Entry, in reference: StyleReference) -> Bool {
        !entry.isCustom && !entry.key.isPlainText && entry.plan.rootKind != .code
            && reference.style.blockBackground.value(of: entry.plan) != nil
    }

    /// Returns the padding around a block's text, which a block that a renderer's view shows
    /// does not have.
    ///
    /// The core draws ink such as a tall stack of accents past the box of its text. In a block with
    /// a background and in a code block or a display formula on a card, the padding grows by whole
    /// points at an edge where the ink does so. The background or the card then holds all of the
    /// block's ink, and the style's padding stays between them. Ink that joins the lines around it,
    /// which ``UnitLayout/clearInkExtent`` leaves out, uses the style's padding instead. The bottom
    /// padding is at least large enough for ink that drawing moves down by ``drawingShift``.
    private func padding(of entry: Entry) -> BlockPadding {
        guard !entry.isCustom else {
            return .zero
        }
        let reference = styleReference(of: entry)
        var padding = reference.blockPadding.value(of: entry.plan)
        guard
            hasBackground(entry, in: reference) || entry.cardKind == .code
                || entry.wideFormula != nil
        else {
            return padding
        }
        if let first = entry.units.first, first.layout.inkCanLeaveItsLine,
            let ink = first.layout.verticalInkExtent
        {
            let clearInk = first.layout.clearInkExtent?.lowerBound ?? .infinity
            padding.top += max(
                Self.clearance(overlap: -(first.offset + clearInk)),
                Self.clearance(overlap: -(first.offset + ink.lowerBound) - padding.top)
            )
        }
        if let last = entry.units.last, last.layout.inkCanLeaveItsLine,
            let ink = last.layout.verticalInkExtent
        {
            let clearInk = last.layout.clearInkExtent?.upperBound ?? -.infinity
            let overlap = last.offset + ink.upperBound - entry.height
            padding.bottom += max(
                Self.clearance(overlap: last.offset + clearInk - entry.height),
                Self.clearance(overlap: overlap + Self.drawingShift - padding.bottom)
            )
        }
        return padding
    }

    /// Returns the card that a part of a unit lies on.
    ///
    /// - Parameters:
    ///   - unit: The unit.
    ///   - formulaCard: The card in the unit's ``UnitLayout/formulaCards`` that holds the part, or
    ///     `nil` for any other part.
    /// - Returns: The card of the unit's block, or that of the formula, or `nil` for a part without
    ///   a card.
    func card(of unit: PlacedUnit, formulaCard: FormulaCard?) -> CardInterior? {
        if let formulaCard {
            return CardInterior(
                id: CardID(block: unit.id.block, formulaPiece: formulaCard.id),
                columns: max(0, formulaCard.frame.minX)..<formulaCard.frame.maxX
            )
        }
        guard let id = unit.card, let position = positions[Key(id: id.block)],
            let kind = entries[position].cardKind
        else {
            return nil
        }
        let entry = entries[position]
        let background = kind.background(in: styleReference(of: entry).style)
        let card = cardExtent(of: entry)
        let left = max(0, card.lowerBound + (background?.borderWidth(on: .left) ?? 0))
        let right = card.upperBound - (background?.borderWidth(on: .right) ?? 0)
        return CardInterior(id: id, columns: left..<max(left, right))
    }

    /// Counts the units of a block.
    ///
    /// - Parameter id: The id of the block.
    /// - Returns: The number of units with those that are not laid out yet, or 0 if the document
    ///   has no block with the id.
    func unitCount(ofBlock id: UInt64) -> Int {
        positions[Key(id: id)].map { entries[$0].plan.count } ?? 0
    }

    /// Returns what VoiceOver reads for a cell in the first row of a table, which may not be laid
    /// out.
    ///
    /// - Parameters:
    ///   - column: The index of the cell's column.
    ///   - id: The id of any row of the table.
    /// - Returns: The text of the cell, or `nil` if the row has no such cell or the document
    ///   removed or replaced the table.
    func headerText(ofColumn column: Int, inTableWithRow id: LayoutFragmentID) -> SpokenText? {
        guard let index = entryIndex(of: id),
            let header = entries[index].plan.sharedUnits(from: 0, to: 1).first
        else {
            return nil
        }
        return TableRow.spokenText(
            ofColumn: column,
            in: header,
            style: styleReference(of: entries[index]).core
        )
    }

    /// Finds out how far the card of a code block or a table scrolls to show a rectangle of its
    /// content.
    ///
    /// The card scrolls as little as possible. It shows the start of a rectangle that is wider than
    /// the card.
    ///
    /// - Parameters:
    ///   - rect: The rectangle in points from the top-left corner of the unscrolled document.
    ///   - card: The card that the rectangle lies on.
    ///   - offset: How far in points the card is scrolled now.
    /// - Returns: How far in points the card is then scrolled to the right, or to the left when the
    ///   distance is negative.
    func offset(
        toShow rect: CGRect,
        on card: CardInterior,
        scrolledBy offset: CGFloat
    ) -> CGFloat {
        guard let position = positions[Key(id: card.id.block)] else {
            return offset
        }
        let toLeftEdge = rect.minX - card.columns.lowerBound
        let toRightEdge = rect.maxX - card.columns.upperBound
        let content = content(of: entries[position])
        let extent = cardExtent(of: entries[position])
        let fits = toRightEdge <= toLeftEdge
        let isRightToLeft = content.lowerBound < extent.lowerBound
        let nearest =
            fits
            ? min(max(offset, toRightEdge), toLeftEdge)
            : isRightToLeft ? toRightEdge : toLeftEdge
        let first = min(0, content.lowerBound - extent.lowerBound)
        let last = max(0, content.upperBound - extent.upperBound)
        return min(max(nearest, first), last)
    }

    /// Returns the style of a block's layout.
    ///
    /// A block that shows a renderer's view, and a block without units, take the latest
    /// ``style``.
    private func styleReference(of entry: Entry) -> StyleReference {
        if entry.keepsItsStyle, let unitsStyle = entry.unitsStyle {
            return unitsStyle
        }
        return styleReference
    }

    /// Returns the distance in points from the top of the document to the end of a block's padding.
    ///
    /// A block without height has no padding. The view of a renderer ends no higher than the
    /// markers beside it, so that the block below never overlaps them.
    private func bottom(of index: Int) -> CGFloat {
        bottom(of: entries[index])
    }

    private func bottom(of entry: Entry) -> CGFloat {
        let paddingBelow = entry.height > 0 ? padding(of: entry).bottom : 0
        return max(entry.top + entry.height + paddingBelow, markerBottom(of: entry))
    }

    /// Returns the distance in points from the top of the document to the end of a block without
    /// its padding, or of the markers beside it if they reach further down.
    ///
    /// It never falls from one block to the next, so a search for the first block in an area can
    /// divide the blocks by it.
    private func contentBottom(of entry: Entry) -> CGFloat {
        max(entry.top + entry.height, markerBottom(of: entry))
    }

    /// Returns the distance in points from the top of the document to the end of the markers beside
    /// a card or a renderer's view, or to the top of a block without them.
    ///
    /// A card that is not laid out yet takes no room, and neither do its markers.
    private func markerBottom(of entry: Entry) -> CGFloat {
        guard entry.markerHeight > 0, entry.isCustom || entry.height > 0 else {
            return entry.top
        }
        return entry.top - (entry.height > 0 ? padding(of: entry).top : 0) + entry.markerHeight
    }

    /// Makes the results of the layout jobs that run now stale, and stops the job for the rest of
    /// the document.
    ///
    /// The next job then takes the blocks near the visible area alone, and the jobs after it
    /// size themselves by the text that waits from then on.
    private func startLayoutGeneration() {
        layoutGeneration += 1
        job?.cancel()
        mostPendingText = 0
        lastJobTookNearBlocksAlone = false
        dueFarKeys = []
    }

    /// Lays out every built-in block again in layout jobs, from its first unit.
    ///
    /// Each block keeps its units until a job's results replace them.
    private func invalidateLayout() {
        startLayoutGeneration()
        for index in entries.indices where !entries[index].isCustom {
            pending[entries[index].key] = 0
        }
        startJob()
    }

    /// Whether the document has blocks that a view should lay out before it first draws them.
    ///
    /// This is `true` until a view first lays out the document, while nothing of it is laid out or
    /// ``layoutFromTop()`` left blocks with estimated heights.
    package var needsFirstLayout: Bool {
        !hasLaidOutFirstScreen && !entries.isEmpty && (!hasLaidOut || leftBlocksForFirstScreen)
    }

    /// Returns whether a view should lay out the visible area before it draws it.
    ///
    /// The visible area needs a layout while ``needsFirstLayout`` is `true`, and while it shows a
    /// part of a block that has only an estimated height. A scroll can show such a part before the
    /// job after a first layout reaches it, as when a scroll view keeps showing its end while the
    /// document grows.
    ///
    /// While a job lays out the visible blocks of a document that a parse off the main actor gave,
    /// the visible area needs no layout and stays blank where those blocks are.
    ///
    /// - Parameter visible: The visible heights, in points from the top of the document.
    /// - Returns: `true` if the view should call ``ensureLayout(in:followsAnchor:)`` before it
    ///   draws.
    package func needsLayout(in visible: Range<CGFloat>) -> Bool {
        if waitsForFirstScreen {
            return false
        }
        if needsFirstLayout {
            return true
        }
        var index = entries.partitioningIndex { contentBottom(of: $0) > visible.lowerBound }
        while index < entries.count, entries[index].top < visible.upperBound {
            if showsEstimate(entries[index], in: visible) {
                return true
            }
            index += 1
        }
        return false
    }

    /// Returns whether every built-in block in an area shows units of its current revision in
    /// the current style.
    ///
    /// After a new width or style, a block keeps showing its earlier units until a layout job
    /// lays it out again. The benchmark calls this to measure how long the visible blocks take.
    ///
    /// - Parameter visible: The heights to check, in points from the top of the document.
    /// - Returns: `false` if a block in the area shows earlier units, units in an earlier style,
    ///   or an estimated height.
    package func hasCurrentLayout(in visible: Range<CGFloat>) -> Bool {
        var index = entries.partitioningIndex { contentBottom(of: $0) > visible.lowerBound }
        while index < entries.count, entries[index].top < visible.upperBound {
            let entry = entries[index]
            if !entry.isCustom,
                entry.laidOutRevision != entry.revision
                    || styleReference(of: entry) !== styleReference
                    || showsEstimate(entry, in: visible)
            {
                return false
            }
            index += 1
        }
        return true
    }

    /// Returns whether the visible area shows units of a block that are not laid out and so have
    /// only an estimated height.
    ///
    /// A block that is not laid out at all counts only if its estimated height is more than zero. A
    /// block that a change adds after the first layout has no height until a job lays it out, unless
    /// it takes the place of text that showed.
    private func showsEstimate(_ entry: Entry, in visible: Range<CGFloat>) -> Bool {
        guard !entry.isCustom else {
            return false
        }
        guard let first = entry.units.first, let last = entry.units.last else {
            return entry.estimate > 0
        }
        let shownTop = max(visible.lowerBound, entry.top)
        let shownBottom = min(visible.upperBound, entry.top + entry.height)
        if entry.firstUnitIndex > 0, shownTop < entry.top + first.offset {
            return true
        }
        return entry.isPartial && shownBottom > entry.top + last.offset + last.layout.height
    }

    /// Returns whether a part that is not laid out can hold text that the part above it still shows.
    ///
    /// The part above shows its earlier text until a job lays it out again, and the job lays out
    /// the new part too. A frame before that would show the text twice.
    private func takesTextFromAbove(at index: Int) -> Bool {
        guard entries[index].laidOutRevision == nil, let above = entries[index].partAbove,
            let source = positions[above].map({ entries[$0] })
        else {
            return false
        }
        return source.laidOutRevision != nil && source.laidOutRevision != source.revision
    }

    /// Lays out blocks from the top on the main actor while ``synchronousBudget`` lasts, before a
    /// view first shows the document.
    ///
    /// A view whose height is the document's height calls this before it reports its size, so a
    /// document that fits in the budget has its exact height in the first frame. If the budget ends
    /// first, the rest of the document keeps its estimated height, and the view's first draw still
    /// lays out the visible area with ``ensureLayout(in:followsAnchor:)``. A block that the budget
    /// ends inside keeps its estimated height as well, so that the first draw can lay out the part
    /// of it that is visible. A block from ``recentBlockLayouts`` takes none of the budget.
    ///
    /// After the first layout, this does nothing, and neither does it for blocks that came from a
    /// parse off the main actor, whose estimated heights add up to the height that the document
    /// kept while it waited for them.
    package func layoutFromTop() {
        guard needsFirstLayout, !arrivedWithEstimates else {
            return
        }
        let anchorLocation = locateAnchor()
        let clock = ContinuousClock()
        let deadline = firstLayoutDeadline(from: clock.now)
        let recentBlocks = recentBlockLayouts?.blocks(under: layoutConditions)
        for index in entries.indices
        where pending[entries[index].key] != nil && entries[index].laidOutRevision == nil
            && !entries[index].isCustom
        {
            let work = work(at: index, fromUnit: 0, sharesUnits: true, measuring: .none)
            guard
                let result = Self.recentLayout(work, in: recentBlocks)
                    ?? firstLayout(work, sharingWith: recentBlocks, while: { clock.now < deadline })
            else {
                break
            }
            pending[work.key] = nil
            Self.release(install(consume result, at: index))
        }
        leftBlocksForFirstScreen = entries.contains {
            !$0.isCustom && ($0.laidOutRevision == nil || $0.isPartial)
        }
        restack(from: 0)
        report(anchorLocation)
        startJob()
    }

    /// Returns the layout that another view of the frame made for the same work, or `nil` without
    /// one.
    ///
    /// The columns of a table can depend on its earlier rows, so a table that this document
    /// measured before has none.
    private static func recentLayout(
        _ work: Work,
        in blocks: RecentBlockLayouts.Blocks?
    ) -> LaidOutBlock? {
        guard let blocks, work.table?.measured == nil else {
            return nil
        }
        return blocks.block(
            units: work.units,
            codeColors: work.codeColors,
            cardInsets: work.cardInsets,
            tableRoom: work.table?.room
        ).map { LaidOutBlock(work, $0) }
    }

    /// Lays out a whole block for the first frame and keeps it for the other views of the frame.
    ///
    /// - Returns: The layout, or `nil` if the time ends before the last unit or if a unit is too
    ///   long to lay out on the main actor.
    private func firstLayout(
        _ work: Work,
        sharingWith blocks: RecentBlockLayouts.Blocks?,
        while hasTime: () -> Bool
    ) -> LaidOutBlock? {
        guard hasTime() else {
            return nil
        }
        let result = Self.layout(
            work,
            width: width,
            style: styleReference.core,
            maximumUnitLength: Self.largestSynchronousUnit
        ) { _ in hasTime() }
        guard result.isComplete else {
            return nil
        }
        if work.table?.measured == nil {
            blocks?.keep(
                RecentBlockLayouts.Block(
                    units: result.units,
                    table: result.table,
                    tableRoom: work.table?.room,
                    codeColors: work.codeColors,
                    cardInsets: work.cardInsets
                )
            )
        }
        return result
    }

    /// Lays out the units in the visible area on the main actor.
    ///
    /// The first time, it then lays out more units from the top while ``synchronousBudget`` lasts.
    /// A view calls this before it first draws the document, so that its first frame shows text.
    /// Beyond the visible units, it lays out only blocks that no running job lays out already. The
    /// rest of the document keeps its estimated height until a job lays it out. If a scroll shows a
    /// block with an estimated height before then, the view calls this again for the new area. Each
    /// later call calls ``onChange`` only if it lays out new units.
    ///
    /// If the visible area follows the anchor, units above the laid-out text at the anchor go in
    /// from the bottom up, so that text stays in place. The visible area then moves with it, and
    /// blocks above that it reaches are laid out from their bottom up too. If estimated space stays
    /// above those units in the visible area and they come out shorter than their estimates, that
    /// space takes the difference instead. The text in view then stays where it was, so the
    /// anchor cannot cross the estimated space to text above it before a job lays it out.
    ///
    /// While no frame has shown the first screen that a job laid out for the blocks of a parse off
    /// the main actor, this lays out the visible blocks in another such job instead, and the view
    /// draws nothing of the document until it ends. It still lays out here when no job laid out the
    /// first screen, and when the area meets only blocks deep inside, which a job does not take.
    ///
    /// - Parameters:
    ///   - visible: The visible heights, in points from the top of the document.
    ///   - followsAnchor: Whether the visible area moves with the text at ``anchor``, which lies
    ///     at the top of the area or below it. Pass `true` only from a view that scrolls by the
    ///     distance that ``onChange`` reports. A fixed area keeps the default, `false`.
    package func ensureLayout(in visible: Range<CGFloat>, followsAnchor: Bool = false) {
        if firstScreenFollowsGeneration == layoutGeneration, startFirstScreenJob(in: visible) {
            return
        }
        frameRowCounts = [:]
        let isFirstScreen = !hasLaidOutFirstScreen
        hasLaidOutFirstScreen = true
        let anchorLocation =
            followsAnchor ? locateAnchor(visibleBottom: visible.upperBound) : locateAnchor()
        let followedAnchor = followsAnchor ? anchorLocation : nil
        let requested = visible
        let clock = ContinuousClock()
        let deadline =
            isFirstScreen && !arrivedWithEstimates
            ? firstLayoutDeadline(from: clock.now) : clock.now
        var firstChange: Int? = isFirstScreen ? 0 : nil
        var visible = visible
        let firstShown = entries.partitioningIndex { contentBottom(of: $0) > visible.lowerBound }
        let anchored = followedAnchor?.key.flatMap { positions[$0] }
        let start = max(firstShown, anchored ?? firstShown)
        func layoutVisibleBlocks() {
            var index = start
            while index < entries.count {
                if let firstChange, firstChange < index {
                    place(at: index)
                }
                guard entries[index].top < visible.upperBound else {
                    break
                }
                if layoutVisibleUnits(at: index, in: &visible, anchor: followedAnchor) {
                    firstChange = firstChange ?? index
                }
                index += 1
            }
        }
        layoutVisibleBlocks()
        var index = start - 1
        var movesVisibleArea = false
        while index >= 0, index + 1 < entries.count, hasLaidOutTop(entries[index + 1]),
            entries[index].top + entries[index].height > visible.lowerBound
        {
            let topBelow = entries[index + 1].top
            if layoutUnitsAboveAnchor(at: index, in: visible) {
                place(at: index)
                place(at: index + 1)
                let shift = entries[index + 1].top - topBelow
                visible = (visible.lowerBound + shift)..<(visible.upperBound + shift)
                firstChange = min(firstChange ?? index, index)
                movesVisibleArea = movesVisibleArea || shift != 0
            }
            index -= 1
        }
        if visible.lowerBound < requested.lowerBound,
            let grown = growEstimatedSpace(
                above: start,
                in: visible,
                by: requested.lowerBound - visible.lowerBound
            )
        {
            visible = requested
            firstChange = min(firstChange ?? grown, grown)
            movesVisibleArea = true
        }
        if movesVisibleArea, let firstChange {
            for index in (firstChange + 1)..<max(firstChange + 1, start) {
                place(at: index)
            }
            layoutVisibleBlocks()
        }
        index = 0
        while index < entries.count, clock.now < deadline {
            if pending[entries[index].key] != nil, entries[index].earlierWidth == nil {
                layoutNow(at: index) { _ in clock.now < deadline }
            }
            index += 1
        }
        if let firstChange {
            restack(from: firstChange)
            report(anchorLocation)
        }
        startJob()
    }

    /// Starts a job that lays out the blocks from a screen above the visible area to a screen below
    /// it, ahead of the job for the rest of the document, and does the same around
    /// ``scrollEndArea``.
    ///
    /// The blocks of a parse off the main actor arrive with this job, because laying out a screen
    /// of text on the main actor and drawing it would take more than a frame together with their
    /// arrival. A view draws nothing of the document until the job ends, and the job's results wait
    /// for the next frame, so that the frame the blocks arrive in draws nothing.
    ///
    /// Each area reaches a screen beyond what the view shows on each side, because exact heights
    /// move the text. A view that keeps showing the end of the document shows more of the text
    /// above when they are smaller than the estimates.
    ///
    /// A block goes into the job only if its first unit reaches into an area, because the job lays
    /// out each block from its first unit and stops at the end of the area. A block that an area
    /// meets deeper inside keeps its estimated height, and the view lays out its visible units on
    /// the main actor once the job ends. A block that the job for the rest of the document lays out
    /// already goes into this job too, because that job can take much longer. If that job has an
    /// earlier text of the block, the block does not take its layout, because ``pending`` no longer
    /// holds what changed since.
    ///
    /// - Parameter visible: The visible heights, in points from the top of the document.
    /// - Returns: Whether a job started, which it does not when no block needs one.
    private func startFirstScreenJob(in visible: Range<CGFloat>) -> Bool {
        var areas: [Range<CGFloat>] = []
        let shown = [visible, scrollEndArea].compactMap { $0 }.filter { !$0.isEmpty }
        for area in shown.sorted(by: { $0.lowerBound < $1.lowerBound }) {
            let screen = area.upperBound - area.lowerBound
            let lower = area.lowerBound - screen
            let upper = area.upperBound + screen
            if let last = areas.last, lower <= last.upperBound {
                areas[areas.count - 1] = last.lowerBound..<max(last.upperBound, upper)
            } else {
                areas.append(lower..<upper)
            }
        }
        var work: [(work: Work, height: CGFloat)] = []
        var next = 0
        for area in areas {
            var index = max(
                next,
                entries.partitioningIndex { contentBottom(of: $0) > area.lowerBound }
            )
            while index < entries.count, entries[index].top < area.upperBound {
                let key = entries[index].key
                let top = entries[index].top
                if !entries[index].isCustom, entries[index].laidOutRevision == nil,
                    pending[key, default: 0] == 0,
                    top >= area.lowerBound || entries[index].plan.count < 2
                        || top + unitTop(1, ofEntryAt: index) > area.lowerBound
                {
                    work.append(
                        (
                            self.work(
                                at: index,
                                fromUnit: 0,
                                preparesDrawing: true,
                                measuring: .rows(height: area.upperBound - top)
                            ),
                            area.upperBound - top
                        )
                    )
                    pending[key] = nil
                    entries[index].firstShownRevision = entries[index].revision
                }
                index += 1
            }
            next = index
        }
        guard !work.isEmpty else {
            return false
        }
        let generation = layoutGeneration
        firstScreenGeneration = generation
        let width = width
        let style = styleReference.core
        schedule { [weak self] in
            Task {
                let results = await BackgroundRelease.shared.pausing {
                    await Self.layout(work, width: width, style: style)
                }
                if self?.layoutGeneration == generation {
                    self?.readyFirstScreenGeneration = generation
                }
                self?.nextFrame { [weak self] in
                    self?.finishFirstScreen(results, generation: generation)
                }
            }
        }
        return true
    }

    private func finishFirstScreen(_ results: [LaidOutBlock], generation: UInt64) {
        if firstScreenGeneration == generation {
            firstScreenGeneration = nil
        }
        if readyFirstScreenGeneration == generation {
            readyFirstScreenGeneration = nil
        }
        install(results, generation: generation)
        nextFrame { [weak self] in
            guard let self, firstScreenGeneration != generation,
                firstScreenFollowsGeneration == generation
            else {
                return
            }
            firstScreenFollowsGeneration = nil
        }
        startJob()
        resumeIdleWaiters()
    }

    private func firstLayoutDeadline(from now: ContinuousClock.Instant) -> ContinuousClock.Instant {
        let own = now + synchronousBudget
        if let shared = Self.sharedFirstLayoutDeadline, now < shared + .milliseconds(16) {
            return min(own, shared)
        }
        Self.sharedFirstLayoutDeadline = own
        return own
    }

    /// Lays out the units of a block that the visible area shows with estimated heights, from where
    /// the visible area starts to where it ends.
    ///
    /// The new units take the style of the block's units, or the latest style if it has none, so
    /// the block keeps its place and its padding until a job lays it out in the latest style.
    /// The new units take the places that their units have now, so the visible text does not move.
    /// If the visible area starts in units that are laid out, the new units follow them. The area
    /// also starts in a laid-out unit whose ink reaches into it below the unit's box.
    ///
    /// If the visible area starts above the laid-out units and reaches them or the ink that rises
    /// from the first of them, and the anchor that it follows lies in those units, the new units go
    /// above them from the bottom up. They stop once they fill the visible space above the laid-out
    /// units or reach a unit too long to lay out on the main actor. The laid-out units then follow
    /// the new ones, so the text in view stays in place, and the visible area moves with the
    /// anchor. If it then ends below the laid-out units, more units follow them to its end. An
    /// area that reaches only that ink does the same without an anchor, and keeps its place, so
    /// the unit that draws the ink stays laid out.
    ///
    /// Otherwise the new units replace the block's units, and the part of the block above them
    /// keeps its height as an estimate, so a block that the visible area meets deep inside does
    /// not lay out everything above on the main actor. The next job lays out the whole block.
    ///
    /// If several views in a window show the document, a block keeps the units of its current
    /// revision, because another view can show them. The visible area then keeps its estimated
    /// height until the job lays out the whole block.
    ///
    /// - Parameters:
    ///   - index: The index of the block's entry.
    ///   - visible: The visible heights, in points from the top of the document. If the anchor
    ///     moves with the block's laid-out units, the heights move with it.
    ///   - anchor: Where the anchor was before this layout, or `nil` if the visible area does
    ///     not follow the anchor.
    /// - Returns: Whether the block got new units.
    private func layoutVisibleUnits(
        at index: Int,
        in visible: inout Range<CGFloat>,
        anchor: AnchorLocation?
    ) -> Bool {
        guard !entries[index].isCustom,
            entries[index].laidOutRevision == nil || showsEstimate(entries[index], in: visible),
            !takesTextFromAbove(at: index)
        else {
            return false
        }
        let key = entries[index].key
        let unitCount = entries[index].plan.count
        let blockTop = entries[index].top
        let unitsStyle = styleReference(of: entries[index])
        let firstUnit = entries[index].firstUnitIndex
        let laidOutUnits = firstUnit..<(firstUnit + entries[index].units.count)
        let hasCurrentUnits = entries[index].laidOutRevision == entries[index].revision
        let visibleTop = visible.lowerBound
        func inkReachesVisibleArea(_ unit: Int) -> Bool {
            guard hasCurrentUnits, laidOutUnits.contains(unit) else {
                return false
            }
            let placed = entries[index].units[unit - firstUnit]
            let ink = placed.layout.verticalInkExtent?.upperBound ?? 0
            return blockTop + placed.offset + ink > visibleTop
        }
        var startUnit = (0..<max(0, unitCount - 1)).partitioningIndex {
            blockTop + unitTop($0 + 1, ofEntryAt: index) > visibleTop
        }
        if hasCurrentUnits {
            var unit = min(startUnit, laidOutUnits.upperBound) - 1
            while unit >= firstUnit {
                let placed = entries[index].units[unit - firstUnit]
                let reach = placed.offset + placed.layout.advance + inkReach.belowAdvance
                guard blockTop + reach > visibleTop else {
                    break
                }
                if inkReachesVisibleArea(unit) {
                    startUnit = unit
                }
                unit -= 1
            }
        }
        let extendsUnits = hasCurrentUnits && laidOutUnits.contains(startUnit)
        if extendsUnits {
            startUnit = laidOutUnits.upperBound
        } else if hasCurrentUnits, showsInSeveralViews {
            return false
        }
        let rise = min(0, entries[index].units.first?.layout.verticalInkExtent?.lowerBound ?? 0)
        let firstTop = entries[index].units.first?.offset ?? 0
        let reachesUnits =
            hasCurrentUnits && !laidOutUnits.isEmpty && startUnit < firstUnit
            && blockTop + firstTop + rise < visible.upperBound
        let followsUnits = anchor?.followsUnits(of: key, version: entries[index].version) == true
        if reachesUnits, followsUnits || blockTop + firstTop >= visible.upperBound {
            let space = blockTop + firstTop - visible.lowerBound
            let filled = layoutUnitsUpward(at: index, before: firstUnit, filling: space)
            if filled, followsUnits {
                let kept = entries[index].units[firstUnit - entries[index].firstUnitIndex]
                let shift = kept.offset - firstTop
                visible = (visible.lowerBound + shift)..<(visible.upperBound + shift)
            }
            let extended = layoutUnitsBelow(at: index, in: visible, anchor: anchor)
            return filled || extended
        }
        guard startUnit < unitCount else {
            return false
        }
        pending[key] = nil
        let previous = extendsUnits ? entries[index].units.last : nil
        let startTop = previous?.offset ?? unitTop(startUnit, ofEntryAt: index)
        let top = blockTop + startTop
        let result = Self.layout(
            work(
                at: index,
                fromUnit: startUnit,
                sharesUnits: true,
                style: unitsStyle,
                measuring: tableMeasuring(at: index, filling: visible.upperBound - top)
            ),
            width: width,
            style: unitsStyle.core,
            maximumUnitLength: Self.largestSynchronousUnit,
            frameRowCount: frameRowCounts[key] ?? 0,
            after: previous?.layout
        ) { top + $0 < visible.upperBound }
        if result.table != nil {
            frameRowCounts[key, default: 0] += result.units.count
        }
        guard !result.units.isEmpty else {
            pending[key] = 0
            return false
        }
        guard startUnit > 0 || entries[index].laidOutRevision != nil else {
            Self.release(install(consume result, at: index))
            return true
        }
        var units: [Unit] = []
        units.reserveCapacity(result.units.count)
        var last = previous
        for unit in result.units {
            let laidOut = Unit(
                serial: nextSerial,
                shown: unit.shown,
                layout: unit.layout,
                lineRuns: unit.lineRuns,
                offset: last.map { $0.offset + Self.distance(from: $0.layout, to: unit.layout) }
                    ?? startTop
            )
            units.append(laidOut)
            last = laidOut
            nextSerial += 1
        }
        let end = result.firstUnit + result.units.count
        if extendsUnits {
            entries[index].units.append(contentsOf: units)
            measureUnits(at: index, adding: units)
        } else {
            let replaced = entries[index].units
            entries[index].units = units
            Self.release(consume replaced)
            measureUnits(at: index)
            entries[index].firstUnitIndex = result.firstUnit
        }
        entries[index].laidOutRevision = result.revision
        entries[index].keepTable(result.table, style: unitsStyle)
        entries[index].unitsStyle = unitsStyle
        entries[index].unitsWidth = width
        entries[index].unitsCardInsets = result.cardInsets
        entries[index].isPartial = true
        entries[index].estimate = estimateHeight(of: entries[index], units: end..<unitCount)
        pending[key] = 0
        hasLaidOut = true
        return true
    }

    /// Returns whether a block shows laid-out content at its top.
    ///
    /// A block above it can then get its height without moving that content, and the view
    /// lays out the visible part of that block from its bottom up. Above an estimated top, the
    /// blocks keep their estimates, so the anchor keeps following the laid-out text below them.
    private func hasLaidOutTop(_ entry: Entry) -> Bool {
        entry.isCustom || (!entry.units.isEmpty && entry.firstUnitIndex == 0)
    }

    /// Adds height to the estimated space nearest above the laid-out text at the anchor, so that
    /// this text stays in place.
    ///
    /// The search goes up from the anchored block while the blocks reach into the visible area.
    /// A block without units has that space, and so has the estimated end of a block above the
    /// anchored one and the estimated top of any of them. Units laid out for an earlier width or
    /// style still show text, so they count as laid out.
    ///
    /// - Parameters:
    ///   - start: The index of the anchored block.
    ///   - visible: The visible heights, in points from the top of the document.
    ///   - height: The height in points to add.
    /// - Returns: The index of the block that got the height. It is `nil` if laid-out text fills
    ///   the visible area above the anchor, or if the space is above units that another view
    ///   shows.
    private func growEstimatedSpace(
        above start: Int,
        in visible: Range<CGFloat>,
        by height: CGFloat
    ) -> Int? {
        var index = start
        while index >= 0, entries[index].top + entries[index].height > visible.lowerBound {
            let entry = entries[index]
            let hasEstimatedEnd = entry.firstUnitIndex + entry.units.count < entry.plan.count
            if entry.isCustom || entry.isMarker {
                index -= 1
            } else if entry.units.isEmpty || (index < start && hasEstimatedEnd) {
                entries[index].estimate += height
                return index
            } else if entry.firstUnitIndex > 0 {
                guard !showsInSeveralViews else {
                    return nil
                }
                for position in entry.units.indices {
                    entries[index].units[position].offset += height
                }
                return index
            } else {
                index -= 1
            }
        }
        return nil
    }

    /// Lays out the visible part of a block above the anchor from its bottom up.
    ///
    /// The view keeps the text at the anchor in place, so the block grows or shrinks at its top.
    /// If its laid-out units reach its end, the new units go above them. Otherwise the new units
    /// replace them, from the last unit of the block up.
    ///
    /// The units fill the space down to where the block must end for the block below it to stay in
    /// place, with the padding and spacing of the latest style of both. A block keeps its place
    /// from before a style change until the document places the blocks again.
    ///
    /// - Parameters:
    ///   - index: The index of the block's entry.
    ///   - visible: The visible heights, in points from the top of the document.
    /// - Returns: Whether the block got new units.
    private func layoutUnitsAboveAnchor(at index: Int, in visible: Range<CGFloat>) -> Bool {
        guard !entries[index].isCustom,
            entries[index].laidOutRevision == nil || showsEstimate(entries[index], in: visible)
        else {
            return false
        }
        let hasCurrentUnits =
            entries[index].laidOutRevision == entries[index].revision
            && !entries[index].units.isEmpty
        if hasCurrentUnits, showsInSeveralViews {
            return false
        }
        let firstUnit = entries[index].firstUnitIndex
        let unitCount = entries[index].plan.count
        let reachesEnd = hasCurrentUnits && firstUnit + entries[index].units.count == unitCount
        let height = entries[index].height
        let gapBelow = placedTop(at: index + 1) - entries[index].top - height
        let top = entries[index + 1].top - gapBelow - height
        let space =
            top + (reachesEnd ? entries[index].units[0].offset : height) - visible.lowerBound
        guard space > 0 else {
            return false
        }
        return layoutUnitsUpward(
            at: index,
            before: reachesEnd ? firstUnit : unitCount,
            filling: space
        )
    }

    /// Returns how a frame that waits for some rows of a table finds its columns.
    ///
    /// If the table shows rows of an earlier text, a long one leaves its new rows to the job. The
    /// frame knows only estimated places in the new text, so it could replace the rows that the
    /// reader sees with others. Its result would also be newer than that of a job that already
    /// runs, and a fast stream could keep the rest of the table empty until its end.
    private func tableMeasuring(at index: Int, filling height: CGFloat) -> TableMeasuring {
        let entry = entries[index]
        let showsEarlierText =
            entry.laidOutRevision != nil && entry.laidOutRevision != entry.revision
        return showsEarlierText ? .none : .rows(height: height)
    }

    /// Lays out the units of a block above one of its units, from the bottom up, until they fill
    /// a height in points or reach a unit too long to lay out on the main actor.
    ///
    /// If the block's laid-out units of its current plan start at that unit, they stay and follow
    /// the new units. Otherwise the new units replace them. The new units start at the estimated
    /// place of the first of them.
    ///
    /// - Parameters:
    ///   - index: The index of the block's entry.
    ///   - end: The index of the unit to lay out above, or the number of units to lay out the
    ///     block from its end.
    ///   - space: The height in points that the new units should fill.
    /// - Returns: Whether the block got new units.
    private func layoutUnitsUpward(
        at index: Int,
        before end: Int,
        filling space: CGFloat
    ) -> Bool {
        let key = entries[index].key
        let unitsStyle = styleReference(of: entries[index])
        let keepsUnits =
            entries[index].laidOutRevision == entries[index].revision
            && !entries[index].units.isEmpty && entries[index].firstUnitIndex == end
        pending[key] = nil
        let result = Self.layoutBackward(
            work(
                at: index,
                fromUnit: 0,
                toUnit: end,
                sharesUnits: true,
                style: unitsStyle,
                measuring: tableMeasuring(at: index, filling: space)
            ),
            width: width,
            style: unitsStyle.core,
            maximumUnitLength: Self.largestSynchronousUnit,
            frameRowCount: frameRowCounts[key] ?? 0,
            unitBelow: keepsUnits ? entries[index].units[0].layout : nil
        ) { $0 < space }
        if result.table != nil {
            frameRowCounts[key, default: 0] += result.units.count
        }
        pending[key] = 0
        guard !result.units.isEmpty else {
            return false
        }
        var units: [Unit] = []
        units.reserveCapacity(result.units.count)
        var offset = unitTop(result.firstUnit, ofEntryAt: index)
        for unit in result.units {
            if let previous = units.last {
                offset = previous.offset + Self.distance(from: previous.layout, to: unit.layout)
            }
            units.append(
                Unit(
                    serial: nextSerial,
                    shown: unit.shown,
                    layout: unit.layout,
                    lineRuns: unit.lineRuns,
                    offset: offset
                )
            )
            nextSerial += 1
        }
        if keepsUnits {
            entries[index].units.insert(contentsOf: units, at: 0)
            measureUnits(at: index, adding: units)
            entries[index].stackUnits(from: units.count)
        } else {
            let replaced = entries[index].units
            entries[index].units = units
            Self.release(consume replaced)
            measureUnits(at: index)
        }
        let unitCount = entries[index].units.count
        entries[index].firstUnitIndex = result.firstUnit
        entries[index].laidOutRevision = result.revision
        entries[index].keepTable(result.table, style: unitsStyle)
        entries[index].unitsStyle = unitsStyle
        entries[index].unitsWidth = width
        entries[index].unitsCardInsets = result.cardInsets
        entries[index].isPartial = true
        entries[index].estimate = estimateHeight(
            of: entries[index],
            units: (result.firstUnit + unitCount)..<entries[index].plan.count
        )
        hasLaidOut = true
        return true
    }

    /// Lays out more units of a block after its laid-out units, to the end of the visible area.
    ///
    /// Nothing is laid out when the laid-out units start below the visible area, which only the
    /// ink that rises from them then reaches.
    ///
    /// - Returns: Whether the block got new units.
    private func layoutUnitsBelow(
        at index: Int,
        in visible: Range<CGFloat>,
        anchor: AnchorLocation?
    ) -> Bool {
        let firstTop = min(
            entries[index].top + (entries[index].units.first?.offset ?? 0),
            visible.upperBound
        )
        var below = max(visible.lowerBound, firstTop)..<visible.upperBound
        guard !below.isEmpty else {
            return false
        }
        return layoutVisibleUnits(at: index, in: &below, anchor: anchor)
    }

    /// Returns the distance in points from the top of a block to the top of one of its units, or
    /// to the bottom of the last unit for the number of units.
    ///
    /// The first call after a change to the block's units, its style or the width sums the
    /// estimated heights of the units from the first changed one. Later calls take the same time
    /// for any number of units. See ``Entry/unitTop(_:)`` for how the places follow the laid-out
    /// units and the estimates.
    private func unitTop(_ unit: Int, ofEntryAt index: Int) -> CGFloat {
        let estimator = styleReference(of: entries[index]).estimator(of: entries[index].plan)
        entries[index].sumEstimatedHeights(
            width: estimateWidth(of: entries[index], inWidth: width),
            estimator: estimator,
            imageRenderer: imageRenderer
        )
        return entries[index].unitTop(unit)
    }

    /// Lays out a block that has no units yet, one unit after another while `shouldContinue`
    /// returns `true` for the bottom of the units so far.
    private func layoutNow(at index: Int, while shouldContinue: (_ bottom: CGFloat) -> Bool) {
        guard entries[index].laidOutRevision == nil, !entries[index].isCustom,
            !takesTextFromAbove(at: index)
        else {
            return
        }
        let result = Self.layout(
            work(at: index, fromUnit: 0, sharesUnits: true, measuring: .none),
            width: width,
            style: styleReference.core,
            maximumUnitLength: Self.largestSynchronousUnit,
            while: shouldContinue
        )
        guard !result.units.isEmpty else {
            return
        }
        pending[entries[index].key] = nil
        Self.release(install(consume result, at: index))
    }

    private func estimateHeight(
        of entry: Entry,
        units: Range<Int>,
        width: CGFloat? = nil
    ) -> CGFloat {
        styleReference(of: entry).estimator(of: entry.plan).height(
            of: entry.plan,
            units: units,
            width: estimateWidth(of: entry, inWidth: width ?? self.width),
            imageRenderer: imageRenderer
        )
    }

    /// Returns the width in points that the text of a block wraps at in an estimate of its height,
    /// for a document of a width.
    ///
    /// It is that of the document, or what lists and quotes leave of it to a table inside them.
    private func estimateWidth(of entry: Entry, inWidth width: CGFloat) -> CGFloat {
        entry.plan.rootKind == .table ? width - shownCardInsets(of: entry).leading : width
    }

    /// Returns what laying out the units of a block from one of them needs.
    ///
    /// - Parameters:
    ///   - index: The index of the block's entry.
    ///   - unit: The index of the first unit to lay out.
    ///   - end: The index of the unit to stop before. Without it, the work goes to the end of
    ///     the block.
    ///   - keepsUnitsAfter: Whether the block keeps the layouts of the units from `end` on.
    ///   - preparesDrawing: Whether the work also does what the first draw of each unit would do
    ///     on the main thread. Pass `true` for work that runs off the main actor.
    ///   - sharesUnits: Whether the work shares the storage of the block's units instead of
    ///     copying them. Pass `true` only for a layout that ends before the block can change,
    ///     such as one on the main actor. Otherwise the next change to the block copies every
    ///     unit while the work lives.
    ///   - reference: The style that the work lays out in, or `nil` for the latest one.
    ///   - tableMeasuring: How much of a long table the work may measure.
    /// - Returns: The work for ``layout(_:width:style:maximumUnitLength:while:)``.
    private func work(
        at index: Int,
        fromUnit unit: Int,
        toUnit end: Int = .max,
        keepsUnitsAfter: Bool = false,
        preparesDrawing: Bool = false,
        sharesUnits: Bool = false,
        style reference: StyleReference? = nil,
        measuring tableMeasuring: TableMeasuring = .everyRow
    ) -> Work {
        let entry = entries[index]
        let first = min(unit, entry.plan.count)
        let isTable = !entry.key.isPlainText && entry.plan.rootKind == .table
        let style = reference ?? styleReference
        let cardInsets = cardInsets(of: entry.plan, in: style)
        return Work(
            key: entry.key,
            version: entry.version,
            revision: entry.revision,
            previousRevision: entry.laidOutRevision,
            unitCount: entry.plan.count,
            firstUnit: first,
            units: sharesUnits
                ? entry.plan.sharedUnits(from: first, to: end)
                : ArraySlice(entry.plan.units(from: first, to: end)),
            codeColors: entry.codeColors,
            cardInsets: cardInsets,
            preparesDrawing: preparesDrawing,
            sourceFormulas: formulasShownAsSource,
            imageRenderer: imageRenderer,
            table: isTable
                ? tableWork(
                    of: entry,
                    cardInsets: cardInsets,
                    sharesUnits: sharesUnits,
                    style: style
                )
                : nil,
            tableMeasuring: tableMeasuring,
            keepsUnitsAfter: keepsUnitsAfter
        )
    }

    /// Returns the index after the last unit that a layout job needs to lay out again, or `nil` if
    /// it needs every unit from the first one on.
    ///
    /// The units after the last change stay only if the block shows the layout from right before
    /// it, with every unit in the style and at the width that the job uses. The columns of a table
    /// depend on every row, so a table lays out all of its rows from the first one on.
    private func endOfChangedUnits(at index: Int, fromUnit unit: Int) -> Int? {
        let entry = entries[index]
        guard let changed = entry.changedUnits, changed.revision == entry.revision,
            changed.range.lowerBound == unit, entry.laidOutRevision == entry.revision - 1,
            showsEveryUnit(entry), entry.units.count == entry.plan.count,
            entry.unitsWidth == width, entry.plan.rootKind != .table,
            entry.unitsCardInsets == cardInsets(of: entry.plan, in: styleReference)
        else {
            return nil
        }
        return changed.range.upperBound
    }

    /// Whether a block shows all units of the text it shows, in the latest style.
    private func showsEveryUnit(_ entry: Entry) -> Bool {
        entry.firstUnitIndex == 0 && !entry.isPartial && entry.unitsStyle === styleReference
    }

    /// Returns what laying out rows of a table needs besides the rows themselves.
    ///
    /// The rows keep their heights only while the table grows or moves to the other side of the
    /// document. A new width or style, or text that replaces the document, lays them out as if they
    /// had never been shown. Rows in estimated columns keep no height either, because they can be
    /// too tall.
    private func tableWork(
        of entry: Entry,
        cardInsets: CardInsets,
        sharesUnits: Bool,
        style: StyleReference
    ) -> TableWork {
        let measured = entry.tableStyle === style ? entry.table : nil
        let keepsHeights =
            measured?.isEstimate == false && entry.unitsStyle === style
            && entry.unitsWidth == width && entry.unitsCardInsets.leading == cardInsets.leading
        return TableWork(
            rows: sharesUnits
                ? entry.plan.sharedUnits(from: 0, to: .max)
                : ArraySlice(entry.plan.units(from: 0, to: .max)),
            room: entry.plan.cardContainers.isEmpty
                ? TableRoom(width: width)
                : TableRoom(
                    left: cardInsets.left,
                    right: width - cardInsets.right,
                    isFilledFromRight: cardInsets.isRightToLeft
                ),
            measured: measured,
            shownColumns: sharesUnits ? nil : entry.table?.columns,
            shownHeights: keepsHeights ? entry.units.map(\.layout.height) : [],
            firstShownRow: entry.firstUnitIndex
        )
    }

    /// Starts a layout job if a block waits for one, unless a job runs.
    private func startJob() {
        guard !isLayingOut, pending.keys.contains(where: { !waitsAtEarlierWidth($0) }) else {
            return
        }
        isLayingOut = true
        schedule { [weak self] in
            self?.runJob()
        }
    }

    /// Returns whether a block waits for ``updateHeightsOffScreen()`` before a job lays it out.
    private func waitsAtEarlierWidth(_ key: Key) -> Bool {
        positions[key].map { entries[$0].earlierWidth != nil } ?? false
    }

    /// Takes the next blocks that wait for layout and lays them out off the main actor.
    private func runJob() {
        let work = takeNextBlocks().map { index, unit in
            let end = endOfChangedUnits(at: index, fromUnit: unit)
            return self.work(
                at: index,
                fromUnit: unit,
                toUnit: end ?? .max,
                keepsUnitsAfter: end != nil,
                preparesDrawing: true
            )
        }
        isRunningJobWithWork = !work.isEmpty
        let generation = layoutGeneration
        let width = width
        let style = styleReference.core
        job = Task { [weak self] in
            let results = await BackgroundRelease.shared.pausing {
                await Self.layout(work, width: width, style: style)
            }
            guard let self else {
                Self.release(consume results)
                return
            }
            finish(consume results, generation: generation)
        }
    }

    /// The least text in half ems that a layout job takes when it takes blocks away from the
    /// visible area.
    ///
    /// On an iPhone 17 Pro simulator with iOS 27.2, a job of this size takes about 30 ms
    /// (2026-12-21). A block that a scroll shows while a job runs waits about that long for the
    /// next one.
    private static let jobBudget = 32_768

    /// The most jobs that lay out the text that waits away from the visible area.
    ///
    /// Such a job takes at least this share of the most text that waited, or all the text that
    /// waits there, so that the work on the main actor to pick and install the blocks of all jobs
    /// grows linearly with the document.
    private static let maximumJobCount = 16

    /// The most text in half ems that waited for layout since ``pending`` was last empty or a
    /// generation started.
    private var mostPendingText = 0

    /// Whether the last layout job took only blocks near the visible area while other blocks
    /// waited.
    private var lastJobTookNearBlocksAlone = false

    /// The blocks that waited away from the visible area when the current round of layout jobs
    /// began and have not been in a job since.
    private var dueFarKeys: Set<Key> = []

    /// A block that waits for layout away from the visible area.
    private struct FarBlock {
        /// The distance in points between the block and the nearest area that counts as near.
        var distance: CGFloat

        /// The index of the block's entry.
        var index: Int

        /// The first unit to lay out.
        var unit: Int

        /// The text from that unit to the block's end, in half ems.
        var size: Int
    }

    /// Takes the blocks for the next layout job out of ``pending``.
    ///
    /// The blocks within a screen of the visible area or of ``scrollEndArea`` count as near. If
    /// near blocks and others wait, the job takes the near ones alone, unless the last job did.
    /// Otherwise it takes the near blocks and then the others nearest to the visible area, until
    /// their text reaches ``jobBudget`` or a ``maximumJobCount``th of the most text that waited,
    /// whichever is more, or all of them if their text fits. The blocks that waited away from the
    /// visible area when the current round of jobs began come first, until each of them was in a
    /// job. A new round then begins with every block that waits. So blocks that keep changing or
    /// keep arriving cannot hold the others back. A block counts as near if any part of its box or
    /// of the ink that the document's units draw past their boxes lies near. If no view set a
    /// visible area, every block counts as near. The visible area is the one that a view set last,
    /// so a block that a scroll shows while a job runs goes into the next job. A block that waits
    /// for ``updateHeightsOffScreen()`` stays in ``pending``.
    ///
    /// - Returns: The indices of the blocks' entries in no particular order, each with the first
    ///   unit to lay out.
    private func takeNextBlocks() -> [(index: Int, unit: Int)] {
        let screen = visibleHeight
        let areas = [anchor..<(anchor + screen), scrollEndArea].compactMap { area in
            area.map { ($0.lowerBound - screen)..<($0.upperBound + screen) }
        }
        .filter { !$0.isEmpty }
        var taken: [(index: Int, unit: Int)] = []
        var due: [FarBlock] = []
        var others: [FarBlock] = []
        var skipped: [Key] = []
        var pendingText = 0
        var farText = 0
        for (key, unit) in pending {
            guard let index = positions[key], !entries[index].isCustom else {
                skipped.append(key)
                continue
            }
            guard entries[index].earlierWidth == nil else {
                continue
            }
            let plan = entries[index].plan
            let size = plan.textCounts(ofUnits: unit..<plan.count).halfEms
            pendingText += size
            let top = entries[index].top - inkReach.above
            let bottom = entries[index].top + entries[index].height + inkReach.below
            let distance =
                areas.map { area in
                    max(0, area.lowerBound - bottom, top - area.upperBound)
                }.min() ?? 0
            if distance == 0 {
                taken.append((index, unit))
                continue
            }
            farText += size
            let block = FarBlock(distance: distance, index: index, unit: unit, size: size)
            if dueFarKeys.contains(key) {
                due.append(block)
            } else {
                others.append(block)
            }
        }
        for key in skipped {
            pending[key] = nil
        }
        mostPendingText = max(mostPendingText, pendingText)
        if due.isEmpty {
            swap(&due, &others)
            dueFarKeys = Set(due.map { entries[$0.index].key })
        }
        let waitsFar = !due.isEmpty
        let takesNearBlocksAlone = !taken.isEmpty && waitsFar && !lastJobTookNearBlocksAlone
        if !takesNearBlocksAlone, waitsFar {
            let share = (mostPendingText + Self.maximumJobCount - 1) / Self.maximumJobCount
            let budget = max(Self.jobBudget, share)
            if farText <= budget {
                taken += (due + others).map { ($0.index, $0.unit) }
            } else {
                let first = Self.nearest(due, reaching: budget, step: screen)
                taken += first.blocks
                if first.text < budget {
                    let rest = budget - first.text
                    taken += Self.nearest(others, reaching: rest, step: screen).blocks
                }
            }
        }
        for block in taken {
            let key = entries[block.index].key
            pending[key] = nil
            dueFarKeys.remove(key)
        }
        lastJobTookNearBlocksAlone = takesNearBlocksAlone
        if pending.isEmpty {
            pending = [:]
            dueFarKeys = []
            mostPendingText = 0
        }
        return taken
    }

    /// The most blocks in the group at the edge of a job's budget that the job sorts by their
    /// distance.
    ///
    /// Blocks that a change adds after the first layout have no height until a job lays them
    /// out, so a large addition puts them all at one distance.
    private static let largestSortedGroup = 64

    /// Returns the blocks nearest to the visible area until their text reaches a budget.
    ///
    /// The method groups the blocks by their distance in steps of a screen, or of a 1,024th of
    /// the largest distance if that is more. It takes whole groups, nearest first, and then the
    /// blocks of the next group by their distance, the earlier block first when two are as far,
    /// until the text reaches the budget. If that group holds more than ``largestSortedGroup``
    /// blocks, it takes the whole group instead. Its time thus grows linearly with the number of
    /// blocks.
    ///
    /// - Parameters:
    ///   - blocks: The blocks to choose from, in any order.
    ///   - budget: The text in half ems that the blocks reach together. The block that reaches
    ///     it is the last one taken.
    ///   - step: The height of the visible area in points.
    /// - Returns: The blocks taken, in no particular order, and their text in half ems.
    private static func nearest(
        _ blocks: [FarBlock],
        reaching budget: Int,
        step: CGFloat
    ) -> (blocks: [(index: Int, unit: Int)], text: Int) {
        guard let farthest = blocks.map(\.distance).max() else {
            return ([], 0)
        }
        let groupCount = 1_024
        let height = max(step, farthest / CGFloat(groupCount), 1)
        let group = { (block: FarBlock) in min(groupCount, Int(block.distance / height)) }
        var groupTexts = [Int](repeating: 0, count: groupCount + 1)
        for block in blocks {
            groupTexts[group(block)] += block.size
        }
        var edge = 0
        var text = 0
        while edge < groupCount, text + groupTexts[edge] < budget {
            text += groupTexts[edge]
            edge += 1
        }
        var taken: [(index: Int, unit: Int)] = []
        var edgeBlocks: [FarBlock] = []
        for block in blocks {
            let blockGroup = group(block)
            if blockGroup < edge {
                taken.append((block.index, block.unit))
            } else if blockGroup == edge {
                edgeBlocks.append(block)
            }
        }
        guard edgeBlocks.count <= largestSortedGroup else {
            taken += edgeBlocks.map { ($0.index, $0.unit) }
            return (taken, text + edgeBlocks.reduce(0) { $0 + $1.size })
        }
        edgeBlocks.sort { ($0.distance, $0.index) < ($1.distance, $1.index) }
        for block in edgeBlocks {
            guard text < budget else {
                break
            }
            text += block.size
            taken.append((block.index, block.unit))
        }
        return (taken, text)
    }

    private func finish(_ results: consuming [LaidOutBlock], generation: UInt64) {
        job = nil
        isLayingOut = false
        isRunningJobWithWork = false
        install(consume results, generation: generation)
        startJob()
        resumeIdleWaiters()
    }

    /// Puts the results of a job in place, unless the blocks changed generation since it started.
    private func install(_ results: consuming [LaidOutBlock], generation: UInt64) {
        guard generation == layoutGeneration else {
            Self.release(consume results)
            return
        }
        let anchorLocation = locateAnchor()
        var firstMoved = entries.count
        var dropped: [any UnitLayout] = []
        for result in results {
            guard let index = positions[result.key], entries[index].version == result.version
            else {
                dropped += result.units.map(\.layout)
                continue
            }
            dropped += install(result, at: index)
            firstMoved = min(firstMoved, index)
        }
        restack(from: firstMoved)
        report(anchorLocation)
        Self.release(consume dropped)
    }

    /// Puts a block's new units in place after the units it keeps, and before those that did not
    /// change.
    ///
    /// The result is in the latest style. A result that the block already shows, or an older one,
    /// changes nothing. Neither does one that stopped before the end of its units if the block has
    /// fewer units now, as after an edit that turned a list into a paragraph. If the units that the
    /// result builds on are gone, the block lays out again whole. If the block's units are in an
    /// earlier style, the result replaces them all, even when a view laid them out from the same
    /// revision while the job ran.
    ///
    /// - Returns: The layouts that the block no longer shows, and the layouts of the result that
    ///   it does not show. The caller releases them with `release(_:)`.
    private func install(_ result: consuming LaidOutBlock, at index: Int) -> [any UnitLayout] {
        guard !entries[index].isCustom, result.revision >= entries[index].firstShownRevision,
            result.isComplete
                || result.firstUnit + result.units.count <= entries[index].plan.count
        else {
            return result.units.map(\.layout)
        }
        if let shown = entries[index].laidOutRevision,
            result.revision < shown
                || (result.revision == shown && !entries[index].isPartial
                    && styleReference(of: entries[index]) === styleReference)
        {
            return result.units.map(\.layout)
        }
        guard let kept = keptUnitCount(for: result, at: index) else {
            pending[result.key] = 0
            return result.units.map(\.layout)
        }
        let firstShown = kept - result.firstUnit
        let end = result.keepsUnitsAfter ? kept + result.units.count : entries[index].units.count
        let removed = entries[index].units[kept..<end].map(\.layout)
        let dropped = removed + result.units.prefix(firstShown).map(\.layout)
        let added = result.units.dropFirst(firstShown).map { unit in
            defer { nextSerial += 1 }
            return Unit(
                serial: nextSerial,
                shown: unit.shown,
                layout: unit.layout,
                lineRuns: unit.lineRuns
            )
        }
        entries[index].units.replaceSubrange(kept..<end, with: added)
        entries[index].stackUnits(from: max(1, kept))
        measureUnits(at: index, adding: added, removing: removed)
        entries[index].firstUnitIndex = 0
        entries[index].laidOutRevision = result.revision
        entries[index].keepTable(
            result.table,
            style: styleReference,
            changedFrom: result.revision == entries[index].revision ? nil : pending[result.key] ?? 0
        )
        entries[index].unitsStyle = styleReference
        entries[index].unitsWidth = width
        entries[index].unitsCardInsets = result.cardInsets
        entries[index].isPartial = !result.isComplete
        if result.isComplete {
            entries[index].estimate = 0
            if result.revision == entries[index].revision {
                pending[result.key] = nil
            }
        } else {
            let next = result.firstUnit + result.units.count
            entries[index].estimate = estimateHeight(
                of: entries[index],
                units: next..<entries[index].plan.count
            )
            pending[result.key] = min(pending[result.key] ?? next, next)
        }
        hasLaidOut = true
        return dropped
    }

    /// Returns how many of a block's units stay in front of a result's units, or `nil` when the
    /// result does not fit after them.
    ///
    /// A result of the revision that the block shows only adds the units that the block lacks. A
    /// block whose first units are missing, whose units are in an earlier style, or whose table has
    /// other columns takes only a whole result. A result that keeps the units after it fits only if
    /// it is complete and the block still shows the units that it was made for.
    private func keptUnitCount(for result: LaidOutBlock, at index: Int) -> Int? {
        let laidOutRevision = entries[index].laidOutRevision
        let unitCount = entries[index].units.count
        if result.keepsUnitsAfter {
            let fits =
                result.isComplete && result.previousRevision == laidOutRevision
                && showsEveryUnit(entries[index])
            return fits ? result.firstUnit : nil
        }
        guard entries[index].firstUnitIndex == 0,
            styleReference(of: entries[index]) === styleReference,
            result.revision != laidOutRevision
                || result.table?.columns == entries[index].table?.columns
        else {
            return result.firstUnit == 0 ? 0 : nil
        }
        let kept: Int
        if result.revision == laidOutRevision {
            kept = unitCount
        } else if result.previousRevision == laidOutRevision || result.firstUnit == 0 {
            kept = result.firstUnit
        } else {
            return nil
        }
        guard result.firstUnit <= kept, kept <= unitCount else {
            return nil
        }
        return kept
    }

    /// Lays out each block from its first changed unit, and stops after the current unit once the
    /// task is canceled.
    @concurrent
    private nonisolated static func layout(
        _ work: [Work],
        width: CGFloat,
        style: CoreLayoutStyle
    ) async -> sending [LaidOutBlock] {
        var results: [LaidOutBlock] = []
        for block in work {
            guard !Task.isCancelled else {
                break
            }
            results.append(layout(block, width: width, style: style) { _ in !Task.isCancelled })
        }
        return results
    }

    /// Lays out each block from its first unit until its units reach a height in points.
    @concurrent
    private nonisolated static func layout(
        _ work: [(work: Work, height: CGFloat)],
        width: CGFloat,
        style: CoreLayoutStyle
    ) async -> sending [LaidOutBlock] {
        work.map { item in
            layout(item.work, width: width, style: style) { $0 < item.height }
        }
    }

    /// Lays out the units of a block from the first changed one, while `shouldContinue` returns
    /// `true` for the bottom of the units so far and the next unit holds at most
    /// `maximumUnitLength` UTF-16 code units of source.
    ///
    /// If `unitAbove` is not `nil`, the units follow it, and the bottom counts from its top, so
    /// the distance to the first unit counts as ``distance(from:to:)`` places it.
    ///
    /// A table measures its changed rows first. If a frame waits for a long table, the columns fit
    /// some of the rows, and the result is not complete even when it holds every row. With a
    /// `maximumUnitLength`, the layout of a table also stops once the frame has laid out
    /// ``TableLayout/largestFrameRowCount`` rows of it, and the next frame or job goes on from
    /// there. The `frameRowCount` rows that the frame laid out before count too. The layout stops
    /// before a row that the columns have no room for as well, which only a job can lay out.
    ///
    /// While a table measures its rows, it asks `shouldContinue` about a bottom of minus infinity,
    /// so that a deadline or a canceled task stops it and the height that a view shows does not.
    private nonisolated static func layout(
        _ work: Work,
        width: CGFloat,
        style: CoreLayoutStyle,
        maximumUnitLength: Int = .max,
        frameRowCount: Int = 0,
        after unitAbove: (any UnitLayout)? = nil,
        while shouldContinue: (_ bottom: CGFloat) -> Bool = { _ in true }
    ) -> LaidOutBlock {
        var units: [LaidOutUnit] = []
        guard work.units.first.map({ $0.sourceLength <= maximumUnitLength }) ?? true else {
            return LaidOutBlock(work, firstUnit: work.firstUnit, units: [], table: nil)
        }
        var table = tableLayout(
            of: work,
            width: width,
            style: style,
            showingEnd: false
        ) {
            shouldContinue(-.infinity)
        }
        guard work.table == nil || table != nil else {
            return LaidOutBlock(work, firstUnit: work.firstUnit, units: [], table: nil)
        }
        var first = work.firstUnit
        if let shown = work.table?.shownColumns, shown != table?.measured.columns {
            first = 0
        }
        let largestCount =
            maximumUnitLength == .max
            ? .max : table.map { $0.largestFrameRowCount - frameRowCount } ?? .max
        var offset: CGFloat = 0
        while first + units.count < work.endUnit, units.count < largestCount,
            units.last.map({ shouldContinue(offset + $0.layout.height) }) ?? true,
            work.unit(first + units.count).sourceLength <= maximumUnitLength,
            table?.hasRoom(forRow: first + units.count) ?? true
        {
            let unit = layoutUnit(
                first + units.count,
                of: work,
                table: table,
                width: width,
                style: style
            )
            if let previous = units.last?.layout ?? unitAbove {
                offset += Self.distance(from: previous, to: unit.layout)
            }
            units.append(unit)
        }
        return LaidOutBlock(work, firstUnit: first, units: units, table: table)
    }

    /// Lays out the units of a block from the last one toward the first, while `shouldContinue`
    /// returns `true` for the height of the units so far and the next unit holds at most
    /// `maximumUnitLength` UTF-16 code units of source.
    ///
    /// The height reaches from the top of the units so far to the top of `unitBelow`, the unit
    /// below them. If `unitBelow` is `nil`, no unit follows, and the height reaches to the bottom
    /// of the work's last unit. The layout of a table also stops once the frame has laid out
    /// ``TableLayout/largestFrameRowCount`` rows of it, with the `frameRowCount` rows that it laid
    /// out before, and at a row that the columns have no room for.
    private nonisolated static func layoutBackward(
        _ work: Work,
        width: CGFloat,
        style: CoreLayoutStyle,
        maximumUnitLength: Int,
        frameRowCount: Int,
        unitBelow: (any UnitLayout)?,
        while shouldContinue: (_ height: CGFloat) -> Bool
    ) -> LaidOutBlock {
        var units: [LaidOutUnit] = []
        var first = work.endUnit
        guard work.units.last.map({ $0.sourceLength <= maximumUnitLength }) ?? true else {
            return LaidOutBlock(work, firstUnit: first, units: [], table: nil)
        }
        var table = tableLayout(
            of: work,
            width: width,
            style: style,
            showingEnd: true
        )
        guard work.table == nil || table != nil else {
            return LaidOutBlock(work, firstUnit: first, units: [], table: nil)
        }
        let largestCount = table.map { $0.largestFrameRowCount - frameRowCount } ?? .max
        var height: CGFloat = 0
        var below = unitBelow
        while first > work.firstUnit, units.count < largestCount, shouldContinue(height),
            work.unit(first - 1).sourceLength <= maximumUnitLength,
            table?.hasRoom(forRow: first - 1) ?? true
        {
            first -= 1
            let unit = layoutUnit(first, of: work, table: table, width: width, style: style)
            height += below.map { distance(from: unit.layout, to: $0) } ?? unit.layout.height
            below = unit.layout
            units.append(unit)
        }
        units.reverse()
        return LaidOutBlock(work, firstUnit: first, units: units, table: table)
    }

    /// Finds the columns of a table, as the work's ``Work/tableMeasuring`` says.
    ///
    /// An estimate measures as many rows as one line of text in each of them would need to fill the
    /// height, from the first row of the work on or up to its last one.
    ///
    /// The text of a table in a quote looks as ``LayoutStyle/quotingTables()`` describes.
    ///
    /// - Returns: `nil` for a block other than a table, for a long table that the work leaves to a
    ///   later layout, for one whose header row alone is too long for a frame, and when
    ///   `shouldContinue` returns `false` before a row.
    private nonisolated static func tableLayout(
        of work: Work,
        width: CGFloat,
        style: CoreLayoutStyle,
        showingEnd: Bool,
        while shouldContinue: () -> Bool = { true }
    ) -> TableLayout? {
        guard let table = work.table else {
            return nil
        }
        let style =
            work.cardInsets.quoteRules.isEmpty
            ? style : CoreLayoutStyle(style.style.quotingTables())
        var shown: [Int]?
        if case .rows(let height) = work.tableMeasuring {
            let padding = style.style.table.cellPadding
            let lineHeight = style.style.tableText.font.lineHeight
            let rowHeight = lineHeight + padding.top + padding.bottom
            let mostRows = min(height / max(1, rowHeight), CGFloat(largestSampledScreen))
            let rows = work.firstUnit..<work.endUnit
            let count = Int(max(0, mostRows).rounded(.up))
            shown = showingEnd ? rows.suffix(count).reversed() : Array(rows.prefix(count))
        }
        return TableLayout(
            units: table.rows,
            earlier: table.measured,
            room: table.room,
            style: style,
            sourceFormulas: work.sourceFormulas,
            showing: shown,
            maximumRowLength: work.tableMeasuring == .everyRow ? nil : largestSynchronousUnit,
            while: shouldContinue
        )
    }

    /// Returns the distance in points from the top of a unit of a block to the top of the unit
    /// after it.
    ///
    /// The distance is the upper unit's ``UnitLayout/advance`` and the lower unit's
    /// ``UnitLayout/leadingSpacing``. When the ink of either of them can leave its line, it grows by
    /// whole points where the lower unit's ink would reach more than 1/64 point into the upper
    /// unit's ink, as ``CoreBlockLayout`` keeps the ink of its paragraphs apart. Only the ink in
    /// their ``UnitLayout/clearInkExtent`` counts. Two rows of a table keep their distance.
    nonisolated static func distance(
        from upper: any UnitLayout,
        to lower: any UnitLayout
    ) -> CGFloat {
        let distance = upper.advance + lower.leadingSpacing
        return distance + inkClearance(from: upper, to: lower, distance: distance)
    }

    /// Returns the whole points that a unit moves down by so that its ink stays clear of the ink
    /// of the unit above it, as ``distance(from:to:)`` describes.
    ///
    /// - Parameters:
    ///   - upper: The unit above.
    ///   - lower: The unit that moves.
    ///   - distance: The distance in points from the top of the upper unit to the top of the
    ///     lower one before the move.
    /// - Returns: 0 when the ink of neither unit can leave its line, when either has no ink to keep
    ///   clear of, or when the ink keeps apart already.
    private nonisolated static func inkClearance(
        from upper: any UnitLayout,
        to lower: any UnitLayout,
        distance: CGFloat
    ) -> CGFloat {
        guard upper.inkCanLeaveItsLine || lower.inkCanLeaveItsLine,
            let upperInk = upper.clearInkExtent,
            let lowerInk = lower.clearInkExtent
        else {
            return 0
        }
        return clearance(overlap: upperInk.upperBound - (distance + lowerInk.lowerBound))
    }

    /// The most in points that drawing can move the ink of a line down.
    ///
    /// Drawing puts a line on the next whole pixel, which lies up to half a point lower at 2 pixels
    /// per point.
    nonisolated static let drawingShift: CGFloat = 0.5

    /// How far a line's box may lie outside a tile for it to draw the line, in points, because a
    /// line's ink can reach past its box.
    nonisolated static let lineReach: CGFloat = 48

    /// Returns the whole points that end an overlap of ink, which may be up to
    /// ``CoreBlockLayout/inkTolerance`` deep, or 0 when the ink does not overlap.
    private nonisolated static func clearance(overlap: CGFloat) -> CGFloat {
        let tolerance = CoreBlockLayout.inkTolerance
        return overlap > tolerance ? (overlap - tolerance).rounded(.up) : 0
    }

    /// Lays out a unit that is not a table row with the core.
    ///
    /// The text gives up its look while the core refuses it, as
    /// ``CoreFontState/simplifyingOnFailure(_:)`` describes. Text that the core still refuses takes
    /// no room.
    @inline(never)
    private nonisolated static func coreLayout(
        of records: UnitRecords,
        width: CGFloat,
        style: CoreLayoutStyle,
        inset: CGFloat = 0,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0,
        sourceFormulas: Set<UInt32> = [],
        imageRenderer: ImageRenderer? = nil
    ) -> CoreBlockLayout {
        CoreFontState.simplifyingOnFailure { fonts, simplification in
            try CoreBlockLayout(
                records: records,
                style: style,
                width: width,
                fonts: fonts,
                inset: inset,
                codeColors: codeColors,
                firstCodeLine: firstCodeLine,
                sourceFormulas: sourceFormulas,
                imageRenderer: imageRenderer,
                simplification: simplification
            )
        } ?? CoreBlockLayout(emptyWithWidth: width)
    }

    /// Lays out the unit at an index in a block, in the columns of `table` if it is a table row.
    private nonisolated static func layoutUnit(
        _ index: Int,
        of work: Work,
        table: TableLayout?,
        width: CGFloat,
        style: CoreLayoutStyle
    ) -> LaidOutUnit {
        let unit = work.unit(index)
        if let table {
            let height =
                work.table?.minimumHeight(ofRow: index, in: table.measured.columns) ?? 0
            let row = table.row(index, minimumHeight: height)
            if work.preparesDrawing {
                row.prepareForDrawing()
            }
            return (unit, row, [row.lines.indices])
        }
        let layout = coreLayout(
            of: unit.records,
            width: width - work.cardInsets.right,
            style: style,
            inset: work.cardInsets.left,
            codeColors: work.codeColors,
            firstCodeLine: index * LayoutUnits.linesPerUnit,
            sourceFormulas: work.sourceFormulas,
            imageRenderer: work.imageRenderer
        )
        if work.preparesDrawing {
            layout.prepareForDrawing()
        }
        return (unit, layout, layout.lineRuns(upTo: maximumTileHeight))
    }

    /// Calls the code highlighter for a code block if lines of the block ended since the last
    /// call, or marks the block for another call once the running one returns.
    ///
    /// A block whose colors another view shared takes those and needs no call.
    private func highlightIfNeeded(at index: Int) {
        guard let codeHighlighter, entries[index].plan.rootKind == .code,
            entries[index].showsCodeColors,
            highlightsLongCode
                || entries[index].plan.codeSize.length <= RecentCodeColors.maximumCodeLength
        else {
            return
        }
        let counts = entries[index].plan.codeLineCounts
        let lines = isComplete ? counts.all : counts.ended
        guard lines != entries[index].highlightedLines ?? 0,
            !takeRecentColors(at: index, lineCount: lines, from: codeHighlighter)
        else {
            return
        }
        guard !entries[index].isHighlighting else {
            entries[index].needsHighlight = true
            return
        }
        entries[index].highlightedLines = lines
        entries[index].coloredCode = nil
        entries[index].isHighlighting = true
        runningHighlights += 1
        let entry = entries[index]
        let request = HighlightRequest(
            units: lines > 0 ? entry.plan.units(from: 0) : [],
            lineCount: lines,
            language: entry.plan.codeLanguage,
            previous: entry.codeColors
        )
        let key = entry.key
        let version = entry.version
        let generation = entry.colorGeneration
        schedule { [weak self] in
            guard let self else {
                return
            }
            guard isCurrent(key: key, version: version, generation: generation) else {
                skipHighlight(key: key, version: version)
                return
            }
            Task { [weak self] in
                let result = await Self.highlight(request, with: codeHighlighter)
                self?.finishHighlight(result, key: key, version: version, generation: generation)
            }
        }
    }

    /// Gives a finished block without colors those that another view shared for the same code.
    ///
    /// - Returns: Whether the block has the colors now.
    private func takeRecentColors(
        at index: Int,
        lineCount: Int,
        from highlighter: CodeHighlighter
    ) -> Bool {
        let plan = entries[index].plan
        guard let recentCodeColors, isFinished(at: index), lineCount == plan.codeLineCounts.all,
            entries[index].highlightedLines == nil
        else {
            return false
        }
        let colors = recentCodeColors.colors(from: highlighter, size: plan.codeSize) {
            MarkdownCode(
                text: plan.codeLines(0..<lineCount).joined(separator: "\n"),
                language: plan.codeLanguage
            )
        }
        guard let colors else {
            return false
        }
        entries[index].highlightedLines = lineCount
        entries[index].needsHighlight = false
        entries[index].codeColors = colors
        colorsDidChange(at: index, fromLine: 0)
        return true
    }

    /// Shares the colors of a block with other views if its code is final and the highlighter
    /// received all of it.
    private func shareColorsIfFinished(at index: Int) {
        let entry = entries[index]
        guard let code = entry.coloredCode, isFinished(at: index),
            entry.highlightedLines == entry.plan.codeLineCounts.all, let codeHighlighter
        else {
            return
        }
        entries[index].coloredCode = nil
        recentCodeColors?.keep(
            entry.codeColors,
            of: code,
            size: entry.plan.codeSize,
            from: codeHighlighter
        )
    }

    /// Returns whether a later block or the end of the document closed a block.
    private func isFinished(at index: Int) -> Bool {
        index < blockCount - 1 || isComplete
    }

    /// Returns whether a block still holds the code and the highlighter of a call that has not
    /// started yet.
    ///
    /// A view that sets another highlighter and then shows another document in the same update
    /// would otherwise send the earlier document's code to the new highlighter.
    private func isCurrent(key: Key, version: UInt64, generation: UInt64) -> Bool {
        guard let index = positions[key], entries[index].version == version else {
            return false
        }
        return entries[index].colorGeneration == generation
    }

    /// Ends a call that did not start because its block changed, and calls the highlighter again
    /// for the block if it still needs a call.
    private func skipHighlight(key: Key, version: UInt64) {
        runningHighlights -= 1
        defer { resumeIdleWaiters() }
        guard let index = positions[key], entries[index].version == version else {
            return
        }
        entries[index].isHighlighting = false
        entries[index].needsHighlight = false
        highlightIfNeeded(at: index)
        startJob()
    }

    /// Shows the colors of a highlighter call, then waits as long as the call took before the
    /// block may call the highlighter again.
    private func finishHighlight(
        _ result: HighlightResult,
        key: Key,
        version: UInt64,
        generation: UInt64
    ) {
        guard let index = positions[key], entries[index].version == version else {
            runningHighlights -= 1
            resumeIdleWaiters()
            return
        }
        if generation == entries[index].colorGeneration {
            entries[index].codeColors = result.colors
            entries[index].coloredCode = result.code
            shareColorsIfFinished(at: index)
            if let line = result.firstChange {
                colorsDidChange(at: index, fromLine: line)
                startJob()
            }
        }
        let pause = pause
        Task { [weak self] in
            await pause(result.duration)
            self?.finishPause(key: key, version: version)
        }
    }

    /// Calls the highlighter again after the wait that follows a call, if more lines of the block
    /// ended in the meantime or the block dropped its colors.
    private func finishPause(key: Key, version: UInt64) {
        runningHighlights -= 1
        defer { resumeIdleWaiters() }
        guard let index = positions[key], entries[index].version == version else {
            return
        }
        entries[index].isHighlighting = false
        if entries[index].needsHighlight {
            entries[index].needsHighlight = false
            highlightIfNeeded(at: index)
            startJob()
        }
    }

    /// Invalidates a block's layout from one of its units, after something other than its records
    /// changed, such as its colors.
    ///
    /// The next job lays the block out again from that unit or from an earlier one.
    private func invalidateLayout(at index: Int, fromUnit unit: Int) {
        let entry = entries[index]
        guard !entry.isCustom else {
            return
        }
        let first = entry.firstUnitIndex == 0 ? min(unit, entry.units.count) : 0
        entries[index].revision += 1
        pending[entry.key] = min(pending[entry.key] ?? first, first)
    }

    /// Returns the colors of the first lines of a code block.
    @concurrent
    private nonisolated static func highlight(
        _ request: HighlightRequest,
        with highlighter: CodeHighlighter
    ) async -> HighlightResult {
        let clock = ContinuousClock()
        let start = clock.now
        var lines: [String] = []
        for unit in request.units where lines.count < request.lineCount {
            lines.append(contentsOf: unit.codeLines())
        }
        if lines.count > request.lineCount {
            lines.removeSubrange(request.lineCount...)
        }
        var code: RecentCodeColors.Code?
        var colors = CodeColors()
        if !lines.isEmpty {
            let text = lines.joined(separator: "\n")
            let received = MarkdownCode(text: text, language: request.language)
            colors = CodeColors(highlighter.highlights(for: received), lines: lines, text: text)
            code = RecentCodeColors.Code(received, colors: colors)
        }
        let firstChange = colors.firstDifference(from: request.previous)
        return HighlightResult(
            code: code,
            colors: colors,
            firstChange: firstChange,
            duration: clock.now - start
        )
    }

    /// Returns where the anchor is, so that a change can keep the content there in place.
    ///
    /// If the anchor lies in estimated space, it follows the first laid-out text or renderer's
    /// view below it that the visible area shows. That space is a block without laid-out units,
    /// the estimated end of a block, or the space above a block whose top is estimated. Blocks
    /// that get their heights above that text then grow or shrink at their top, so the text in
    /// view does not move.
    ///
    /// - Parameter visibleBottom: The bottom of the visible area, in points from the top of the
    ///   document. Without it, the visible area ends ``visibleHeight`` below the anchor.
    /// - Returns: The place of the anchor, or `nil` if the anchor is at the top of the document or
    ///   above it.
    private func locateAnchor(visibleBottom: CGFloat? = nil) -> AnchorLocation? {
        guard anchor > 0 else {
            return nil
        }
        guard anchor < height else {
            return .below(height: height)
        }
        if let anchorInUnitPart, case let .insidePart(y, _, _, _, _) = anchorInUnitPart,
            y == anchor, awaitsUnit(of: anchorInUnitPart)
        {
            return anchorInUnitPart
        }
        if let location = locateAnchorInInkOutsideBox() {
            return location
        }
        let index = entries.partitioningIndex { contentBottom(of: $0) > anchor }
        guard index < entries.count else {
            return .below(height: height)
        }
        let entry = entries[index]
        let bottom = visibleBottom ?? anchor + visibleHeight
        guard anchor >= entry.top else {
            let hasEstimatedTop = entry.units.isEmpty || entry.firstUnitIndex > 0
            if !entry.isCustom, hasEstimatedTop,
                let text = locateAnchor(aboveTextFrom: index, before: bottom)
            {
                return text
            }
            return .aboveText(
                y: anchor,
                key: entry.key,
                version: entry.version,
                distanceBelowPadding: anchor - entry.top + padding(of: entry).top
            )
        }
        let unit = entry.units.partitioningIndex {
            entry.top + $0.offset + $0.layout.height > anchor
        }
        if !entry.isCustom, unit == entry.units.count,
            let text = locateAnchor(aboveTextFrom: index + 1, before: bottom)
        {
            return text
        }
        let unitTop = unit < entry.units.count ? entry.units[unit].offset : 0
        return .inside(
            y: anchor,
            key: entry.key,
            version: entry.version,
            unit: unit < entry.units.count ? entry.firstUnitIndex + unit : nil,
            distanceBelowUnit: anchor - entry.top - unitTop,
            distanceBelowBlock: anchor - entry.top,
            isInInk: false
        )
    }

    /// Returns where the anchor is, as a part of the height of the unit that holds it, or the
    /// place that ``locateAnchor(visibleBottom:)`` gives if no laid-out unit does or the latest
    /// records of the block have no such unit.
    private func locateAnchorInUnitPart() -> AnchorLocation? {
        let location = locateAnchor()
        guard case let .inside(y, key, version, unit?, distance, _, _) = location,
            let index = positions[key], unit < entries[index].plan.count
        else {
            return location
        }
        let height = entries[index].units[unit - entries[index].firstUnitIndex].layout.height
        let part = height > 0 ? min(max(distance / height, 0), 1) : 0
        return .insidePart(y: y, key: key, version: version, unit: unit, part: part)
    }

    /// Returns whether an anchor in a part of a unit waits for the unit's layout at the document's
    /// width.
    private func awaitsUnit(of location: AnchorLocation) -> Bool {
        guard case let .insidePart(_, key, version, unit, _) = location,
            let index = positions[key], entries[index].version == version,
            unit < entries[index].plan.count
        else {
            return false
        }
        let entry = entries[index]
        return entry.unitsWidth != width
            || !entry.units.indices.contains(unit - entry.firstUnitIndex)
    }

    /// Returns the place of the anchor in a laid-out unit whose ink reaches above or below its box
    /// to the anchor, if that ink holds the anchor.
    ///
    /// Of the units whose box or ink reaches the anchor, the anchor belongs to the one that
    /// ``PlacedUnit/upperUnitHolds(_:upper:lower:)`` gives it to, as a point there finds a link of
    /// that unit. When the anchor lies outside the box of that unit, it lies in ink that the core
    /// lets reach past the units and blocks around the unit. The anchor then keeps its distance to
    /// the unit while they change, because the document places them clear of the unit's ink.
    private func locateAnchorInInkOutsideBox() -> AnchorLocation? {
        guard inkReach.above > 0 || inkReach.below > 0 else {
            return nil
        }
        var owner: PlacedUnit?
        for unit in units(drawingIn: CGRect(x: 0, y: anchor, width: 0, height: 0)) {
            if let upper = owner, PlacedUnit.upperUnitHolds(anchor, upper: upper, lower: unit) {
                continue
            }
            owner = unit
        }
        guard let owner, anchor < owner.top || anchor >= owner.top + owner.layout.height,
            let index = entryIndex(of: owner.id)
        else {
            return nil
        }
        let entry = entries[index]
        return .inside(
            y: anchor,
            key: entry.key,
            version: entry.version,
            unit: owner.id.index,
            distanceBelowUnit: anchor - owner.top,
            distanceBelowBlock: anchor - entry.top,
            isInInk: true
        )
    }

    /// Returns the place of the anchor above the first laid-out text or renderer's view from a
    /// block on, if that text's box or ink or the view starts above the bottom of the visible
    /// area.
    ///
    /// The blocks before that text have no laid-out units. The ink of later units never rises into
    /// such a block, because the document places those units clear of it.
    private func locateAnchor(aboveTextFrom start: Int, before bottom: CGFloat) -> AnchorLocation? {
        var index = start
        while index < entries.count, entries[index].top - inkReach.above < bottom {
            let entry = entries[index]
            if let first = entry.units.first {
                let rise = min(0, first.layout.verticalInkExtent?.lowerBound ?? 0)
                guard entry.top + first.offset + rise < bottom else {
                    return nil
                }
                return .inside(
                    y: anchor,
                    key: entry.key,
                    version: entry.version,
                    unit: entry.firstUnitIndex,
                    distanceBelowUnit: anchor - entry.top - first.offset,
                    distanceBelowBlock: anchor - entry.top,
                    isInInk: false
                )
            }
            guard entry.top < bottom else {
                return nil
            }
            if entry.isCustom {
                return .aboveText(
                    y: anchor,
                    key: entry.key,
                    version: entry.version,
                    distanceBelowPadding: anchor - entry.top + padding(of: entry).top
                )
            }
            index += 1
        }
        return nil
    }

    private func report(_ location: AnchorLocation?) {
        var shift: CGFloat = 0
        switch location {
        case nil:
            break
        case let .below(oldHeight):
            shift = height - oldHeight
        case let .aboveText(y, key, version, distanceBelowPadding):
            guard let index = positions[key], entries[index].version == version else {
                break
            }
            let entry = entries[index]
            shift = entry.top - padding(of: entry).top + distanceBelowPadding - y
        case let .insidePart(y, key, version, unit, part):
            guard let index = positions[key], entries[index].version == version,
                unit < entries[index].plan.count
            else {
                break
            }
            let entry = entries[index]
            if let placed = entry.units[safe: unit - entry.firstUnitIndex] {
                shift = entry.top + placed.offset + part * placed.layout.height - y
            } else {
                let top = unitTop(unit, ofEntryAt: index)
                let height = unitTop(unit + 1, ofEntryAt: index) - top
                shift = entry.top + top + part * height - y
            }
        case let .inside(y, key, version, unit, distanceBelowUnit, distanceBelowBlock, isInInk):
            guard let index = positions[key], entries[index].version == version else {
                break
            }
            let entry = entries[index]
            if let unit, entry.units.indices.contains(unit - entry.firstUnitIndex) {
                let placed = entry.units[unit - entry.firstUnitIndex]
                let ink = placed.layout.verticalInkExtent
                let reach = max(placed.layout.height, ink?.upperBound ?? 0)
                let rise = isInInk ? min(0, ink?.lowerBound ?? 0) : distanceBelowUnit
                shift = entry.top + placed.offset + min(max(distanceBelowUnit, rise), reach) - y
            } else {
                shift = entry.top + min(distanceBelowBlock, entry.height) - y
            }
        }
        anchor += shift
        anchorInUnitPart = nil
        if case let .insidePart(_, key, version, unit, part) = location {
            let moved = AnchorLocation.insidePart(
                y: anchor,
                key: key,
                version: version,
                unit: unit,
                part: part
            )
            anchorInUnitPart = awaitsUnit(of: moved) ? moved : nil
        }
        if location?.isInText == true {
            pixelOrigin += shift
        }
        notifyChange(shift)
        reportHeightChange()
    }

    /// Calls ``onHeightChange`` if ``height`` differs from the height it last reported.
    private func reportHeightChange() {
        let height = height
        guard height != reportedHeight else {
            return
        }
        let oldHeight = reportedHeight
        reportedHeight = height
        onHeightChange?(oldHeight)
    }
}

extension DocumentLayout {
    /// Starts, keeps or drops the views of renderers for the code blocks that a change can
    /// close or alter.
    ///
    /// Every block above the last one has already closed, unless its records changed. A change can
    /// therefore close only the blocks it changed and the block that was last before it. If the
    /// change replaced the blocks or completed the document, every block can close.
    ///
    /// - Parameters:
    ///   - ids: The ids of the blocks whose records changed.
    ///   - lastBlock: The key of the last block before the change, or `nil` if the document had
    ///     none.
    ///   - all: Whether every block can have closed or changed.
    /// - Returns: The index of the first code block whose height can have changed, or the number
    ///   of entries if none can.
    private func updateCustomBlocks(
        changed ids: some Collection<UInt64>,
        lastBlock: Key?,
        all: Bool
    ) -> Int {
        guard !codeBlockRenderers.isEmpty else {
            return entries.count
        }
        var indexes: Set<Int> = []
        if all {
            indexes = Set(0..<blockCount)
        } else {
            for key in ids.map({ Key(id: $0) }) + [lastBlock].compactMap(\.self) {
                if let index = positions[key], index < blockCount {
                    indexes.insert(index)
                }
            }
        }
        var first = entries.count
        for index in indexes {
            updateCustomBlock(at: index)
            if entries[index].plan.rootKind == .code {
                first = min(first, index)
            }
        }
        return first
    }

    /// Starts, keeps or drops the view that a renderer of the app draws for a block.
    ///
    /// A block that a later block or the end of the document closed stays closed. The first
    /// renderer that draws the block's language takes it, a closed renderer only once the block has
    /// closed.
    ///
    /// - Returns: Whether the block's height can have changed.
    @discardableResult
    private func updateCustomBlock(at index: Int) -> Bool {
        guard index < blockCount, entries[index].plan.rootKind == .code else {
            return dropCustomBlock(at: index)
        }
        let wasClosed = entries[index].isClosed
        if isFinished(at: index) {
            entries[index].isClosed = true
        }
        let language = entries[index].plan.codeLanguage
        var heightChanged = false
        if let custom = entries[index].custom {
            if custom.hasLanguage(language) {
                if !wasClosed, entries[index].isClosed, custom.isLive {
                    changedLiveBlocks.insert(entries[index].key)
                    scheduleLiveFrame()
                }
                return false
            }
            heightChanged = dropCustomBlock(at: index)
        }
        guard let renderer = codeBlockRenderers.first(where: { $0.drawsBlocks(in: language) })
        else {
            return heightChanged
        }
        let serial = nextSerial
        switch renderer.kind {
        case .closed:
            guard entries[index].isClosed else {
                return heightChanged
            }
            nextSerial += 1
            entries[index].custom = CustomBlock(
                serial: serial,
                renderer: renderer,
                language: language,
                content: .awaitingCode
            )
            joinCode(at: index)
            return heightChanged
        case .streaming:
            nextSerial += 1
            let code = MarkdownStreamingCode(language: language)
            entries[index].custom = CustomBlock(
                serial: serial,
                renderer: renderer,
                language: language,
                content: .streaming(code, renderer.makeView(code: code), .init())
            )
            dropUnits(at: index)
            buildLines(at: index)
            return true
        case .uiKit:
            nextSerial += 1
            entries[index].custom = CustomBlock(
                serial: serial,
                renderer: renderer,
                language: language,
                content: .uiKit
            )
            dropUnits(at: index)
            return true
        }
    }

    /// Drops the view that a renderer draws for a block, so that the built-in block draws the
    /// block again.
    ///
    /// - Returns: Whether the block's height can have changed.
    @discardableResult
    private func dropCustomBlock(at index: Int) -> Bool {
        guard entries[index].custom != nil else {
            return false
        }
        changedLiveBlocks.remove(entries[index].key)
        let wasCustom = entries[index].isCustom
        entries[index].custom = nil
        guard wasCustom else {
            return false
        }
        entries[index].estimate = estimateHeight(
            of: entries[index],
            units: 0..<entries[index].plan.count
        )
        invalidateLayout(at: index, fromUnit: 0)
        return true
    }

    /// Forgets a measurement of zero points once it no longer holds, so that the block shows
    /// what it showed before its view was first measured.
    ///
    /// The surface finds the views to measure by their area, and a block without height has
    /// none. A live block takes its estimated height and a closed block shows the built-in block
    /// until the view is measured again.
    ///
    /// - Returns: Whether the block's height changed.
    @discardableResult
    private func forgetEmptyMeasurement(at index: Int) -> Bool {
        guard let custom = entries[index].custom, custom.height == 0 else {
            return false
        }
        entries[index].custom?.height = nil
        entries[index].estimate = estimateHeight(
            of: entries[index],
            units: 0..<entries[index].plan.count
        )
        invalidateLayout(at: index, fromUnit: 0)
        return true
    }

    /// Lets go of a block's laid-out units once a renderer's view shows the block in their place, or
    /// before a part of a list or a quote turns from text into markers or a card, or back.
    ///
    /// The block keeps its version, so that VoiceOver keeps its place in it.
    private func dropUnits(at index: Int) {
        pending[entries[index].key] = nil
        let dropped = entries[index].units
        entries[index].units = []
        entries[index].unitsStyle = nil
        Self.release(consume dropped)
        measureUnits(at: index)
        entries[index].firstUnitIndex = 0
        entries[index].laidOutRevision = nil
        entries[index].unitsWidth = nil
        entries[index].isPartial = false
        let isLive = entries[index].custom?.isLive ?? false
        entries[index].estimate =
            isLive ? estimateHeight(of: entries[index], units: 0..<entries[index].plan.count) : 0
    }

    /// Brings a renderer's view up to date after a change to the records of its block.
    ///
    /// The records of a closed block do not change, so a change means that the block had not
    /// closed, and its view goes until the block closes again.
    private func customBlockDidChange(at index: Int, fromRecord record: Int) {
        guard let custom = entries[index].custom else {
            return
        }
        switch custom.content {
        case .awaitingCode, .closed:
            dropCustomBlock(at: index)
            entries[index].isClosed = false
        case .streaming:
            markLinesStale(at: index, from: entries[index].plan.codeLine(holding: record))
        case .uiKit:
            changedLiveBlocks.insert(entries[index].key)
            scheduleLiveFrame()
        }
        if entries[index].custom?.isLive == true {
            entries[index].estimate = estimateHeight(
                of: entries[index],
                units: 0..<entries[index].plan.count
            )
        }
    }

    /// Shows new highlighter colors of a block from one of its lines.
    private func colorsDidChange(at index: Int, fromLine line: Int) {
        if entries[index].isCustom {
            markLinesStale(at: index, from: line)
        } else {
            invalidateLayout(at: index, fromUnit: line / LayoutUnits.linesPerUnit)
        }
    }

    /// Joins the code of a closed block off the main actor, then has the renderer make its view.
    private func joinCode(at index: Int) {
        let entry = entries[index]
        guard let serial = entry.custom?.serial else {
            return
        }
        let units = entry.plan.units(from: 0)
        let lineCount = entry.plan.codeLineCounts.all
        let key = entry.key
        let version = entry.version
        runningCustomBuilds += 1
        schedule { [weak self] in
            Task { [weak self] in
                let text = await Self.joinCode(of: units, lineCount: lineCount)
                self?.finishCode(text, key: key, version: version, serial: serial)
            }
        }
    }

    private func finishCode(_ text: String, key: Key, version: UInt64, serial: UInt64) {
        runningCustomBuilds -= 1
        defer { resumeIdleWaiters() }
        guard let index = positions[key], entries[index].version == version,
            let custom = entries[index].custom, custom.serial == serial,
            case .awaitingCode = custom.content
        else {
            return
        }
        let code = MarkdownCode(text: text, language: custom.language)
        entries[index].custom?.content = .closed(custom.renderer.makeView(code: code))
        notifyChange(0)
        reportHeightChange()
    }

    /// Marks the lines of a streaming block from one of them as changed and builds them again.
    private func markLinesStale(at index: Int, from line: Int) {
        guard let custom = entries[index].custom,
            case .streaming(let code, let view, var lines) = custom.content
        else {
            return
        }
        lines.firstStaleLine = min(lines.firstStaleLine ?? line, line)
        entries[index].custom?.content = .streaming(code, view, lines)
        buildLines(at: index)
    }

    /// Builds the changed lines of a streaming block off the main actor, unless a build for the
    /// block runs already.
    private func buildLines(at index: Int) {
        guard let custom = entries[index].custom,
            case .streaming(let code, let view, var lines) = custom.content,
            let first = lines.firstStaleLine, !lines.isBuilding
        else {
            return
        }
        lines.firstStaleLine = nil
        lines.isBuilding = true
        entries[index].custom?.content = .streaming(code, view, lines)
        let plan = entries[index].plan
        let firstUnit = min(first / LayoutUnits.linesPerUnit, plan.count - 1)
        let units = plan.units(from: firstUnit)
        let lineCount = plan.codeLineCounts.all
        let colors = entries[index].codeColors.lines
        let style = CodeLineStyle(self.style.code)
        let key = entries[index].key
        let version = entries[index].version
        let serial = custom.serial
        runningCustomBuilds += 1
        schedule { [weak self] in
            Task { [weak self] in
                let built = await Self.makeLines(
                    of: units,
                    firstUnit: firstUnit,
                    from: first,
                    lineCount: lineCount,
                    colors: colors,
                    style: style
                )
                self?.finishLines(built, from: first, key: key, version: version, serial: serial)
            }
        }
    }

    private func finishLines(
        _ built: [MarkdownCodeLine],
        from first: Int,
        key: Key,
        version: UInt64,
        serial: UInt64
    ) {
        runningCustomBuilds -= 1
        defer { resumeIdleWaiters() }
        guard let index = positions[key], entries[index].version == version,
            let custom = entries[index].custom, custom.serial == serial,
            case .streaming(let code, let view, var lines) = custom.content
        else {
            return
        }
        lines.isBuilding = false
        if let pending = lines.pending, pending.first < first {
            let pendingEnd = pending.first + pending.lines.count
            if first <= pendingEnd {
                lines.pending = (
                    pending.first,
                    Array(pending.lines.prefix(first - pending.first)) + built
                )
            } else {
                lines.firstStaleLine = min(lines.firstStaleLine ?? pendingEnd, pendingEnd)
            }
        } else {
            lines.pending = (first, built)
        }
        entries[index].custom?.content = .streaming(code, view, lines)
        changedLiveBlocks.insert(key)
        scheduleLiveFrame()
        buildLines(at: index)
    }

    private func scheduleLiveFrame() {
        guard !isLiveFrameScheduled else {
            return
        }
        isLiveFrameScheduled = true
        nextFrame { [weak self] in
            self?.showLiveChanges()
        }
    }

    /// Gives the views that show blocks while they stream the changes since the last frame, and
    /// asks for their measurement.
    ///
    /// This runs at most once in each frame, however many updates arrived since the last one.
    private func showLiveChanges() {
        isLiveFrameScheduled = false
        guard !changedLiveBlocks.isEmpty else {
            return
        }
        let anchorLocation = locateAnchor()
        var firstResized = entries.count
        let keys = changedLiveBlocks
        changedLiveBlocks = []
        for key in keys {
            guard let index = positions[key], var custom = entries[index].custom, custom.isLive
            else {
                continue
            }
            if case .streaming(let code, let view, var lines) = custom.content {
                if let pending = lines.pending {
                    code.replaceLines(from: pending.first, with: pending.lines)
                    lines.pending = nil
                }
                code.setComplete(
                    code.isComplete
                        || entries[index].isClosed && lines.firstStaleLine == nil
                            && !lines.isBuilding
                )
                custom.content = .streaming(code, view, lines)
            }
            custom.heights = [:]
            custom.heightsAhead = [:]
            entries[index].custom = custom
            entries[index].liveRevision += 1
            if forgetEmptyMeasurement(at: index) {
                firstResized = min(firstResized, index)
            }
        }
        if firstResized < entries.count {
            restack(from: firstResized)
            report(anchorLocation)
        } else {
            notifyChange(0)
            reportHeightChange()
        }
    }
}

/// A handler that a view added to follow the changes of a document.
private struct ChangeObserver {
    /// The view that shows the document.
    weak var owner: UIView?

    /// Called with the distance in points that the content at the document's anchor moved down.
    let handler: (_ anchorShift: CGFloat) -> Void
}

/// The counts of a document's text that estimate its height before it is laid out.
///
/// Each character counts as it counts in the width that the core gives each segment.
package struct TextCounts: Equatable {
    /// The width of the text in half ems.
    ///
    /// A character that is East Asian Wide or Fullwidth counts as two, and every other character,
    /// line breaks included, as one.
    package var halfEms = 0

    /// The number of lines that hold text, ended by a line feed, a carriage return or both.
    ///
    /// A line of spaces holds no text.
    package var lines = 0

    /// The number of runs of lines between blank lines.
    package var paragraphs = 0

    /// Creates the counts of blocks, where each paragraph and each line break starts a line.
    init(halfEms: Int, lines: Int, paragraphs: Int) {
        self.halfEms = halfEms
        self.lines = lines
        self.paragraphs = paragraphs
    }

    /// Counts the text of a document whose blocks are not known yet.
    ///
    /// The count reads the Markdown source, so it also counts the syntax that segments leave out,
    /// such as the `*` around emphasis. The core reads the text eight bytes at a time, so the count
    /// is fastest when lines are long and in ASCII. If the core fails, every count is 0.
    ///
    /// - Parameter text: The text to count.
    package init(of text: String) {
        var text = text
        var counts = RmdTextCounts()
        _ = text.withUTF8 { rmd_text_counts($0.baseAddress, $0.count, &counts) }
        halfEms = counts.half_ems
        lines = counts.lines
        paragraphs = counts.paragraphs
    }

    /// Estimates the height of the text in points when it wraps at a width.
    ///
    /// - Parameters:
    ///   - metrics: The measures of the text's style.
    ///   - width: The width in points. An infinite width estimates the text as if no line wraps.
    ///   - imageHeight: The height in points that the images in the text take beyond their lines.
    /// - Returns: The height rounded up to a whole point, or 0 if the core fails.
    func estimatedHeight(
        in metrics: TextMetrics,
        width: CGFloat,
        imageHeight: CGFloat = 0
    ) -> CGFloat {
        let counts = RmdTextCounts(half_ems: halfEms, lines: lines, paragraphs: paragraphs)
        let metrics = RmdTextMetrics(
            point_size: metrics.pointSize,
            line_height: metrics.lineHeight,
            paragraph_spacing: metrics.paragraphSpacing,
            block_spacing: metrics.blockSpacing
        )
        var height = 0.0
        _ = rmd_estimated_height(metrics, counts, width, imageHeight, &height)
        return height
    }
}

/// The measures of a style that estimate the height of its text, in points.
struct TextMetrics: Equatable {
    /// The point size of the text's font.
    var pointSize: CGFloat

    /// The distance between the tops of two lines.
    var lineHeight: CGFloat

    /// The space that each paragraph or table row adds to its lines.
    var paragraphSpacing: CGFloat

    /// The space that each paragraph after the first one adds, which is 0 for a parsed block.
    var blockSpacing: CGFloat = 0
}
