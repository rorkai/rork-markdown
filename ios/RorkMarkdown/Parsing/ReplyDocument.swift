package import UIKit

/// The text of one reply, parsed by the core as it grows, with the layout that shows it.
///
/// When new text extends the text before it, the parser reads only the added part, so an update
/// costs time that grows with the update, not with the reply. Any other change starts a new
/// generation that parses the whole text again. If the core cannot parse, the reply shows its
/// text as plain paragraphs.
@MainActor
package final class ReplyDocument {
    /// The layout that shows the reply.
    package let layout: ReplyLayout

    /// The text the parser has read.
    package private(set) var text = ""

    /// Whether the parser has ended the reply.
    package private(set) var isComplete = false

    private var parser: CoreParser?
    private var consumer = PatchConsumer()

    /// Whether the layout shows the whole source as plain text, after the core failed or could
    /// not send a snapshot.
    private var showsOnlyPlainText = false

    /// Creates an empty reply.
    ///
    /// - Parameters:
    ///   - width: The width in points that the text wraps at.
    ///   - style: The fonts, colors and spacing of the reply.
    ///   - schedule: Runs the start of each layout job later, as ``ReplyLayout`` describes.
    ///   - pause: Waits after each highlighter call, as ``ReplyLayout`` describes.
    ///   - nextFrame: Runs work at the start of the next frame, as ``ReplyLayout`` describes.
    package init(
        width: CGFloat,
        style: LayoutStyle,
        schedule: @escaping ReplyLayout.JobScheduler = { start in Task { start() } },
        pause: @escaping ReplyLayout.HighlightPause = { duration in
            try? await Task.sleep(for: duration)
        },
        nextFrame: @escaping ReplyLayout.FrameScheduler = { NextFrame.main.schedule($0) }
    ) {
        layout = ReplyLayout(
            width: width,
            style: style,
            schedule: schedule,
            pause: pause,
            nextFrame: nextFrame
        )
        parser = try? CoreParser()
        if parser == nil {
            consumer.receiveNoSnapshot()
        }
    }

    /// Shows new text, and ends the reply if it is complete.
    ///
    /// Text that starts with the previous text, compared by its UTF-8 bytes, appends only what it
    /// adds. Other text, or new text after a complete reply, replaces the reply.
    ///
    /// - Parameters:
    ///   - text: The whole text of the reply so far.
    ///   - isComplete: Whether the text is final. A complete reply shows what a parse of the
    ///     whole text gives, including the end that the parser held back.
    /// - Returns: `false` if the text and whether it is final are the same as before, so that the
    ///   reply did not change.
    @discardableResult
    package func update(text: String, isComplete: Bool) -> Bool {
        let startsWithText = Self.utf8(of: text, startsWith: self.text)
        if startsWithText, text.utf8.count == self.text.utf8.count, isComplete == self.isComplete {
            return false
        }
        var changes = PatchChanges()
        if startsWithText, !self.isComplete {
            let start = text.utf8.index(text.startIndex, offsetBy: self.text.utf8.count)
            let added = text[start...]
            if !added.isEmpty {
                consumer.append(String(added))
                changes = deliver { parser throws(CoreParser.Failure) in try parser.append(added) }
            }
        } else {
            let generation = consumer.generation + 1
            consumer.reset(generation: generation, source: text)
            changes = deliver { parser throws(CoreParser.Failure) in
                try parser.reset(generation: generation, text: text[...])
            }
            changes.isFullReplacement = true
            changes.startsNewGeneration = true
        }
        self.text = text
        self.isComplete = isComplete
        if isComplete {
            changes.merge(deliver { parser throws(CoreParser.Failure) in try parser.finish() })
        }
        showModel(changes)
        return true
    }

    /// Returns whether the UTF-8 bytes of a text start with the bytes of a prefix.
    ///
    /// Native strings compare their contiguous bytes at once, so the check takes a fraction of
    /// the time of a parse even for a long reply.
    private static func utf8(of text: String, startsWith prefix: String) -> Bool {
        let comparison = text.utf8.withContiguousStorageIfAvailable { textBytes in
            prefix.utf8.withContiguousStorageIfAvailable { prefixBytes in
                prefixBytes.count <= textBytes.count
                    && (prefixBytes.isEmpty
                        || memcmp(textBytes.baseAddress, prefixBytes.baseAddress, prefixBytes.count)
                            == 0)
            }
        }
        return (comparison ?? nil) ?? text.utf8.starts(with: prefix.utf8)
    }

    /// Calls the parser and hands each patch it returns to the consumer, with the snapshot the
    /// consumer asks for after a gap or a rejected patch.
    ///
    /// - Returns: The changes of every patch the consumer applied.
    private func deliver(
        _ call: (CoreParser) throws(CoreParser.Failure) -> CoreParser.Reply
    ) -> PatchChanges {
        guard let parser else {
            return PatchChanges()
        }
        var changes = PatchChanges()
        var reply: CoreParser.Reply
        do {
            reply = try call(parser)
        } catch {
            stopParsing()
            return changes
        }
        while true {
            switch reply {
            case .noChange:
                return changes
            case .snapshotServed:
                consumer.receiveNoSnapshot()
                return changes
            case .patch(let patch):
                let delivery = consumer.receive(patch)
                changes.merge(delivery.changes)
                guard delivery.requestsSnapshot else {
                    return changes
                }
                do {
                    reply = try parser.snapshot()
                } catch {
                    stopParsing()
                    return changes
                }
            }
        }
    }

    /// Drops a parser that failed, so the reply shows its text as plain paragraphs from now on.
    private func stopParsing() {
        parser = nil
        consumer.receiveNoSnapshot()
    }

    private func showModel(_ changes: PatchChanges) {
        var changes = changes
        guard parser != nil, !consumer.showsPlainText else {
            changes.isFullReplacement = changes.isFullReplacement || !showsOnlyPlainText
            changes.changedBlocks = [:]
            changes.removedBlocks = []
            showsOnlyPlainText = true
            layout.apply(
                changes,
                blocks: [],
                source: consumer.source,
                plainTextFrom: 0,
                isComplete: isComplete
            )
            return
        }
        if showsOnlyPlainText {
            changes.isFullReplacement = true
            showsOnlyPlainText = false
        }
        layout.apply(
            changes,
            blocks: consumer.blocks,
            source: consumer.source,
            plainTextFrom: consumer.plainTextFrom,
            isComplete: isComplete
        )
    }
}

extension PatchChanges {
    /// Adds the changes of a later patch.
    ///
    /// A block keeps the earliest changed record that either patch names, and a later full
    /// replacement makes the sum one too. The sum starts a new generation if either part does.
    mutating func merge(_ later: PatchChanges) {
        if later.isFullReplacement {
            let startsNewGeneration = startsNewGeneration || later.startsNewGeneration
            self = later
            self.startsNewGeneration = startsNewGeneration
            return
        }
        for (id, record) in later.changedBlocks {
            changedBlocks[id] = min(changedBlocks[id] ?? record, record)
            removedBlocks.remove(id)
        }
        for id in later.removedBlocks {
            changedBlocks[id] = nil
            removedBlocks.insert(id)
        }
        startsPlainText = startsPlainText || later.startsPlainText
    }
}
