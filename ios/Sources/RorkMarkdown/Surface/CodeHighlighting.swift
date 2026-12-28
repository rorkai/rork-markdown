import Foundation

/// The calls of the code highlighter for the code blocks of a document.
///
/// The document keeps the colors of its blocks. This keeps what the highlighter received for each
/// block, so that a block has at most one call at a time and pauses after it.
@MainActor
final class CodeHighlighting {
    /// A code block as the document has it now.
    struct Block {
        let plan: TextElements
        let colors: CodeColors

        /// Whether what shows the block takes the colors of the code highlighter.
        let showsColors: Bool

        /// Whether a later block or the end of the document closed the block.
        let isFinished: Bool
    }

    /// The calls for one block.
    private struct Calls {
        /// The number of lines that the latest highlighter call received, or `nil` before the
        /// first call.
        var highlightedLines: Int?

        /// The code that the latest highlighter call received, once the document has its colors and
        /// until the finished block shares them.
        var coloredCode: RecentCodeColors.Code?

        /// Whether a highlighter call for the block has not returned yet.
        var isHighlighting = false

        /// Whether lines of the block ended during that call, so that it needs another one.
        var needsHighlight = false

        /// Counts the times that the block dropped its colors, so that a highlighter call that
        /// started before the latest drop colors nothing.
        var colorGeneration: UInt64 = 0
    }

    /// The lines of a code block that a highlighter call colors.
    private struct HighlightRequest: Sendable {
        /// Every element of the block.
        let elements: [TextElement]

        /// The number of lines from the top of the block to color.
        let lineCount: Int
        let language: String?

        /// The colors that the block shows when the call starts.
        let previous: CodeColors
    }

    private struct HighlightResult: Sendable {
        /// The code that the highlighter colored, or `nil` if its colors are not shared.
        let code: RecentCodeColors.Code?
        let colors: CodeColors

        /// The first line whose colors changed, or `nil` if none did.
        let firstChange: Int?

        /// The time that the call took, from joining the lines to comparing the colors.
        let duration: Duration
    }

    private var calls: [DocumentLayout.BlockVersion: Calls] = [:]

    /// The number of highlighter calls that have not returned yet.
    private var runningHighlights = 0

    private let schedule: DocumentLayout.JobScheduler

    /// Waits after each highlighter call before the block may call the highlighter again.
    private let pause: DocumentLayout.HighlightPause

    init(
        schedule: @escaping DocumentLayout.JobScheduler,
        pause: @escaping DocumentLayout.HighlightPause
    ) {
        self.schedule = schedule
        self.pause = pause
    }

    /// Whether no highlighter call runs or waits.
    var isIdle: Bool { runningHighlights == 0 }

    /// Returns the language of a code block and its lines from the one that holds a record to
    /// the last one that the latest highlighter call received, or `nil` before the first call.
    func highlightedCode(
        of block: DocumentLayout.BlockVersion,
        in plan: TextElements,
        from record: Int
    ) -> CodeExcerpt? {
        guard let lines = calls[block]?.highlightedLines else {
            return nil
        }
        return CodeExcerpt(of: plan, lines: min(plan.codeLine(holding: record), lines)..<lines)
    }

    /// Notes that a block dropped its colors, so that the next highlighter call receives every line
    /// again and a call that started before colors nothing.
    func didDropColors(of block: DocumentLayout.BlockVersion) {
        calls[block]?.colorGeneration += 1
        calls[block]?.highlightedLines = nil
        calls[block]?.coloredCode = nil
    }

    /// Forgets the calls for a block that the document no longer has.
    func forget(_ block: DocumentLayout.BlockVersion) {
        calls[block] = nil
    }

    /// Forgets the calls for every block, after the document dropped its blocks.
    func forgetAll() {
        calls = [:]
    }

    /// Calls the code highlighter for a code block if lines of the block ended since the last
    /// call, or marks the block for another call once the running one returns.
    ///
    /// A block whose colors another view shared takes those and needs no call.
    func highlightIfNeeded(_ block: DocumentLayout.BlockVersion, in document: DocumentLayout) {
        guard let codeHighlighter = document.codeHighlighter,
            let code = document.codeBlock(block), code.showsColors,
            document.highlightsLongCode
                || code.plan.codeSize.length <= RecentCodeColors.maximumCodeLength
        else {
            return
        }
        let counts = code.plan.codeLineCounts
        let lines = document.isComplete ? counts.all : counts.ended
        var latest = calls[block] ?? Calls()
        guard lines != latest.highlightedLines ?? 0,
            !takeRecentColors(
                for: block,
                code,
                lineCount: lines,
                from: codeHighlighter,
                in: document
            )
        else {
            return
        }
        guard !latest.isHighlighting else {
            calls[block]?.needsHighlight = true
            return
        }
        latest.highlightedLines = lines
        latest.coloredCode = nil
        latest.isHighlighting = true
        calls[block] = latest
        runningHighlights += 1
        let request = HighlightRequest(
            elements: lines > 0 ? code.plan.elements(from: 0) : [],
            lineCount: lines,
            language: code.plan.codeLanguage,
            previous: code.colors
        )
        let generation = latest.colorGeneration
        schedule { [weak self, weak document] in
            guard let self, let document else {
                return
            }
            guard calls[block]?.colorGeneration == generation else {
                skipHighlight(block, in: document)
                return
            }
            Task { [weak self, weak document] in
                let result = await Self.highlight(request, with: codeHighlighter)
                guard let self, let document else {
                    return
                }
                finishHighlight(result, of: block, generation: generation, in: document)
            }
        }
    }

