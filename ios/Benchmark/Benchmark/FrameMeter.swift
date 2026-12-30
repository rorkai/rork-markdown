import QuartzCore
import UIKit

/// Measures how late frames arrive and how long the main thread stays busy at a time.
///
/// A frame counts as a hitch when the display link fires more than one and a half frame
/// durations after the frame before it, and the hitch lasts for the time beyond one frame. The
/// main thread is busy from the moment its run loop wakes until it goes back to sleep, which
/// includes Core Animation's commit. Each busy period is measured in wall time and in the main
/// thread's CPU time, which leaves out the time that other processes on a busy machine took.
@MainActor
final class FrameMeter: NSObject {
    /// What a run measured.
    struct Result: Encodable {
        var seconds: Double
        var frames: Int
        var maximumFramesPerSecond: Int
        var hitchMillisecondsPerSecond: Double
        var longestFrameGapMilliseconds: Double
        var longestBusyMilliseconds: Double
        var longestBusyCPUMilliseconds: Double
        var busyPeriodsOverOneFrameAt120Hertz: Int
        var busyPeriodsOverOneFrameAt120HertzOfCPU: Int

        /// The CPU time that the main thread took while the run measured.
        var mainThreadCPUMilliseconds: Double

        /// The CPU time that all threads of the process took while the run measured.
        var processCPUMilliseconds: Double

        /// The median CPU time of the main thread for one streamed update, or `nil` when the run
        /// streams nothing.
        var medianUpdateCPUMilliseconds: Double?

        /// The longest CPU time of the main thread for one streamed update, or `nil` when the run
        /// streams nothing.
        var longestUpdateCPUMilliseconds: Double?
    }

    /// Called on every frame, before the frame is measured.
    var onFrame: ((CADisplayLink) -> Void)?

    private var link: CADisplayLink?
    /// Observers of the main run loop's turns.
    ///
    /// They observe only the main run loop, so their handlers run on the main actor.
    private var observers: [CFRunLoopObserver] = []
    private var warmUpEnds: CFTimeInterval = 0
    private var measuringSince: CFTimeInterval?
    private var mainThreadCPUSince: UInt64 = 0
    private var processCPUSince: UInt64 = 0
    private var lastTimestamp: CFTimeInterval?
    private var lastFrameEnd: CFTimeInterval = 0
    private var frames = 0
    private var hitches: CFTimeInterval = 0
    private var longestGap: CFTimeInterval = 0
    private var busySince: CFTimeInterval?
    private var busyCPUSince: UInt64 = 0
    private var longestBusy: CFTimeInterval = 0
    private var longestBusyCPU: CFTimeInterval = 0
    private var busyOverBudget = 0
    private var busyCPUOverBudget = 0
    private var updateCPUTimes: [CFTimeInterval] = []

    /// The longest time the main thread may stay busy, one frame at 120 Hz.
    private static let budget: CFTimeInterval = 1.0 / 120

    /// Starts the display link and the run loop observer.
    ///
    /// - Parameter warmUp: The time in seconds to wait before measuring.
    func start(warmUp: CFTimeInterval) {
        warmUpEnds = CACurrentMediaTime() + warmUp
        let link = CADisplayLink(target: self, selector: #selector(tick))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        self.link = link
        for (activity, order) in [
            (CFRunLoopActivity.afterWaiting, CFIndex.min), (.beforeWaiting, CFIndex.max),
        ] {
            let observer = CFRunLoopObserverCreateWithHandler(nil, activity.rawValue, true, order) {
                [weak self] _, activity in
                MainActor.assumeIsolated {
                    self?.runLoop(did: activity)
                }
            }
            if let observer {
                CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
                observers.append(observer)
            }
        }
    }

    /// Stops measuring.
    ///
    /// - Parameter maximumFramesPerSecond: The highest refresh rate of the screen.
    /// - Returns: What the run measured after its warm-up.
    func stop(maximumFramesPerSecond: Int) -> Result {
        link?.invalidate()
        link = nil
        for observer in observers {
            CFRunLoopRemoveObserver(CFRunLoopGetMain(), observer, .commonModes)
        }
        observers = []
        let seconds = max(0.001, lastFrameEnd - (measuringSince ?? lastFrameEnd))
        let updates = updateCPUTimes.sorted()
        let mainThreadCPU =
            measuringSince == nil
            ? 0 : clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) - mainThreadCPUSince
        let processCPU =
            measuringSince == nil
            ? 0 : clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID) - processCPUSince
        return Result(
            seconds: seconds,
            frames: frames,
            maximumFramesPerSecond: maximumFramesPerSecond,
            hitchMillisecondsPerSecond: hitches * 1_000 / seconds,
            longestFrameGapMilliseconds: longestGap * 1_000,
            longestBusyMilliseconds: longestBusy * 1_000,
            longestBusyCPUMilliseconds: longestBusyCPU * 1_000,
            busyPeriodsOverOneFrameAt120Hertz: busyOverBudget,
            busyPeriodsOverOneFrameAt120HertzOfCPU: busyCPUOverBudget,
            mainThreadCPUMilliseconds: Double(mainThreadCPU) / 1_000_000,
            processCPUMilliseconds: Double(processCPU) / 1_000_000,
            medianUpdateCPUMilliseconds: updates.isEmpty ? nil : updates[updates.count / 2] * 1_000,
            longestUpdateCPUMilliseconds: updates.last.map { $0 * 1_000 }
        )
    }

    /// Runs one streamed update and measures the CPU time that the main thread spends on it.
    ///
    /// - Parameter update: Changes the document and applies the change to its layout.
    func measureUpdate(_ update: () -> Void) {
        let start = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
        update()
        let cpu = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
        if measuringSince != nil {
            updateCPUTimes.append(CFTimeInterval(cpu - start) / 1_000_000_000)
        }
    }

    @objc private func tick(_ link: CADisplayLink) {
        onFrame?(link)
        let now = link.timestamp
        defer { lastTimestamp = now }
        guard now >= warmUpEnds else {
            return
        }
        guard measuringSince != nil, let last = lastTimestamp else {
            measuringSince = now
            mainThreadCPUSince = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
            processCPUSince = clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID)
            return
        }
        let frame = link.targetTimestamp - link.timestamp
        let gap = now - last
        frames += 1
        lastFrameEnd = now
        if gap > frame * 1.5 {
            hitches += gap - frame
        }
        longestGap = max(longestGap, gap)
    }

    private func runLoop(did activity: CFRunLoopActivity) {
        let now = CACurrentMediaTime()
        let cpu = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
        if activity == .afterWaiting {
            busySince = now
            busyCPUSince = cpu
            return
        }
        guard let start = busySince, measuringSince != nil else {
            return
        }
        busySince = nil
        let busy = now - start
        let busyCPU = CFTimeInterval(cpu - busyCPUSince) / 1_000_000_000
        longestBusy = max(longestBusy, busy)
        longestBusyCPU = max(longestBusyCPU, busyCPU)
        if busy > Self.budget {
            busyOverBudget += 1
        }
        if busyCPU > Self.budget {
            busyCPUOverBudget += 1
        }
    }
}
