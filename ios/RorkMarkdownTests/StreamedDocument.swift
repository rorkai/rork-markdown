import RorkMarkdown

/// Markdown source that the core parser reads a few characters at a time, as a streamed reply.
final class StreamedDocument {
    private let markdown: [UInt16]
    private let endsReply: Bool
    private let parser: CoreParser
    private var consumer = PatchConsumer()

    /// The number of UTF-16 code units that the parser has read.
    private(set) var length = 0

    /// Creates a stream that has not started.
    ///
    /// - Parameters:
    ///   - markdown: The whole source.
    ///   - mathDelimiters: The TeX delimiters that the parser reads as math.
    ///   - endsReply: Whether the reply ends after the source.
    init(
        _ markdown: String,
        mathDelimiters: MarkdownMathDelimiters = [],
        endsReply: Bool = true
    ) {
        self.markdown = Array(markdown.utf16)
        self.endsReply = endsReply
        do {
            parser = try CoreParser(mathDelimiters: mathDelimiters)
        } catch {
            preconditionFailure("The core gives no parser: \(error)")
        }
    }

    /// Creates a stream of a document that has not started.
    convenience init(_ document: TestDocument) {
        self.init(String(decoding: document.source, as: UTF16.self))
    }

    /// The blocks of the text that the parser has read, in document order.
    var blocks: [PatchBlock] {
        consumer.blocks
    }

    /// The source that the parser has read.
    var source: [UInt16] {
        consumer.source
    }

    /// Whether the parser has read the whole source.
    var isComplete: Bool {
        length == markdown.count
    }

    /// Hands the source up to an offset to the parser.
    ///
    /// - Parameter offset: The offset in UTF-16 code units, which moves forward out of a surrogate
    ///   pair.
    /// - Returns: The changes since the last step.
    func reveal(upTo offset: Int) -> PatchChanges {
        var end = min(max(offset, length), markdown.count)
        while end < markdown.count, UTF16.isTrailSurrogate(markdown[end]) {
            end += 1
        }
        let added = String(decoding: markdown[length..<end], as: UTF16.self)
        length = end
        consumer.append(added)
        var changes = PatchChanges()
        do {
            changes.merge(receive(try parser.append(added[...])))
            if isComplete, endsReply {
                changes.merge(receive(try parser.finish()))
            }
        } catch {
            preconditionFailure("The core cannot read the source: \(error)")
        }
        return changes
    }

    private func receive(_ reply: CoreParser.Reply) -> PatchChanges {
        guard case .patch(let patch) = reply else {
            return PatchChanges()
        }
        let delivery = consumer.receive(patch)
        precondition(delivery.outcome == .applied, "The patch was not applied: \(delivery)")
        precondition(consumer.plainTextFrom == nil, "The parser gave up on part of the source.")
        return delivery.changes
    }
}
