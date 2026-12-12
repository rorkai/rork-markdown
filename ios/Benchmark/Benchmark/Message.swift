import RorkMarkdown
import UIKit

/// One message of the benchmark's conversation, finished or streaming.
@MainActor
final class Message {
    private let document: TestDocument
    private var stream: StreamedDocument?
    private var source: [UInt16] = []
    private var replyLayout: ReplyLayout?

    /// Creates a finished message.
    init(_ document: TestDocument) {
        self.document = document
    }

    /// Creates a message that has shown its text up to an offset and streams the rest.
    init(_ document: TestDocument, streamingFrom offset: Int) {
        self.document = document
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
        var changes = PatchChanges()
        changes.isFullReplacement = true
        if let stream {
            reply.apply(changes, blocks: stream.blocks, source: source, plainTextFrom: nil)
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
            plainTextFrom: nil
        )
    }
}
