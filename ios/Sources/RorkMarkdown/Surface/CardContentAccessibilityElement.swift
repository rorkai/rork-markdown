package import UIKit

/// A VoiceOver element for the copy button of a code block.
///
/// Activating the element copies the block's code.
final class CopyCodeAccessibilityElement: CardContentAccessibilityElement {
    var showsCopied: () -> Bool = { false }
    var copy: (() -> Void)?

    override var accessibilityLabel: String? {
        get {
            showsCopied()
                ? String(localized: "Copied", bundle: #bundle)
                : String(localized: "Copy", bundle: #bundle)
        }
        set {}
    }

    override func accessibilityActivate() -> Bool {
        copy?()
        return copy != nil
    }
}

/// A VoiceOver element for a part of the document, which can lie on cards that scroll sideways.
///
/// A swipe left or right with three fingers scrolls the element's card.
package class CardContentAccessibilityElement: UIAccessibilityElement {
    /// A rectangle that the part covers.
    struct Area {
        /// The rectangle in the container's coordinates while no card is scrolled.
        var rect: CGRect

        /// The card that the rectangle lies on, or `nil` for a rectangle outside cards.
        var card: CardInterior?
    }

    /// The rectangles that the part covers, or none for an element that keeps its place while its
    /// card scrolls.
    private(set) var areas: [Area] = []

    /// The cards that a swipe with three fingers can scroll.
    private(set) var cards: [CardID] = []

    /// The view that shows the part.
    var surface: MarkdownSurfaceView? {
        accessibilityContainer as? MarkdownSurfaceView
    }

    /// The text that the ``accessibilityCustomActions`` work on, or `nil` for an element without
    /// text of its own, such as a link inside a paragraph.
    var textRange: DocumentTextRange? {
        nil
    }

    /// The entries of the menu of selected text, for the element's text.
    package override var accessibilityCustomActions: [UIAccessibilityCustomAction]? {
        get {
            takeLatestText()
            return surface?.textActions(of: self)
        }
        set {}
    }

    /// Takes the text that arrived since VoiceOver last read the elements of the view.
    ///
    /// VoiceOver can ask an element that it holds without asking the view for its elements. The
    /// view makes them again only once after a change of the document.
    func takeLatestText() {
        _ = surface?.accessibilityElements
    }

    /// Places the element on the rectangles that the part covers, which move with their cards.
    func setAreas(_ areas: [Area]) {
        self.areas = areas
        cards = areas.compactMap(\.card?.id).reduce(into: []) { cards, card in
            if !cards.contains(card) {
                cards.append(card)
            }
        }
        let frame = areas.reduce(CGRect.null) { $0.union($1.rect) }
        accessibilityFrameInContainerSpace = frame.isNull ? .zero : frame
    }

    /// Places the element on a frame in the container's coordinates, which stays while the cards
    /// that the element reads scroll.
    func setFrame(_ frame: CGRect, cards: [CardID]) {
        areas = []
        self.cards = cards
        accessibilityFrameInContainerSpace = frame
    }

    /// Scrolls the first of the element's cards whose content goes on in the direction.
    ///
    /// The answer is `false` for a swipe up or down and at the end of the content, so that UIKit
    /// goes on to the scroll view that shows the document.
    package override func accessibilityScroll(
        _ direction: UIAccessibilityScrollDirection
    ) -> Bool {
        takeLatestText()
        guard let surface else {
            return false
        }
        return cards.contains { surface.scrollCard($0, byPage: direction) }
    }

    /// Where the part shows on the screen.
    package override var accessibilityFrame: CGRect {
        get {
            takeLatestText()
            let areas = areas
            guard areas.contains(where: { $0.card != nil }), let surface else {
                return super.accessibilityFrame
            }
            var frame = CGRect.null
            for (index, area) in areas.enumerated()
            where areas.firstIndex(where: { $0.card == area.card }) == index {
                let rect = areas.lazy.filter { $0.card == area.card }
                    .reduce(CGRect.null) { $0.union($1.rect) }
                frame = frame.union(surface.shownFrame(of: Area(rect: rect, card: area.card)))
            }
            return UIAccessibility.convertToScreenCoordinates(frame, in: surface)
        }
        set {
            super.accessibilityFrame = newValue
        }
    }

    /// The rectangles of the part that react to a touch.
    var touchAreas: [Area] {
        areas
    }

    /// The middle of the widest rectangle that the reader sees of the ``touchAreas``, where
    /// VoiceOver touches the screen to open the menu of a link.
    ///
    /// The middle of the whole part can lie beside a link that runs over two lines.
    package override var accessibilityActivationPoint: CGPoint {
        get {
            takeLatestText()
            let areas = touchAreas
            guard let surface, !areas.isEmpty else {
                return super.accessibilityActivationPoint
            }
            let visible = surface.visibleFrames(of: areas)
            let frames = visible.isEmpty ? areas.map(surface.shownFrame) : visible
            guard let widest = frames.max(by: { $0.width < $1.width }) else {
                return super.accessibilityActivationPoint
            }
            let frame = UIAccessibility.convertToScreenCoordinates(widest, in: surface)
            return CGPoint(x: frame.midX, y: frame.midY)
        }
        set {
            super.accessibilityActivationPoint = newValue
        }
    }
}
