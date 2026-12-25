import CRorkMarkdown

/// The core parser of one reply, called through its C ABI.
///
/// A ``CoreReplyLayout`` reads the blocks that the parser finds. Each call that changes the reply
/// also returns a patch for a ``PatchConsumer``. The parser is not thread-safe, so one owner calls
/// it from one actor at a time.
package final class CoreParser {
    /// What a call that can change the reply returned.
    package enum Reply {
        /// The change to the reply as a patch.
        case patch(Patch)

        /// The call changed nothing that the reader sees.
        case noChange
    }

    /// The bytes of a patch, which the core keeps until nothing holds the patch.
    package final class Patch {
        private var buffer: OpaquePointer?

        fileprivate init(taking buffer: OpaquePointer?) {
            self.buffer = buffer
        }

        deinit {
            _ = rmd_buffer_free(&buffer)
        }

        /// A copy of the bytes.
        package var bytes: [UInt8] {
            var bytes: UnsafePointer<UInt8>?
            var count = 0
            guard rmd_buffer_bytes(buffer, &bytes, &count) == RMD_OK else {
                return []
            }
            return Array(UnsafeBufferPointer(start: bytes, count: count))
        }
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
    @discardableResult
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
    @discardableResult
    package func finish() throws(Failure) -> Reply {
        try call { parser, buffer in
            rmd_parser_finish(parser, &buffer)
        }
    }

    /// Calls a function with the core's parser, which stays valid until the function returns.
    func withPointer<Result>(
        _ body: (OpaquePointer?) throws(Failure) -> Result
    ) throws(Failure) -> Result {
        try withExtendedLifetime(self) { () throws(Failure) -> Result in try body(parser) }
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
        let patch = Patch(taking: buffer)
        switch status {
        case RMD_OK:
            return .patch(patch)
        case RMD_NO_CHANGE:
            return .noChange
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
