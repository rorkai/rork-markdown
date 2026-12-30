package import UIKit

/// How the view draws the text and the backgrounds of blocks near the visible area.
extension MarkdownSurfaceView {
    /// Names a tile across the layouts of its fragment.
    struct TileKey: Hashable {
        var fragment: LayoutFragmentID

        /// The index in ``PlacedFragment/lineRuns`` of the lines that the tile draws, or `nil` for
        /// a tile of a wide formula.
        var run: Int?

        /// The formula that the tile draws, or `nil` for a tile of a run of lines.
        var formulaPiece: FormulaPieceID?

        /// The index of the tile's row in the area that the run or the formula draws, which is 0
        /// unless the area is taller than ``DocumentLayout/maximumTileHeight``, as a line whose ink
        /// reaches far past its box can be.
        var row: Int

        /// The index of the tile's column, which is 0 unless what the tile draws is wider than its
        /// card.
        var column: Int
    }

    /// A part of a fragment that draws in tiles of its own.
    private struct TilePart {
        var content: TileLayer.Content

        /// The index in ``PlacedFragment/lineRuns`` of the lines, or `nil` for a wide formula.
        var run: Int?

        /// The card that the part scrolls on, or `nil` for a part without one.
        var card: CardID?

        /// The area that the part draws, in the fragment's coordinates.
        var drawing: CGRect

        /// Returns the part of a fragment's wide formula.
        static func formula(_ card: FormulaCard, of fragment: PlacedFragment) -> Self {
            Self(
                content: .formula(card),
                card: CardID(block: fragment.id.block, formulaPiece: card.id),
                drawing: CGRect(
                    x: card.content.lowerBound,
                    y: card.frame.minY,
                    width: card.content.upperBound - card.content.lowerBound,
                    height: card.frame.height
                )
            )
        }

        /// Returns the parts of a fragment's lines that draw into a band of heights, without its
        /// wide formulas.
        ///
        /// A long paragraph has thousands of lines, so a pass must not go through all of them. A
        /// fragment with a single run, as a table row is, gives it without a search.
        ///
        /// - Parameters:
        ///   - fragment: The fragment that holds the lines.
        ///   - heights: Distances in points in the coordinates that `top` is in.
        ///   - top: The height of the fragment's top.
        /// - Returns: The parts in the order of the lines.
        static func lines(
            of fragment: PlacedFragment,
            drawingIn heights: Range<CGFloat>,
            placedAt top: CGFloat
        ) -> [Self] {
            let runs = fragment.lineRuns
            var near = runs.indices
            if runs.count > 1 {
                let lines = fragment.layout.lineIndices(drawingIn: heights, placedAt: top).ranges
                guard let first = lines.first?.lowerBound, let end = lines.last?.upperBound else {
                    return []
                }
                let start = runs.partitioningIndex { $0.upperBound > first }
                near = start..<runs.partitioningIndex { $0.lowerBound >= end }
            }
            let drawing = fragment.layout.drawingBounds
            return near.map { index in
                let run = runs[index]
                let top = fragment.layout.top(ofLines: run)
                return Self(
                    content: .lines(run),
                    run: index,
                    card: fragment.card,
                    drawing: CGRect(
                        x: drawing.minX,
                        y: top,
                        width: drawing.width,
                        height: fragment.layout.bottom(ofLines: run) - top
                    )
                )
            }
        }
    }

    /// Returns whether two trait collections resolve the colors and the scale of the text alike.
    private static func drawsAlike(_ first: UITraitCollection, _ second: UITraitCollection)
        -> Bool
    {
        first.userInterfaceStyle == second.userInterfaceStyle
            && first.accessibilityContrast == second.accessibilityContrast
            && first.userInterfaceLevel == second.userInterfaceLevel
            && first.displayGamut == second.displayGamut
            && first.displayScale == second.displayScale
            && first.horizontalSizeClass == second.horizontalSizeClass
            && first.verticalSizeClass == second.verticalSizeClass
            && first.userInterfaceIdiom == second.userInterfaceIdiom
    }

