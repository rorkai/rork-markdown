import UIKit

/// How the view places the cards of code blocks, tables and wide formulas, and keeps some for reuse.
extension MarkdownSurfaceView {
    func placeCards(in area: CGRect, of layout: DocumentLayout, scale: CGFloat) {
        var needed: Set<CardID> = []
        var showedCard = false
        UIView.performWithoutAnimation {
            for placed in layout.cards(in: area) {
                needed.insert(placed.id)
                let top = Self.pixelAligned(placed.frame.minY, in: layout, scale: scale)
                let frame = CGRect(
                    x: placed.frame.minX,
                    y: top,
                    width: placed.frame.width,
                    height: Self.pixelAligned(placed.frame.maxY, in: layout, scale: scale) - top
                )
                showedCard = showedCard || cardViews[placed.id] == nil
                let card = cardViews[placed.id] ?? makeCard(for: placed.id)
                card.showsCopied = copyConfirmations[placed.id.block] != nil
                let offset = card.configure(
                    placed,
                    frame: frame,
                    contentOffset: cardOffsets[placed.id] ?? 0,
                    earlierColumns: shownColumns[placed.id],
                    traits: traitCollection
                )
                if !placed.lacksLines, offset != cardOffsets[placed.id] ?? 0 {
                    cardOffsets[placed.id] = offset
                }
                if let columns = placed.tableColumns {
                    shownColumns[placed.id] = ShownColumns(
                        columns: columns,
                        visibleWidth: placed.frame.width
                    )
                }
            }
        }
        for (id, card) in cardViews where !needed.contains(id) {
            cardViews[id] = nil
            remove(card)
        }
        if !needed.isEmpty, let window {
            CardPool.pool(for: window).buildSpareCards(
                in: self,
                queue: idleQueue,
                showedCard: showedCard
            )
        }
    }

    /// Hides a card that the view no longer shows and gives it to its next owner, as
    /// ``CardPool`` describes.
    func remove(_ card: CardView) {
        card.prepareForReuse()
        if let window, CardPool.pool(for: window).add(card) {
            return
        }
        if spareCard == nil {
            spareCard = card
        } else {
            card.removeFromSuperview()
        }
    }

    /// Removes every card that the view does not show from its container and releases its spare.
    ///
    /// The pool that holds one of those cards keeps it without a superview.
    func removeHiddenCards() {
        spareCard = nil
        let shown = Set(cardViews.values.map(ObjectIdentifier.init))
        for case let card as CardView in cardContainer.subviews
        where !shown.contains(ObjectIdentifier(card)) {
            card.removeFromSuperview()
        }
    }

    /// Adds a hidden spare card that its window's ``CardPool`` builds to the view's
    /// container.
    func addSpareCard(_ card: CardView) {
        card.isHidden = true
        UIView.performWithoutAnimation {
            cardContainer.addSubview(card)
        }
    }

    /// Configures a spare card for the first card within a screen of the visible area, so
    /// that UIKit lays out its row with the language and its copy button now, and hides it.
    ///
    /// Without such a block, the card stays unconfigured. A card in another view's container
    /// moves into this view's container first.
    func prepareSpareCard(_ card: CardView) {
        var block: PlacedCard?
        if let layout {
            let visible = visibleRect()
            let reach = CGRect(x: bounds.minX, y: 0, width: bounds.width, height: layout.height)
            let area = visible.insetBy(dx: 0, dy: -visible.height).intersection(reach)
            block = layout.cards(in: area, limit: 1).first
        }
        prepareHiddenCard(card, for: block)
    }

    private func makeHiddenCard(for block: PlacedCard) -> CardView {
        let card = CardView()
        addSpareCard(card)
        prepareHiddenCard(card, for: block)
        return card
    }

    private func prepareHiddenCard(_ card: CardView, for block: PlacedCard?) {
        UIView.performWithoutAnimation {
            if card.superview !== cardContainer {
                cardContainer.addSubview(card)
            }
            if let block {
                card.configure(
                    block,
                    frame: block.frame,
                    contentOffset: 0,
                    traits: traitCollection
                )
            }
            card.layoutIfNeeded()
            card.prepareForReuse()
        }
    }

    /// Starts loading the copy button's symbols off the main actor if the document's code blocks
    /// have a row with the language, so that the first card that the view configures finds them.
    func loadCopySymbols(for layout: DocumentLayout) {
        if let header = layout.style.codeHeader {
            CardView.loadSymbols(pointSize: header.symbolSize)
        }
    }

    /// Builds hidden cards, one at each frame from the next, for the cards within a screen of the
    /// visible area and of the scroll view's end, while a job lays out the first screen of a
    /// document.
    ///
    /// Building a card and loading the copy symbol for the first time take a few milliseconds,
    /// which the frame that shows the first screen has no room for. Each frame that starts while
    /// the job still runs builds one card, which keeps it short, and the cards wait in the
    /// window's ``CardPool``. The areas reach a screen beyond what the view shows, because the
    /// blocks still have estimated places. A job that ends before a frame starts leaves the cards
    /// that are still missing to the frame that installs its results.
    func prepareCards(for layout: DocumentLayout) {
        loadCopySymbols(for: layout)
        guard !preparesCards else {
            return
        }
        preparesCards = true
        buildCardAtNextFrame(for: layout)
    }

