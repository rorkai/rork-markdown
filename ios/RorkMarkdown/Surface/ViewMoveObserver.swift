import QuartzCore
import UIKit

/// Gives a layout pass to each Markdown view that moved without one.
///
/// A stack that changes the order of its rows moves the Markdown views in them but does not lay
/// them out, and UIKit does not tell a view that a view around it moved. At the end of each turn of
/// the main run loop, the observer therefore compares the visible part of each Markdown view with
/// that of its latest layout pass. It wakes no turn of its own, so it does nothing while the app is
/// at rest.
///
/// The observer also tells a view when UIKit has ended an animation of its list to another width,
/// or when a finger lands on the list meanwhile, because the document waits for that with some of
/// its heights.
@MainActor
final class ViewMoveObserver {
    /// The observer that the views on the main thread share.
    static let main = ViewMoveObserver()

    /// The order of the run loop observer, just after the one that commits Core Animation's
    /// implicit transaction at 2,000,000 (iOS 26.5 and 27.2, 2026-12-23).
    private static let order: CFIndex = 2_000_001

    private let views = NSHashTable<MarkdownSurfaceView>.weakObjects()

    /// Observes the end of each turn of the main run loop.
    ///
    /// The observer runs only on the main run loop, so its handler runs on the main actor.
    private var turnEnd: CFRunLoopObserver?

    private init() {}

    /// Starts to look for moves of a view.
    func add(_ view: MarkdownSurfaceView) {
        views.add(view)
        guard turnEnd == nil else {
            return
        }
        turnEnd = CFRunLoopObserverCreateWithHandler(
            nil,
            CFRunLoopActivity.beforeWaiting.rawValue,
            true,
            Self.order
        ) { [weak self] _, _ in
            MainActor.assumeIsolated {
                self?.layoutMovedViews()
            }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), turnEnd, .commonModes)
    }

    /// Stops looking for moves of a view.
    func remove(_ view: MarkdownSurfaceView) {
        views.remove(view)
    }

    /// Lays out all views that moved in one commit, together with those that waited for their list.
    private func layoutMovedViews() {
        let views = views.allObjects
        let waiting = views.filter(\.canUpdateHeightsOffScreen)
        let moved = views.filter { $0.needsLayoutAfterMove() }
        guard !waiting.isEmpty || !moved.isEmpty else {
            return
        }
        CATransaction.begin()
        for view in waiting {
            view.updateHeightsOffScreen()
        }
        for view in moved {
            view.setNeedsLayout()
        }
        CATransaction.commit()
    }
}
