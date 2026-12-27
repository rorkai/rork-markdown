import RorkMarkdown

/// Markdown source that the core parser reads a few characters at a time, as text arrives from a
/// stream.
final class StreamedDocument {
    private let markdown: [UInt16]
    private let endsReply: Bool
    private let parser: CoreParser
    private var layout: CoreReplyLayout

    /// The number of UTF-16 code units that the parser has read.
    private(set) var length = 0

    /// Creates a stream that has not started.
    ///
    /// - Parameters:
    ///   - markdown: The whole source.
    ///   - mathDelimiters: The TeX delimiters that the parser reads as math.
    ///   - endsReply: Whether the document ends after the source.
    ///   - earlier: The stream of another source whose layout this one updates, or `nil` for a new
    ///     layout.
    init(
        _ markdown: String,
        mathDelimiters: MarkdownMathDelimiters = [],
        endsReply: Bool = true,
        after earlier: StreamedDocument? = nil
    ) {
        self.markdown = Array(markdown.utf16)
        self.endsReply = endsReply
        do {
            parser = try CoreParser(mathDelimiters: mathDelimiters)
            layout = try earlier?.layout ?? CoreReplyLayout()
        } catch {
            preconditionFailure("The core gives no parser: \(error)")
        }
    }

    /// Creates a stream of a document that has not started.
    convenience init(_ document: TestDocument) {
        self.init(String(decoding: document.source, as: UTF16.self))
    }

    /// Whether the parser has read the whole source.
    var isComplete: Bool {
        length == markdown.count
    }

    /// Hands the source up to an offset to the parser.
    ///
    /// - Parameter offset: The offset in UTF-16 code units, which moves forward out of a surrogate
    ///   pair.
    /// - Returns: What changed in the parts of the document since the last step.
    func reveal(upTo offset: Int) -> ReplyChange {
        var end = min(max(offset, length), markdown.count)
        while end < markdown.count, UTF16.isTrailSurrogate(markdown[end]) {
            end += 1
        }
        let added = String(decoding: markdown[length..<end], as: UTF16.self)
        length = end
        do {
            try parser.append(added[...])
            if isComplete, endsReply {
                try parser.finish()
            }
        } catch {
            preconditionFailure("The core cannot read the source: \(error)")
        }
        return readParts()
    }

    /// Returns every part of the text that the parser has read, as new ones.
    func wholeReply() -> ReplyChange {
        do {
            layout = try CoreReplyLayout()
        } catch {
            preconditionFailure("The core gives no layout: \(error)")
        }
        return readParts()
    }

    private func readParts() -> ReplyChange {
        do {
            let change = try layout.update(to: parser)
            precondition(
                change.parts.allSatisfy { !PartID.isPlainText($0.id) },
                "The parser gave up on part of the source."
            )
            return change
        } catch {
            preconditionFailure("The core cannot split the reply: \(error)")
        }
    }
}
