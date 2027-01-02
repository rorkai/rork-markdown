import Synchronization
package import UIKit

/// The text of one document, parsed by the core as it grows, with the layout that shows it.
///
/// When new text extends the text before it, the parser reads only the added part, so an update
/// costs time that grows with the update, not with the document. A new parser reads any other text
/// whole. If that text only checks or unchecks task boxes, only the blocks that differ change.
/// Otherwise the layout drops the blocks that it has. If the core cannot parse, the document shows
/// its text as plain paragraphs.
///
/// If the parser has to read at least ``largeTextLength`` bytes from the start, it runs off the
/// main actor, because the first update of a 350 KB document took 21 to 35 ms on an iPhone 17 Pro
/// (2026-12-14), several frames. Until it is ready, the layout keeps its blocks if only task boxes
/// changed. For any other text it shows no blocks and keeps a height estimated from the text. Newer
/// text waits for the parse to end.
@MainActor
package final class DocumentStorage {
    /// The layout that shows the document.
    package let layout: DocumentLayout

    /// The text the parser has read.
    package private(set) var text = ""

    /// Whether the parser has ended the document.
    package private(set) var isComplete = false

    /// How many times another text took the place of the text before it.
    ///
    /// A text that goes on from the one before it does not count, and neither do checked or unchecked
    /// task boxes.
    package private(set) var replacementCount: UInt64 = 0

    /// The TeX delimiters that the parser reads as math.
    private let mathDelimiters: MarkdownMathDelimiters

    /// The core's parser of a document and the content that follows it.
    ///
    /// Neither is thread-safe, so a lock guards both. The main actor leaves them alone while a parse
    /// runs off the main actor, so no call waits for the lock.
    fileprivate final class Core: Sendable {
        private struct Reading {
            /// The parser, or `nil` after it failed or its text ended.
            var parser: CoreParser?
            let content: CoreDocumentContent

            /// Whether the content shows the text as plain text, because the parser failed.
            var showsPlainText: Bool

            /// Reads what a text got at its end, or shows the whole text as plain text once its
            /// parser failed.
            mutating func read(
                _ added: Substring,
                endOf text: String,
                isComplete: Bool
            ) throws(CoreParser.Failure) -> DocumentContentChange {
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
                    showsPlainText = true
                    return try content.showPlainText(text)
                }
                return try content.update(to: parser)
            }
        }

        private let reading: Mutex<Reading>

        /// Whether the content has the blocks of the text, so that it can find what an edit of the
        /// text changed.
        var hasBlocks: Bool {
            reading.withLock { !$0.showsPlainText }
        }

        /// Creates the content of a new document.
        ///
        /// - Parameter mathDelimiters: The TeX delimiters that the parser reads as math, or `nil`
        ///   to show the document as plain text.
        /// - Throws: ``CoreParser/Failure`` if the core cannot create the content.
        init(mathDelimiters: MarkdownMathDelimiters?) throws(CoreParser.Failure) {
            let parser = mathDelimiters.flatMap { try? CoreParser(mathDelimiters: $0) }
            reading = Mutex(
                Reading(
                    parser: parser,
                    content: try CoreDocumentContent(),
                    showsPlainText: parser == nil
                )
            )
        }

        /// Reads what a text got at its end, or shows the whole text as plain text once its parser
        /// failed.
        ///
        /// - Parameters:
        ///   - added: The end of the text, which the parser has not read.
        ///   - text: The whole text.
        ///   - isComplete: Whether the text is final.
        /// - Returns: What changed in the parts of the document.
        /// - Throws: ``CoreParser/Failure`` if the core fails.
        func read(
            _ added: Substring,
            endOf text: String,
            isComplete: Bool
        ) throws(CoreParser.Failure) -> DocumentContentChange {
            try reading.withLock { reading throws(CoreParser.Failure) in
                try reading.read(added, endOf: text, isComplete: isComplete)
            }
        }

        /// Reads a text that keeps blocks of the one before with a new parser, and compares its
        /// blocks with those that the content has.
        ///
        /// - Parameters:
        ///   - text: The whole text after the change.
        ///   - isComplete: Whether the text is final.
        ///   - mathDelimiters: The TeX delimiters that the parser reads as math.
        ///   - goesOn: Whether the text goes on from the end of the one before, and otherwise it
        ///     only checks tasks.
        /// - Returns: What changed in the parts of the document, or `nil` if a longer text gives
        ///   other ids to its blocks. The text needs a new parser and new content then.
        /// - Throws: ``CoreParser/Failure`` if the core fails. The text needs a new parser and new
        ///   content then.
        func read(
            _ text: String,
            isComplete: Bool,
            mathDelimiters: MarkdownMathDelimiters,
            goesOn: Bool
        ) throws(CoreParser.Failure) -> DocumentContentChange? {
            try reading.withLock { reading throws(CoreParser.Failure) in
                let parser = try CoreParser(mathDelimiters: mathDelimiters)
                try parser.append(text[...])
                if isComplete {
                    try parser.finish()
                }
                reading.parser = parser
                return goesOn
                    ? try reading.content.followGrowth(to: parser)
                    : try reading.content.update(to: parser)
            }
        }

        /// Shows the text that waits, because it can still turn out to be a formula.
        ///
        /// - Returns: What changed in the parts of the document.
        /// - Throws: ``CoreParser/Failure`` if the core fails.
        func showWaitingText() throws(CoreParser.Failure) -> DocumentContentChange {
            try reading.withLock { reading throws(CoreParser.Failure) in
                try reading.content.showWaitingText()
            }
        }

        /// Frees the parser and the parsed blocks of a document that has ended.
        func releaseParser() {
            reading.withLock { $0.parser = nil }
        }
    }

    /// The parser and the content of the text, or `nil` when the core gives none and after a
    /// document that shows plain text ended.
    private var core: Core?

    /// How many times new text has replaced the text before it.
    ///
    /// A wait or a parse that began before the last time no longer counts.
    private var generation: UInt64 = 0

    /// The offset of the `$` from which text may still turn out to be a formula and stays hidden,
    /// or `nil` when no text waits.
    private var waitingStart: UInt32?

    /// The text from a single `$` on that may still turn out to be a formula.
    private struct PendingFormula: Equatable {
        let generation: UInt64

        /// The offset of the `$` in the source text.
        let start: UInt32
    }

    /// The longest time that such text stays hidden.
    private static let longestWait = Duration.milliseconds(400)

    /// The wait that a pause limits, or `nil` when no pause runs.
    private var limitedWait: PendingFormula?

    private let pause: DocumentLayout.HighlightPause

    /// The length in UTF-8 bytes from which a document that the parser reads from the start parses
    /// off the main actor.
    package let largeTextLength: Int

    /// The newest text and completion that arrived while a parse ran off the main actor, or `nil`
    /// when no parse runs there.
    private var textAfterParse: (text: String, isComplete: Bool)?

    /// Whether the layout still shows the blocks from before the text that is parsed off the main
    /// actor, because that text only checks tasks or goes on from their end.
    private var keepsBlocksWhileParsing = false

    /// Creates an empty document.
    ///
    /// - Parameters:
    ///   - width: The width in points that the text wraps at.
    ///   - style: The fonts, colors and spacing of the document.
    ///   - mathDelimiters: The TeX delimiters that the parser reads as math, where the empty set
    ///     keeps math off.
    ///   - schedule: Runs the start of each layout job later, as ``DocumentLayout`` describes.
    ///   - pause: Waits after each highlighter call, as ``DocumentLayout`` describes, and for the
    ///     longest time that text after a single `$` stays hidden.
    ///   - nextFrame: Runs work at the start of the next frame, as ``DocumentLayout`` describes.
    ///   - largeTextLength: The length in UTF-8 bytes from which a document that the parser reads
    ///     from the start parses off the main actor. Such an update took up to 0.1 ms per KB on an
    ///     iPhone 17 Pro (2026-12-14), which makes about 4 ms for the default 40 KB. A view can
    ///     show a shorter document in its first frame.
    package init(
        width: CGFloat,
        style: LayoutStyle,
        mathDelimiters: MarkdownMathDelimiters = .all,
        schedule: @escaping DocumentLayout.JobScheduler = { start in Task { start() } },
        pause: @escaping DocumentLayout.HighlightPause = { duration in
            try? await Task.sleep(for: duration)
        },
        nextFrame: @escaping DocumentLayout.FrameScheduler = { NextFrame.main.schedule($0) },
        largeTextLength: Int = 40_960
    ) {
        self.largeTextLength = largeTextLength
        self.mathDelimiters = mathDelimiters
        self.pause = pause
        layout = DocumentLayout(
            width: width,
            style: style,
            schedule: schedule,
            pause: pause,
            nextFrame: nextFrame
        )
        if !mathDelimiters.isEmpty {
            style.formulaFonts.prepare(beside: style.body.font, of: style.faces)
        }
        core = try? Core(mathDelimiters: mathDelimiters)
        layout.onFailure = { [weak self] in self?.showPlainText() }
    }

    /// Shows the latest text as plain text, after its layout failed.
    ///
    /// The layout stays empty if it fails for plain text too.
    private func showPlainText() {
        guard coreWithBlocks != nil else {
            return
        }
        if let latest = textAfterParse {
            textAfterParse = nil
            text = latest.text
            isComplete = latest.isComplete
        }
        show(Self.readPlainText(text))
        releaseParsedBlocks()
    }

    /// Shows new text, and ends the document if it is complete.
    ///
    /// Text that starts with the previous text, compared by its UTF-8 bytes, appends only what it
    /// adds. Text that only checks or unchecks task boxes, as ``isEdit(_:of:)`` tells, changes only
    /// the blocks that differ. A complete document stays complete then, and also if it gets the
    /// same text again. More text after a complete document can change what its end means, so the
    /// whole text is parsed again, and the blocks above the last one stay. Other text replaces the
    /// document.
    ///
    /// If other text arrives while a long document is parsed whose earlier blocks are still on
    /// screen, that parse no longer counts, so that those blocks go at once.
    ///
    /// - Parameters:
    ///   - text: The whole text of the document so far.
    ///   - isComplete: Whether the text is final. A complete document shows what a parse of the
    ///     whole text gives, including the end that the parser held back.
    package func update(text: String, isComplete: Bool) {
        if let latest = textAfterParse {
            let isEdit = Self.isEdit(text, of: latest.text)
            let goesOn = isEdit || Self.utf8(of: text, startsWith: latest.text[...])
            if !goesOn {
                replacementCount += 1
            }
            guard keepsBlocksWhileParsing, !goesOn else {
                textAfterParse = (text, isComplete || isEdit && latest.isComplete)
                return
            }
            textAfterParse = nil
            generation += 1
            readWhole(text, isComplete: isComplete, keeping: nil)
            return
        }
        let shownLength = self.text.utf8.count
        let length = text.utf8.count
        let startsWithText = Self.utf8(of: text, startsWith: self.text[...])
        if startsWithText, length == shownLength, self.isComplete || !isComplete {
            return
        }
        if !startsWithText, !Self.isContinuation(text, of: self.text) {
            replacementCount += 1
        }
        layout.preparedText = nil
        let isOpen = startsWithText && !self.isComplete
        if !(isOpen && shownLength > 0), showPreparedText(text, isComplete: isComplete) {
            return
        }
        if isOpen, shownLength > 0 || length < largeTextLength {
            self.text = text
            self.isComplete = isComplete
            follow(text[text.utf8.index(text.startIndex, offsetBy: shownLength)...])
            releaseParsedBlocks()
        } else if coreWithBlocks != nil, Self.isEdit(text, of: self.text) {
            readWhole(
                text,
                isComplete: isComplete || self.isComplete,
                keeping: earlierText(before: .tasks)
            )
        } else if startsWithText, shownLength > 0 {
            readWhole(text, isComplete: isComplete, keeping: earlierText(before: .growth))
        } else {
            readWhole(text, isComplete: isComplete, keeping: nil)
        }
    }

    /// Reads the first text of the document off the main actor, also if it is short.
    ///
    /// ``DocumentLayout/waitForLayout()`` returns after the text is read and laid out.
    ///
    /// - Parameters:
    ///   - text: The whole text so far, which is not empty.
    ///   - isComplete: Whether the text is final.
    func readOffMainActor(_ text: String, isComplete: Bool) {
        parseOffMainActor(text, isComplete: isComplete, keeping: nil)
    }

    /// Shows finished text that ``prepare(_:mathDelimiters:in:style:)`` parsed and laid out.
    ///
    /// If the text only checks or unchecks task boxes of the text on screen, the document keeps its
    /// blocks instead.
    ///
    /// - Returns: Whether the document took text that was laid out ahead.
    private func showPreparedText(_ text: String, isComplete: Bool) -> Bool {
        guard isComplete, coreWithBlocks == nil || !Self.isEdit(text, of: self.text),
            let prepared = layout.recentBlockLayouts?.text(text, mathDelimiters: mathDelimiters)
        else {
            return false
        }
        self.text = text
        self.isComplete = true
        layout.preparedText = (text, mathDelimiters)
        show(prepared.parsed)
        releaseParsedBlocks()
        return true
    }

    /// Parses and lays out finished text off the main actor, before a view shows it.
    ///
    /// - Parameters:
    ///   - text: The whole text.
    ///   - mathDelimiters: The TeX delimiters that the parser reads as math.
    ///   - layout: An empty document with the width, the style, the highlighter and the image
    ///     renderer that the view will have. It ends up with the text.
    ///   - style: The owner of the document's style, which the result holds for the view.
    /// - Returns: The document for ``RecentBlockLayouts/keep(_:)``, or `nil` if the task was
    ///   canceled.
    static func prepare(
        _ text: String,
        mathDelimiters: MarkdownMathDelimiters,
        in layout: DocumentLayout,
        style: SharedLayoutStyle? = nil
    ) async -> RecentBlockLayouts.PreparedText? {
        guard !Task.isCancelled else {
            return nil
        }
        if !mathDelimiters.isEmpty {
            layout.style.formulaFonts.prepare(
                beside: layout.style.body.font,
                of: layout.style.faces
            )
        }
        let parsed = await readOffMainActor(
            text,
            isComplete: true,
            mathDelimiters: mathDelimiters,
            keeping: nil
        )
        guard !Task.isCancelled, let change = parsed.change else {
            return nil
        }
        parsed.core?.releaseParser()
        layout.apply(change, startsOver: true, isComplete: true)
        await layout.waitForLayout()
        guard !Task.isCancelled else {
            return nil
        }
        return RecentBlockLayouts.PreparedText(
            text: text,
            mathDelimiters: mathDelimiters,
            parsed: parsed,
            blocks: layout.finishedBlocks(),
            style: style
        )
    }

    /// Reads the whole text with a new parser and shows it, or parses it off the main actor if it
    /// is long.
    ///
    /// - Parameters:
    ///   - text: The whole text.
    ///   - isComplete: Whether the text is final.
    ///   - earlierText: The text whose blocks stay, or `nil` if `text` takes the place of all blocks.
    private func readWhole(_ text: String, isComplete: Bool, keeping earlierText: EarlierText?) {
        guard text.utf8.count < largeTextLength else {
            parseOffMainActor(text, isComplete: isComplete, keeping: earlierText)
            return
        }
        self.text = text
        self.isComplete = isComplete
        show(
            Self.read(
                text,
                isComplete: isComplete,
                mathDelimiters: mathDelimiters,
                keeping: earlierText
            )
        )
        releaseParsedBlocks()
    }

    /// Frees the parser and the parsed blocks of a document that has ended, once the layout has
    /// them.
    ///
    /// The layout copies the records and the source that it shows, and a new parser reads any text
    /// that comes after the end, so nothing reads them again. A chat keeps many such documents, and
    /// their parsed blocks take several times the memory of their text. The core's content stays,
    /// so that it can find what an edit changes. It shares its elements with the document's own
    /// layout.
    private func releaseParsedBlocks() {
        guard isComplete else {
            return
        }
        core = coreWithBlocks
        core?.releaseParser()
        waitingStart = nil
    }

    /// The core's parser and content if they can find what an edit of the text changes.
    private var coreWithBlocks: Core? {
        core.flatMap { $0.hasBlocks ? $0 : nil }
    }

    /// Returns whether new text is an edit of the text before it, which means that the two differ
    /// in nothing but the characters in task boxes.
    ///
    /// Such a character is a space, `x` or `X` between `[` and `]`, and any number of them can
    /// differ. Until the changed blocks are laid out, the document shows them as they were. A list
    /// that uses a cell again for another message would then show words of the old one for a frame,
    /// so text with other words never counts as an edit.
    ///
    /// - Parameters:
    ///   - text: The new text.
    ///   - previous: The text before it.
    /// - Returns: Whether the two differ only in task boxes, or not at all.
    private static func isEdit(_ text: String, of previous: String) -> Bool {
        text.utf8.count == previous.utf8.count && isContinuation(text, of: previous)
    }

    /// Returns whether new text starts with the text before it, where only the characters in task
    /// boxes can differ, as ``isEdit(_:of:)`` describes them.
    private static func isContinuation(_ text: String, of previous: String) -> Bool {
        guard text.utf8.count >= previous.utf8.count else {
            return false
        }
        var text = text
        var previous = previous
        return text.withUTF8 { text in
            previous.withUTF8 { previous in
                previous.indices.allSatisfy { index in
                    text[index] == previous[index]
                        || isInTaskBox(index, of: text) && isInTaskBox(index, of: previous)
                }
            }
        }
    }

    /// Returns whether the byte at an index is what a task box holds between its brackets.
    private static func isInTaskBox(_ index: Int, of text: UnsafeBufferPointer<UInt8>) -> Bool {
        guard index > 0, index + 1 < text.count else {
            return false
        }
        return text[index - 1] == UInt8(ascii: "[") && text[index + 1] == UInt8(ascii: "]")
            && [UInt8(ascii: " "), UInt8(ascii: "x"), UInt8(ascii: "X")].contains(text[index])
    }

    /// The newest text, including text that waits for a parse off the main actor to end.
    package var latestText: String {
        textAfterParse?.text ?? text
    }

    /// Returns the task whose marker starts at an offset of the text that the layout shows.
    ///
    /// - Parameter markerStart: The offset in UTF-16 code units of ``text``.
    /// - Returns: The task, or `nil` if the text has no marker there.
    func task(markedAt markerStart: Int) -> MarkdownTask? {
        let units = text.utf16
        guard
            let start = units.index(
                units.startIndex,
                offsetBy: markerStart,
                limitedBy: units.endIndex
            ),
            let end = units.index(start, offsetBy: 3, limitedBy: units.endIndex)
        else {
            return nil
        }
        return MarkdownTask(markerRange: start..<end, in: text)
    }

    /// Returns a task of an earlier text as the newest text has it.
    ///
    /// The earlier text still has to be there, with other boxes checked or more text after it at
    /// most. Another document can have the same marker in the same place, such as the next message
    /// that a view shows, and its task is not the one that the reader saw.
    ///
    /// - Parameter task: The task.
    /// - Returns: The task with its place in ``latestText``, or `nil` if that text does not go on
    ///   from the earlier one, has another box up to the end of the marker, or no longer has a task
    ///   there.
    func latest(_ task: MarkdownTask) -> MarkdownTask? {
        let latestText = latestText
        guard Self.isContinuation(latestText, of: task.text),
            let latest = task.located(in: latestText),
            layout.hasTask(markedAt: latest.markerRange.lowerBound.utf16Offset(in: latestText))
        else {
            return nil
        }
        return latest
    }

    /// Whether the height that the layout shows can still change without a change to the text, the
    /// style or the width, as it does when the text after a single `$` shows.
    package var isHeightEstimated: Bool {
        layout.isHeightEstimated || waitingStart != nil
    }

    /// Adds text to the end of an open document, and reads only the added text.
    ///
    /// The document keeps the only copy of its text, so an append costs time that grows with the
    /// added text, not with the document. After a complete document, or before the first text, the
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

    /// Parses the whole text with a new parser off the main actor, and shows it once it is ready.
    ///
    /// The layout keeps the blocks of an earlier text that stay until the parse ends, and otherwise
    /// a height estimated from the text. Text that arrives before then shows after it, as an append
    /// or in place of it.
    ///
    /// - Parameters:
    ///   - text: The whole text.
    ///   - isComplete: Whether the text is final.
    ///   - earlierText: The text whose blocks stay, or `nil` if `text` takes the place of all blocks.
    private func parseOffMainActor(
        _ text: String,
        isComplete: Bool,
        keeping earlierText: EarlierText?
    ) {
        let generation = generation
        textAfterParse = (text, isComplete)
        keepsBlocksWhileParsing = earlierText != nil
        switch earlierText?.difference ?? .whole {
        case .whole: layout.waitForBlocks(of: text)
        case .tasks: layout.waitForEdit()
        case .growth: layout.waitForGrowth()
        }
        guard self.generation == generation else {
            return
        }
        Task { [weak self, mathDelimiters] in
            let read = await BackgroundRelease.shared.pausing {
                await Self.readOffMainActor(
                    text,
                    isComplete: isComplete,
                    mathDelimiters: mathDelimiters,
                    keeping: earlierText
                )
            }
            if let self, self.generation == generation {
                show(read, of: text, isComplete: isComplete)
            }
        }
    }

    /// A document that a new parser read from the start.
    ///
    /// Several documents can show one, because only an edit changes the core's content, and an edit
    /// goes to content that no other document has.
    struct ParsedText: Sendable {
        fileprivate var core: Core?

        /// The parts of the text that changed, which are all parts for ``Difference/whole``.
        ///
        /// It is `nil` when the core failed for the plain text too.
        var change: DocumentContentChange?

        /// How the text differs from the one before it.
        ///
        /// Unless it is ``Difference/whole``, the parts that did not change stay.
        var difference = Difference.whole
    }

    @concurrent
    private nonisolated static func readOffMainActor(
        _ text: String,
        isComplete: Bool,
        mathDelimiters: MarkdownMathDelimiters,
        keeping earlierText: EarlierText?
    ) async -> ParsedText {
        read(text, isComplete: isComplete, mathDelimiters: mathDelimiters, keeping: earlierText)
    }

    /// How a text that a new parser reads differs from the one before it.
    enum Difference: Sendable {
        /// All of it can be other text.
        case whole
        /// Only its tasks are checked or unchecked.
        case tasks
        /// More follows at its end.
        case growth
    }

    /// The text before one that keeps its blocks.
    private struct EarlierText: Sendable {
        let core: Core

        /// How the new text differs from this one.
        let difference: Difference

        /// The text if another document can have the same core, or `nil` if none has.
        let sharedText: String?

        /// Returns a core that no other document has, with the blocks of the text.
        ///
        /// - Throws: ``CoreParser/Failure`` if the core cannot read the text again.
        func makeOwnCore(
            mathDelimiters: MarkdownMathDelimiters
        ) throws(CoreParser.Failure) -> Core {
            guard let sharedText else {
                return core
            }
            let core = try Core(mathDelimiters: mathDelimiters)
            _ = try core.read(sharedText[...], endOf: sharedText, isComplete: true)
            return core
        }
    }

    /// Returns the text that the document shows, for a new one that keeps its blocks, or `nil` if
    /// the core has no blocks of it.
    ///
    /// Only finished text can have come with a core that other documents have.
    private func earlierText(before difference: Difference) -> EarlierText? {
        let isShared = isComplete && !isKnownUniquelyReferenced(&core)
        return coreWithBlocks.map {
            EarlierText(core: $0, difference: difference, sharedText: isShared ? text : nil)
        }
    }

    /// Reads the whole text with a new parser.
    ///
    /// - Parameters:
    ///   - text: The whole text.
    ///   - isComplete: Whether the text is final.
    ///   - mathDelimiters: The TeX delimiters that the parser reads as math.
    ///   - earlierText: The text whose blocks stay, or `nil` to read the text with new content.
    /// - Returns: The parser and the content with the parts that changed since the earlier text, or
    ///   with all parts without one. The parts are plain text when the core fails.
    private nonisolated static func read(
        _ text: String,
        isComplete: Bool,
        mathDelimiters: MarkdownMathDelimiters,
        keeping earlierText: EarlierText?
    ) -> ParsedText {
        if let earlierText,
            let core = try? earlierText.makeOwnCore(mathDelimiters: mathDelimiters),
            let change = try? core.read(
                text,
                isComplete: isComplete,
                mathDelimiters: mathDelimiters,
                goesOn: earlierText.difference == .growth
            )
        {
            return ParsedText(core: core, change: change, difference: earlierText.difference)
        }
        guard let core = try? Core(mathDelimiters: mathDelimiters),
            let change = try? core.read(text[...], endOf: text, isComplete: isComplete)
        else {
            return readPlainText(text)
        }
        return ParsedText(core: core, change: change)
    }

    /// Reads the whole text as plain text with new content, after the core failed.
    private nonisolated static func readPlainText(_ text: String) -> ParsedText {
        guard let core = try? Core(mathDelimiters: nil),
            let change = try? core.read("", endOf: text, isComplete: false)
        else {
            return ParsedText(core: nil, change: nil)
        }
        return ParsedText(core: core, change: change)
    }

    /// Shows the document that a parse off the main actor read, then the text that arrived
    /// meanwhile.
    ///
    /// Text keeps waiting until the parsed blocks show, so that the newest text wins even when
    /// it arrives from a change handler that showing them calls.
    private func show(_ read: ParsedText, of text: String, isComplete: Bool) {
        keepsBlocksWhileParsing = false
        self.text = text
        self.isComplete = isComplete
        show(read)
        releaseParsedBlocks()
        let latest = textAfterParse
        textAfterParse = nil
        if let latest {
            update(text: latest.text, isComplete: latest.isComplete)
        }
    }

    /// Returns whether two strings have the same UTF-8 bytes.
    static func hasSameBytes(_ first: String, _ second: String) -> Bool {
        first.utf8.count == second.utf8.count && utf8(of: first, startsWith: second[...])
    }

    /// Returns whether the UTF-8 bytes of a text start with the bytes of a prefix.
    ///
    /// Native strings compare their contiguous bytes at once, so the check takes a fraction of the
    /// time of a parse even for a long document.
    nonisolated static func utf8(of text: String, startsWith prefix: Substring) -> Bool {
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

    /// Reads the text that an open document got since the last change and shows what changed.
    ///
    /// After the parser fails, the document shows its text as plain paragraphs until other text
    /// replaces it.
    ///
    /// - Parameter added: The end of ``text``, which the parser has not read.
    private func follow(_ added: Substring) {
        show(try? core?.read(added, endOf: text, isComplete: isComplete))
    }

    /// Shows what changed in the core's content, or the whole text as plain text if the core
    /// failed.
    private func show(_ change: DocumentContentChange?) {
        guard let change else {
            show(Self.readPlainText(text))
            return
        }
        show(change, startsOver: false)
    }

    /// Shows a document that a new parser read.
    ///
    /// A text that only checks tasks or goes on from the one before keeps the blocks that it did not
    /// change, and any other text takes the place of all blocks that the layout has.
    private func show(_ read: ParsedText) {
        core = read.core
        switch read.difference {
        case .whole: generation += 1
        case .tasks: layout.waitForEdit()
        case .growth: break
        }
        guard let change = read.change else {
            waitingStart = nil
            layout.startOver()
            return
        }
        show(change, startsOver: read.difference == .whole)
    }

    /// Shows what changed in the parts of the document, and limits the time that text at its end
    /// stays hidden.
    private func show(_ change: DocumentContentChange, startsOver: Bool) {
        waitingStart = change.waitingStart
        layout.apply(change, startsOver: startsOver, isComplete: isComplete)
        limitWait()
    }

    /// Starts the pause that limits a new wait.
    private func limitWait() {
        guard let waitingStart else {
            return
        }
        let wait = PendingFormula(generation: generation, start: waitingStart)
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
    ///
    /// While an edit is parsed off the main actor, the text cannot show. The wait then starts again
    /// after the parse.
    private func end(_ wait: PendingFormula) {
        if limitedWait == wait {
            limitedWait = nil
        }
        guard textAfterParse == nil, wait.generation == generation, wait.start == waitingStart
        else {
            return
        }
        show(try? core?.showWaitingText())
    }
}