    private func buildCardAtNextFrame(for layout: DocumentLayout) {
        layout.nextFrame { [weak self, weak layout] in
            guard let self else {
                return
            }
            guard let layout, layout === self.layout, window != nil, layout.waitsForFirstScreen,
                !layout.firstScreenIsReady, buildReusableCard(for: layout)
            else {
                preparesCards = false
                return
            }
            buildCardAtNextFrame(for: layout)
        }
    }

    /// Builds one hidden card for the blocks that ``prepareCards(for:)`` describes,
    /// unless the cards in the window's pool cover them.
    ///
    /// - Returns: Whether those blocks need another card.
    private func buildReusableCard(for layout: DocumentLayout) -> Bool {
        let limit = CardPool.limit
        guard let window else {
            return false
        }
        let pool = CardPool.pool(for: window)
        guard pool.cards.count < limit else {
            return false
        }
        var shown = [visibleRect()]
        if let end = layout.scrollEndArea {
            shown.append(
                CGRect(
                    x: bounds.minX,
                    y: end.lowerBound,
                    width: bounds.width,
                    height: end.upperBound - end.lowerBound
                )
            )
        }
        let reach = CGRect(x: bounds.minX, y: 0, width: bounds.width, height: layout.height)
        let areas = shown.map { $0.insetBy(dx: 0, dy: -$0.height).intersection(reach) }
        var ids: Set<CardID> = []
        let blocks = areas.flatMap { layout.cards(in: $0, limit: limit) }.filter {
            ids.insert($0.id).inserted
        }
        let wanted = min(blocks.count, limit)
        guard pool.cards.count < wanted else {
            return false
        }
        let card = makeHiddenCard(for: blocks[pool.cards.count])
        if !pool.add(card) {
            card.removeFromSuperview()
        }
        return pool.cards.count < wanted
    }

    /// Returns a card for a block, as ``CardPool`` describes.
    private func makeCard(for id: CardID) -> CardView {
        let card: CardView
        let spare = spareCard
        spareCard = nil
        if let reused = spare
            ?? window.flatMap({ CardPool.pool(for: $0).takeCard(for: cardContainer) })
        {
            card = reused
            if card.superview !== cardContainer {
                cardContainer.addSubview(card)
            }
            card.isHidden = false
            card.updateColors(traits: traitCollection)
        } else {
            card = CardView()
            cardContainer.addSubview(card)
        }
        card.onScroll = { [weak self] offset in
            self?.cardDidScroll(id, to: offset)
        }
        card.onScrollStateChange = { [weak self] in
            self?.setNeedsLayout()
        }
        card.onCopy = { [weak self] in
            self?.copyCode(of: id.block)
        }
        card.fadeStart =
            fadeStart(of: id.formulaPiece.map { .formula($0.formula) } ?? .block(id.block))
        addGestures(of: card)
        cardViews[id] = card
        return card
    }

    /// Gives the gestures of a card to the view that gets the touches on the text, which takes them
    /// from the one that had them.
    func addGestures(of card: CardView) {
        let view = touchView ?? self
        view.addGestureRecognizer(card.scrollView.panGestureRecognizer)
        view.addGestureRecognizer(card.touchRecognizer)
    }

    /// Draws the columns that a sideways scroll of a card brings near the visible area, and moves
    /// the selection with the content.
    private func cardDidScroll(_ id: CardID, to offset: CGFloat) {
        cardOffsets[id] = offset
        isUpdatingLayers = true
        updateTiles()
        isUpdatingLayers = false
        showLatestLayout()
        if selection != nil {
            updateSelectionDisplay()
        }
        onCardScroll?()
    }

    /// Copies the code of a block to the general pasteboard and shows a check mark on its copy
    /// button for ``CardView/copyConfirmation``.
    ///
    /// An empty block leaves the pasteboard as it is. So does every block while the view still
    /// shows the cards from before the document reset, because the id may then name another block.
    /// Otherwise the view first shows the document's latest layout, as ``showLatestLayoutNow()``
    /// does, so that it copies the code that the reader then sees.
    func copyCode(of id: UInt64) {
        guard let layout, layout.resets == cardResets else {
            return
        }
        showLatestLayoutNow()
        guard let code = layout.code(ofBlock: id), !code.isEmpty else {
            return
        }
        UIPasteboard.general.string = code
        let card = CardID(block: id)
        cardViews[card]?.playCopyFeedback()
        cardViews[card]?.showsCopied = true
        copyConfirmations[id]?.cancel()
        let clock = copyConfirmationClock
        copyConfirmations[id] = Task { [weak self] in
            do {
                try await clock.sleep(for: CardView.copyConfirmation)
            } catch {
                return
            }
            self?.copyConfirmations[id] = nil
            self?.cardViews[card]?.showsCopied = false
        }
    }

    /// Shows the document's latest layout in a layout pass now.
    ///
    /// A copy and a selection gesture call it first, so that the text they find is the text on
    /// screen from this frame on.
    func showLatestLayoutNow() {
        layoutIfNeeded()
    }

    /// Drops the scroll offsets and check marks of cards, so that a block that reuses an id
    /// starts unscrolled and without a check mark.
    func forgetCards() {
        cardResets = layout?.resets ?? 0
        cardOffsets = [:]
        shownColumns = [:]
        for confirmation in copyConfirmations.values {
            confirmation.cancel()
        }
        copyConfirmations = [:]
        for card in cardViews.values {
            card.scrollToStart()
            card.showsCopied = false
        }
    }

    /// Returns whether a code block's copy button shows its check mark.
    func showsCopied(_ id: UInt64) -> Bool {
        copyConfirmations[id] != nil
    }
}
