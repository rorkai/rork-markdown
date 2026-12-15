import CRorkMarkdown
import Darwin

/// What one export did when it panicked, compared with what the export promises for a panic.
struct PanicCheck: Sendable {
    let export: String
    let failures: [String]

    var passed: Bool { failures.isEmpty }
}

/// Panics once in each export of a core built with the panic-injection feature and checks the
/// postconditions that each export promises for a panic.
///
/// Every check sets `RMD_INJECT_PANIC` to one export's name for one call and removes it right
/// after. A core built without the feature never panics, so every check fails with a message that
/// says which status came back instead of `RMD_PANIC`.
enum PanicChecks {
    static let variable = "RMD_INJECT_PANIC"

    static func run() -> [PanicCheck] {
        [abiVersion(), create()]
            + parserCalls.map { poisoningCall(named: $0.name, $0.call) }
            + [bufferBytes(), bufferFree(), lastError(), free()]
    }

    private typealias ParserCall = (OpaquePointer?, inout OpaquePointer?) -> RmdStatus

    private static let text: [UInt8] = Array("Hello, *world*".utf8)

    private static var unwritten: OpaquePointer? { OpaquePointer(bitPattern: 0x10) }

    private static var parserCalls: [(name: String, call: ParserCall)] {
        [
            (
                "rmd_parser_append",
                { parser, buffer in rmd_parser_append(parser, text, text.count, &buffer) }
            ),
            ("rmd_parser_finish", { parser, buffer in rmd_parser_finish(parser, &buffer) }),
            (
                "rmd_parser_reset",
                { parser, buffer in rmd_parser_reset(parser, 2, text, text.count, &buffer) }
            ),
            ("rmd_parser_snapshot", { parser, buffer in rmd_parser_snapshot(parser, &buffer) }),
            (
                "rmd_parser_export",
                { parser, buffer in rmd_parser_export(parser, 0, 0, RMD_EXPORT_PLAIN_TEXT, &buffer)
                }
            ),
        ]
    }

    private static func abiVersion() -> PanicCheck {
        var check = Expectations(export: "rmd_abi_version")
        let version = panicking(in: check.export) { rmd_abi_version() }
        check.expect(version == 0, "returned \(version) instead of 0")
        check.expect(
            rmd_abi_version() == RMD_ABI_VERSION,
            "did not return the ABI version once the panic was over"
        )
        return check.result
    }

    private static func create() -> PanicCheck {
        var check = Expectations(export: "rmd_parser_create")
        var parser = unwritten
        let status = panicking(in: check.export) { rmd_parser_create(0, &parser) }
        check.expect(status, RMD_PANIC)
        check.expect(parser == nil, "left a parser in its output")
        check.expect(rmd_parser_create(0, &parser) == RMD_OK, "failed once the panic was over")
        check.expect(
            rmd_parser_free(&parser) == RMD_OK,
            "made a parser that rmd_parser_free refused"
        )
        return check.result
    }

    private static func poisoningCall(named name: String, _ call: ParserCall) -> PanicCheck {
        var check = Expectations(export: name)
        var parser: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK else {
            return check.failing("rmd_parser_create failed before the check")
        }
        var buffer = unwritten
        let status = panicking(in: name) { call(parser, &buffer) }
        check.expect(status, RMD_PANIC)
        check.expect(buffer == nil, "left a buffer in its output")
        for other in parserCalls {
            var later = unwritten
            let laterStatus = other.call(parser, &later)
            check.expect(
                laterStatus == RMD_POISONED && later == nil,
                "\(other.name) returned \(describe(laterStatus)) on the poisoned parser"
            )
        }
        let message = lastError(of: parser)
        check.expect(message?.contains(name) == true, "left the last error \(message ?? "unread")")
        check.expect(
            rmd_parser_free(&parser) == RMD_OK,
            "left a parser that rmd_parser_free refused"
        )
        check.expect(parser == nil, "left a parser that rmd_parser_free did not clear")
        return check.result
    }

    private static func bufferBytes() -> PanicCheck {
        var check = Expectations(export: "rmd_buffer_bytes")
        var parser: OpaquePointer?
        var buffer: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK,
            rmd_parser_append(parser, text, text.count, &buffer) == RMD_OK
        else {
            return check.failing("rmd_parser_create or rmd_parser_append failed before the check")
        }
        var bytes = UnsafePointer<UInt8>(bitPattern: 0x10)
        var length = 99
        let status = panicking(in: check.export) { rmd_buffer_bytes(buffer, &bytes, &length) }
        check.expect(status, RMD_PANIC)
        check.expect(bytes == nil && length == 0, "left \(length) bytes in its outputs")
        var second: OpaquePointer?
        check.expect(
            rmd_parser_append(parser, text, text.count, &second) == RMD_BUSY,
            "let the parser make a second buffer while the first was out"
        )
        check.expect(
            rmd_buffer_bytes(buffer, &bytes, &length) == RMD_OK && bytes != nil && length > 0,
            "left a buffer that rmd_buffer_bytes could not read once the panic was over"
        )
        check.expect(rmd_buffer_free(&buffer) == RMD_OK, "left a buffer that would not free")
        check.expect(
            rmd_parser_free(&parser) == RMD_OK,
            "left a parser that rmd_parser_free refused"
        )
        return check.result
    }

