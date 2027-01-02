import UIKit

/// The elements that VoiceOver reads.
extension MarkdownSurfaceView {
    /// Lets go of the elements, because the view shows another document whose blocks can have the
    /// same ids.
    func forgetElements() {
        accessibilityByFragment = [:]
        codeHeaders = [:]
        tableElements = [:]
        taskWords = nil
    }

    func makeAccessibilityElements() -> [Any] {
        guard let layout else {
            return []
        }
        var elements: [Any] = []
        let whole = CGRect(x: 0, y: 0, width: bounds.width, height: layout.height)
        let cards = Dictionary(
            layout.cards(in: whole).map { ($0.id, $0) },
            uniquingKeysWith: { first, _ in first }
        )
        let customBlocks = layout.customBlocks(in: whole).filter(\.isShown)
        var nextCustomBlock = 0
        func appendCustomBlocks(above top: CGFloat) {
            while nextCustomBlock < customBlocks.count,
                customBlocks[nextCustomBlock].frame.minY < top
            {
                elements.append(customElement(for: customBlocks[nextCustomBlock], of: layout))
                nextCustomBlock += 1
            }
        }
        var lastCard: CardID?
        let fragments = layout.allFragments()
        var words = Self.openingWords(of: fragments)
        var knownFragments = self.accessibilityByFragment
        var accessibilityByFragment: [LayoutFragmentID: FragmentAccessibility] = [:]
        var tableElements: [CardID: TableAccessibilityElement] = [:]
        var hasTasks = false
        for (index, fragment) in fragments.enumerated() {
            let startsCard = fragment.card != lastCard
            lastCard = fragment.card
            if let id = fragment.card, fragment.layout is TableRowLayout {
                if startsCard {
                    appendCustomBlocks(above: fragment.top)
                    let end = fragments[index...].firstIndex { $0.card != id } ?? fragments.endIndex
                    let rows = fragments[index..<end]
                    let known = self.tableElements[id].flatMap { $0.holds(fragment) ? $0 : nil }
                    let table = known ?? TableAccessibilityElement(surface: self)
                    table.update(
                        rows: rows,
                        rowCount: layout.elementCount(ofBlock: id.block),
                        words: words
                    )
                    tableElements[id] = table
                    elements.append(table)
                }
                continue
            }
            appendCustomBlocks(above: fragment.top)
            if let id = fragment.card, startsCard, let card = cards[id] {
                elements.append(contentsOf: makeHeaderElements(of: card))
            }
            guard !fragment.isMarker || Self.isRead(marker: fragment.layout) else {
                continue
            }
            if fragment.isMarker, knownFragments[fragment.id] == nil, index > 0 {
                let above = fragments[index - 1].id
                knownFragments[fragment.id] =
                    knownFragments[above.next]
                    ?? accessibilityByFragment[above].map {
                        FragmentAccessibility(fragment, in: self, splitFrom: $0)
                    }
            }
            let accessibility =
                knownFragments[fragment.id] ?? FragmentAccessibility(fragment, in: self)
            accessibility.update(fragment, in: self)
            accessibilityByFragment[fragment.id] = accessibility
            if fragment.card == nil || accessibility.hasFormulas {
                words = accessibility.ownWords ?? words
                accessibility.words = words
            }
            hasTasks = hasTasks || accessibility.hasTasks
            elements += accessibility.elements(
                of: fragment,
                in: self,
                frame: accessibilityFrame(of: fragment)
            )
            elements += fragment.layout.images.compactMap { image in
                accessibility.isInLink(image)
                    ? nil : imageElement(for: PlacedImage(image, fragmentTop: fragment.top))
            }
        }
        self.accessibilityByFragment = accessibilityByFragment
        self.tableElements = tableElements
        taskWords =
            hasTasks
            ? Self.firstWords(of: fragments.lazy.filter { $0.card == nil })
                ?? Self.openingWords(of: fragments) : nil
        codeHeaders = codeHeaders.filter { cards[$0.key] != nil }
        appendCustomBlocks(above: .infinity)
        return elements
    }

    /// Returns the words that tell the language of a formula with no words above it, or `nil` for a
    /// document without words.
    ///
    /// They are the first words outside code and tables. In a document without such words, they are
    /// those of its first 32 table rows together, because one row often has too few of them to tell
    /// a language. The limit keeps an update of a long table of numbers fast.
    private static func openingWords(of fragments: [PlacedFragment]) -> FragmentAccessibility.Words?
    {
        let text = fragments.lazy.filter { $0.card == nil }.compactMap(words(of:)).first
        if let text {
            return text
        }
        return firstWords(of: fragments.lazy.filter { $0.layout is TableRowLayout })
    }

