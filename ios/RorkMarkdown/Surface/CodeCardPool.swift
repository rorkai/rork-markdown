import UIKit

/// The hidden code block cards that the surface views of one window share.
///
/// When a code block leaves a surface's visible area, its card goes to the pool of the surface's
/// window and stays hidden in that surface's container. A surface that needs a card takes one
/// from the pool and moves it into its own container. While a transcript scrolled on the iOS 27.2
/// simulator on 2026-12-21, moving a card and showing it took about 0.2 ms, and building one and
/// adding it to the window took 0.8 to 1.4 ms.
///
/// The pool holds its cards strongly, so a card outlives the surface where it waits. Before a
/// surface leaves the window, it calls ``removeCards(from:)`` for its container. Every card in the
/// pool therefore sits hidden in a view of the pool's window or has no superview.
///
/// While a surface shows code blocks and the pool holds fewer than ``spareCount`` cards, the pool
/// builds spare cards in the main thread's spare time, in that surface's container. Building a
/// card in one piece took 1.2 to 1.8 ms on that simulator, so the pool builds each card in three
/// pieces. It creates the card, adds it to the container, and then configures it and lays it out.
/// No piece runs in a turn in which a surface showed a card that it did not show before, because
/// that turn also draws the code of the card.
@MainActor
final class CodeCardPool: SpareTimeWork {
    /// The largest number of cards that a pool holds.
    ///
    /// A hidden card kept 100 to 120 KB of memory at 3x scale on the iOS 27.2 simulator on
    /// 2026-12-21, so a full pool holds about 0.5 MB.
    static let limit = 4

    /// The number of cards that the pool builds ahead while a surface shows code blocks.
    static let spareCount = 2

    /// The hidden cards, the most recently added last.
    private(set) var cards: [CodeBlockView] = []

    /// The surface that builds the next spare card, or `nil` if the pool builds none.
    private weak var spareBuilder: MarkdownSurfaceView?

    /// The spare card that the pool builds until it joins ``cards``.
    private var spareCard: CodeBlockView?

    /// The queue that does the pieces of the spare cards.
    private var spareQueue: SpareTimeQueue?

    /// The turn of ``spareQueue`` in which a surface last showed a card that it did not show
    /// before, or `nil` if no surface did.
    private var showTurn: UInt64?

    private weak var window: UIWindow?

    private init(window: UIWindow) {
        self.window = window
    }

    /// The key of the pool that a window holds as an associated object.
    ///
    /// The window holds its pool, so the pool and its cards go away with the window.
    private static let windowKey = UnsafeRawPointer(
        UnsafeMutableRawPointer.allocate(byteCount: 1, alignment: 1)
    )

    /// Returns the pool of a window, which the window holds from the first call on.
    static func pool(for window: UIWindow) -> CodeCardPool {
        if let pool = existingPool(for: window) {
            return pool
        }
        let pool = CodeCardPool(window: window)
        objc_setAssociatedObject(window, windowKey, pool, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        return pool
    }

    /// Returns the pool of a window, or `nil` if no surface used one in that window yet.
    static func existingPool(for window: UIWindow) -> CodeCardPool? {
        objc_getAssociatedObject(window, windowKey) as? CodeCardPool
    }

    /// Adds a hidden card that ``CodeBlockView/prepareForReuse()`` prepared.
    ///
    /// - Returns: `true` if the pool holds the card, and `false` if it holds ``limit`` cards
    ///   already. If the result is `false`, the caller removes the card from its superview.
    func add(_ card: CodeBlockView) -> Bool {
        guard cards.count < Self.limit, !cards.contains(where: { $0 === card }) else {
            return false
        }
        cards.append(card)
        return true
    }

    /// Removes a card from the pool, preferring one that waits in a container already.
    ///
    /// - Parameter container: The view where the caller shows the card. If no card waits in it,
    ///   the caller adds the card to it.
    /// - Returns: The card, or `nil` if the pool is empty.
    func takeCard(for container: UIView) -> CodeBlockView? {
        let index = cards.lastIndex { $0.superview === container } ?? cards.indices.last
        return index.map { cards.remove(at: $0) }
    }

    /// Removes the cards that wait in a container from that container and keeps them.
    ///
    /// A surface calls it before it leaves the window, so that no card waits outside the window.
    func removeCards(from container: UIView) {
        for card in cards + [spareCard].compactMap(\.self) where card.superview === container {
            card.removeFromSuperview()
        }
    }

    /// Builds spare cards in a surface's container in the spare time of its queue, until the
    /// pool holds ``spareCount`` cards or the surface leaves the pool's window.
    ///
    /// - Parameters:
    ///   - surface: The surface that shows code blocks in the pool's window.
    ///   - queue: The queue of the surface.
    ///   - showedCard: Whether the surface showed a card in this turn that it did not show
    ///     before.
    func buildSpareCards(
        in surface: MarkdownSurfaceView,
        queue: SpareTimeQueue,
        showedCard: Bool
    ) {
        spareBuilder = surface
        spareQueue = queue
        if showedCard {
            showTurn = queue.currentTurn
        }
        if isWaiting {
            queue.add(self)
        }
    }

    var isWaiting: Bool {
        spareBuilder != nil && cards.count < Self.spareCount
    }

    func doNextPiece() {
        guard let window, let surface = spareBuilder, surface.window === window,
            let queue = spareQueue
        else {
            spareBuilder = nil
            return
        }
        guard queue.currentTurn != showTurn else {
            return
        }
        guard let card = spareCard else {
            let card = CodeBlockView()
            card.isHidden = true
            spareCard = card
            return
        }
        guard card.superview != nil else {
            surface.addSpareCodeView(card)
            return
        }
        surface.prepareSpareCodeView(card)
        spareCard = nil
        if !add(card) {
            card.removeFromSuperview()
        }
    }
}
