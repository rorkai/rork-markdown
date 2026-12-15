import CRorkMarkdown
import RorkMarkdown

/// Streams a document through the C ABI of the core into ``PatchConsumer`` and writes the
/// transcript that the `transcript` program of `crates/rork-markdown-benchmark` writes for the
/// same document.
///
/// The document streams in the appends that the Rust program's `appends` function returns. The
/// host drops the first patch at or after the middle append, so the consumer finds a gap and takes
/// a snapshot. After the finish, the reply is reset to generation 2 with the whole document and
/// finished again. A call that fails writes its status and the parser's last error, which no Rust
/// transcript holds, and ends the document.
enum StreamTranscript {
    /// How many appends go by between two digests of the model.
    static let digestEvery = 1024

    static func stream(name: String, text: [UInt8]) -> String {
        let host = Host()
        host.transcript += "document \(name)\n"
        guard host.parser != nil else {
            host.transcript += "create failed\n"
            return host.transcript
        }
        let pieces = appends(text)
        let middle = pieces.count / 2
        var dropped = false
        for (index, piece) in pieces.enumerated() {
            let number = index + 1
            host.consumer.append(String(decoding: piece, as: UTF8.self))
            let reply = host.call { parser, buffer in
                piece.withUnsafeBufferPointer { bytes in
                    rmd_parser_append(parser, bytes.baseAddress, bytes.count, &buffer)
                }
            }
            host.transcript += "append \(number) "
            switch reply {
            case .noChange:
                host.transcript += "no-change\n"
            case .patch where !dropped && index >= middle:
                dropped = true
                host.transcript += "dropped\n"
            case .patch(let patch):
                host.deliver(patch)
            case .served, .failure:
                host.transcript += "failed \(reply)\n"
                return host.transcript
            }
            if number.isMultiple(of: digestEvery) {
                host.digest()
            }
        }
        host.transcript += "finish "
        guard host.deliverOrNoChange(host.call { rmd_parser_finish($0, &$1) }) else {
            return host.transcript
        }
        host.transcript += PatchTranscript.model(of: host.consumer)
        host.consumer.reset(generation: 2, source: String(decoding: text, as: UTF8.self))
        host.transcript += "reset 2 "
        let reset = host.call { parser, buffer in
            text.withUnsafeBufferPointer { bytes in
                rmd_parser_reset(parser, 2, bytes.baseAddress, bytes.count, &buffer)
            }
        }
        guard host.deliverOrNoChange(reset) else {
            return host.transcript
        }
        host.transcript += "finish "
        guard host.deliverOrNoChange(host.call { rmd_parser_finish($0, &$1) }) else {
            return host.transcript
        }
        host.digest()
        return host.transcript
    }

    /// Splits a reply into appends of 24 to 42 bytes, the way the Rust benchmark crate does.
    ///
    /// An append that would end inside a UTF-8 sequence takes the rest of the sequence too.
    static func appends(_ text: [UInt8]) -> [[UInt8]] {
        var random = Random(seed: 0x2545_F491_4F6C_DD1D)
        var appends: [[UInt8]] = []
        var start = 0
        while start < text.count {
            var end = min(start + random.between(24, 42), text.count)
            while end < text.count, text[end] & 0xC0 == 0x80 {
                end += 1
            }
            appends.append(Array(text[start..<end]))
            start = end
        }
        return appends
    }
}

/// What a call that can return a patch gave back.
private enum Reply {
    case patch([UInt8])
    case noChange
    case served
    case failure(String)
}

/// The parser and the consumer of one reply, as a host app holds them.
private final class Host {
    var parser: OpaquePointer?
    var consumer = PatchConsumer()
    var transcript = ""

    init() {
        if rmd_parser_create(0, &parser) != RMD_OK {
            parser = nil
        }
    }

    deinit {
        _ = rmd_parser_free(&parser)
    }

