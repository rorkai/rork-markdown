import CRorkMarkdown
import Dispatch
import Synchronization

/// Frees values that the main actor no longer needs on a background queue.
///
/// On the main actor, the time that it takes to free the layouts of a long document would land in
/// the frame that lets go of the document. Freeing many objects also slows down a parse or a layout
/// that allocates at the same time, even on another core. The queue therefore frees nothing while
/// such work runs, unless it holds more than its limit or memory runs low.
package final class BackgroundRelease: Sendable {
    /// The instance that documents hand the layouts they drop to.
    static let shared = makeShared()

    /// The most bytes that the shared instance holds while work pauses it, as the documents
    /// estimate them.
    ///
    /// Eight documents of 350 KB came to 238 MB by that estimate, and an iOS 27.2 simulator
    /// measured 206 MB for them (2026-12-15). The app used that memory while it showed those
    /// documents. Opening another document right after them raised the estimate to 288 MB at most.
    /// The limit leaves room for them and for the next document, and it keeps a stream whose layout
    /// jobs never stop from holding more.
    static let sharedLimit = 300 << 20

    private let schedule: @Sendable (@escaping @Sendable () -> Void) -> Void
    private let state: Mutex<State>

    private struct State {
        /// The total cost that the instance holds at most while work pauses it.
        let limit: Int

        var parcels: [any Droppable] = []

        /// The sum of the costs of the elements that the parcels hold.
        var heldCost = 0

        /// The number of jobs that pause the drain now.
        var pauses = 0

        /// Whether a drain is scheduled or running.
        var isDraining = false

        /// Whether the drain frees every parcel whatever the pauses, from a memory warning until
        /// the instance holds nothing.
        var freesEverything = false

        /// The source that reports low memory to the shared instance.
        var pressure: (any DispatchSourceMemoryPressure)?

        var mayFree: Bool {
            pauses == 0 || heldCost > limit || freesEverything
        }

        /// Marks a drain as started if none runs and the parcels may be freed.
        ///
        /// - Returns: Whether the caller schedules the drain.
        mutating func startsDrain() -> Bool {
            guard !isDraining, !parcels.isEmpty, mayFree else {
                return false
            }
            isDraining = true
            return true
        }
    }

    /// Creates an instance that frees values in the work that `schedule` runs.
    ///
    /// - Parameters:
    ///   - limit: The total cost that the instance holds at most while work pauses it.
    ///   - schedule: Runs the work that frees values. Tests pass their own function to choose
    ///     when that work runs.
    package init(
        limit: Int,
        schedule: @escaping @Sendable (@escaping @Sendable () -> Void) -> Void
    ) {
        self.schedule = schedule
        state = Mutex(State(limit: limit))
    }

    private static func makeShared() -> BackgroundRelease {
        let queue = DispatchQueue(label: "RorkMarkdown.BackgroundRelease", qos: .utility)
        let release = BackgroundRelease(limit: sharedLimit) { queue.async(execute: $0) }
        let pressure = DispatchSource.makeMemoryPressureSource(
            eventMask: [.warning, .critical],
            queue: queue
        )
        pressure.setEventHandler {
            release.memoryRunsLow()
        }
        pressure.activate()
        release.state.withLock { $0.pressure = pressure }
        return release
    }

    /// Frees the elements of an array on the queue, one element at a time.
    ///
    /// Pass the caller's last reference with `consume`. The objects that only the array holds are
    /// then freed on the queue. Pass only elements whose objects may be freed on any thread.
    ///
    /// - Parameters:
    ///   - elements: The elements to free.
    ///   - cost: Returns how much of the limit an element takes, such as the number of bytes that
    ///     it keeps.
    package func release<Element>(_ elements: consuming [Element], cost: (Element) -> Int) {
        guard !elements.isEmpty else {
            return
        }
        let costs = elements.map(cost)
        let total = costs.reduce(0, +)
        release(Parcel(consume elements, costs: costs), cost: total)
    }

    /// Frees what a document of the core no longer shows on the queue, one block or replaced
    /// fragment at a time.
    ///
    /// - Parameters:
    ///   - layouts: The layouts from `rmd_document_layout_take_dropped`, which the queue owns now.
    ///   - byteCount: The number of bytes that they keep.
    func release(_ layouts: OpaquePointer, byteCount: Int) {
        release(DroppedLayouts(layouts, cost: byteCount), cost: byteCount)
    }

    /// Frees a layout job whose results no document shows on the queue.
    ///
    /// - Parameters:
    ///   - job: The job from `rmd_document_layout_take_job`, which the queue owns now.
    ///   - byteCount: The number of bytes that its results keep.
    func release(job: OpaquePointer, byteCount: Int) {
        release(UnusedJob(job, cost: byteCount), cost: byteCount)
    }

    /// Frees the layouts that documents shared before their first frame on the queue.
    ///
    /// - Parameters:
    ///   - layouts: The layouts from `rmd_recent_layouts_create`, which the queue owns now.
    ///   - byteCount: The number of bytes that they keep.
    func release(recentLayouts layouts: OpaquePointer, byteCount: Int) {
        release(RecentLayouts(layouts, cost: byteCount), cost: byteCount)
    }

    private func release(_ parcel: any Droppable, cost: Int) {
        let startsDrain = state.withLock { state in
            state.parcels.append(parcel)
            state.heldCost += cost
            return state.startsDrain()
        }
        if startsDrain {
            schedule { self.drain() }
        }
    }

    /// Runs work during which the queue frees nothing, such as a parse or a layout job.
    ///
    /// A drain that runs when the work starts stops after the element that it frees. If the queue
    /// holds more than its limit during the work, it frees elements until it holds no more than
    /// the limit. If memory runs low, it frees everything that it holds, and pauses again once it
    /// holds nothing.
    @MainActor
    package func pausing<Value>(_ work: () async -> Value) async -> Value {
        pause()
        defer {
            resume()
        }
        return await work()
    }

    private func pause() {
        state.withLock { $0.pauses += 1 }
    }

    private func resume() {
        let startsDrain = state.withLock { state in
            state.pauses -= 1
            return state.startsDrain()
        }
        if startsDrain {
            schedule { self.drain() }
        }
    }

    /// Frees everything that the instance holds, whatever the work that runs.
    package func memoryRunsLow() {
        let startsDrain = state.withLock { state in
            guard !state.parcels.isEmpty else {
                return false
            }
            state.freesEverything = true
            return state.startsDrain()
        }
        if startsDrain {
            schedule { self.drain() }
        }
    }

    private func drain() {
        while let parcel = nextParcel() {
            let dropped = parcel.dropLast()
            state.withLock { state in
                state.heldCost -= dropped.cost
                if dropped.isEmpty {
                    state.parcels.removeFirst()
                    if state.parcels.isEmpty {
                        state.freesEverything = false
                    }
                }
            }
        }
    }

    /// Returns the parcel to free an element of, or `nil` when the drain ends.
    private func nextParcel() -> (any Droppable)? {
        state.withLock { state in
            guard let parcel = state.parcels.first, state.mayFree else {
                state.isDraining = false
                return nil
            }
            return parcel
        }
    }
}

