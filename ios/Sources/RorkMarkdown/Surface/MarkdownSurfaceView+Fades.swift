import UIKit

/// How new text fades in.
extension MarkdownSurfaceView {
    /// Finds the content that the document gained since the last pass, and schedules its fade.
    ///
    /// The first pass that shows the document only notes where its text ends, because nothing in it
    /// is new to the reader. Blocks that arrive further than half a screen from the visible area do
    /// not fade in either. A row that joins a table fades in as one piece, and so does a card that
    /// the view did not show before. The text of a block that waits for its layout stays new when a
    /// view of the app below it shows first.
    ///
    /// - Parameters:
    ///   - layout: The document that the view shows.
    ///   - area: The part of the document that the view draws.
    func updateFades(of layout: DocumentLayout, in area: CGRect) {
        guard fadesNewContent else {
            return
        }
        let isReplaced =
            fadesVersion.resets != layout.resets || (fades?.shownEnd == 0 && layout.isComplete)
        if isReplaced {
            removeFades()
        }
        guard var schedule = fades else {
            fades = FadeSchedule(shownEnd: shownEnd(of: layout, in: area))
            sourceMappedTexts = [:]
            fadesVersion = (layout.revision, layout.resets)
            return
        }
        guard fadesVersion.revision != layout.revision else {
            return
        }
        fadesVersion = (layout.revision, layout.resets)
        let shownEnd = schedule.shownEnd
        let waitingStart = layout.firstWaitingOffset(in: area.minY..<area.maxY)
        var end = shownEnd
        var words: [Int] = []
        for fragment in layout.fragments(drawingIn: area) {
            guard let root = layout.shownFragment(fragment.id)?.element.records.first,
                root.end > shownEnd
            else {
                continue
            }
            guard fragment.layout.textLength <= FadeSchedule.longestText else {
                end = max(end, Int(root.end))
                continue
            }
            guard let text = sourceMappedText(of: fragment, in: layout) else {
                continue
            }
            let start = Int(root.start)
            end = max(end, text.sourceEnd ?? start + 1)
            if let card = fragment.card, cardViews[card] == nil,
                let cardStart = layout.sourceRange(ofBlock: card.block)?.lowerBound,
                cardStart >= shownEnd
            {
                words.append(cardStart)
            } else if start >= shownEnd {
                let isRow = fragment.layout is TableRowLayout
                words.append(start)
                words += isRow ? [] : text.wordStarts(from: shownEnd).dropFirst()
            } else {
                words += text.wordStarts(from: shownEnd)
            }
        }
        var wordsEnd = end
        for block in layout.customBlocks(in: area) where block.isShown {
            guard let source = layout.sourceRange(ofBlock: block.id) else {
                continue
            }
            if source.lowerBound >= shownEnd, customHosts[block.id] == nil {
                words.append(source.lowerBound)
            }
            wordsEnd = max(wordsEnd, source.upperBound)
            if source.lowerBound < waitingStart ?? .max {
                end = max(end, source.upperBound)
            }
        }
        if waitingStart == nil, area.maxY < layout.height {
            end = max(end, layout.sourceEnd)
        }
        words.sort()
        let distinct = words.indices.filter { $0 == 0 || words[$0] != words[$0 - 1] }
        schedule.add(distinct.map { words[$0] }, through: wordsEnd, at: currentTime())
        schedule.show(through: end)
        fades = schedule
        removeEndedFades()
        waitForFadeEnd()
    }

    /// Returns the offset in the source up to which the view shows the document when it first shows
    /// it.
    ///
    /// Blocks that wait for their first layout count, because the document had them before the view
    /// showed it. Text at the end that the parser holds back does not.
    private func shownEnd(of layout: DocumentLayout, in area: CGRect) -> Int {
        guard !layout.isComplete, area.maxY >= layout.height,
            layout.firstWaitingOffset(in: area.minY..<area.maxY) == nil,
            let last = layout.lastFragment, last.layout.textLength <= FadeSchedule.longestText,
            let text = sourceMappedText(of: last, in: layout),
            let block = layout.sourceRange(ofBlock: last.id.block),
            block.upperBound == layout.sourceEnd
        else {
            return layout.sourceEnd
        }
        return text.sourceEnd ?? block.lowerBound
    }

