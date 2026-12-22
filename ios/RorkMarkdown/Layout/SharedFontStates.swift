import Synchronization

/// Gives layouts one font state to share, and a new one once it holds too many fonts.
///
/// A ``CoreFontState`` keeps each of its fonts until it is freed. A layout keeps the state that it
/// was built with, so a state that made way for a new one is freed with the last of its layouts.
/// An app that shows its text at one size after another thus keeps the fonts of the text that it
/// still shows, and not those of every size.
package final class SharedFontStates: Sendable {
    private let fontLimit: Int
    private let state = Mutex<CoreFontState?>(nil)

    /// Creates an instance that makes a state when a layout first asks for one.
    ///
    /// - Parameter fontLimit: The most fonts that a state holds when a layout gets it. The layout
    ///   can then add more.
    package init(fontLimit: Int) {
        self.fontLimit = fontLimit
    }

    /// The state for the next layout, or `nil` when the core was built for another version of the
    /// C ABI or cannot create a state.
    package var current: CoreFontState? {
        state.withLock { state in
            if let state, state.fontCount <= fontLimit {
                return state
            }
            state = try? CoreFontState()
            return state
        }
    }
}
