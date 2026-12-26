import Dispatch

/// The actor that owns the glyph renderer and its atlas.
///
/// The actor runs on one serial queue of its own at the user-interactive quality of service.
@globalActor
package actor TextRenderActor {
    /// The actor that the glyph renderer and the atlas belong to.
    package static let shared = TextRenderActor()

    private static let queue = DispatchSerialQueue(
        label: "RorkMarkdown.text-render",
        qos: .userInteractive
    )

    /// Runs the actor's jobs on its serial queue.
    package nonisolated var unownedExecutor: UnownedSerialExecutor {
        Self.queue.asUnownedSerialExecutor()
    }
}
