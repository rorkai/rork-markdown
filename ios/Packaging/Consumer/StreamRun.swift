import Foundation
import RorkStream
import Synchronization

/// Creates a rork-stream session, streams from the test sender and counts the frames it decodes.
@MainActor
struct StreamRun {
    let view: StreamVideoView

    /// Returns the fields of the gate line, from `session=` on.
    ///
    /// The run ends once `frames` frames are decoded, or when `timeout` passes without them.
    func run(sender: URL, frames target: Int, timeout: Duration) async -> [String] {
        let loopback = ["127.0.0.1", "localhost"].contains(sender.host() ?? "")
        let session = StreamSession(interfaces: loopback ? .loopback : .all)
        let receiver = Receiver()
        let offer: String
        do {
            try session.addVideo()
            try session.addAudio()
            _ = try session.addChannel(label: "input", ordered: false, maxRetransmits: 0)
            offer = try session.createOffer()
        } catch {
            return ["session=failed", "error=\(token(error))"]
        }
        var fields = ["session=created"]
        let started = ContinuousClock.now
        do {
            try session.applyAnswer(try await answer(to: offer, from: sender))
            try session.start(delegate: receiver)
        } catch {
            session.stop()
            return fields + ["stream=failed", "error=\(token(error))"]
        }
        let deadline = Task {
            try? await Task.sleep(for: timeout)
            receiver.finish()
        }
        var decoded = 0
        var first: ContinuousClock.Instant?
        for await frame in receiver.frames {
            view.enqueue(frame.sampleBuffer)
            decoded += 1
            if first == nil {
                first = .now
            }
            if decoded == target {
                break
            }
        }
        deadline.cancel()
        session.stop()
        fields += [
            "stream=\(decoded >= target ? "ok" : "short")",
            "frames=\(decoded)",
            "access_units=\(receiver.accessUnits)",
        ]
        if let first {
            let toFirst = first - started
            let rest = ContinuousClock.now - first
            let seconds =
                Double(rest.components.seconds) + Double(rest.components.attoseconds) / 1e18
            fields.append("first_frame_ms=\(Harness.milliseconds(milliseconds(toFirst)))")
            if decoded > 1, seconds > 0 {
                fields.append(String(format: "fps=%.1f", Double(decoded - 1) / seconds))
            }
        }
        return fields
    }

    private func answer(to offer: String, from sender: URL) async throws -> String {
        var request = URLRequest(url: sender)
        request.httpMethod = "POST"
        request.setValue("application/sdp", forHTTPHeaderField: "Content-Type")
        request.httpBody = Data(offer.utf8)
        let (body, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 201 else {
            throw SenderError(status: status)
        }
        return String(decoding: body, as: UTF8.self)
    }

    private func milliseconds(_ duration: Duration) -> Double {
        Double(duration.components.seconds) * 1000 + Double(duration.components.attoseconds) / 1e15
    }

    private func token(_ error: any Error) -> String {
        String(describing: error).split(whereSeparator: \.isWhitespace).joined(separator: "_")
    }
}

struct SenderError: Error, CustomStringConvertible {
    let status: Int

    var description: String { "sender-answered-\(status)" }
}

/// Decodes every access unit the session hands over and passes the frames to the main actor.
final class Receiver: StreamSessionDelegate {
    let frames: AsyncStream<H264Decoder.Frame>
    private let continuation: AsyncStream<H264Decoder.Frame>.Continuation
    private let decoder: H264Decoder
    private let units = Mutex(0)

    init() {
        let (frames, continuation) = AsyncStream.makeStream(
            of: H264Decoder.Frame.self,
            bufferingPolicy: .bufferingNewest(16)
        )
        self.frames = frames
        self.continuation = continuation
        decoder = H264Decoder { frame in
            continuation.yield(frame)
        }
    }

    var accessUnits: Int { units.withLock { $0 } }

    func finish() {
        continuation.finish()
    }

    func session(_: StreamSession, didChange state: StreamSession.State) {
        if state == .failed || state == .closed {
            continuation.finish()
        }
    }

    func session(_: StreamSession, didReceive accessUnit: AccessUnit) {
        units.withLock { $0 += 1 }
        decoder.decode(accessUnit)
    }

    func session(_: StreamSession, didOpen _: StreamSession.Channel) {}

    func session(_: StreamSession, didClose _: StreamSession.Channel) {}

    func session(_: StreamSession, didReceive _: Data, on _: StreamSession.Channel, binary _: Bool)
    {}
}
