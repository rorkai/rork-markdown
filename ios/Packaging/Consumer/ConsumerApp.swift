import Foundation
import Observation
import RorkStream
import SwiftUI

/// An app that streams from the test sender and, in every packaging option, calls each export of
/// the C ABI.
///
/// The stream-only baseline builds the same sources without the `CORE` condition, so the size
/// and launch measurements subtract everything but the core and the code that calls it.
@main
struct ConsumerApp: App {
    @State private var model = ConsumerModel()

    var body: some Scene {
        WindowGroup {
            ZStack(alignment: .bottom) {
                VideoSurface(view: model.videoView)
                    .ignoresSafeArea()
                Text(model.status)
                    .padding()
            }
            .background(
                FirstFrameProbe { milliseconds in
                    model.start(firstFrame: milliseconds)
                }
            )
        }
    }
}

@MainActor
@Observable
final class ConsumerModel {
    private(set) var status = "Ready"
    let videoView = StreamVideoView(frame: .zero)

    func start(firstFrame milliseconds: Double) {
        switch Harness.mode {
        case "launch":
            Harness.reportLaunch(milliseconds)
            Harness.end()
        case "gate":
            Task { await runGate() }
        case "panics":
            finish(with: CoreRun.panicChecks())
        case "bench":
            finish(with: CoreRun.bench())
        default:
            break
        }
    }

    private func runGate() async {
        let defaults = UserDefaults.standard
        guard let sender = defaults.string(forKey: "sender").flatMap(URL.init(string:)) else {
            finish(with: "GATE app=\(Harness.app) error=missing-sender")
            return
        }
        if !["127.0.0.1", "localhost"].contains(sender.host() ?? "") {
            status = "Waiting for local network access"
            guard await LocalNetworkAccess.wait(for: sender, timeout: .seconds(60)) else {
                finish(with: "GATE app=\(Harness.app) error=sender-unreachable")
                return
            }
        }
        let seconds = defaults.double(forKey: "seconds")
        var fields = ["GATE app=\(Harness.app)", "panic=\(CoreRun.panicAndRecover())"]
        fields += await StreamRun(view: videoView).run(
            sender: sender,
            frames: 150,
            timeout: .seconds(seconds > 0 ? seconds : 30)
        )
        finish(with: fields.joined(separator: " "))
    }

    private func finish(with line: String) {
        status = line
        Harness.report(line)
        Harness.end()
    }
}

struct VideoSurface: UIViewRepresentable {
    let view: StreamVideoView

    func makeUIView(context: Context) -> StreamVideoView {
        view
    }

    func updateUIView(_ view: StreamVideoView, context: Context) {}
}
