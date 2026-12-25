import CRorkMarkdown

/// The core parser of one reply, called through its C ABI.
///
/// Each call that changes the reply returns the bytes of a patch for a ``PatchConsumer``. The
/// parser is not thread-safe, so one owner calls it from one actor at a time.
package final class CoreParser {
    /// What a call that can change the reply returned.
    package enum Reply: Equatable {
        /// The bytes of a patch.
        case patch([UInt8])

        /// The call changed nothing that the reader sees.
        case noChange

        /// The parser already served a snapshot at its current revision.
        case snapshotServed
    }

    /// A call that the core refused or that failed inside the core.
    package struct Failure: Error, Equatable {
        /// The status code that the call returned.
        package let status: UInt32

        /// The core's message for the failure, which may be empty.
        package let message: String
    }

    private var parser: OpaquePointer?

    /// Creates a parser at generation 1.
    ///
    /// - Parameter mathDelimiters: The TeX delimiters that the parser reads as math for its whole
    ///   life. The empty set keeps math off.
    /// - Throws: ``Failure`` if the core was built for another version of the C ABI, does not
    ///   define a flag in `mathDelimiters`, or cannot create a parser.
    package init(mathDelimiters: MarkdownMathDelimiters = []) throws(Failure) {
        guard rmd_abi_version() == RMD_ABI_VERSION else {
            throw Failure(status: RMD_UNSUPPORTED, message: "")
        }
        let status = rmd_parser_create(mathDelimiters.rawValue, &parser)
        guard status == RMD_OK, parser != nil else {
            throw Failure(status: status, message: "")
        }
    }

    deinit {
        _ = rmd_parser_free(&parser)
    }

    /// Appends text to the end of the reply.
    ///
    /// - Throws: ``Failure`` after ``finish()``, or if the core fails.
    package func append(_ text: Substring) throws(Failure) -> Reply {
        try withBytes(of: text) { parser, bytes, buffer in
            rmd_parser_append(parser, bytes.baseAddress, bytes.count, &buffer)
        }
    }

    /// Ends the reply, so that text the parser still withholds shows as what it is.
    ///
    /// A second call returns ``Reply/noChange``.
    ///
    /// - Throws: ``Failure`` if the core fails.
    package func finish() throws(Failure) -> Reply {
        try call { parser, buffer in
            rmd_parser_finish(parser, &buffer)
        }
    }

    /// Replaces the reply with new text under a newer generation, and opens it for appends.
    ///
    /// The result is a full replacement at revision 1 of the new generation.
    ///
    /// - Throws: ``Failure`` if `generation` is not newer than the parser's, or if the core fails.
    func reset(generation: UInt64, text: Substring) throws(Failure) -> Reply {
        try withBytes(of: text) { parser, bytes, buffer in
            rmd_parser_reset(parser, generation, bytes.baseAddress, bytes.count, &buffer)
        }
    }

    /// Returns a full replacement of the reply at the parser's current revision.
    ///
    /// The parser serves one snapshot per revision. Another request at the same revision returns
    /// ``Reply/snapshotServed``.
    ///
    /// - Throws: ``Failure`` if the core fails.
    func snapshot() throws(Failure) -> Reply {
        try call { parser, buffer in
            rmd_parser_snapshot(parser, &buffer)
        }
    }

    private func withBytes(
        of text: Substring,
        _ export: (OpaquePointer?, UnsafeBufferPointer<UInt8>, inout OpaquePointer?) -> RmdStatus
    ) throws(Failure) -> Reply {
        var text = text
        let result: Result<Reply, Failure> = text.withUTF8 { bytes in
            Result { () throws(Failure) -> Reply in
                try call { parser, buffer in
                    export(parser, bytes, &buffer)
                }
            }
        }
        return try result.get()
    }

    private func call(
        _ export: (OpaquePointer?, inout OpaquePointer?) -> RmdStatus
    ) throws(Failure) -> Reply {
        var buffer: OpaquePointer?
        let status = export(parser, &buffer)
        defer {
            _ = rmd_buffer_free(&buffer)
        }
        switch status {
        case RMD_OK:
            var bytes: UnsafePointer<UInt8>?
            var count = 0
            guard rmd_buffer_bytes(buffer, &bytes, &count) == RMD_OK, let bytes else {
                throw Failure(status: RMD_INVALID_ARGUMENT, message: lastError())
            }
            return .patch(Array(UnsafeBufferPointer(start: bytes, count: count)))
        case RMD_NO_CHANGE:
            return .noChange
        case RMD_SNAPSHOT_SERVED:
            return .snapshotServed
        default:
            throw Failure(status: status, message: lastError())
        }
    }

    private func lastError() -> String {
        var count = 0
        guard rmd_parser_last_error(parser, nil, 0, &count) == RMD_OK, count > 0 else {
            return ""
        }
        var message = [UInt8](repeating: 0, count: count)
        guard rmd_parser_last_error(parser, &message, count, &count) == RMD_OK else {
            return ""
        }
        return String(decoding: message.prefix(count), as: UTF8.self)
    }
}
