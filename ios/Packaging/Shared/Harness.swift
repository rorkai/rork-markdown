import Darwin
import Foundation
import SwiftUI
import UIKit

/// What a harness script asked a packaging app to do, read from its launch arguments.
///
/// A script passes `-mode launch` to measure a cold launch, `-mode gate` to run the panic,
/// session and stream sequence, `-mode panics` to run the panic checks and `-mode bench` to time
/// the bare call and the empty append. Each mode prints its result on one line of standard output
/// and ends the process, so the script reads the line once the launch returns.
enum Harness {
    static var mode: String { UserDefaults.standard.string(forKey: "mode") ?? "" }

    static var app: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String ?? "unknown"
    }

    static func report(_ line: String) {
        print(line)
        fflush(stdout)
    }

    static func end() -> Never {
        exit(0)
    }

    /// The thermal state, which a timed run records when it starts and when it ends.
    static var thermal: String {
        switch ProcessInfo.processInfo.thermalState {
        case .nominal: "nominal"
        case .fair: "fair"
        case .serious: "serious"
        case .critical: "critical"
        @unknown default: "unknown"
        }
    }

    static func milliseconds(_ value: Double) -> String {
        String(format: "%.2f", value)
    }

    static func millisecondsSinceProcessStart() -> Double {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var name: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        let count = UInt32(name.count)
        guard sysctl(&name, count, &info, &size, nil, 0) == 0 else {
            return -1
        }
        let start = info.kp_proc.p_un.__p_starttime
        var now = timeval()
        gettimeofday(&now, nil)
        let seconds = Double(now.tv_sec - start.tv_sec)
        let microseconds = Double(now.tv_usec - start.tv_usec)
        return seconds * 1000 + microseconds / 1000
    }
}

/// A view that calls back once, at the first display refresh after it enters a window.
///
/// That refresh comes after the first frame that holds the view was committed, so the time
/// from process start to the callback is the time to first frame that the launch measurement
/// reports.
struct FirstFrameProbe: UIViewRepresentable {
    let onFirstFrame: @MainActor (Double) -> Void

    func makeUIView(context: Context) -> ProbeView {
        ProbeView(onFirstFrame: onFirstFrame)
    }

    func updateUIView(_ view: ProbeView, context: Context) {}
}

final class ProbeView: UIView {
    private let onFirstFrame: @MainActor (Double) -> Void
    private var link: CADisplayLink?

    init(onFirstFrame: @escaping @MainActor (Double) -> Void) {
        self.onFirstFrame = onFirstFrame
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard window != nil, link == nil else {
            return
        }
        let link = CADisplayLink(target: self, selector: #selector(refresh))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    @objc private func refresh(_ link: CADisplayLink) {
        link.invalidate()
        onFirstFrame(Harness.millisecondsSinceProcessStart())
    }
}

extension Harness {
    static func reportLaunch(_ milliseconds: Double) {
        report(
            "LAUNCH app=\(app) first_frame_ms=\(Self.milliseconds(milliseconds)) thermal=\(thermal)"
        )
    }
}
