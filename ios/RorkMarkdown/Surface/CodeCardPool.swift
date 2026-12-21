import UIKit

/// The hidden code block cards that the surface views of one window share.
///
/// When a code block leaves a surface's visible area, its card goes to the pool of the surface's
/// window and stays hidden in that surface's container. A surface that needs a card takes one
/// from the pool and moves it into its own container. On the iOS 27.2 simulator on 2026-12-21,
/// moving a card and showing it took about 0.03 ms, and building one and adding it to a window
/// took about 1.4 ms while a transcript scrolled.
///
/// The pool holds its cards strongly, so a card outlives the surface where it waits. Before a
/// surface leaves the window, it calls ``removeCards(from:)`` for its container. Every card in the
/// pool therefore sits hidden in a view of the pool's window or has no superview.
///
/// While a surface shows code blocks and the pool holds fewer than ``spareCount`` cards, the pool
/// builds one card at a time in the main thread's spare time, in that surface's container.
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
        for card in cards where card.superview === container {
            card.removeFromSuperview()
        }
    }

    /// Builds spare cards in a surface's container in the spare time of its queue, until the
    /// pool holds ``spareCount`` cards or the surface leaves the pool's window.
    ///
    /// - Parameters:
    ///   - surface: The surface that shows code blocks in the pool's window.
    ///   - queue: The queue of the surface.
    func buildSpareCards(in surface: MarkdownSurfaceView, queue: SpareTimeQueue) {
        spareBuilder = surface
        if isWaiting {
            queue.add(self)
        }
    }

    var isWaiting: Bool {
        spareBuilder != nil && cards.count < Self.spareCount
    }

    func doNextPiece() {
        guard let surface = spareBuilder, surface.window === window,
            let card = surface.makeSpareCodeView()
        else {
            spareBuilder = nil
            return
        }
        if !add(card) {
            card.removeFromSuperview()
        }
    }
}