/// Elements that ``BackgroundRelease`` frees one at a time.
private protocol Droppable: AnyObject, Sendable {
    /// Frees the last element.
    ///
    /// - Returns: The cost of the element, and whether no element is left.
    func dropLast() -> (cost: Int, isEmpty: Bool)
}

/// The elements of one array that ``BackgroundRelease`` holds until it frees them.
///
/// It is `@unchecked Sendable` because only the drain reads or changes the elements, and one
/// drain runs at a time. The caller of ``BackgroundRelease/release(_:cost:)`` passes only
/// elements whose objects may be freed on any thread.
private final class Parcel<Element>: Droppable, @unchecked Sendable {
    private var elements: [Element]
    private var costs: [Int]

    init(_ elements: consuming [Element], costs: [Int]) {
        self.elements = elements
        self.costs = costs
    }

    func dropLast() -> (cost: Int, isEmpty: Bool) {
        elements.removeLast()
        return (costs.removeLast(), elements.isEmpty)
    }
}

/// Layouts that a document of the core no longer shows.
///
/// It is `@unchecked Sendable` because only the drain frees them, and one drain runs at a time.
private final class DroppedLayouts: Droppable, @unchecked Sendable {
    private var layouts: OpaquePointer?

    /// The number of bytes that the layouts still keep.
    private var cost: Int

    init(_ layouts: OpaquePointer, cost: Int) {
        self.layouts = layouts
        self.cost = cost
    }

    func dropLast() -> (cost: Int, isEmpty: Bool) {
        var byteCount = 0
        var isEmpty = false
        let status = rmd_dropped_layouts_release_next(layouts, &byteCount, &isEmpty)
        guard status == RMD_OK, !isEmpty else {
            _ = rmd_dropped_layouts_free(&layouts)
            return (cost, true)
        }
        cost -= byteCount
        return (byteCount, false)
    }
}

/// A layout job whose document is gone or changed before the job ended.
///
/// It is `@unchecked Sendable` because only the drain frees the job, and one drain runs at a time.
private final class UnusedJob: Droppable, @unchecked Sendable {
    private var job: OpaquePointer?
    private let cost: Int

    init(_ job: OpaquePointer, cost: Int) {
        self.job = job
        self.cost = cost
    }

    func dropLast() -> (cost: Int, isEmpty: Bool) {
        _ = rmd_layout_job_free(&job)
        return (cost, true)
    }
}

/// The layouts that documents shared before their first frame.
///
/// It is `@unchecked Sendable` because only the drain frees them, and one drain runs at a time.
private final class RecentLayouts: Droppable, @unchecked Sendable {
    private var layouts: OpaquePointer?
    private let cost: Int

    init(_ layouts: OpaquePointer, cost: Int) {
        self.layouts = layouts
        self.cost = cost
    }

    func dropLast() -> (cost: Int, isEmpty: Bool) {
        _ = rmd_recent_layouts_free(&layouts)
        return (cost, true)
    }
}
