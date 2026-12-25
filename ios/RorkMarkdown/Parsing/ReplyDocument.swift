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

    /// The core's parser of a text and the layout that follows it.
    private struct Core {
        /// The parser, or `nil` after it failed, when the layout shows the text as plain text.
        private var parser: CoreParser?
        let layout: CoreReplyLayout

        /// Creates a layout for a new text.
        ///
        /// - Parameter parser: The parser of the text, or `nil` to show it as plain text.
        /// - Throws: ``CoreParser/Failure`` if the core cannot create a layout.
        init(parser: CoreParser?) throws(CoreParser.Failure) {
            self.parser = parser
            layout = try CoreReplyLayout()
        }

        /// Reads what a text got at its end, or shows the whole text as plain text once its parser
        /// failed.
        ///
        /// - Parameters:
        ///   - added: The end of the text, which the parser has not read.
        ///   - text: The whole text.
        ///   - isComplete: Whether the text is final.
        /// - Returns: What changed in the parts of the reply.
        /// - Throws: ``CoreParser/Failure`` if the layout fails.
        mutating func read(
            _ added: Substring,
            endOf text: String,
            isComplete: Bool
        ) throws(CoreParser.Failure) -> ReplyChange {
            do {
                if !added.isEmpty {
                    try parser?.append(added)
                }
                if isComplete {
                    try parser?.finish()
                }
            } catch {
                parser = nil
            }
            guard let parser else {
                return try layout.showPlainText(text)
            }
            return try layout.update(to: parser)
        }
    }

    /// The parser and the layout of the text, or `nil` when the core gives none and after the reply
    /// ended.
    private var core: Core?

    /// The number of texts that a new parser read.
    private var generation: UInt64 = 0

    /// The offset of the `$` from which text may still turn out to be a formula and stays hidden,
    /// or `nil` when no text waits.
    private var waitingStart: UInt32?

    /// The text from a single `$` on that may still turn out to be a formula.
    private struct Wait: Equatable {
        let generation: UInt64

        /// The offset of the `$` in the reply's source.
        let start: UInt32
    }

    /// The longest time that such text stays hidden.
    private static let longestWait = Duration.milliseconds(400)

    /// The last wait that a pause limits.
    private var limitedWait: Wait?

    private let pause: ReplyLayout.HighlightPause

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
    ///   - mathDelimiters: The TeX delimiters that the parser reads as math, where the empty set
    ///     keeps math off.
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
        mathDelimiters: MarkdownMathDelimiters = .all,
        schedule: @escaping ReplyLayout.JobScheduler = { start in Task { start() } },
        pause: @escaping ReplyLayout.HighlightPause = { duration in
            try? await Task.sleep(for: duration)
        },
        nextFrame: @escaping ReplyLayout.FrameScheduler = { NextFrame.main.schedule($0) },
        largeTextLength: Int = 40_960
    ) {
        self.largeTextLength = largeTextLength
        self.mathDelimiters = mathDelimiters
        self.pause = pause
        layout = ReplyLayout(
            width: width,
            style: style,
            schedule: schedule,
            pause: pause,
            nextFrame: nextFrame
        )
        if !mathDelimiters.isEmpty {
            style.formulaFonts.prepare(beside: style.body.font, of: style.faces)
        }
        core = try? Core(parser: try? CoreParser(mathDelimiters: mathDelimiters))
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
        let shownLength = self.text.utf8.count
        let startsWithText = Self.utf8(of: text, startsWith: self.text)
        if startsWithText, text.utf8.count == shownLength, isComplete == self.isComplete {
            return
        }
        let wasComplete = self.isComplete
        if !startsWithText || wasComplete || shownLength == 0, text.utf8.count >= largeTextLength {
            parseOffMainActor(text, isComplete: isComplete)
            return
        }
        self.text = text
        self.isComplete = isComplete
        if startsWithText, !wasComplete {
            follow(text[text.utf8.index(text.startIndex, offsetBy: shownLength)...])
        } else {
            startOver(with: Self.read(text, isComplete: isComplete, mathDelimiters: mathDelimiters))
        }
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
        core = nil
        waitingStart = nil
    }

    /// The newest text, including text that waits for a parse off the main actor to end.
    package var latestText: String {
        textAfterParse?.text ?? text
    }

    /// Whether the height that the layout shows can still change without a change to the text, the
    /// style or the width, as it does when the text after a single `$` shows.
    package var isHeightEstimated: Bool {
        layout.isHeightEstimated || layout.shownHeight != layout.height
            || waitingStart != nil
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
        text.append(added)
        follow(added[...])
    }

    /// Parses a whole text with a new parser off the main actor, and shows it once it is ready.
    ///
    /// The layout keeps a height estimated from the text meanwhile. Text that arrives before the
    /// parse ends shows after it, as an append or as another whole text.
    private func parseOffMainActor(_ text: String, isComplete: Bool) {
        textAfterParse = (text, isComplete)
        layout.waitForBlocks(of: text)
        Task { [weak self, mathDelimiters] in
            let read = await BackgroundRelease.shared.pausing {
                await Self.readOffMainActor(
                    text,
                    isComplete: isComplete,
                    mathDelimiters: mathDelimiters
                )
            }
            self?.show(read, of: text, isComplete: isComplete)
        }
    }

    /// A text that a new parser read whole.
    private struct ReadText {
        var core: Core?

        /// The parts of the text, which are all new.
        var change: ReplyChange
    }

    @concurrent
    private nonisolated static func readOffMainActor(
        _ text: String,
        isComplete: Bool,
        mathDelimiters: MarkdownMathDelimiters
    ) async -> sending ReadText {
        read(text, isComplete: isComplete, mathDelimiters: mathDelimiters)
    }

    /// Reads a whole text with a new parser and a new layout of the core.
    ///
    /// - Returns: The parser and the layout with all parts of the text, which are plain text when
    ///   the core fails.
    private nonisolated static func read(
        _ text: String,
        isComplete: Bool,
        mathDelimiters: MarkdownMathDelimiters
    ) -> sending ReadText {
        let parser = try? CoreParser(mathDelimiters: mathDelimiters)
        guard var core = try? Core(parser: parser),
            let change = try? core.read(text[...], endOf: text, isComplete: isComplete)
        else {
            return readPlainText(text)
        }
        return ReadText(core: core, change: change)
    }

    /// Reads a whole text as plain text with a new layout, after the core failed.
    private nonisolated static func readPlainText(_ text: String) -> sending ReadText {
        guard let core = try? Core(parser: nil),
            let change = try? core.layout.showPlainText(text)
        else {
            return ReadText(core: nil, change: ReplyChange())
        }
        return ReadText(core: core, change: change)
    }

    /// Shows a text that a parse off the main actor read, then the text that arrived meanwhile.
    ///
    /// Text keeps waiting until the parsed blocks show, so that the newest text wins even when
    /// it arrives from a change handler that showing them calls.
    private func show(_ read: sending ReadText, of text: String, isComplete: Bool) {
        self.text = text
        self.isComplete = isComplete
        startOver(with: read)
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

    /// Reads the text that an open reply got since the last change and shows what changed.
    ///
    /// After the parser fails, the reply shows its text as plain paragraphs until another text
    /// replaces it.
    ///
    /// - Parameter added: The end of ``text``, which the parser has not read.
    private func follow(_ added: Substring) {
        show(try? core?.read(added, endOf: text, isComplete: isComplete))
    }

    /// Shows what changed in the core's layout, or the whole text as plain text if the layout
    /// failed.
    private func show(_ change: ReplyChange?) {
        guard let change else {
            startOver(with: Self.readPlainText(text))
            return
        }
        show(change, startsOver: false)
    }

    /// Shows a text that was read whole in place of the blocks that the layout has.
    private func startOver(with read: ReadText) {
        core = read.core
        generation += 1
        show(read.change, startsOver: true)
    }

    /// Shows what changed in the parts of the reply, and limits the time that text at its end stays
    /// hidden.
    private func show(_ change: ReplyChange, startsOver: Bool) {
        waitingStart = change.waitingStart
        layout.apply(change, startsOver: startsOver, isComplete: isComplete)
        limitWait()
    }

    /// Starts the pause that limits a new wait.
    private func limitWait() {
        guard let waitingStart else {
            return
        }
        let wait = Wait(generation: generation, start: waitingStart)
        guard limitedWait != wait else {
            return
        }
        limitedWait = wait
        Task { [weak self, pause] in
            await pause(Self.longestWait)
            self?.end(wait)
        }
    }

    /// Shows the text of a wait, unless something ended the wait before.
    private func end(_ wait: Wait) {
        guard textAfterParse == nil, wait.generation == generation, wait.start == waitingStart
        else {
            return
        }
        show(try? core?.layout.showWaitingText())
    }
}