    /// Returns whether drawn tiles cover the content of a card within the visible area, or `nil`
    /// for a card that the view does not show.
    ///
    /// The method returns true from a change of the document until the layout pass that shows it,
    /// because the tiles still show the layout before the change.
    package func tilesCoverContent(of card: CardView) -> Bool? {
        guard let id = cardViews.first(where: { $0.value === card })?.key else {
            return nil
        }
        return presentation?.revision != layout?.revision
            || tilesCoverContent(of: id, on: card, in: card.frame.intersection(visibleRect()))
    }

    /// Returns whether drawn tiles cover the content that a card shows in a part of the view.
    private func tilesCoverContent(
        of id: CardID,
        on card: CardView,
        in rect: CGRect
    ) -> Bool {
        guard let layout, !rect.isNull, !rect.isEmpty else {
            return true
        }
        let scroll = card.scrollView
        let top = card.frame.minY + scroll.frame.minY
        let seen = CGRect(
            x: scroll.bounds.minX,
            y: rect.minY - top,
            width: scroll.bounds.width,
            height: rect.height
        )
        let drawn = tiles.values.filter {
            $0.superlayer === card.contentView.layer && $0.contents != nil && !$0.waitsToDraw
        }
        let scale = max(1, traitCollection.displayScale)
        return layout.fragments(drawingIn: rect).allSatisfy { fragment in
            let fragmentTop = Self.pixelAligned(fragment.top, in: layout, scale: scale)
            let formulas = fragment.layout.formulaCards.map { TilePart.formula($0, of: fragment) }
            let lines = TilePart.lines(
                of: fragment,
                drawingIn: rect.minY - 1..<rect.maxY + 1,
                placedAt: fragmentTop
            )
            return (lines + formulas).filter { $0.card == id }.allSatisfy {
                let partTop = Self.round(fragmentTop + $0.drawing.minY, scale: scale)
                let partBottom = Self.round(fragmentTop + $0.drawing.maxY, scale: scale)
                let shown = CGRect(
                    x: $0.drawing.minX - card.contentLeft,
                    y: partTop - top,
                    width: $0.drawing.width,
                    height: partBottom - partTop
                )
                .intersection(seen)
                guard !shown.isNull, !shown.isEmpty else {
                    return true
                }
                let covered = drawn.reduce(0) { area, tile in
                    let part = tile.frame.intersection(shown)
                    return part.isNull ? area : area + part.width * part.height
                }
                return covered >= shown.width * shown.height - 1
            }
        }
    }

