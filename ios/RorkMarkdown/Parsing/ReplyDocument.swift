package import UIKit

/// The text of one reply, parsed by the core as it grows, with the layout that shows it.
///
/// When new text extends the text before it, the parser reads only the added part, so an update
/// costs time that grows with the update, not with the reply. Any other change starts a new
/// generation that parses the whole text again. If the core cannot parse, the reply shows its
/// text as plain paragraphs.
///
/// A whole text of at least ``largeTextLength`` bytes parses off the main actor, because the
/// first update of a 350 KB reply took 21 to 35 ms on an iPhone 17 Pro (2026-12-14), several
/// frames. Until it is ready, the layout shows no blocks and keeps a height estimated from the
/// text, and newer text waits for the parse to end.
@MainActor
package final class ReplyDocument {
    /// The layout that shows the reply.
    package let layout: ReplyLayout

    /// The text the parser has read.
    package private(set) var text = ""

    /// Whether the parser has ended the reply.
    package private(set) var isComplete = false

    /// The TeX delimiters that the parser reads as math.
    private let mathDelimiters: MarkdownMathDelimiters

    /// The parser of the text, or `nil` after the core failed or the reply ended.
    private var parser: CoreParser?

    /// The parsed blocks of the text and its source, which are empty after the reply ended.
    private var consumer = PatchConsumer()

    /// The text from a single `$` on that may still turn out to be a formula.
    private struct Wait: Equatable {
        let generation: UInt64

        /// The offset of the `$` in the reply's source.
        let start: UInt32
    }

    /// The longest time that such text stays hidden.
    private static let longestWait = Duration.milliseconds(400)

    /// The most records that follow the record of such text, which ends the reply and has at most
    /// 64 UTF-16 code units after its `$`.
    private static let maximumRecordsInWait = 65

    /// The last wait that a pause limits.
    private var limitedWait: Wait?

    /// The last wait that took too long, so that its text shows.
    private var endedWait: Wait?

    private let pause: ReplyLayout.HighlightPause

    /// Whether the layout shows the whole source as plain text, after the core failed or could
    /// not send a snapshot.
    private var showsOnlyPlainText = false

    /// The length in UTF-8 bytes from which a text that the parser reads whole parses off the
    /// main actor.
    package let largeTextLength: Int

    /// The newest text and completion that arrived while a parse ran off the main actor, or `nil`
    /// when no parse runs there.
    private var textAfterParse: (text: String, isComplete: Bool)?

    /// Creates an empty reply.
    ///
    /// - Parameters:
    ///   - width: The width in points that the text wraps at.
    ///   - style: The fonts, colors and spacing of the reply.
    ///   - laysOutTextWithCore: Whether the core lays out the reply's paragraphs, headings,
    ///     quotes and list items, as ``ReplyLayout/laysOutTextWithCore`` describes.
    ///   - mathDelimiters: The TeX delimiters that the parser reads as math, where the empty set
    ///     keeps math off. Math also stays off when TextKit lays out the text.
    ///   - schedule: Runs the start of each layout job later, as ``ReplyLayout`` describes.
    ///   - pause: Waits after each highlighter call, as ``ReplyLayout`` describes, and for the
    ///     longest time that text after a single `$` stays hidden.
    ///   - nextFrame: Runs work at the start of the next frame, as ``ReplyLayout`` describes.
    ///   - largeTextLength: The length in UTF-8 bytes from which a text that the parser reads
    ///     whole parses off the main actor. Such an update took up to 0.1 ms per KB on an iPhone
    ///     17 Pro (2026-12-14), which makes about 4 ms for the default 40 KB. A view can show a
    ///     shorter text in its first frame.
    package init(
        width: CGFloat,
        style: LayoutStyle,
        laysOutTextWithCore: Bool = ReplyLayout.laysOutTextWithCoreByDefault,
        mathDelimiters: MarkdownMathDelimiters = .all,
        schedule: @escaping ReplyLayout.JobScheduler = { start in Task { start() } },
        pause: @escaping ReplyLayout.HighlightPause = { duration in
            try? await Task.sleep(for: duration)
        },
        nextFrame: @escaping ReplyLayout.FrameScheduler = { NextFrame.main.schedule($0) },
        largeTextLength: Int = 40_960
    ) {
        let mathDelimiters = laysOutTextWithCore ? mathDelimiters : []
        self.largeTextLength = largeTextLength
        self.mathDelimiters = mathDelimiters
        self.pause = pause
        layout = ReplyLayout(
            width: width,
            style: style,
            laysOutTextWithCore: laysOutTextWithCore,
            schedule: schedule,
            pause: pause,
            nextFrame: nextFrame
        )
        if !mathDelimiters.isEmpty {
            style.formulaFonts.prepare(beside: style.body.font, of: style.faces)
        }
        parser = try? CoreParser(mathDelimiters: mathDelimiters)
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
    package func update(text: String, isComplete: Bool) {
        if textAfterParse != nil {
            textAfterParse = (text, isComplete)
            return
        }
        let startsWithText = Self.utf8(of: text, startsWith: self.text)
        if startsWithText, text.utf8.count == self.text.utf8.count, isComplete == self.isComplete {
            return
        }
        let readsWhole = !startsWithText || self.isComplete || self.text.isEmpty
        if readsWhole, text.utf8.count >= largeTextLength {
            parseOffMainActor(text, isComplete: isComplete)
            return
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
            parser = try? CoreParser(mathDelimiters: mathDelimiters)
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
        releaseParsedBlocks()
    }

    /// Frees the parser and the parsed blocks of a reply that has ended, once the layout has them.
    ///
    /// The layout copies the records and the source that it shows, and text that comes after the
    /// end replaces the reply, so nothing reads them again. A chat keeps many such replies, and
    /// their parsed blocks take several times the memory of their text.
    private func releaseParsedBlocks() {
        guard isComplete else {
            return
        }
        parser = nil
        consumer.reset(generation: consumer.generation + 1, source: "")
    }

    /// The newest text, including text that waits for a parse off the main actor to end.
    package var latestText: String {
        textAfterParse?.text ?? text
    }

    /// Whether the height that the layout shows can still change without a change to the text, the
    /// style or the width, as it does when the text after a single `$` shows.
    package var isHeightEstimated: Bool {
        layout.isHeightEstimated || layout.shownHeight != layout.height
            || currentWait.map { $0.wait != endedWait } ?? false
    }

    /// Adds text to the end of an open reply, and reads only the added text.
    ///
    /// The reply keeps the only copy of its text, so an append costs time that grows with the
    /// added text, not with the reply. After a complete reply, or before the first text, the
    /// whole text is read again, as ``update(text:isComplete:)`` reads it.
    ///
    /// - Parameter added: The text to add.
    package func append(_ added: String) {
        guard !added.isEmpty else {
            return
        }
        if textAfterParse != nil {
            textAfterParse?.text.append(added)
            textAfterParse?.isComplete = false
            return
        }
        guard !isComplete, !text.isEmpty else {
            update(text: text + added, isComplete: false)
            return
        }
        consumer.append(added)
        let changes = deliver { parser throws(CoreParser.Failure) in try parser.append(added[...]) }
        text.append(added)
        showModel(changes)
    }

    /// Parses a whole text with a new parser off the main actor, and shows it once it is ready.
    ///
    /// The layout keeps a height estimated from the text meanwhile. Text that arrives before the
    /// parse ends shows after it, as an append or as another whole text.
    private func parseOffMainActor(_ text: String, isComplete: Bool) {
        textAfterParse = (text, isComplete)
        layout.waitForBlocks(of: text)
        let generation = consumer.generation + 1
        Task { [weak self, mathDelimiters] in
            let parsed = await BackgroundRelease.shared.pausing {
                await Self.parse(
                    text,
                    generation: generation,
                    isComplete: isComplete,
                    mathDelimiters: mathDelimiters
                )
            }
            self?.show(parsed)
        }
    }

    /// The parser and the blocks of a text that a parse off the main actor read whole.
    private struct ParsedText {
        let text: String
        let isComplete: Bool

        /// The parser, or `nil` when the core could not parse the text.
        let parser: CoreParser?
        let consumer: PatchConsumer
        let changes: PatchChanges

        /// The layout units of each of the consumer's blocks.
        let plans: [LayoutUnits]
    }

    @concurrent
    private nonisolated static func parse(
        _ text: String,
        generation: UInt64,
        isComplete: Bool,
        mathDelimiters: MarkdownMathDelimiters
    ) async -> sending ParsedText {
        var consumer = PatchConsumer()
        consumer.reset(generation: generation, source: text)
        var parser = try? CoreParser(mathDelimiters: mathDelimiters)
        var changes = PatchChanges()
        if parser != nil {
            changes = deliver(to: &consumer, from: &parser) { parser throws(CoreParser.Failure) in
                try parser.reset(generation: generation, text: text[...])
            }
            changes.isFullReplacement = true
            changes.startsNewGeneration = true
            if isComplete {
                changes.merge(
                    deliver(to: &consumer, from: &parser) { parser throws(CoreParser.Failure) in
                        try parser.finish()
                    }
                )
            }
        }
        let source = consumer.source
        let plans =
            parser == nil || consumer.showsPlainText
            ? [] : consumer.blocks.map { LayoutUnits(of: $0, source: source) }
        return ParsedText(
            text: text,
            isComplete: isComplete,
            parser: parser,
            consumer: consumer,
            changes: changes,
            plans: plans
        )
    }

    /// Shows a text that a parse off the main actor read, then the text that arrived meanwhile.
    ///
    /// Text keeps waiting until the parsed blocks show, so that the newest text wins even when
    /// it arrives from a change handler that showing them calls.
    private func show(_ parsed: ParsedText) {
        parser = parsed.parser
        consumer = parsed.consumer
        text = parsed.text
        isComplete = parsed.isComplete
        showModel(parsed.changes, plans: parsed.plans)
        releaseParsedBlocks()
        let latest = textAfterParse
        textAfterParse = nil
        if let latest {
            update(text: latest.text, isComplete: latest.isComplete)
        }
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
        Self.deliver(to: &consumer, from: &parser, call)
    }

    /// Calls a parser and hands each patch it returns to a consumer, with the snapshot the
    /// consumer asks for after a gap or a rejected patch.
    ///
    /// A parser that fails is dropped, so the reply shows its text as plain paragraphs from then
    /// on.
    ///
    /// - Returns: The changes of every patch the consumer applied.
    private nonisolated static func deliver(
        to consumer: inout PatchConsumer,
        from parser: inout CoreParser?,
        _ call: (CoreParser) throws(CoreParser.Failure) -> CoreParser.Reply
    ) -> PatchChanges {
        guard let reader = parser else {
            return PatchChanges()
        }
        var changes = PatchChanges()
        var reply: CoreParser.Reply
        do {
            reply = try call(reader)
        } catch {
            parser = nil
            consumer.receiveNoSnapshot()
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
                    reply = try reader.snapshot()
                } catch {
                    parser = nil
                    consumer.receiveNoSnapshot()
                    return changes
                }
            }
        }
    }

    /// Shows the consumer's model, or the source as plain text after the core failed.
    ///
    /// - Parameters:
    ///   - changes: The changes that the patches made.
    ///   - plans: The layout units of each of the consumer's blocks, made off the main actor, or
    ///     `nil` to make them here.
    private func showModel(_ changes: PatchChanges, plans: [LayoutUnits]? = nil) {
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
        limitWait()
        layout.apply(
            changes,
            blocks: consumer.blocks,
            source: consumer.source,
            plainTextFrom: consumer.plainTextFrom,
            isComplete: isComplete,
            plans: plans
        )
    }

    /// The wait that the text ends with, and the place of its record in the consumer's blocks.
    private var currentWait: (wait: Wait, block: Int, record: Int)? {
        guard !mathDelimiters.isEmpty, let block = consumer.blocks.indices.last else {
            return nil
        }
        let records = consumer.blocks[block].records
        guard
            let record = records.suffix(Self.maximumRecordsInWait + 1)
                .lastIndex(where: \.isWaitingFormula)
        else {
            return nil
        }
        let wait = Wait(generation: consumer.generation, start: records[record].start)
        return (wait, block, record)
    }

    /// Shows the text of a wait that took too long, or starts the pause that limits a new wait.
    private func limitWait() {
        guard let (wait, block, record) = currentWait else {
            return
        }
        if endedWait == wait {
            consumer.showWaitingText(ofRecord: record, inBlock: block)
        } else if limitedWait != wait {
            limitedWait = wait
            Task { [weak self, pause] in
                await pause(Self.longestWait)
                self?.end(wait)
            }
        }
    }

    /// Shows the text of a wait, unless something ended the wait before.
    private func end(_ wait: Wait) {
        guard textAfterParse == nil, let current = currentWait, current.wait == wait else {
            return
        }
        endedWait = wait
        var changes = PatchChanges()
        changes.changedBlocks[consumer.blocks[current.block].id] = current.record
        showModel(changes)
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
