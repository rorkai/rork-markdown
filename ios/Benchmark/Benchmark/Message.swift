import RorkMarkdown
import UIKit

/// One message of the benchmark's conversation, finished or streaming.
@MainActor
final class Message {
    private let document: TestDocument
    private var stream: StreamedDocument?
    private var source: [UInt16] = []
    private var replyLayout: ReplyLayout?
    private let highlighter: BenchmarkHighlighter?

    /// Creates a finished message.
    init(_ document: TestDocument) {
        self.document = document
        highlighter = nil
    }

    /// Creates a message that has shown its text up to an offset and streams the rest.
    ///
    /// - Parameters:
    ///   - document: The message's whole text.
    ///   - offset: The UTF-16 offset up to which the message shows its text at the start.
    ///   - highlighter: The highlighter that colours the message's code, or `nil` for none.
    init(
        _ document: TestDocument,
        streamingFrom offset: Int,
        highlighter: BenchmarkHighlighter? = nil
    ) {
        self.document = document
        self.highlighter = highlighter
        var stream = StreamedDocument(document)
        _ = stream.reveal(upTo: offset)
        source = Array(document.source[..<stream.length])
        self.stream = stream
    }

    /// Whether the message has streamed all of its text.
    var isComplete: Bool {
        stream?.isComplete ?? true
    }

    /// Returns the message's layout at a width, creating it with the text shown so far.
    func reply(width: CGFloat, style: LayoutStyle) -> ReplyLayout {
        if let replyLayout {
            replyLayout.setWidth(width)
            return replyLayout
        }
        let reply = ReplyLayout(width: width, style: style)
        reply.codeHighlighter = highlighter.map(CodeHighlighter.init)
        var changes = PatchChanges()
        changes.isFullReplacement = true
        if let stream {
            reply.apply(
                changes,
                blocks: stream.blocks,
                source: source,
                plainTextFrom: nil,
                isComplete: isComplete
            )
        } else {
            reply.apply(
                changes,
                blocks: document.blocks,
                source: document.source,
                plainTextFrom: nil
            )
        }
        replyLayout = reply
        return reply
    }

    /// Shows the next part of a streaming message.
    func streamNextUpdate() {
        guard let start = stream?.length,
            let changes = stream?.reveal(upTo: start + Scenario.unitsPerUpdate),
            let end = stream?.length
        else {
            return
        }
        source.append(contentsOf: document.source[start..<end])
        replyLayout?.apply(
            changes,
            blocks: stream?.blocks ?? [],
            source: source,
            plainTextFrom: nil,
            isComplete: isComplete
        )
    }

    /// Waits until the message's layout and its highlighter calls have finished.
    func laidOut() async {
        await replyLayout?.laidOut()
    }
}
