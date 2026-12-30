import QuartzCore
import UIKit

/// Work that an ``IdleQueue`` does piece by piece.
@MainActor
protocol IdleWork: AnyObject {
    /// Whether a piece of the work is left to do.
    var isWaiting: Bool { get }

    /// Whether the next piece goes ahead of the pieces of other work, also in a turn that has no
    /// time left.
    var isUrgent: Bool { get }

    /// Does the next piece of the work.
    func doNextPiece()
}

extension IdleWork {
    var isUrgent: Bool {
        false
    }
}

/// Does work that can wait in main run loop turns that leave time to spare.
///
/// A turn starts when the main run loop wakes up and ends when it goes back to sleep. Just
/// before the run loop sleeps, after Core Animation has committed the turn's frame, the queue
/// does one piece of each waiting work. Urgent work goes first, and the rest follows in the order
/// that it was added. The queue checks the time before each piece and starts no more pieces once
/// ``turnLimit`` has passed, so a long turn does only the pieces of urgent work. If work is still
/// waiting after that, the queue goes on in the next frame.
///
/// All turns of a frame share the limit. The main run loop can wake up again in the same frame, as
/// when a layout job ends, and with a limit for each turn, their work together could take longer than
/// the frame. After a turn with work, the time therefore counts on until the next frame starts.
///
/// Frames can also leave no time for seconds, as when an animation of the app takes most of each
/// one. The queue then does a single piece after every ``longestPause``.
///
/// Surface views draw their tiles that are not on screen yet in these pieces, and they make and
/// measure the views of renderers.
@MainActor
package final class IdleQueue {
    /// The queue that the surface views on the main thread share.
    package static let main = IdleQueue()

    /// How long a turn or its frame may have run for the queue to start another piece of work.
    ///
    /// The limit is meant for a frame at 120 Hz, whose rest has to hold the last piece. In the
    /// heaviest frames of a fling on an iPhone 17 Pro, the main thread did about two million
    /// instructions in a millisecond (2026-12-30), and a full tile of Japanese text takes about six
    /// million.
    static let turnLimit: CFTimeInterval = 0.004

    /// How long after the start of a frame a turn starts another one, although the queue still waits
    /// for the next frame.
    ///
    /// The display link that wakes the queue fires at 60 Hz at most on an iPhone, unless the app sets
    /// `CADisableMinimumFrameDurationOnPhone` in its Info.plist. UIKit still scrolls at 120 Hz there,
    /// and every second frame of the scroll would get no time. The value is a little less than a
    /// frame at 120 Hz, because a frame's first turn can start late.
    private static let shortestFrame: CFTimeInterval = 0.0075

    /// How long work waits without a piece before the queue does one in a frame that has no time
    /// left.
    ///
    /// Such a piece can make its frame too long, so it stays rare. At ten pieces in a second, the
    /// text next to the screen is still ready within a second or two.
    private static let longestPause: CFTimeInterval = 0.1

    /// The order of the observer that does the work, just after Core Animation's commit at
    /// 2,000,000.
    private static let workOrder: CFIndex = 2_000_001

    /// Returns the current time in seconds.
    private let now: @MainActor () -> Double

    /// Whether the turns of the main run loop start and end the queue's turns.
    private let followsMainRunLoop: Bool

    /// Runs an action at the start of the next frame, or `nil` if every turn is a frame of its own.
    private let nextFrame: DocumentLayout.FrameScheduler?

    private var waiting: [any IdleWork] = []
    private var queued: Set<ObjectIdentifier> = []
    private var turnStart: CFTimeInterval

    /// When the first turn of the current frame started, or the current turn if the queue does not
    /// wait for the next frame.
    private var frameStart: CFTimeInterval

    /// When the queue last did a piece that was not urgent, or when work came into the empty queue
    /// if that was later.
    private var pauseStart: CFTimeInterval

    /// Whether the next frame wakes the queue, because work waits or because the queue has worked in
    /// the current frame.
    private var waitsForNextFrame = false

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

    private init() {
        now = CACurrentMediaTime
        followsMainRunLoop = true
        nextFrame = { NextFrame.main.schedule($0) }
        turnStart = CACurrentMediaTime()
        frameStart = turnStart
        pauseStart = turnStart
    }

    /// Creates a queue whose turns start only when you call ``startTurn()`` and end only when you
    /// call ``doWaitingWork()``.
    ///
    /// - Parameters:
    ///   - now: Returns the current time in seconds.
    ///   - nextFrame: Runs an action at the start of the next frame. If it is `nil`, every turn is a
    ///     frame of its own.
    package init(
        now: @escaping @MainActor () -> Double,
        nextFrame: DocumentLayout.FrameScheduler? = nil
    ) {
        self.now = now
        self.nextFrame = nextFrame
        followsMainRunLoop = false
        turnStart = now()
        frameStart = turnStart
        pauseStart = turnStart
    }

    /// The number of the current turn.
    ///
    /// Core Animation displays every layer of a commit in the same turn, so all layers that draw
    /// in one commit read the same number. The first read installs the queue's run loop
    /// observers, and the count starts from there.
    var currentTurn: UInt64 {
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
    /// arrives after the queue's observer has run. The queue therefore also waits for the next
    /// frame, so the work never waits for an unrelated event.
    func add(_ work: any IdleWork) {
        guard queued.insert(ObjectIdentifier(work)).inserted else {
            return
        }
        if waiting.isEmpty {
            pauseStart = now()
        }
        waiting.append(work)
        observeRunLoop()
        waitForNextFrame()
    }

    /// Starts a turn.
    package func startTurn() {
        turnStart = now()
        if !waitsForNextFrame || turnStart - frameStart > Self.shortestFrame {
            frameStart = turnStart
        }
        turn &+= 1
    }

    /// Whether the queue may start another piece of work that is not urgent.
    private var hasTime: Bool {
        now() - frameStart < Self.turnLimit || now() - pauseStart > Self.longestPause
    }

    /// Does one piece of each urgent work, then one piece of each other waiting work while the
    /// frame has time left, in one transaction.
    package func doWaitingWork() {
        let works = waiting
        waiting = []
        var isWorking = false
        let urgent = works.map(\.isUrgent)
        for urgentPass in [true, false] {
            for (work, wasUrgent) in zip(works, urgent) where wasUrgent == urgentPass {
                let isUrgent = work.isUrgent
                guard work.isWaiting, isUrgent || hasTime else {
                    continue
                }
                if !isWorking {
                    CATransaction.begin()
                    isWorking = true
                }
                work.doNextPiece()
                if !isUrgent {
                    pauseStart = now()
                }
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
        if isWorking || !waiting.isEmpty {
            waitForNextFrame()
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
        frameStart = turnStart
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

    /// Starts a frame when the display shows the next one, which also wakes the main run loop.
    ///
    /// The frame starts with the turn, because other work for the frame can run before this action.
    private func waitForNextFrame() {
        guard let nextFrame, !waitsForNextFrame else {
            return
        }
        waitsForNextFrame = true
        nextFrame { [weak self] in
            guard let self else {
                return
            }
            waitsForNextFrame = false
            frameStart = turnStart
        }
    }
}
