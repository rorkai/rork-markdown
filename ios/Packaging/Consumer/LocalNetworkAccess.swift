import Foundation
import Network
import os

/// Waits until iOS lets the app reach the sender on the local network.
///
/// iOS asks the person whether the app may use the local network the first time the app connects
/// to a host on it. If the first request fails and the process exits at once, iOS 27 neither shows
/// that question nor records it, so a gate run holds a connection open until it becomes ready.
enum LocalNetworkAccess {
    /// Returns whether a TCP connection to the sender's host and port became ready within
    /// `timeout`.
    static func wait(for sender: URL, timeout: Duration) async -> Bool {
        guard let host = sender.host(),
            let port = NWEndpoint.Port(rawValue: UInt16(sender.port ?? 80))
        else {
            return false
        }
        let connection = NWConnection(host: NWEndpoint.Host(host), port: port, using: .tcp)
        let ready: Bool = await withCheckedContinuation { continuation in
            let resumed = OSAllocatedUnfairLock(initialState: false)
            let resume: @Sendable (Bool) -> Void = { value in
                let first = resumed.withLock { done in
                    defer { done = true }
                    return !done
                }
                if first {
                    continuation.resume(returning: value)
                }
            }
            connection.stateUpdateHandler = { state in
                switch state {
                case .ready: resume(true)
                case .failed, .cancelled: resume(false)
                default: break
                }
            }
            connection.start(queue: .global())
            Task {
                try? await Task.sleep(for: timeout)
                resume(false)
            }
        }
        connection.cancel()
        return ready
    }
}
