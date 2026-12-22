import QuartzCore
import UIKit

/// Work that a ``SpareTimeQueue`` does piece by piece.
@MainActor
protocol SpareTimeWork: AnyObject {
    /// Whether a piece of the work is left to do.
    var isWaiting: Bool { get }

    /// Whether the next piece goes ahead of the pieces of other work, also in a turn that has no
    /// time left.
    var isUrgent: Bool { get }

    /// Does the next piece of the work.
    func doNextPiece()
}

extension SpareTimeWork {
    var isUrgent: Bool {
        false
    }
}

/// Does work that can wait in main run loop turns that leave time to spare.
///
/// A turn starts when the main run loop wakes up and ends when it goes back to sleep. Just
/// before the run loop sleeps, after Core Animation has committed the turn's frame, the queue
/// does one piece of each waiting work. Urgent work goes first, and the rest follows in the order
/// that it was added. The queue checks the time before each piece and does no more pieces once
/// the turn has run for ``turnLimit``, so a long turn does only the pieces of urgent work. If work
/// is still waiting after that, the queue wakes the run loop again after about one frame.
///
/// Surface views draw their tiles that are not on screen yet in these pieces, and they make and
/// measure the views of renderers.
@MainActor
package final class SpareTimeQueue {
    /// The queue that the surface views on the main thread share.
    package static let main = SpareTimeQueue()

    /// How long a turn may have run for the queue to start another piece of work in it.
    static let turnLimit: CFTimeInterval = 0.003

    /// The order of the observer that does the work, just after Core Animation's commit at
    /// 2,000,000.
    private static let workOrder: CFIndex = 2_000_001

    private static let wakeUpDelay: TimeInterval = 1.0 / 120

    /// Returns the current time in seconds.
    private let now: @MainActor () -> Double

    /// Whether the turns of the main run loop start and end the queue's turns.
    private let followsMainRunLoop: Bool

    private var waiting: [any SpareTimeWork] = []
    private var queued: Set<ObjectIdentifier> = []
    private var turnStart: CFTimeInterval

    /// Counts the turns that started.
    private(set) var turn: UInt64 = 0

    /// The turn in which a view on screen last took a step toward being shown, or `nil` before
    /// the first.
    ///
    /// The surfaces that share the queue share it, so together they take at most one such step
    /// in a turn that has no time left.
    private var stepOnScreenTurn: UInt64?

    /// Observers of the start and end of each main run loop turn.
    ///
    /// They observe only the main run loop, so their handlers run on the main actor.
    private var observers: [CFRunLoopObserver] = []

    /// Wakes the main run loop to do the work that is still waiting.
    ///
    /// The timer runs only on the main run loop, so its handler runs on the main actor.
    private var wakeUp: Timer?

    private init() {
        now = CACurrentMediaTime
        followsMainRunLoop = true
        turnStart = CACurrentMediaTime()
    }

    /// Creates a queue whose turns start only when you call ``startTurn()`` and end only when you
    /// call ``doWaitingWork()``.
    ///
    /// - Parameter now: Returns the current time in seconds.
    package init(now: @escaping @MainActor () -> Double) {
        self.now = now
        followsMainRunLoop = false
        turnStart = now()
    }

    /// The number of the current turn.
    ///
    /// Core Animation displays every layer of a commit in the same turn, so all layers that draw
    /// in one commit read the same number. The first read installs the queue's run loop
    /// observers, and the count starts from there.
    package var currentTurn: UInt64 {
        observeRunLoop()
        return turn
    }

    /// Whether work waits in the queue.
    package var hasWaitingWork: Bool {
        !waiting.isEmpty
    }

    /// How long the current turn has run, in seconds.
    var timeInTurn: Double {
        observeRunLoop()
        return now() - turnStart
    }

    /// Whether the current turn has run for less than ``turnLimit``.
    var turnHasTimeLeft: Bool {
        timeInTurn < Self.turnLimit
    }

    /// Whether a view on screen has taken a step toward being shown in the current turn.
    var hasStepOnScreenInTurn: Bool {
        stepOnScreenTurn == turn
    }

    /// Records that a view on screen took a step toward being shown in the current turn.
    func recordStepOnScreen() {
        stepOnScreenTurn = turn
    }

    /// Adds work, unless it waits in the queue already.
    ///
    /// Work that arrives just before the main run loop sleeps can miss the current turn. That
    /// happens when the queue installs its observers in Core Animation's commit, and when the work
    /// arrives after the queue's observer has run. The queue therefore wakes the run loop after
    /// about one frame, so the work never waits for an unrelated event.
    func add(_ work: any SpareTimeWork) {
        guard queued.insert(ObjectIdentifier(work)).inserted else {
            return
        }
        waiting.append(work)
        observeRunLoop()
        scheduleWakeUp()
    }

    /// Starts a turn.
    package func startTurn() {
        turnStart = now()
        turn &+= 1
    }

    /// Does one piece of each urgent work, then one piece of each other waiting work while the
    /// turn has time left, in one transaction.
    package func doWaitingWork() {
        let works = waiting
        waiting = []
        var isWorking = false
        let urgent = works.map(\.isUrgent)
        for urgentPass in [true, false] {
            for (work, wasUrgent) in zip(works, urgent) where wasUrgent == urgentPass {
                guard work.isWaiting, now() - turnStart < Self.turnLimit || work.isUrgent else {
                    continue
                }
                if !isWorking {
                    CATransaction.begin()
                    isWorking = true
                }
                work.doNextPiece()
            }
        }
        for work in works {
            if work.isWaiting {
                waiting.append(work)
            } else {
                queued.remove(ObjectIdentifier(work))
            }
        }
        if isWorking {
            CATransaction.commit()
        }
        if !waiting.isEmpty {
            scheduleWakeUp()
        }
    }

    /// Installs the observers that start and end the queue's turns, unless they exist already.
    ///
    /// The turn that installs them started before the queue could see it, so it counts from now.
    private func observeRunLoop() {
        guard followsMainRunLoop, observers.isEmpty else {
            return
        }
        turnStart = now()
        let start = CFRunLoopObserverCreateWithHandler(
            nil,
            CFRunLoopActivity.afterWaiting.rawValue,
            true,
            CFIndex.min
        ) { [weak self] _, _ in
            MainActor.assumeIsolated {
                self?.startTurn()
            }
        }
        let end = CFRunLoopObserverCreateWithHandler(
            nil,
            CFRunLoopActivity.beforeWaiting.rawValue,
            true,
            Self.workOrder
        ) { [weak self] _, _ in
            MainActor.assumeIsolated {
                self?.doWaitingWork()
            }
        }
        for observer in [start, end].compactMap(\.self) {
            CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
            observers.append(observer)
        }
    }

    private func scheduleWakeUp() {
        guard followsMainRunLoop, wakeUp == nil else {
            return
        }
        let timer = Timer(timeInterval: Self.wakeUpDelay, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.wakeUp = nil
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        wakeUp = timer
    }
}