    /// Returns the words of the first 32 fragments together, or `nil` if they have no words.
    private static func firstWords(of elements: some Sequence<PlacedFragment>)
        -> FragmentAccessibility.Words?
    {
        let words = elements.prefix(32).compactMap(words(of:))
        guard !words.isEmpty else {
            return nil
        }
        return FragmentAccessibility.Words(
            serials: words.flatMap(\.serials),
            text: words.map(\.text).joined(separator: "\n")
        )
    }

    /// Returns what VoiceOver says after the text of a task.
    ///
    /// All the tasks of a document have one language, which its first words tell together, because
    /// a task of one word has too few of them.
    func state(ofTaskThatIsDone isDone: Bool) -> String {
        let language = taskLanguage ?? FormulaAccessibility.Language(of: taskWords?.text ?? "")
        taskLanguage = language
        return switch language {
        case .english: isDone ? "checked" : "not checked"
        case .russian: isDone ? "отмечено" : "не отмечено"
        }
    }

    /// Returns the words of a fragment beside its formulas, or `nil` for a fragment without words.
    private static func words(of fragment: PlacedFragment) -> FragmentAccessibility.Words? {
        let text = fragment.layout.textBesideFormulas
        return FragmentAccessibility.hasWords(text)
            ? FragmentAccessibility.Words(serials: [fragment.serial], text: text) : nil
    }

    /// Returns whether VoiceOver reads the markers beside a card, which it does for a number and
    /// for a task.
    ///
    /// A bullet alone would only stop the reader before the card.
    private static func isRead(marker: any LayoutFragment) -> Bool {
        !marker.tasks.isEmpty
            || marker.text.unicodeScalars.contains { $0.properties.numericType != nil }
    }

    private func accessibilityFrame(of fragment: PlacedFragment) -> CGRect {
        guard !fragment.isMarker else {
            let text = fragment.layout.frames(of: [0..<fragment.layout.textLength]).joined()
            return text.reduce(CGRect.null) { $0.union($1) }.offsetBy(dx: 0, dy: fragment.top)
        }
        let extent = fragment.verticalExtent
        return CGRect(
            x: 0,
            y: extent.lowerBound,
            width: bounds.width,
            height: extent.upperBound - extent.lowerBound
        )
    }

    /// Returns the card that a fragment lies on, or the cards of the wide formulas in it.
    func cards(of fragment: PlacedFragment) -> [CardID] {
        if let card = fragment.card {
            return [card]
        }
        return fragment.layout.formulaCards.map {
            CardID(block: fragment.id.block, formulaPiece: $0.id)
        }
    }

    /// Scrolls the content of a card sideways as ``CardView/scrollByPage(_:)`` does.
    ///
    /// - Returns: Whether the content scrolls, which it does not on a card far from the visible
    ///   area, because the card has no view there.
    func scrollCard(_ card: CardID, byPage direction: UIAccessibilityScrollDirection) -> Bool {
        cardViews[card]?.scrollByPage(direction) ?? false
    }

    /// Returns rectangles of a fragment in the view's coordinates, each with the card that it lies
    /// on.
    func areas(of rects: [CGRect], in fragment: PlacedFragment) -> [CardContentAccessibilityElement
        .Area]
    {
        rects.map { rect in
            let formulaCard = fragment.layout.formulaCard(at: rect.midY)
            return CardContentAccessibilityElement.Area(
                rect: rect.offsetBy(dx: 0, dy: fragment.top),
                card: layout?.card(of: fragment, formulaCard: formulaCard)
            )
        }
    }

    /// Returns the parts of areas that the reader sees.
    ///
    /// - Parameter areas: The areas, as they lie while no card is scrolled.
    /// - Returns: Where they show in the visible part of the view, without the areas that a card
    ///   hides beside itself.
    func visibleFrames(of areas: [CardContentAccessibilityElement.Area]) -> [CGRect] {
        let visibleRect = visibleRect()
        return areas.compactMap(cardFrame).map { $0.intersection(visibleRect) }
            .filter { !$0.isEmpty }
    }

    /// Returns the part of an area that its card shows, or `nil` if the card hides the area beside
    /// itself.
    private func cardFrame(of area: CardContentAccessibilityElement.Area) -> CGRect? {
        guard let card = area.card, let layout else {
            return area.rect
        }
        let visible = layout.visibleRect(area.rect, on: card, scrolledBy: cardOffsets)
        return visible.width > 0 ? visible : nil
    }

