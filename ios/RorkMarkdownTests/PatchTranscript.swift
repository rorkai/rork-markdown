import RorkMarkdown

/// A fixture folder, case or step that the tests cannot read.
struct PatchFixtureError: Error, CustomStringConvertible {
    let description: String
}

/// The fixture steps and transcript that `docs/PatchFormat.md` defines for patch format 1.0.
enum PatchTranscript {
    /// Runs every step of a fixture case on a new consumer and returns the transcript.
    ///
    /// - Parameters:
    ///   - input: The text of the case's `input.txt`, one step per line.
    ///   - patch: Returns the bytes of the patch file with the given name, or `nil` when the case
    ///     holds no such file.
    ///   - applied: Receives the blocks before and after each applied patch, with the changes that
    ///     the consumer reported for it.
    /// - Returns: The transcript, which matches the case's `expected.txt` byte for byte when the
    ///   consumer follows the specification.
    /// - Throws: ``PatchFixtureError`` when a step cannot be read or names a missing patch, and any
    ///   error that `patch` throws.
    static func replay(
        _ input: String,
        patch: (String) throws -> [UInt8]?,
        applied: (_ before: [PatchBlock], _ after: [PatchBlock], PatchChanges) -> Void = {
            _,
            _,
            _ in
        }
    ) throws -> String {
        var consumer = PatchConsumer()
        var transcript = ""
        for line in lines(of: input) {
            transcript += "> \(line)\n"
            let unreadable = PatchFixtureError(
                description:
                    "The step `\(line)` does not follow the step grammar in docs/PatchFormat.md."
            )
            if let rest = line.removingPrefix("append ") {
                guard let (text, tail) = unquote(rest), tail.isEmpty else {
                    throw unreadable
                }
                consumer.append(text)
            } else if let rest = line.removingPrefix("reset ") {
                guard let space = rest.unicodeScalars.firstIndex(of: " "),
                    let generation = UInt64(Substring(rest.unicodeScalars[..<space])),
                    let (text, tail) = unquote(
                        Substring(rest.unicodeScalars[space...].dropFirst())
                    ),
                    tail.isEmpty
                else {
                    throw unreadable
                }
                consumer.reset(generation: generation, source: text)
                transcript += model(of: consumer)
            } else if line.unicodeScalars.elementsEqual("no-snapshot".unicodeScalars) {
                if consumer.receiveNoSnapshot() {
                    transcript += "plain text\n"
                }
                transcript += model(of: consumer)
            } else if let name = line.removingPrefix("patch ") {
                guard let bytes = try patch(String(name)) else {
                    throw PatchFixtureError(
                        description:
                            "The step `\(line)` names a patch that the case folder does not hold."
                    )
                }
                let before = consumer.blocks
                let delivery = consumer.receive(bytes)
                if delivery.outcome == .applied {
                    applied(before, consumer.blocks, delivery.changes)
                }
                transcript += "\(outcomeLine(of: delivery.outcome))\n"
                if delivery.requestsSnapshot {
                    transcript += "request snapshot\n"
                }
                if delivery.showsPlainText {
                    transcript += "plain text\n"
                }
                if delivery.outcome == .applied {
                    if delivery.replacedInput {
                        transcript += "replaced-input\n"
                    }
                    for diagnostic in delivery.diagnostics
                    where diagnostic.code == PatchDiagnostic.replacedInputCode {
                        transcript +=
                            "diagnostic replaced-input \(diagnostic.start)..\(diagnostic.end) "
                            + "value=\(diagnostic.value)\n"
                    }
                }
                transcript += model(of: consumer)
            } else {
                throw unreadable
            }
        }
        return transcript
    }