    /// Shows the document's latest layout near the visible area.
    ///
    /// The pass first gives the views of renderers the environment that
    /// ``setRendererEnvironment(_:)`` set last, so that it measures them in that environment.
    /// After a reset, the cards drop their scroll offsets and check marks in this pass,
    /// when they start to show the new blocks. Their copy buttons copy again only from then on.
    func updateTiles() {
        showRendererEnvironment()
        if let layout, layout.resets != cardResets {
            forgetCards()
        }
        guard let layout, window != nil else {
            removeAllLayers()
            return
        }
        updateAnchor()
        let visible = shownRect()
        if selection != nil, !selectionArea.contains(visible) {
            updateSelectionDisplay()
        }
        guard !layout.waitsForFirstScreen else {
            removeAllLayers()
            return
        }
        var area = nearArea(of: visible, in: layout)
        guard !area.isNull, !area.isEmpty else {
            removeAllLayers()
            if fadesNewContent, layout.height == 0, !layout.isComplete {
                fades = FadeSchedule(shownEnd: 0)
                fadesVersion = (layout.revision, layout.resets)
            }
            return
        }
        updateFades(of: layout, in: area)
        let scale = max(1, traitCollection.displayScale)
        if let presentation, !Self.drawsAlike(presentation.traits, traitCollection) {
            redrawTiles()
        }
        if updateCustomBlocks(in: area, visible: visible, of: layout, scale: scale) {
            area = nearArea(of: visible, in: layout)
            guard !area.isNull, !area.isEmpty else {
                removeAllLayers()
                return
            }
        }
        updateImages(in: area, visible: visible, of: layout, scale: scale)
        placeCards(in: area, of: layout, scale: scale)
        var needed: Set<TileKey> = []
        var tilesOffScreen: [(tile: TileLayer, distance: CGFloat)] = []
        for fragment in layout.fragments(drawingIn: area) {
            let fragmentTop = Self.pixelAligned(fragment.top, in: layout, scale: scale)
            var parts = fragment.layout.formulaCards.map { TilePart.formula($0, of: fragment) }
            parts += TilePart.lines(
                of: fragment,
                drawingIn: area.minY - 1..<area.maxY + 1,
                placedAt: fragmentTop
            )
            var fadingAreas: [FadeArea]?
            for part in parts {
                let host = tileHost(for: part)
                let drawing = Self.integral(part.drawing, scale: scale)
                let partTop = Self.round(fragmentTop + part.drawing.minY, scale: scale)
                let partBottom = Self.round(fragmentTop + part.drawing.maxY, scale: scale)
                guard partBottom > area.minY, partTop < area.maxY, partBottom > partTop else {
                    continue
                }
                let rowHeight = DocumentLayout.maximumTileHeight
                let firstRow = Int(max(0, ((area.minY - partTop) / rowHeight).rounded(.down)))
                let rowEnd = Int(((min(partBottom, area.maxY) - partTop) / rowHeight).rounded(.up))
                for row in firstRow..<max(firstRow, rowEnd) {
                    let top = partTop + CGFloat(row) * rowHeight
                    let bottom = min(partBottom, top + rowHeight)
                    guard bottom > area.minY, top < area.maxY else {
                        continue
                    }
                    let rowDistance = max(0, visible.minY - bottom, top - visible.maxY)
                    for (column, span) in host.columns(of: drawing) {
                        let key = TileKey(
                            fragment: fragment.id,
                            run: part.run,
                            formulaPiece: part.card?.formulaPiece,
                            row: row,
                            column: column
                        )
                        needed.insert(key)
                        let frame = CGRect(
                            x: span.lowerBound - host.origin.x,
                            y: top - host.origin.y,
                            width: span.upperBound - span.lowerBound,
                            height: bottom - top
                        )
                        let origin = CGPoint(x: span.lowerBound, y: top - fragmentTop)
                        let distance = max(rowDistance, host.distance(to: span))
                        let shown = tiles[key]
                        let isCurrent = shown?.layout === fragment.layout
                        let staysDrawn =
                            isCurrent
                            || shown?.takeLayout(
                                fragment.layout,
                                content: part.content,
                                size: frame.size,
                                origin: origin,
                                traits: traitCollection
                            ) == true
                        let tile = shown ?? reusableTiles.popLast() ?? TileLayer()
                        if !staysDrawn {
                            shown?.clear()
                            tile.configure(
                                layout: fragment.layout,
                                content: part.content,
                                origin: origin,
                                traits: traitCollection,
                                scale: scale
                            )
                            tile.frame = frame
                        }
                        if !isCurrent {
                            var areas: [FadeArea] = []
                            if part.run != nil {
                                fadingAreas =
                                    fadingAreas
                                    ?? self.fadingAreas(of: fragment, in: layout, near: area)
                                areas = fadingAreas ?? []
                            }
                            tile.fadeIn(areas)
                        }
                        if tile.superlayer !== host.layer {
                            insert(tile, into: host.layer)
                        }
                        guard !staysDrawn else {
                            tile.setFrame(frame, origin: origin)
                            if distance == 0, tile.waitsToDraw {
                                tile.drawInNextCommit()
                            }
                            continue
                        }
                        if distance == 0 {
                            tile.drawInNextCommit()
                        } else {
                            tilesOffScreen.append((tile, distance))
                        }
                        tiles[key] = tile
                    }
                }
            }
        }
        for (tile, _) in tilesOffScreen.sorted(by: { $0.distance < $1.distance }) {
            tile.waitsToDraw = true
            idleQueue.add(tile)
        }
        for (key, tile) in tiles where !needed.contains(key) {
            tiles[key] = nil
            recycle(tile)
        }
        updateBackgrounds(in: area, of: layout, scale: scale)
        presentation = Presentation(
            revision: layout.revision,
            height: layout.height,
            traits: traitCollection
        )
    }

