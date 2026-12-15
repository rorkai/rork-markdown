import Dispatch

/// Moves the release of values that the main actor no longer needs to a background queue.
///
/// Freeing the TextKit objects of a long reply takes tens of milliseconds. On the main actor,
/// that time would land in the frame that lets go of the reply.
enum BackgroundRelease {
    private static let queue = DispatchQueue(
        label: "RorkMarkdown.BackgroundRelease",
        qos: .utility
    )

    /// Releases a value on the queue.
    ///
    /// Pass the caller's last reference with `consume`. The objects that only the value holds are
    /// then freed on the queue. Pass only values whose objects may be freed on any thread.
    static func release<Value>(_ value: consuming Value) {
        let parcel = Parcel(consume value)
        queue.async {
            parcel.drop()
        }
    }
}

/// A value that ``BackgroundRelease`` holds until its queue lets go of it.
///
/// It is `@unchecked Sendable` because the queue never reads the value. The queue only drops it,
/// and the caller of ``BackgroundRelease/release(_:)`` passes only values whose objects may be
/// freed on any thread.
private final class Parcel<Value>: @unchecked Sendable {
    private var value: Value?

    init(_ value: consuming Value) {
        self.value = value
    }

    /// Lets go of the value on the calling thread.
    func drop() {
        value = nil
    }
}
