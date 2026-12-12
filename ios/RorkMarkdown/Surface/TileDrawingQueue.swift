import QuartzCore
import UIKit

/// Draws tiles that are not on screen yet in main run loop turns that leave time to spare.
///
/// A turn starts when the main run loop wakes up and ends when it goes back to sleep. Just
/// before the run loop sleeps, after Core Animation has committed the turn's frame, the queue
/// draws waiting tiles in the order that they were added. It checks the time before each tile
/// and stops once the turn has run for ``turnLimit``, so a long turn draws no tiles. If tiles
/// are still waiting after that, the queue wakes the run loop again after about one frame.
///
/// When a waiting tile comes on screen before the queue draws it, the view that shows it calls
/// ``TileLayer/drawInNextCommit()``, and the queue skips the tile.
@MainActor
final class TileDrawingQueue {
    /// The queue that the surface views on the main thread share.
    static let main = TileDrawingQueue()

    /// How long a turn may have run for the queue to start drawing another tile in it.
    static let turnLimit: CFTimeInterval = 0.003

    /// The order of the observer that draws, just after Core Animation's commit at 2,000,000.
    private static let drawingOrder: CFIndex = 2_000_001

    private static let wakeUpDelay: TimeInterval = 1.0 / 120

    private var waiting: [TileLayer] = []
    private var turnStart: CFTimeInterval = -.infinity

    /// Observers of the start and end of each main run loop turn.
    ///
    /// They observe only the main run loop, so their handlers run on the main actor.
    private var observers: [CFRunLoopObserver] = []

    /// Wakes the main run loop to draw the tiles that are still waiting.
    ///
    /// The timer runs only on the main run loop, so its handler runs on the main actor.
    private var wakeUp: Timer?

    /// Adds a tile that has no contents yet.
    func add(_ tile: TileLayer) {
        tile.waitsToDraw = true
        waiting.append(tile)
        observeRunLoop()
    }

    private func observeRunLoop() {
        guard observers.isEmpty else {
            return
        }
        let start = CFRunLoopObserverCreateWithHandler(
            nil,
            CFRunLoopActivity.afterWaiting.rawValue,
            true,
            CFIndex.min
        ) { [weak self] _, _ in
            MainActor.assumeIsolated {
                self?.turnStart = CACurrentMediaTime()
            }
        }
        let end = CFRunLoopObserverCreateWithHandler(
            nil,
            CFRunLoopActivity.beforeWaiting.rawValue,
            true,
            Self.drawingOrder
        ) { [weak self] _, _ in
            MainActor.assumeIsolated {
                self?.drawWaitingTiles()
            }
        }
        for observer in [start, end].compactMap(\.self) {
            CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
            observers.append(observer)
        }
    }

    private func drawWaitingTiles() {
        var drawn = 0
        var isDrawing = false
        while drawn < waiting.count {
            let tile = waiting[drawn]
            guard tile.waitsToDraw else {
                drawn += 1
                continue
            }
            guard CACurrentMediaTime() - turnStart < Self.turnLimit else {
                break
            }
            if !isDrawing {
                CATransaction.begin()
                CATransaction.setDisableActions(true)
                isDrawing = true
            }
            drawn += 1
            tile.waitsToDraw = false
            tile.setNeedsDisplay()
            tile.displayIfNeeded()
        }
        if isDrawing {
            CATransaction.commit()
        }
        waiting.removeFirst(drawn)
        if !waiting.isEmpty {
            scheduleWakeUp()
        }
    }

    private func scheduleWakeUp() {
        guard wakeUp == nil else {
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