    /// Returns where an area shows in the view.
    ///
    /// - Parameter area: The area, as it lies while no card is scrolled.
    /// - Returns: The part of the area that its card shows. An area that the card hides beside
    ///   itself comes back whole, so that every element of a table has a place that VoiceOver can
    ///   move to.
    func shownFrame(of area: CardContentAccessibilityElement.Area) -> CGRect {
        if let visible = cardFrame(of: area) {
            return visible
        }
        let offset = area.card.flatMap { layout?.offset(of: $0.id, in: cardOffsets) } ?? 0
        return area.rect.offsetBy(dx: -offset, dy: 0)
    }

    /// Scrolls the card of a code block or a table sideways, as little as it takes to show a
    /// rectangle of its content.
    ///
    /// A card that is far from the visible area takes the offset once the view shows it. The offset
    /// then counts in the latest columns of a table, as the rectangle does.
    ///
    /// - Parameters:
    ///   - card: The card that the rectangle lies on.
    ///   - rect: The rectangle in the view's coordinates while the card is not scrolled.
    func scroll(_ card: CardInterior, toShow rect: CGRect) {
        let view = cardViews[card.id]
        if view == nil {
            shownColumns[card.id] = nil
        }
        let current = cardOffsets[card.id] ?? 0
        guard let offset = layout?.offset(toShow: rect, on: card, scrolledBy: current),
            abs(offset - current) > 0.5
        else {
            return
        }
        if let view {
            view.scrollView.contentOffset.x += offset - current
        } else {
            cardOffsets[card.id] = offset
        }
    }

    /// Returns what VoiceOver reads for a block that a renderer's view shows.
    ///
    /// It is the view itself near the visible area, and an element that reads the block's code
    /// elsewhere, so that VoiceOver can move to the block before the view exists.
    private func customElement(for block: PlacedCustomBlock, of layout: DocumentLayout) -> Any {
        if let host = customHosts[block.id] {
            return host.view
        }
        let element = UIAccessibilityElement(accessibilityContainer: self)
        element.accessibilityLabel = layout.code(ofBlock: block.id)
        element.accessibilityTraits = .staticText
        element.accessibilityFrameInContainerSpace = block.frame
        return element
    }

    /// Returns what VoiceOver finds in the box of an image, or `nil` for an image that has neither a
    /// view nor alternative text.
    ///
    /// It is the renderer's view near the visible area, and an element that reads the alternative
    /// text elsewhere, so that VoiceOver can move to the image before the view exists.
    private func imageElement(for placed: PlacedImage) -> Any? {
        if let host = imageHosts[placed.id] {
            return host.view
        }
        guard !placed.image.alternativeText.isEmpty else {
            return nil
        }
        let element = UIAccessibilityElement(accessibilityContainer: self)
        element.accessibilityLabel = placed.image.alternativeText
        element.accessibilityTraits = .image
        element.accessibilityFrameInContainerSpace = placed.frame
        return element
    }

    /// Returns the VoiceOver elements of the row at the top of a code block, which are the
    /// language's name and the copy button, or none for a table.
    private func makeHeaderElements(of card: PlacedCard) -> [Any] {
        guard card.header != nil,
            let frames = CardView.headerFrames(width: card.frame.width, style: card.style)
        else {
            return []
        }
        let origin = card.frame.origin
        let (language, button) = codeHeaders[card.id] ?? makeCodeHeader(of: card.id)
        codeHeaders[card.id] = (language, button)
        language.accessibilityLabel = card.languageName
        language.setFrame(frames.label.offsetBy(dx: origin.x, dy: origin.y), cards: [card.id])
        button.setFrame(frames.touchArea.offsetBy(dx: origin.x, dy: origin.y), cards: [card.id])
        return card.language == nil ? [button] : [language, button]
    }

    private func makeCodeHeader(
        of card: CardID
    ) -> (language: CardContentAccessibilityElement, button: CopyCodeAccessibilityElement) {
        let language = CardContentAccessibilityElement(accessibilityContainer: self)
        language.accessibilityTraits = .staticText
        let button = CopyCodeAccessibilityElement(accessibilityContainer: self)
        button.accessibilityTraits = .button
        button.showsCopied = { [weak self] in
            self?.showsCopied(card.block) ?? false
        }
        button.copy = { [weak self] in
            self?.copyCode(of: card.block)
        }
        return (language, button)
    }
}