    private static func bufferFree() -> PanicCheck {
        var check = Expectations(export: "rmd_buffer_free")
        var parser: OpaquePointer?
        var buffer: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK,
            rmd_parser_append(parser, text, text.count, &buffer) == RMD_OK
        else {
            return check.failing("rmd_parser_create or rmd_parser_append failed before the check")
        }
        let status = panicking(in: check.export) { rmd_buffer_free(&buffer) }
        check.expect(status, RMD_PANIC)
        check.expect(buffer == nil, "left the caller's buffer pointer set")
        check.expect(rmd_buffer_free(&buffer) == RMD_OK, "failed on a cleared pointer")
        check.expect(
            rmd_parser_free(&parser) == RMD_OK,
            "left a parser that rmd_parser_free refused"
        )
        return check.result
    }

    private static func lastError() -> PanicCheck {
        var check = Expectations(export: "rmd_parser_last_error")
        var parser: OpaquePointer?
        var buffer: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK,
            [RMD_OK, RMD_NO_CHANGE].contains(rmd_parser_finish(parser, &buffer)),
            rmd_buffer_free(&buffer) == RMD_OK,
            rmd_parser_append(parser, text, text.count, &buffer) == RMD_INVALID_ARGUMENT,
            let stored = lastError(of: parser), !stored.isEmpty
        else {
            return check.failing("could not store a failure message before the check")
        }
        var message = [UInt8](repeating: 0xAA, count: 512)
        let capacity = message.count
        var length = 99
        let status = panicking(in: check.export) {
            rmd_parser_last_error(parser, &message, capacity, &length)
        }
        check.expect(status, RMD_PANIC)
        check.expect(length == 0, "reported a length of \(length)")
        check.expect(message.allSatisfy { $0 == 0xAA }, "wrote into the caller's array")
        var later: OpaquePointer?
        let laterStatus = rmd_parser_append(parser, text, text.count, &later)
        check.expect(
            laterStatus == RMD_POISONED,
            "left the parser unpoisoned, so rmd_parser_append returned \(describe(laterStatus))"
        )
        let kept = lastError(of: parser)
        check.expect(kept == stored, "replaced the stored message with \(kept ?? "nothing")")
        check.expect(
            rmd_parser_free(&parser) == RMD_OK,
            "left a parser that rmd_parser_free refused"
        )
        return check.result
    }

    private static func free() -> PanicCheck {
        var check = Expectations(export: "rmd_parser_free")
        var parser: OpaquePointer?
        var buffer: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK,
            rmd_parser_append(parser, text, text.count, &buffer) == RMD_OK
        else {
            return check.failing("rmd_parser_create or rmd_parser_append failed before the check")
        }
        let status = panicking(in: check.export) { rmd_parser_free(&parser) }
        check.expect(status, RMD_PANIC)
        check.expect(parser == nil, "left the caller's parser pointer set")
        check.expect(rmd_parser_free(&parser) == RMD_OK, "failed on a cleared pointer")
        var bytes: UnsafePointer<UInt8>?
        var length = 0
        check.expect(
            rmd_buffer_bytes(buffer, &bytes, &length) == RMD_OK && length > 0,
            "left a buffer from the freed parser that could not be read"
        )
        check.expect(rmd_buffer_free(&buffer) == RMD_OK, "left a buffer that would not free")
        return check.result
    }

    private static func panicking<Result>(in export: String, _ body: () -> Result) -> Result {
        setenv(variable, export, 1)
        defer { unsetenv(variable) }
        return body()
    }

    private static func lastError(of parser: OpaquePointer?) -> String? {
        var length = 0
        guard rmd_parser_last_error(parser, nil, 0, &length) == RMD_OK else {
            return nil
        }
        var message = [UInt8](repeating: 0, count: length)
        let capacity = message.count
        guard rmd_parser_last_error(parser, &message, capacity, &length) == RMD_OK else {
            return nil
        }
        return String(decoding: message, as: UTF8.self)
    }
}

private struct Expectations {
    let export: String
    private var failures: [String] = []

    init(export: String) {
        self.export = export
    }

    var result: PanicCheck { PanicCheck(export: export, failures: failures) }

    mutating func expect(_ condition: Bool, _ failure: @autoclosure () -> String) {
        if !condition {
            failures.append(failure())
        }
    }

    mutating func expect(_ status: RmdStatus, _ expected: RmdStatus) {
        expect(
            status == expected,
            "returned \(describe(status)) instead of \(describe(expected))"
        )
    }

    func failing(_ failure: String) -> PanicCheck {
        PanicCheck(export: export, failures: failures + [failure])
    }
}

func describe(_ status: RmdStatus) -> String {
    switch status {
    case RMD_OK: "RMD_OK"
    case RMD_NO_CHANGE: "RMD_NO_CHANGE"
    case RMD_BUSY: "RMD_BUSY"
    case RMD_INVALID_ARGUMENT: "RMD_INVALID_ARGUMENT"
    case RMD_SNAPSHOT_SERVED: "RMD_SNAPSHOT_SERVED"
    case RMD_POISONED: "RMD_POISONED"
    case RMD_PANIC: "RMD_PANIC"
    case RMD_UNSUPPORTED: "RMD_UNSUPPORTED"
    default: "status \(status)"
    }
}