    /// Gives a finished block without colors those that another view shared for the same code.
    ///
    /// - Returns: Whether the block has the colors now.
    private func takeRecentColors(
        for block: DocumentLayout.BlockVersion,
        _ code: Block,
        lineCount: Int,
        from highlighter: CodeHighlighter,
        in document: DocumentLayout
    ) -> Bool {
        let plan = code.plan
        guard let recentCodeColors = document.recentCodeColors, code.isFinished,
            lineCount == plan.codeLineCounts.all, calls[block]?.highlightedLines == nil
        else {
            return false
        }
        let colors = recentCodeColors.colors(from: highlighter, size: plan.codeSize) {
            MarkdownCode(
                text: plan.codeLines(0..<lineCount).joined(separator: "\n"),
                language: plan.codeLanguage
            )
        }
        guard let colors else {
            return false
        }
        calls[block, default: Calls()].highlightedLines = lineCount
        calls[block]?.needsHighlight = false
        document.setCodeColors(colors, of: block, changedFrom: 0)
        return true
    }

    /// Shares the colors of a block with other views if its code is final and the highlighter
    /// received all of it.
    func shareColorsIfFinished(_ block: DocumentLayout.BlockVersion, in document: DocumentLayout) {
        guard let code = calls[block]?.coloredCode, let shown = document.codeBlock(block),
            shown.isFinished, calls[block]?.highlightedLines == shown.plan.codeLineCounts.all,
            let codeHighlighter = document.codeHighlighter
        else {
            return
        }
        calls[block]?.coloredCode = nil
        document.recentCodeColors?.keep(
            shown.colors,
            of: code,
            size: shown.plan.codeSize,
            from: codeHighlighter
        )
    }

    /// Ends a call that did not start because its block changed, and calls the highlighter again
    /// for the block if it still needs a call.
    ///
    /// A view that sets another highlighter and then shows another document in the same update
    /// would otherwise send the earlier document's code to the new highlighter.
    private func skipHighlight(
        _ block: DocumentLayout.BlockVersion,
        in document: DocumentLayout
    ) {
        runningHighlights -= 1
        defer { document.resumeIdleWaiters() }
        guard calls[block] != nil else {
            return
        }
        calls[block]?.isHighlighting = false
        calls[block]?.needsHighlight = false
        highlightIfNeeded(block, in: document)
        document.startJob()
    }

    /// Shows the colors of a highlighter call, then waits as long as the call took before the
    /// block may call the highlighter again.
    private func finishHighlight(
        _ result: HighlightResult,
        of block: DocumentLayout.BlockVersion,
        generation: UInt64,
        in document: DocumentLayout
    ) {
        guard let latest = calls[block] else {
            runningHighlights -= 1
            document.resumeIdleWaiters()
            return
        }
        if generation == latest.colorGeneration {
            document.setCodeColors(result.colors, of: block, changedFrom: result.firstChange)
            calls[block]?.coloredCode = result.code
            shareColorsIfFinished(block, in: document)
            if result.firstChange != nil {
                document.startJob()
            }
        }
        let pause = pause
        Task { [weak self, weak document] in
            await pause(result.duration)
            guard let self, let document else {
                return
            }
            finishPause(of: block, in: document)
        }
    }

    /// Calls the highlighter again after the wait that follows a call, if more lines of the block
    /// ended in the meantime or the block dropped its colors.
    private func finishPause(of block: DocumentLayout.BlockVersion, in document: DocumentLayout) {
        runningHighlights -= 1
        defer { document.resumeIdleWaiters() }
        guard let latest = calls[block] else {
            return
        }
        calls[block]?.isHighlighting = false
        if latest.needsHighlight {
            calls[block]?.needsHighlight = false
            highlightIfNeeded(block, in: document)
            document.startJob()
        }
    }

    /// Returns the colors of the first lines of a code block.
    @concurrent
    private nonisolated static func highlight(
        _ request: HighlightRequest,
        with highlighter: CodeHighlighter
    ) async -> HighlightResult {
        let clock = ContinuousClock()
        let start = clock.now
        var lines: [String] = []
        for element in request.elements where lines.count < request.lineCount {
            lines.append(contentsOf: element.codeLines())
        }
        if lines.count > request.lineCount {
            lines.removeSubrange(request.lineCount...)
        }
        var code: RecentCodeColors.Code?
        var colors = CodeColors()
        if !lines.isEmpty {
            let text = lines.joined(separator: "\n")
            let received = MarkdownCode(text: text, language: request.language)
            colors = CodeColors(highlighter.highlights(for: received), lines: lines, text: text)
            code = RecentCodeColors.Code(received, colors: colors)
        }
        let firstChange = colors.firstDifference(from: request.previous)
        return HighlightResult(
            code: code,
            colors: colors,
            firstChange: firstChange,
            duration: clock.now - start
        )
    }
}