    /// Returns the part of the document within half a screen of the visible area.
    func nearArea(of visible: CGRect, in layout: DocumentLayout) -> CGRect {
        visible.insetBy(dx: 0, dy: -visible.height / 2).intersection(
            CGRect(x: bounds.minX, y: 0, width: bounds.width, height: layout.height)
        )
    }

    /// Where the tiles of a part of a fragment go, and which columns of the part they draw.
    private struct TileHost {
        /// The layer that the tiles are sublayers of.
        var layer: CALayer

        /// The point in the view's coordinates at the origin of ``layer``.
        var origin: CGPoint

        /// The horizontal range in the fragment's coordinates that the reader sees, or `nil` when
        /// the part does not scroll sideways and draws its whole width.
        var visible: Range<CGFloat>?

        /// Returns the columns to draw, each with its index and its horizontal range in the
        /// fragment's coordinates.
        ///
        /// A part that does not scroll draws one column as wide as the part. A part on a card draws
        /// the columns of ``MarkdownSurfaceView/cardColumnWidth`` that lie within half the card's
        /// width of what the reader sees.
        func columns(of drawing: CGRect) -> [(index: Int, span: Range<CGFloat>)] {
            guard let visible, drawing.width > 0 else {
                return [(0, drawing.minX..<drawing.maxX)]
            }
            return MarkdownSurfaceView.cardColumns(of: drawing, near: visible)
        }

        /// Returns how far in points a column lies to the side of the visible part.
        func distance(to span: Range<CGFloat>) -> CGFloat {
            guard let visible else {
                return 0
            }
            return max(
                0,
                visible.lowerBound - span.upperBound,
                span.lowerBound - visible.upperBound
            )
        }
    }

    /// The width in points of the columns that the tiles of a card draw.
    ///
    /// A long line or a wide table then needs tiles only for the part near the visible area,
    /// however wide it is.
    nonisolated static let cardColumnWidth: CGFloat = 512

    /// Returns the columns of a card's fragment that lie within half the card's width of the part
    /// that the reader sees.
    ///
    /// A fragment narrower than the content has no columns once the reader scrolls past its end.
    ///
    /// - Parameters:
    ///   - drawing: The area that the fragment draws, in the fragment's coordinates.
    ///   - visible: The horizontal range that the reader sees, in the fragment's coordinates.
    /// - Returns: Each column's index and horizontal range, from left to right.
    package nonisolated static func cardColumns(
        of drawing: CGRect,
        near visible: Range<CGFloat>
    ) -> [(index: Int, span: Range<CGFloat>)] {
        let width = cardColumnWidth
        let margin = (visible.upperBound - visible.lowerBound) / 2
        let count = Int((drawing.width / width).rounded(.up))
        let first = Int(((visible.lowerBound - margin - drawing.minX) / width).rounded(.down))
        let last = Int(((visible.upperBound + margin - drawing.minX) / width).rounded(.down))
        let lowest = max(0, first)
        let highest = min(count - 1, last)
        guard lowest <= highest else {
            return []
        }
        return (lowest...highest).map { index in
            let lower = drawing.minX + CGFloat(index) * width
            return (index, lower..<min(drawing.maxX, lower + width))
        }
    }

