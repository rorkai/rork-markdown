import Synchronization

/// Gives layouts one font state to share, and a new one once it holds too many fonts.
///
/// A ``CoreFontState`` keeps each of its fonts until it is freed. A layout uses its state only while
/// it is built, so ``BackgroundRelease`` frees a state that made way for a new one once the layouts
/// that got it are built. An app that shows its text at one size after another then does not keep
/// the core's tables and caches for the fonts of every size.
package final class SharedFontStates: Sendable {
    private struct Shared {
        let state: CoreFontState
        var layoutCount = 0
    }

    private let fontLimit: Int
    private let shared = Mutex<Shared?>(nil)

    /// Creates an instance that makes a state when a layout first asks for one.
    ///
    /// - Parameter fontLimit: The most fonts that a state holds before it can make way for a new
    ///   one, as ``stateForLayout()`` describes.
    package init(fontLimit: Int) {
        self.fontLimit = fontLimit
    }

    /// Returns the state for one layout.
    ///
    /// Once the state holds more fonts than the limit, a new one takes its place as soon as the
    /// old one has served as many layouts as it holds fonts. Text that needs more fonts than the
    /// limit would otherwise get a new state for each of its layouts and add its fonts again each
    /// time. A state with more than four times the limit makes way at once. The layouts that get a
    /// state at the same time can still add more fonts to it.
    ///
    /// - Returns: The state, or `nil` when the core was built for another version of the C ABI or
    ///   cannot create a state.
    package func stateForLayout() -> CoreFontState? {
        let (state, retired) = shared.withLock { shared in
            var retired: [CoreFontState] = []
            if let kept = shared, makesWay(kept) {
                retired = [kept.state]
                shared = nil
            }
            if shared == nil {
                shared = (try? CoreFontState()).map { Shared(state: $0) }
            }
            shared?.layoutCount += 1
            return (shared?.state, retired)
        }
        BackgroundRelease.shared.release(consume retired) { $0.fontCount * Self.bytesPerFont }
        return state
    }

    /// About how many bytes a font of a state takes, for ``BackgroundRelease``.
    private static let bytesPerFont = 45 << 10

    private func makesWay(_ shared: Shared) -> Bool {
        let fontCount = shared.state.fontCount
        return fontCount > fontLimit
            && (shared.layoutCount >= fontCount || fontCount > 4 * fontLimit)
    }
}