    /// Removes the masks once the last word has faded in, however many updates come until then.
    ///
    /// The timer is only ever added to the main run loop, so it fires on the main actor.
    private func waitForFadeEnd() {
        let now = currentTime()
        guard fadeEndTimer == nil, let end = fades?.end, end > now else {
            return
        }
        let timer = Timer(timeInterval: end - now, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.fadeEndTimer = nil
                self?.removeEndedFades()
                self?.waitForFadeEnd()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        fadeEndTimer = timer
    }

    /// Removes the masks of the layers whose content has faded in.
    ///
    /// A layer with a mask draws off screen first, so masks that stay would slow a scroll down.
    private func removeEndedFades() {
        let now = currentTime()
        for tile in tiles.values {
            tile.removeEndedFade(at: now)
        }
        sourceMappedTexts = sourceMappedTexts.filter { id, located in
            fades?.isFading(located.source, now: now) ?? false
                && layout?.fragment(id)?.layout === located.layout
        }
    }

    /// Shows everything that still fades in, and forgets what the view has shown.
    func removeFades() {
        fades = nil
        sourceMappedTexts = [:]
        for tile in tiles.values {
            tile.removeFade()
        }
        for card in cardViews.values {
            card.fadeStart = nil
        }
        let views = imageHosts.values.map(\.view) + customHosts.values.map(\.view)
        let boxes = Array(backgrounds.values) + Array(placeholders.values)
        for layer in views.map(\.layer) + boxes {
            layer.fadeIn(from: nil)
        }
    }

    /// Returns when the text at an offset in the source starts to fade in, or `nil` when it shows
    /// already.
    func fadeStart(at offset: Int) -> CFTimeInterval? {
        fades?.start(at: offset, now: currentTime())
    }

    /// Returns when a block that the view starts to show fades in, or `nil` when it appears at
    /// once.
    func fadeStart(ofBlock id: UInt64) -> CFTimeInterval? {
        guard fades?.end != nil, let start = layout?.sourceRange(ofBlock: id)?.lowerBound else {
            return nil
        }
        return fadeStart(at: start)
    }

    /// Returns the areas of a fragment that fade in, in the coordinates of the fragment.
    ///
    /// The areas cover the lines of every tile that reaches into the drawn part of the document.
    ///
    /// A fragment that is new fades in with its first word, except for the words that start later.
    /// What starts with the fragment's card fades in with the card, so it gives no area.
    ///
    /// - Returns: `nil` while a new style waits for the layout, which then shows what it showed
    ///   before.
    func fadingAreas(
        of fragment: PlacedFragment,
        in layout: DocumentLayout,
        near area: CGRect
    ) -> [FadeArea]? {
        guard let fades, fragment.layout.textLength <= FadeSchedule.longestText,
            let root = layout.shownFragment(fragment.id)?.element.records.first,
            fades.isFading(Int(root.start)..<Int(max(root.start, root.end)), now: currentTime())
        else {
            return []
        }
        guard let text = sourceMappedText(of: fragment, in: layout) else {
            return nil
        }
        var ranges = fades.fadingRanges(in: text, now: currentTime())
        var elementStart = fadeStart(at: Int(root.start))
        if let card = fragment.card, let start = cardViews[card]?.fadeStart {
            ranges.removeAll { $0.start == start }
            elementStart = elementStart == start ? nil : elementStart
        }
        let heights = area.insetBy(dx: 0, dy: -DocumentLayout.maximumTileHeight)
        return FadeArea.areas(
            of: ranges,
            elementStart: elementStart,
            in: fragment.layout,
            lines: fragment.layout.lineIndices(
                drawingIn: heights.minY..<heights.maxY,
                placedAt: fragment.top
            ),
            text: text
        )
    }

    /// Returns the whole pixel on which tiles, backgrounds and cards place a height of a document.
    ///
    /// The method rounds ``DocumentLayout/pixelOrigin`` and the height's distance from it, each
    /// half up, and adds them. When the origin moves with the text, every height moves by the same
    /// number of pixels.
    ///
    /// - Parameters:
    ///   - height: The distance in points from the document's top.
    ///   - layout: The document whose origin the pixels follow.
    ///   - scale: The number of pixels in a point.
    /// - Returns: The distance in points from the document's top to that pixel.
    static func pixelAligned(_ height: CGFloat, in layout: DocumentLayout, scale: CGFloat)
        -> CGFloat
    {
        let origin = (layout.pixelOrigin * scale + 0.5).rounded(.down)
        return (origin + ((height - layout.pixelOrigin) * scale + 0.5).rounded(.down)) / scale
    }
}
