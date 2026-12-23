@_spi(TextEngine) import RorkMarkdown
import UIKit

/// One message of the benchmark's conversation, finished or streaming.
@MainActor
final class Message {
    private var document: TestDocument
    private var stream: StreamedDocument?
    private var source: [UInt16] = []
    private var markdownDocument: MarkdownDocument?
    private let highlighter: BenchmarkHighlighter?

    /// The renderers that draw the message's code blocks, which the message's layout takes when
    /// the message first creates it.
    var renderers: [CodeBlockRenderer] = []

    /// The renderer that draws the message's images, which the message's layout takes with the
    /// renderers of its code blocks.
    var imageRenderer: ImageRenderer?

    /// The UTF-16 offset after the line break of the opening code fence, or `nil` when the
    /// message has no code block.
    private var codeStart: Int?

    /// The number of code lines that had ended when the message started streaming.
    private var initialCodeLines = 0

    /// The number of code lines that have ended so far.
    private var endedCodeLines = 0

    /// The number of ended code lines after each streamed update that ended one, and when.
    private var codeLineEnds: [(lines: Int, time: ContinuousClock.Instant)] = []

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
    ///   - highlighter: The highlighter that colors the message's code, or `nil` for none.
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
        let fence = Array("```".utf16)
        if highlighter != nil,
            let start = document.source.indices.first(where: {
                document.source[$0...].starts(with: fence)
            }),
            let lineBreak = document.source[start...].firstIndex(of: 10)
        {
            codeStart = lineBreak + 1
            endedCodeLines = countCodeLineEnds(in: 0..<source.count)
            initialCodeLines = endedCodeLines
        }
    }

    private func countCodeLineEnds(in range: Range<Int>) -> Int {
        guard let codeStart else {
            return 0
        }
        let start = max(range.lowerBound, codeStart)
        guard start < range.upperBound else {
            return 0
        }
        return source[start..<range.upperBound].count { $0 == 10 }
    }

    /// Returns how long each code line that ended while the message streamed waited for a
    /// highlighter call to return with it, in milliseconds.
    ///
    /// - Parameter returns: The highlighter's returns, oldest first.
    /// - Returns: One time for each line, in the order the lines ended.
    func colorLags(_ returns: [BenchmarkHighlighter.Return]) -> [Double] {
        var lags: [Double] = []
        var previous = initialCodeLines
        var next = 0
        for end in codeLineEnds {
            while next < returns.count, returns[next].lines < end.lines {
                next += 1
            }
            guard next < returns.count else {
                break
            }
            let wait = returns[next].time - end.time
            let milliseconds =
                Double(wait.components.seconds) * 1_000
                + Double(wait.components.attoseconds) / 1_000_000_000_000_000
            lags += Array(repeating: milliseconds, count: end.lines - previous)
            previous = end.lines
        }
        return lags
    }

    /// Whether the message has streamed all of its text.
    var isComplete: Bool {
        stream?.isComplete ?? true
    }

    /// The message's document, or `nil` until ``document(width:theme:)`` creates it.
    var existingDocument: MarkdownDocument? {
        markdownDocument
    }

    /// Returns the message's document at a width, creating it with the text shown so far.
    ///
    /// The document takes the message's parsed blocks straight into its layout, so the benchmark
    /// measures layout and drawing without the parser.
    func document(width: CGFloat, theme: MarkdownTheme) -> MarkdownDocument {
        if let markdownDocument {
            markdownDocument.width = width
            return markdownDocument
        }
        let document = MarkdownDocument(theme: theme, width: width)
        let reply = document.reply.layout
        reply.codeHighlighter = highlighter.map(CodeHighlighter.init)
        reply.codeBlockRenderers = renderers
        reply.setImageRenderer(imageRenderer)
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
                blocks: self.document.blocks,
                source: self.document.source,
                plainTextFrom: nil,
                isComplete: true
            )
        }
        markdownDocument = document
        return document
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
        let ended = countCodeLineEnds(in: start..<end)
        if ended > 0 {
            endedCodeLines += ended
            codeLineEnds.append((lines: endedCodeLines, time: ContinuousClock.now))
        }
        markdownDocument?.reply.layout.apply(
            changes,
            blocks: stream?.blocks ?? [],
            source: source,
            plainTextFrom: nil,
            isComplete: isComplete
        )
    }

    /// Shows another text in place of the finished text that the message shows.
    ///
    /// - Parameters:
    ///   - document: The new text.
    ///   - changes: The blocks of the new text that differ from the text that the message shows.
    func replace(with document: TestDocument, changes: PatchChanges) {
        self.document = document
        markdownDocument?.reply.layout.apply(
            changes,
            blocks: document.blocks,
            source: document.source,
            plainTextFrom: nil,
            isComplete: true
        )
    }

    /// Waits until the message's layout and its highlighter calls have finished.
    func laidOut() async {
        await markdownDocument?.reply.layout.laidOut()
    }
}