    /// Quotes text the way that fixture steps and transcripts write it.
    ///
    /// The quotation mark, the backslash, the line feed, the carriage return and the tab get their
    /// own escapes. Every other scalar of the general category Cc is written as its code point in
    /// uppercase hexadecimal, such as `\u{1B}`.
    static func quote(_ text: String) -> String {
        var quoted = String.UnicodeScalarView()
        quoted.append("\"")
        for scalar in text.unicodeScalars {
            switch scalar {
            case "\"": quoted.append(contentsOf: #"\""#.unicodeScalars)
            case "\\": quoted.append(contentsOf: #"\\"#.unicodeScalars)
            case "\n": quoted.append(contentsOf: #"\n"#.unicodeScalars)
            case "\r": quoted.append(contentsOf: #"\r"#.unicodeScalars)
            case "\t": quoted.append(contentsOf: #"\t"#.unicodeScalars)
            case _ where scalar.properties.generalCategory == .control:
                let digits = String(scalar.value, radix: 16, uppercase: true)
                quoted.append(contentsOf: #"\u{\#(digits)}"#.unicodeScalars)
            default: quoted.append(scalar)
            }
        }
        quoted.append("\"")
        return String(quoted)
    }

    /// Reads a string that ``quote(_:)`` wrote, and returns it with the rest of the line after it.
    static func unquote(_ text: Substring) -> (text: String, rest: Substring)? {
        let scalars = text.unicodeScalars
        guard scalars.first == "\"" else {
            return nil
        }
        var unquoted = String.UnicodeScalarView()
        var index = scalars.index(after: scalars.startIndex)
        while index < scalars.endIndex {
            let scalar = scalars[index]
            index = scalars.index(after: index)
            if scalar == "\"" {
                return (String(unquoted), Substring(scalars[index...]))
            }
            guard scalar == "\\" else {
                unquoted.append(scalar)
                continue
            }
            guard index < scalars.endIndex else {
                return nil
            }
            let escape = scalars[index]
            index = scalars.index(after: index)
            switch escape {
            case "\"", "\\": unquoted.append(escape)
            case "n": unquoted.append("\n")
            case "r": unquoted.append("\r")
            case "t": unquoted.append("\t")
            case "u":
                guard index < scalars.endIndex, scalars[index] == "{",
                    let close = scalars[index...].firstIndex(of: "}"),
                    let value = UInt32(
                        Substring(scalars[scalars.index(after: index)..<close]),
                        radix: 16
                    ),
                    let decoded = Unicode.Scalar(value)
                else {
                    return nil
                }
                unquoted.append(decoded)
                index = scalars.index(after: close)
            default:
                return nil
            }
        }
        return nil
    }

    private static func lines(of input: String) -> [Substring] {
        var lines = input.unicodeScalars.split(separator: "\n", omittingEmptySubsequences: false)
        if lines.last?.isEmpty == true {
            lines.removeLast()
        }
        return lines.map { line in
            Substring(line.last == "\r" ? line.dropLast() : line)
        }
    }

    /// Returns the line that a transcript writes for the outcome of a patch.
    static func outcomeLine(of outcome: PatchOutcome) -> String {
        switch outcome {
        case .applied: "applied"
        case .droppedOlderGeneration: "dropped older-generation"
        case .droppedOlderRevision: "dropped older-revision"
        case .ignoredAwaitingSnapshot: "ignored awaiting-snapshot"
        case .gap: "gap"
        case .rejected(let failure): "rejected \(failure.rawValue)"
        }
    }

    /// Returns the consumer's model in the form that transcripts write it.
    static func model(of consumer: PatchConsumer) -> String {
        var text = "model generation=\(consumer.generation) revision=\(consumer.revision)"
        if let offset = consumer.plainTextFrom {
            text += " plain-text-from=\(offset)"
        }
        if consumer.isAwaitingSnapshot {
            text += " awaiting-snapshot"
        }
        if consumer.showsPlainText {
            text += " plain-text"
        }
        text += "\n"
        for block in consumer.blocks {
            text += "block \(block.id)\n"
            var index = block.records.startIndex
            while index < block.records.endIndex {
                let record = block.records[index]
                let indent = String(repeating: "  ", count: Int(record.depth) + 1)
                text += "\(indent)\(recordLine(of: record, source: consumer.source))\n"
                index += record.kind.name == nil ? max(Int(record.size), 1) : 1
            }
        }
        return text
    }

    private static func recordLine(of record: PatchRecord, source: [UInt16]) -> String {
        let start = min(Int(record.start), source.count)
        let end = max(min(Int(record.end), source.count), start)
        let sourceText = quote(String(decoding: source[start..<end], as: UTF16.self))
        let range = "\(record.start)..\(record.end)"
        guard let name = record.kind.name else {
            return "unknown kind=\(record.kind.rawValue) \(range) \(sourceText)"
        }
        var line = "\(name) \(range)"
        if record.flags != 0 {
            line += " flags=\(record.flags)"
        }
        func string(_ index: Int) -> String {
            quote(record.strings.indices.contains(index) ? record.strings[index] : "")
        }
        switch record.kind {
        case .text:
            line += " \(sourceText)"
        case .replaced:
            line += " \(string(0))"
        case .code:
            line += " info=\(string(0))"
        case .link, .image:
            line += " destination=\(string(0)) title=\(string(1))"
        default:
            if record.values.contains(where: { $0 != 0 }) {
                line += " values=" + record.values.map(String.init).joined(separator: ",")
            }
        }
        return line
    }
}

extension Substring {
    fileprivate func removingPrefix(_ prefix: String) -> Substring? {
        guard unicodeScalars.starts(with: prefix.unicodeScalars) else {
            return nil
        }
        return Substring(unicodeScalars.dropFirst(prefix.unicodeScalars.count))
    }
}
