package import UIKit

/// What one strip of a view draws, before anything collects its glyphs.
///
/// The view creates it on the main actor, where it takes only references to what the units draw.
/// ``content()`` then copies the glyphs, which takes longer than a frame allows the main thread when
/// a long reply streams in. The glyphs of a unit without a ``UnitLayout/drawing`` are the
/// exception, because the view copies them at once.
package struct StripDrawing: Sendable {
    /// Some lines of a unit, with the place of the unit in the strip.
    package struct Unit: Sendable {
        private enum Source {
            case lines(RangeSet<Int>, of: any UnitDrawing)
            case collected(runs: [GlyphRun], rectangles: [TextRectangle])
        }

        private let source: Source

        /// The distance in points from the strip's top to the unit's top.
        private let top: CGFloat

        /// Describes some lines of a layout.
        ///
        /// If the layout has no ``UnitLayout/drawing``, this collects the glyphs and rectangles of
        /// the lines at once.
        ///
        /// - Parameters:
        ///   - lines: The indices of the lines.
        ///   - layout: The unit's layout.
        ///   - top: The distance in points from the strip's top to the unit's top.
        ///   - height: The height of the strip in points.
        ///   - scale: The number of pixels in a point.
        package init(
            lines: RangeSet<Int>,
            of layout: any UnitLayout,
            top: CGFloat,
            stripHeight height: CGFloat,
            scale: CGFloat
        ) {
            self.top = top
            if let drawing = layout.drawing {
                source = .lines(lines, of: drawing)
            } else {
                let band = StripDrawing.band(ofStripHeight: height, from: top)
                source = .collected(
                    runs: layout.glyphRuns(lines: lines, drawingIn: band),
                    rectangles: layout.rectangles(lines: lines, drawingIn: band, scale: scale)
                )
            }
        }

        /// Every color object that the unit's lines draw with.
        fileprivate var colors: [UIColor] {
            switch source {
            case .lines(_, let drawing):
                return drawing.colors
            case .collected(let runs, let rectangles):
                var found = ColorObjects()
                found.insert(contentsOf: runs.map(\.color))
                found.insert(contentsOf: rectangles.map(\.color))
                return found.colors
            }
        }

        /// Returns the lines' glyphs and rectangles in the strip's coordinates.
        ///
        /// - Parameters:
        ///   - height: The height of the strip in points.
        ///   - scale: The number of pixels in a point.
        ///   - dx: How far the lines move to the right.
        ///   - columns: The range of x in the strip outside which nothing shows, or `nil` for the
        ///     whole width.
        /// - Returns: The runs and the rectangles, without those that lie outside `columns`.
        fileprivate func placed(
            stripHeight height: CGFloat,
            scale: CGFloat,
            movedBy dx: CGFloat,
            shownIn columns: Range<CGFloat>?
        ) -> (runs: [GlyphRun], rectangles: [TextRectangle]) {
            var runs: [GlyphRun]
            var rectangles: [TextRectangle]
            switch source {
            case .lines(let lines, let drawing):
                let band = StripDrawing.band(ofStripHeight: height, from: top)
                runs = drawing.glyphRuns(lines: lines, drawingIn: band)
                rectangles = drawing.rectangles(lines: lines, drawingIn: band, scale: scale)
            case .collected(let collectedRuns, let collectedRectangles):
                runs = collectedRuns
                rectangles = collectedRectangles
            }
            if let columns {
                let unmoved = columns.lowerBound - dx..<columns.upperBound - dx
                runs = runs.compactMap { $0.trimmingGlyphs(outside: unmoved) }
            }
            runs = runs.map { $0.offsetBy(dx: dx, dy: top) }
            for index in rectangles.indices {
                rectangles[index].frame = rectangles[index].frame.offsetBy(dx: dx, dy: top)
            }
            if let columns {
                rectangles.removeAll {
                    $0.frame.maxX <= columns.lowerBound || $0.frame.minX >= columns.upperBound
                }
            }
            return (runs, rectangles)
        }
    }

    /// A card that the strip draws over its units, in the strip's coordinates.
    package struct Card: Sendable {
        /// The card's frame, on whole pixels.
        package var frame: CGRect

        /// The part of the card that the content draws in, below the row with the language of a
        /// code block.
        package var contentArea: CGRect

        /// What the mask with the coverage of the card's background, content and border is drawn
        /// for.
        package var maskKey: CardMask.Key

        /// The color of the card's background, which may be dynamic.
        package var background: UIColor

        /// The color of the card's border, which may be dynamic.
        package var border: UIColor

        /// How far the reader scrolled the card's content to the left, in points.
        package var contentOffset: CGFloat

        /// The units of the card's content.
        package var units: [Unit]
    }

    private let units: [Unit]
    private let cards: [Card]

    /// The view's width in points.
    package let width: CGFloat

    private let height: CGFloat
    private let scale: CGFloat
    private let traits: UITraitCollection

    /// The colors of the units and cards without their dependence on traits, by the identity of
    /// the color that they replace.
    private let resolvedColors: [ObjectIdentifier: UIColor]

    /// The resolved colors that all strips share.
    @MainActor private static var recentColors = ResolvedColors()

    /// Describes a strip and resolves its dynamic colors with `traits`.
    ///
    /// A dynamic color's provider can be isolated to the main actor, so the colors resolve here
    /// and the render queue never calls a provider.
    ///
    /// - Parameters:
    ///   - units: The units outside cards that the strip draws.
    ///   - cards: The cards that the strip draws over `units`, from the top.
    ///   - width: The view's width in points.
    ///   - height: The strip's height in points, a whole number of pixels.
    ///   - scale: The number of pixels in a point.
    ///   - traits: The traits that resolve dynamic colors.
    @MainActor package init(
        units: [Unit],
        cards: [Card] = [],
        width: CGFloat,
        height: CGFloat,
        scale: CGFloat,
        traits: UITraitCollection
    ) {
        self.units = units
        self.cards = cards
        self.width = width
        self.height = height
        self.scale = scale
        self.traits = traits
        var found = ColorObjects()
        for unit in units {
            found.insert(contentsOf: unit.colors)
        }
        for card in cards {
            found.insert(card.background)
            found.insert(card.border)
            for unit in card.units {
                found.insert(contentsOf: unit.colors)
            }
        }
        resolvedColors = Self.recentColors.resolve(found.colors, with: traits)
    }

    /// Returns the band of heights in a unit that a strip draws, from the unit's top.
    ///
    /// It reaches ``ReplyLayout/lineReach`` past the strip on either side.
    private static func band(ofStripHeight height: CGFloat, from top: CGFloat) -> Range<CGFloat> {
        -ReplyLayout.lineReach - top..<height + ReplyLayout.lineReach - top
    }

    /// Collects the glyphs and rectangles of the strip's units and cards.
    ///
    /// The content of a card leaves out what lies farther than ``StripRenderer/horizontalMargin``
    /// from the card.
    package func content() -> StripContent {
        let (runs, rectangles) = collect(units)
        return StripContent(
            runs: runs,
            rectangles: rectangles,
            cards: cards.map { card in
                let margin = StripRenderer.horizontalMargin
                let content = collect(
                    card.units,
                    movedBy: -card.contentOffset,
                    shownIn: card.frame.minX - margin..<card.frame.maxX + margin
                )
                return StripContent.Card(
                    frame: card.frame,
                    contentArea: card.contentArea,
                    mask: CardMask.mask(for: card.maskKey),
                    background: resolved(card.background),
                    border: resolved(card.border),
                    runs: content.runs,
                    rectangles: content.rectangles
                )
            },
            width: width,
            height: height,
            scale: scale,
            traits: traits
        )
    }

    private func collect(
        _ units: [Unit],
        movedBy dx: CGFloat = 0,
        shownIn columns: Range<CGFloat>? = nil
    ) -> (runs: [GlyphRun], rectangles: [TextRectangle]) {
        var runs: [GlyphRun] = []
        var rectangles: [TextRectangle] = []
        for unit in units {
            let placed = unit.placed(
                stripHeight: height,
                scale: scale,
                movedBy: dx,
                shownIn: columns
            )
            for var run in placed.runs {
                run.color = resolved(run.color)
                runs.append(run)
            }
            for var rectangle in placed.rectangles {
                rectangle.color = resolved(rectangle.color)
                rectangles.append(rectangle)
            }
        }
        return (runs, rectangles)
    }

    private func resolved(_ color: UIColor) -> UIColor {
        resolvedColors[ObjectIdentifier(color)] ?? color
    }
}
