import CRorkMarkdown

/// The core parser of one document, called through its C ABI.
///
/// A ``CoreDocumentContent`` reads the blocks that the parser finds. The parser is not thread-safe,
/// so one owner calls it from one actor at a time.
package final class CoreParser {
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

    /// Appends text to the end of the document.
    ///
    /// - Throws: ``Failure`` after ``finish()``, or if the core fails.
    package func append(_ text: Substring) throws(Failure) {
        var text = text
        let result = text.withUTF8 { bytes in
            Result { () throws(Failure) in
                try call { parser, buffer in
                    rmd_parser_append(parser, bytes.baseAddress, bytes.count, &buffer)
                }
            }
        }
        try result.get()
    }

    /// Ends the document, so that text the parser still withholds shows as what it is.
    ///
    /// A second call changes nothing.
    ///
    /// - Throws: ``Failure`` if the core fails.
    package func finish() throws(Failure) {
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

    /// Calls an export that changes the document, and frees the patch that it returns.
    private func call(
        _ export: (OpaquePointer?, inout OpaquePointer?) -> RmdStatus
    ) throws(Failure) {
        var patch: OpaquePointer?
        let status = export(parser, &patch)
        _ = rmd_buffer_free(&patch)
        guard status == RMD_OK || status == RMD_NO_CHANGE else {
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
