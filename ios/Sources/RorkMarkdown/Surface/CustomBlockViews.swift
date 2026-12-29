import SwiftUI

/// The views that renderers of the app draw for the code blocks of a document.
///
/// The document decides which block has a view, and how tall it is. This makes the views and gives
/// them their code. The views of blocks that stream change at most once in each frame.
@MainActor
final class CustomBlockViews {
    private struct BlockView {
        let block: DocumentLayout.BlockVersion
        let renderer: CodeBlockRenderer
        let language: String?
        var content: Content

        /// Whether the block is a code block that a later block or the end of the document closed.
        var isClosed: Bool

        /// Counts the frames that changed the code of a view that shows its block while it streams.
        var revision: UInt64 = 0

        /// The view that a host shows, or `nil` while the code of a closed block is being joined.
        var hostedContent: CustomBlockContent? {
            switch content {
            case .awaitingCode:
                nil
            case .closed(let view), .streaming(_, let view, _):
                .swiftUI(view)
            case .uiKit:
                .uiKit(renderer, language: language)
            }
        }
    }

    private enum Content {
        /// A closed block whose code is being joined off the main actor.
        case awaitingCode

        /// The view of a closed block.
        case closed(AnyView)

        /// The view of a streaming block and the lines it shows.
        case streaming(MarkdownStreamingCode, AnyView, StreamingLines)

        /// A UIKit view that the surface makes and feeds with the block's code.
        case uiKit
    }

    /// The lines of a streaming block that wait to be built or shown.
    private struct StreamingLines {
        /// The first line whose text changed since the last build, or `nil` if none did.
        var firstStaleLine: Int? = 0

        /// Whether a build of lines runs off the main actor.
        var isBuilding = false

        /// Built lines that the next frame shows, from the index of the first of them.
        var pending: (first: Int, lines: [MarkdownCodeLine])?
    }

    /// The views by the serials that the document gave them.
    private var views: [UInt64: BlockView] = [:]

    /// The number of blocks whose code or lines are being built off the main actor for a
    /// renderer of the app.
    private var runningCustomBuilds = 0

    /// The serials of the views that show blocks while they stream and that changed since the last
    /// frame.
    private var changedLiveBlocks: Set<UInt64> = []

    /// Whether the next frame shows the changes of ``changedLiveBlocks``.
    private var isLiveFrameScheduled = false

    private let schedule: DocumentLayout.JobScheduler
    private let nextFrame: DocumentLayout.FrameScheduler

    init(
        schedule: @escaping DocumentLayout.JobScheduler,
        nextFrame: @escaping DocumentLayout.FrameScheduler
    ) {
        self.schedule = schedule
        self.nextFrame = nextFrame
    }

    /// Whether code or lines are being built for a view.
    var isBuilding: Bool { runningCustomBuilds > 0 }

    /// Whether the code of a view changed since the last frame, so that the next one tells the
    /// document, also when the block of the view is gone by then.
    var hasChanges: Bool { !changedLiveBlocks.isEmpty }

    /// Returns what draws a block, or `nil` while the code of a closed block is being joined.
    func content(of serial: UInt64) -> CustomBlockContent? {
        views[serial]?.hostedContent
    }

    /// Returns how many frames changed the code of a view.
    func revision(of serial: UInt64) -> UInt64 {
        views[serial]?.revision ?? 0
    }

    /// Makes the view of a renderer for a block, or starts to join the code that a closed block's
    /// view needs first.
    ///
    /// - Parameters:
    ///   - serial: The number that the document gave the view.
    ///   - renderer: The renderer that draws the block.
    ///   - language: The language of the block.
    ///   - isClosed: Whether the block has closed.
    ///   - block: The block.
    ///   - document: The document that has the block.
    func addView(
        _ serial: UInt64,
        from renderer: CodeBlockRenderer,
        language: String?,
        isClosed: Bool,
        for block: DocumentLayout.BlockVersion,
        in document: DocumentLayout
    ) {
        let content: Content
        switch renderer.kind {
        case .closed:
            content = .awaitingCode
        case .streaming:
            let code = MarkdownStreamingCode(language: language)
            content = .streaming(code, renderer.makeView(code: code), .init())
        case .uiKit:
            content = .uiKit
        }
        views[serial] = BlockView(
            block: block,
            renderer: renderer,
            language: language,
            content: content,
            isClosed: isClosed
        )
        switch renderer.kind {
        case .closed:
            joinCode(of: serial, in: document)
        case .streaming:
            buildLines(of: serial, in: document)
        case .uiKit:
            break
        }
    }

    /// Drops a view whose block goes on without it.
    func removeView(_ serial: UInt64) {
        changedLiveBlocks.remove(serial)
        views[serial] = nil
    }

    /// Drops a view together with its block.
    ///
    /// The next frame still tells the views of the document about the change.
    func removeViewOfRemovedBlock(_ serial: UInt64) {
        views[serial] = nil
    }

    /// Drops every view, after the document dropped its blocks.
    func removeAllViews() {
        changedLiveBlocks = []
        views = [:]
    }

    /// Notes that the code of a block with a view that shows it while it streams changed from a
    /// line on.
    func codeDidChange(of serial: UInt64, fromLine line: Int, in document: DocumentLayout) {
        if case .uiKit = views[serial]?.content {
            changedLiveBlocks.insert(serial)
            scheduleLiveFrame(in: document)
        } else {
            markLinesStale(of: serial, from: line, in: document)
        }
    }