    /// Calls an export that can return a buffer, and copies and frees the buffer.
    func call(_ export: (OpaquePointer?, inout OpaquePointer?) -> RmdStatus) -> Reply {
        var buffer: OpaquePointer?
        let status = export(parser, &buffer)
        switch status {
        case RMD_OK:
            var bytes: UnsafePointer<UInt8>?
            var length = 0
            defer { _ = rmd_buffer_free(&buffer) }
            guard rmd_buffer_bytes(buffer, &bytes, &length) == RMD_OK, let bytes else {
                return .failure("rmd_buffer_bytes could not read the buffer")
            }
            return .patch(Array(UnsafeBufferPointer(start: bytes, count: length)))
        case RMD_NO_CHANGE:
            return .noChange
        case RMD_SNAPSHOT_SERVED:
            return .served
        default:
            return .failure("\(status) \(lastError())")
        }
    }

    /// Gives a patch to the consumer and writes what happened, then takes a snapshot if the
    /// consumer asks for one.
    func deliver(_ patch: [UInt8]) {
        let delivery = consumer.receive(patch)
        describe(delivery)
        guard delivery.requestsSnapshot else {
            return
        }
        transcript += "snapshot "
        switch call({ rmd_parser_snapshot($0, &$1) }) {
        case .patch(let snapshot):
            describe(consumer.receive(snapshot))
        case .served:
            transcript += "served\n"
            if consumer.receiveNoSnapshot() {
                transcript += "plain text\n"
            }
        case .noChange:
            transcript += "no-change\n"
        case .failure(let failure):
            transcript += "failed \(failure)\n"
        }
        digest()
    }

    /// Delivers a reply's patch or writes `no-change`, and returns false when the call failed.
    func deliverOrNoChange(_ reply: Reply) -> Bool {
        switch reply {
        case .patch(let patch):
            deliver(patch)
            return true
        case .noChange:
            transcript += "no-change\n"
            return true
        case .served, .failure:
            transcript += "failed \(reply)\n"
            return false
        }
    }

    func describe(_ delivery: PatchDelivery) {
        transcript += "\(PatchTranscript.outcomeLine(of: delivery.outcome))\n"
        if delivery.requestsSnapshot {
            transcript += "request snapshot\n"
        }
        if delivery.showsPlainText {
            transcript += "plain text\n"
        }
    }

    /// Writes a 64-bit FNV-1a digest of the model's transcript form.
    func digest() {
        var hash: UInt64 = 0xCBF2_9CE4_8422_2325
        for byte in PatchTranscript.model(of: consumer).utf8 {
            hash = (hash ^ UInt64(byte)) &* 0x0000_0100_0000_01B3
        }
        let digits = String(hash, radix: 16)
        transcript += "model fnv1a=\(String(repeating: "0", count: 16 - digits.count))\(digits)\n"
    }

    private func lastError() -> String {
        var length = 0
        guard rmd_parser_last_error(parser, nil, 0, &length) == RMD_OK else {
            return "and rmd_parser_last_error failed"
        }
        var message = [UInt8](repeating: 0, count: length)
        let capacity = message.count
        guard rmd_parser_last_error(parser, &message, capacity, &length) == RMD_OK else {
            return "and rmd_parser_last_error failed"
        }
        return String(decoding: message, as: UTF8.self)
    }
}

/// The xorshift generator of the Rust benchmark crate, so both programs split a reply the same
/// way.
private struct Random {
    private var state: UInt64

    init(seed: UInt64) {
        state = seed | 1
    }

    mutating func next() -> UInt64 {
        var value = state
        value ^= value >> 12
        value ^= value << 25
        value ^= value >> 27
        state = value
        return value &* 0x2545_F491_4F6C_DD1D
    }

    /// Returns a number from `low` to `high`, both included.
    mutating func between(_ low: Int, _ high: Int) -> Int {
        low + Int(next() % UInt64(high - low + 1))
    }
}
