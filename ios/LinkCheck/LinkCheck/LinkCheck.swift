import CNeighbor
import CRorkMarkdown

/// Calls the core and a second Rust library from one app.
///
/// The app reaches the core through the `RorkMarkdown` package product, the way any app adds
/// it, and links the second library from its own xcframework. Both libraries carry a Rust
/// runtime, so each call shows that its library still runs its own.
enum LinkCheck {
    /// The reply that the check streams through the core, in three pieces that each end in the
    /// middle of a line.
    static let pieces = [
        "# Release notes\n\nThe build now ", "finishes sooner.\n\n- Faster ",
        "start\n- Smaller app",
    ]

    /// Runs every step and describes the ones that failed.
    ///
    /// - Returns: One clause per failed step, such as "rmd_parser_finish returned status 3", or an
    ///   empty array when every step worked.
    static func failures() -> [String] {
        var failures = roundTrip(42)
        failures += streamReply()
        failures += roundTrip(7)
        return failures
    }

    private static func roundTrip(_ value: UInt32) -> [String] {
        let returned = neighbor_round_trip(value)
        return returned == value ? [] : ["the second library returned \(returned) for \(value)"]
    }

    private static func streamReply() -> [String] {
        guard rmd_abi_version() == RMD_ABI_VERSION else {
            return ["the core reports ABI version \(rmd_abi_version()), not \(RMD_ABI_VERSION)"]
        }
        var parser: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK, parser != nil else {
            return ["rmd_parser_create did not return a parser"]
        }
        defer { _ = rmd_parser_free(&parser) }
        var failures: [String] = []
        for piece in pieces {
            let bytes = Array(piece.utf8)
            failures += patch("rmd_parser_append") { buffer in
                rmd_parser_append(parser, bytes, bytes.count, &buffer)
            }
        }
        failures += patch("rmd_parser_finish", allowsNoChange: true) { buffer in
            rmd_parser_finish(parser, &buffer)
        }
        return failures
    }

    private static func patch(
        _ export: String,
        allowsNoChange: Bool = false,
        _ call: (inout OpaquePointer?) -> RmdStatus
    ) -> [String] {
        var buffer: OpaquePointer?
        let status = call(&buffer)
        if allowsNoChange, status == RMD_NO_CHANGE {
            return []
        }
        guard status == RMD_OK else {
            return ["\(export) returned status \(status)"]
        }
        defer { _ = rmd_buffer_free(&buffer) }
        var bytes: UnsafePointer<UInt8>?
        var length = 0
        guard rmd_buffer_bytes(buffer, &bytes, &length) == RMD_OK, bytes != nil, length > 0 else {
            return ["\(export) returned an empty patch"]
        }
        return []
    }
}