    /// Returns the host of the tiles of a part of a fragment.
    ///
    /// A part on a card draws in the card's content, and any other part draws in the view's own
    /// layer.
    private func tileHost(for part: TilePart) -> TileHost {
        guard let id = part.card, let card = cardViews[id] else {
            return TileHost(layer: layer, origin: .zero)
        }
        let scroll = card.scrollView
        return TileHost(
            layer: card.contentView.layer,
            origin: CGPoint(x: card.contentLeft, y: card.frame.minY + scroll.frame.minY),
            visible: scroll.bounds.minX + card.contentLeft..<scroll.bounds.maxX + card.contentLeft
        )
    }

    private func insert(_ tile: TileLayer, into host: CALayer) {
        if host === layer {
            layer.insertSublayer(tile, above: highlight.layer)
        } else {
            host.addSublayer(tile)
        }
    }

    private func updateBackgrounds(in area: CGRect, of layout: DocumentLayout, scale: CGFloat) {
        var needed: Set<PlacedBackground.ID> = []
        for placed in layout.backgrounds(in: area) {
            needed.insert(placed.id)
            let top = Self.pixelAligned(placed.frame.minY, in: layout, scale: scale)
            let frame = CGRect(
                x: placed.frame.minX,
                y: top,
                width: placed.frame.width,
                height: Self.pixelAligned(placed.frame.maxY, in: layout, scale: scale) - top
            )
            let box: BackgroundLayer
            if let existing = backgrounds[placed.id] {
                box = existing
            } else {
                box = BackgroundLayer()
                box.fadeIn(from: fadeStart(ofBlock: placed.id.block))
                backgroundContainer.addSublayer(box)
                backgrounds[placed.id] = box
            }
            if box.background != placed.background {
                box.configure(placed.background, traits: traitCollection)
            }
            if box.frame != frame {
                box.frame = frame
            }
        }
        for (id, box) in backgrounds where !needed.contains(id) {
            backgrounds[id] = nil
            box.removeFromSuperlayer()
        }
    }

    private func redrawTiles() {
        let scale = max(1, traitCollection.displayScale)
        for tile in tiles.values {
            tile.update(traits: traitCollection, scale: scale)
        }
        for box in backgrounds.values {
            box.update(traits: traitCollection)
        }
        for box in placeholders.values {
            box.update(traits: traitCollection)
        }
        for card in cardViews.values {
            card.updateColors(traits: traitCollection)
        }
    }

    func removeAllLayers() {
        removeFades()
        presentation = nil
        for tile in tiles.values {
            recycle(tile)
        }
        tiles.removeAll()
        for box in backgrounds.values {
            box.removeFromSuperlayer()
        }
        backgrounds.removeAll()
        for box in placeholders.values {
            box.removeFromSuperlayer()
        }
        placeholders.removeAll()
        for card in cardViews.values {
            remove(card)
        }
        cardViews.removeAll()
        for id in customHosts.keys {
            removeHost(of: id)
        }
        for id in imageHosts.keys {
            removeImageHost(of: id)
        }
    }

    private func recycle(_ tile: TileLayer) {
        tile.removeFromSuperlayer()
        tile.clear()
        if reusableTiles.count < 8 {
            reusableTiles.append(tile)
        }
    }

    static func round(_ value: CGFloat, scale: CGFloat) -> CGFloat {
        (value * scale).rounded() / scale
    }

    /// Returns the smallest rectangle with edges on device pixels that contains a rectangle.
    ///
    /// Core Animation stretches the backing store of a layer whose width ends between pixels to
    /// fit the layer. That blurs its text more the farther right it lies, where right-to-left
    /// text sits.
    private static func integral(_ rect: CGRect, scale: CGFloat) -> CGRect {
        let pixels = CGRect(
            x: rect.minX * scale,
            y: rect.minY * scale,
            width: rect.width * scale,
            height: rect.height * scale
        )
        .integral
        return CGRect(
            x: pixels.minX / scale,
            y: pixels.minY / scale,
            width: pixels.width / scale,
            height: pixels.height / scale
        )
    }
}
