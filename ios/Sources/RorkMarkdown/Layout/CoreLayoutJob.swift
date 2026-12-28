import CRorkMarkdown

/// Blocks of a document that the core lays out away from the main actor.
///
/// It is `@unchecked Sendable` because one thread at a time uses it. The document makes it on the
/// main actor, a task runs it, and the main actor takes it back once ``run()`` has returned.
final class CoreLayoutJob: @unchecked Sendable {
    /// Tells the results apart from those of a job that started before a new width, a new style or
    /// another document.
    let generation: UInt64

    /// The core's job, which holds the results once it has run.
    private(set) var pointer: OpaquePointer?

    private let callbacks: LayoutCallbacks

    /// Whether the core failed outside the layout of an element.
    private(set) var hasFailed = false

    /// Whether the document took the results.
    var isInstalled = false

    /// Takes ownership of a job that a document gave.
    ///
    /// - Parameters:
    ///   - job: The core's job.
    ///   - generation: The generation of the document.
    ///   - callbacks: The answers of the document, whose colors and images the job takes as they
    ///     are now.
    init(taking job: OpaquePointer, generation: UInt64, of callbacks: LayoutCallbacks) {
        pointer = job
        self.generation = generation
        self.callbacks = callbacks.makeCopy()
    }

    deinit {
        if let pointer, !isInstalled, callbacks.byteCount > 0 {
            BackgroundRelease.shared.release(job: pointer, byteCount: callbacks.byteCount)
        } else {
            _ = rmd_layout_job_free(&pointer)
        }
    }

    /// Lays out the blocks, and stops after the current element once the task is canceled.
    @concurrent
    nonisolated func run() async {
        callbacks.shouldContinue = { !Task.isCancelled }
        runNow()
    }

    /// Lays out the blocks on this thread.
    func runNow() {
        withExtendedLifetime(callbacks) {
            var functions = callbacks.functions
            hasFailed = rmd_layout_job_run(pointer, &functions) != RMD_OK
        }
    }
}