    /// Notes that a block with a view that showed it while it streamed has closed.
    func blockDidClose(_ serial: UInt64, in document: DocumentLayout) {
        views[serial]?.isClosed = true
        changedLiveBlocks.insert(serial)
        scheduleLiveFrame(in: document)
    }

    /// Joins the code of a closed block off the main actor, then has the renderer make its view.
    private func joinCode(of serial: UInt64, in document: DocumentLayout) {
        guard let view = views[serial], let code = document.codeBlock(view.block),
            let lineCount = code.elements.codeLineCounts?.all
        else {
            return
        }
        let elements = code.elements.elements(from: 0)
        runningCustomBuilds += 1
        schedule { [weak self, weak document] in
            Task { [weak self, weak document] in
                let text = await Self.joinCode(of: elements, lineCount: lineCount)
                guard let self, let document else {
                    return
                }
                finishCode(text, of: serial, in: document)
            }
        }
    }

    private func finishCode(_ text: String, of serial: UInt64, in document: DocumentLayout) {
        runningCustomBuilds -= 1
        defer { document.resumeIdleWaiters() }
        guard let view = views[serial], case .awaitingCode = view.content else {
            return
        }
        let code = MarkdownCode(text: text, language: view.language)
        views[serial]?.content = .closed(view.renderer.makeView(code: code))
        document.customBlockViewIsReady(for: view.block)
    }

    /// Marks the lines of a streaming block from one of them as changed and builds them again.
    func markLinesStale(of serial: UInt64, from line: Int, in document: DocumentLayout) {
        guard case .streaming(let code, let view, var lines) = views[serial]?.content else {
            return
        }
        lines.firstStaleLine = min(lines.firstStaleLine ?? line, line)
        views[serial]?.content = .streaming(code, view, lines)
        buildLines(of: serial, in: document)
    }

    /// Builds the changed lines of a streaming block off the main actor, unless a build for the
    /// block runs already.
    private func buildLines(of serial: UInt64, in document: DocumentLayout) {
        guard let blockView = views[serial], let block = document.codeBlock(blockView.block),
            case .streaming(let code, let view, var lines) = blockView.content,
            let first = lines.firstStaleLine, !lines.isBuilding,
            let lineCount = block.elements.codeLineCounts?.all
        else {
            return
        }
        lines.firstStaleLine = nil
        lines.isBuilding = true
        views[serial]?.content = .streaming(code, view, lines)
        let firstElement = min(first / TextElements.linesPerElement, block.elements.count - 1)
        let elements = block.elements.elements(from: firstElement)
        let colors = block.colors.lines
        let style = CodeLineStyle(document.style.code)
        runningCustomBuilds += 1
        schedule { [weak self, weak document] in
            Task { [weak self, weak document] in
                let built = await Self.makeLines(
                    of: elements,
                    firstElement: firstElement,
                    from: first,
                    lineCount: lineCount,
                    colors: colors,
                    style: style
                )
                guard let self, let document else {
                    return
                }
                finishLines(built, from: first, of: serial, in: document)
            }
        }
    }

    private func finishLines(
        _ built: [MarkdownCodeLine],
        from first: Int,
        of serial: UInt64,
        in document: DocumentLayout
    ) {
        runningCustomBuilds -= 1
        defer { document.resumeIdleWaiters() }
        guard case .streaming(let code, let view, var lines) = views[serial]?.content else {
            return
        }
        lines.isBuilding = false
        if let pending = lines.pending, pending.first < first {
            let pendingEnd = pending.first + pending.lines.count
            if first <= pendingEnd {
                lines.pending = (
                    pending.first,
                    Array(pending.lines.prefix(first - pending.first)) + built
                )
            } else {
                lines.firstStaleLine = min(lines.firstStaleLine ?? pendingEnd, pendingEnd)
            }
        } else {
            lines.pending = (first, built)
        }
        views[serial]?.content = .streaming(code, view, lines)
        changedLiveBlocks.insert(serial)
        scheduleLiveFrame(in: document)
        buildLines(of: serial, in: document)
    }

    private func scheduleLiveFrame(in document: DocumentLayout) {
        guard !isLiveFrameScheduled else {
            return
        }
        isLiveFrameScheduled = true
        nextFrame { [weak self, weak document] in
            guard let self, let document else {
                return
            }
            showLiveChanges(in: document)
        }
    }

    /// Gives the views that show blocks while they stream the changes since the last frame, and
    /// asks for their measurement.
    ///
    /// This runs at most once in each frame, however many updates arrived since the last one.
    private func showLiveChanges(in document: DocumentLayout) {
        isLiveFrameScheduled = false
        guard !changedLiveBlocks.isEmpty else {
            return
        }
        let serials = changedLiveBlocks
        changedLiveBlocks = []
        var blocks: [DocumentLayout.BlockVersion] = []
        for serial in serials {
            guard let blockView = views[serial] else {
                continue
            }
            if case .streaming(let code, let view, var lines) = blockView.content {
                if let pending = lines.pending {
                    code.replaceLines(from: pending.first, with: pending.lines)
                    lines.pending = nil
                }
                let isClosed = views[serial]?.isClosed ?? false
                code.setComplete(
                    code.isComplete || isClosed && lines.firstStaleLine == nil && !lines.isBuilding
                )
                views[serial]?.content = .streaming(code, view, lines)
            }
            views[serial]?.revision += 1
            blocks.append(blockView.block)
        }
        document.customBlockViewsDidChange(for: blocks)
    }
}
