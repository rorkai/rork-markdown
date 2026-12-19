import Foundation
@_spi(TextEngine) import RorkMarkdown
import SwiftUI
import UIKit

/// Runs each scenario in a collection view of messages and prints what it measured.
///
/// Each result is one line that starts with `BENCHMARK` and holds JSON. After the last scenario
/// the app prints `BENCHMARK done` and exits.
final class BenchmarkViewController: UIViewController, UICollectionViewDataSource,
    UICollectionViewDataSourcePrefetching, UICollectionViewDelegateFlowLayout
{
    private let scenarios: [Scenario]
    private var current = -1
    private var messages: [Message] = []
    private let collectionView: UICollectionView
    private var meter = FrameMeter()
    /// Streams the next update of the last message.
    ///
    /// The timer runs only on the main run loop, so its handler runs on the main actor.
    private var updateTimer: Timer?
    private var followsEnd = false
    private var scrollDirection: CGFloat = 0

    /// When the current fling of `fling-transcript` or `fling-reversal` started and the content
    /// offset it started from, or `nil` before the next fling starts.
    private var fling: (start: CFTimeInterval, offset: CGFloat)?

    /// The direction of the end that `fling-reversal` works toward, 1 for the bottom.
    private var reversalGoal: CGFloat = 1

    /// When the run last asked for strips ahead of the scroll, and the content offset then.
    private var lastPreparation: (time: CFTimeInterval, offset: CGFloat)?
    private var startTime: CFTimeInterval = 0
    private var layoutMilliseconds: Double?
    private var theme = MarkdownTheme(environment: EnvironmentValues())

    /// The run's rows that showed a height other than their document's exact height.
    private var rowHeights = RowHeights()

    /// The link that checks the visible rows after each UI update commits, until the run ends.
    private var updateLink: UIUpdateLink?
    private var textMessages: [TextMessage] = []
    private var transcript: UIHostingController<SwiftUITranscript>?

    /// The finished reply that the run opens once it has measured for half a second, or `nil`
    /// when the run opens no reply or has opened it.
    private var replyToOpen: TextMessage?

    /// When the run opened its reply, or `nil` before it did.
    private var openTime: CFTimeInterval?

    /// The time between opening a reply and the end of the run.
    private static let secondsAfterOpening: CFTimeInterval = 3

    /// The highlighter of the run's streamed reply, or `nil` when the run colors no code.
    private var highlighter: BenchmarkHighlighter?

    /// The strip statistics before the run showed its views.
    private var stripsAtStart = StripCache.shared.statistics

    /// The strip statistics when the run's warm-up ended, or `nil` before it ends.
    private var stripsAfterWarmUp: StripCache.Statistics?

    /// The time in seconds from the start of a run until it measures.
    private static let warmUp: CFTimeInterval = 1

    /// Whether the run still has to select the text of its last message.
    private var selectsLastMessage = false

    /// The surface that holds the run's selection, or `nil` before the run selects.
    private weak var selectedSurface: MarkdownSurfaceView?

    private static let inset: CGFloat = 16

    init(scenarios: [Scenario]) {
        self.scenarios = scenarios
        collectionView = TranscriptView(frame: .zero, collectionViewLayout: Self.makeLayout())
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("BenchmarkViewController is created in code only.")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        collectionView.backgroundColor = .systemBackground
        collectionView.register(MessageCell.self, forCellWithReuseIdentifier: "message")
        collectionView.dataSource = self
        collectionView.prefetchDataSource = self
        collectionView.delegate = self
        collectionView.frame = view.bounds
        collectionView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(collectionView)
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if current < 0 {
            runNext()
        }
    }

    /// Returns a flow layout that sizes each row from its message's document.
    ///
    /// A row never measures its cell, so a layout pass costs the same whether a cell enters or
    /// not.
    private static func makeLayout() -> UICollectionViewLayout {
        let layout = UICollectionViewFlowLayout()
        layout.minimumLineSpacing = inset
        layout.sectionInset = UIEdgeInsets(top: inset, left: inset, bottom: inset, right: inset)
        return layout
    }

    private var replyWidth: CGFloat {
        collectionView.bounds.width - 2 * Self.inset
    }

    /// Returns the theme that a ``Markdown`` view has in a trait collection.
    private static func theme(for traits: UITraitCollection) -> MarkdownTheme {
        var environment = EnvironmentValues()
        if let size = DynamicTypeSize(traits.preferredContentSizeCategory) {
            environment.dynamicTypeSize = size
        }
        environment.legibilityWeight = LegibilityWeight(traits.legibilityWeight)
        return MarkdownTheme(environment: environment)
    }

    /// Returns the document of a message, and creates it with a change handler that resizes the
    /// message's row.
    private func document(of message: Message, at item: Int) -> MarkdownDocument {
        if let document = message.existingDocument {
            return document
        }
        let document = message.document(width: replyWidth, theme: theme)
        document.layoutChangeHandler = { [weak self, weak message] change in
            guard let self, let message else {
                return
            }
            rowHeightDidChange(of: message, at: item, change)
        }
        return document
    }

    /// Returns the height of a row that shows a document, rounded up to whole pixels.
    private func rowHeight(of document: MarkdownDocument) -> CGFloat {
        let scale = max(1, traitCollection.displayScale)
        return (document.height * scale).rounded(.up) / scale
    }

    /// Resizes a message's row if its document's height changed by a pixel or more.
    private func rowHeightDidChange(
        of message: Message,
        at item: Int,
        _ change: MarkdownLayoutChange
    ) {
        let scale = max(1, traitCollection.displayScale)
        guard item < messages.count, messages[item] === message,
            (change.oldHeight * scale).rounded(.up) != (change.newHeight * scale).rounded(.up)
        else {
            return
        }
        rowHeights.heightChanges += 1
        let context = UICollectionViewFlowLayoutInvalidationContext()
        context.invalidateFlowLayoutDelegateMetrics = true
        collectionView.collectionViewLayout.invalidateLayout(with: context)
    }

    func collectionView(
        _ collectionView: UICollectionView,
        layout collectionViewLayout: UICollectionViewLayout,
        sizeForItemAt indexPath: IndexPath
    ) -> CGSize {
        let document = document(of: messages[indexPath.item], at: indexPath.item)
        return CGSize(width: replyWidth, height: rowHeight(of: document))
    }

    func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int)
        -> Int
    {
        messages.count
    }

    func collectionView(
        _ collectionView: UICollectionView,
        cellForItemAt indexPath: IndexPath
    ) -> UICollectionViewCell {
        let cell = collectionView.dequeueReusableCell(
            withReuseIdentifier: "message",
            for: indexPath
        )
        if let cell = cell as? MessageCell {
            let document = document(of: messages[indexPath.item], at: indexPath.item)
            cell.surface.reply = document.reply.layout
        }
        return cell
    }

    func collectionView(
        _ collectionView: UICollectionView,
        prefetchItemsAt indexPaths: [IndexPath]
    ) {
        let screen = CGRect(x: 0, y: 0, width: replyWidth, height: collectionView.bounds.height)
        for indexPath in indexPaths {
            document(of: messages[indexPath.item], at: indexPath.item).layoutIfNeeded(for: screen)
        }
    }

    private func runNext() {
        current += 1
        guard current < scenarios.count else {
            print("BENCHMARK done")
            exit(0)
        }
        let scenario = scenarios[current]
        theme = Self.theme(for: traitCollection)
        layoutMilliseconds = nil
        if scenario.kind.showsSwiftUI {
            messages = []
            highlighter = nil
            collectionView.reloadData()
            startSwiftUI(scenario)
            return
        }
        let next = messages(for: scenario)
        let renderers = scenario.renderer.map { [$0.makeRenderer()] } ?? []
        for message in next {
            message.renderers = renderers
        }
        guard scenario.kind == .scrollTranscriptCold else {
            let layoutStart = CACurrentMediaTime()
            for (item, message) in next.enumerated() {
                _ = document(of: message, at: item)
            }
            Task {
                for message in next {
                    await message.laidOut()
                }
                layoutMilliseconds = (CACurrentMediaTime() - layoutStart) * 1000
                start(scenario, with: next)
            }
            return
        }
        start(scenario, with: next)
    }

    private func start(_ scenario: Scenario, with next: [Message]) {
        stripsAtStart = StripCache.shared.statistics
        messages = next
        rowHeights = RowHeights()
        observeUpdates()
        collectionView.reloadData()
        collectionView.layoutIfNeeded()
        followsEnd = scenario.kind.rawValue.hasPrefix("stream")
        scrollDirection = followsEnd ? 0 : 1
        fling = nil
        reversalGoal = 1
        lastPreparation = nil
        selectsLastMessage = scenario.selectsLastMessage
        selectedSurface = nil
        collectionView.contentOffset.y = -collectionView.adjustedContentInset.top
        startMeasuring(streams: followsEnd)
    }

    /// Shows a conversation in a SwiftUI scroll view, then streams its reply or opens one.
    ///
    /// A run that opens a reply starts with a short question, so the scroll view shows its end
    /// when the reply opens and keeps showing the end of the reply, as a chat does.
    private func startSwiftUI(_ scenario: Scenario) {
        stripsAtStart = StripCache.shared.statistics
        let streamed = Int(scenario.seconds / Scenario.updateInterval) * Scenario.unitsPerUpdate
        openTime = nil
        switch scenario.kind {
        case .openLongSwiftUI:
            textMessages = [
                TextMessage(id: 0, document: BenchmarkDocuments.transcript(messages: 1)[0])
            ]
            replyToOpen = TextMessage(id: 1, document: BenchmarkDocuments.longReply())
        case .openTablesSwiftUI:
            textMessages = [
                TextMessage(id: 0, document: BenchmarkDocuments.transcript(messages: 1)[0])
            ]
            replyToOpen = TextMessage(id: 1, text: BenchmarkDocuments.releaseNotes())
        default:
            let reply = BenchmarkDocuments.longReply()
            textMessages =
                BenchmarkDocuments.transcript(messages: 20).enumerated().map {
                    TextMessage(id: $0.offset, document: $0.element)
                } + [
                    TextMessage(
                        id: 20,
                        document: reply,
                        streamingFrom: max(0, reply.source.count - streamed)
                    )
                ]
        }
        let transcript = UIHostingController(rootView: SwiftUITranscript(messages: textMessages))
        addChild(transcript)
        transcript.view.frame = view.bounds
        transcript.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(transcript.view)
        transcript.didMove(toParent: self)
        self.transcript = transcript
        collectionView.isHidden = true
        followsEnd = true
        startMeasuring(streams: !scenario.kind.opensReply)
    }

    private func startMeasuring(streams: Bool) {
        meter = FrameMeter()
        meter.onFrame = { [weak self] link in
            self?.frame(link)
        }
        startTime = CACurrentMediaTime()
        stripsAfterWarmUp = nil
        meter.start(warmUp: Self.warmUp)
        guard streams else {
            return
        }
        updateTimer = Timer(timeInterval: Scenario.updateInterval, repeats: true) {
            [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else {
                    return
                }
                self.meter.measureUpdate {
                    if let message = self.textMessages.last {
                        message.streamNextUpdate()
                    } else {
                        self.messages.last?.streamNextUpdate()
                    }
                }
            }
        }
        if let updateTimer {
            RunLoop.main.add(updateTimer, forMode: .common)
        }
    }

    private func messages(for scenario: Scenario) -> [Message] {
        let streamed = Int(scenario.seconds / Scenario.updateInterval) * Scenario.unitsPerUpdate
        highlighter = scenario.highlightsCode ? BenchmarkHighlighter() : nil
        func earlier() -> [Message] {
            BenchmarkDocuments.transcript(messages: 20).map(Message.init)
        }
        switch scenario.kind {
        case .streamLong:
            let reply = BenchmarkDocuments.longReply()
            return earlier()
                + [Message(reply, streamingFrom: max(0, reply.source.count - streamed))]
        case .streamLongSwiftUI, .openLongSwiftUI, .openTablesSwiftUI:
            return []
        case .streamCode:
            return earlier() + [
                Message(
                    BenchmarkDocuments.codeReply(lines: scenario.codeLines),
                    streamingFrom: 0,
                    highlighter: highlighter
                )
            ]
        case .streamLongCode:
            let reply = BenchmarkDocuments.longCodeReply()
            return earlier() + [
                Message(
                    reply,
                    streamingFrom: max(0, reply.source.count - streamed),
                    highlighter: highlighter
                )
            ]
        case .streamLongHTML:
            let reply = BenchmarkDocuments.longHTMLReply()
            return earlier()
                + [Message(reply, streamingFrom: max(0, reply.source.count - streamed))]
        case .streamScripts:
            return earlier() + [Message(BenchmarkDocuments.scriptsReply(), streamingFrom: 0)]
        case .streamTable:
            return earlier() + [Message(BenchmarkDocuments.tableReply(), streamingFrom: 0)]
        case .scrollTranscript, .scrollTranscriptCold, .flingTranscript:
            return BenchmarkDocuments.transcript().map(Message.init)
        case .flingReversal:
            return BenchmarkDocuments.reversalTranscript().map(Message.init)
        case .scrollLong:
            return [Message(BenchmarkDocuments.longReply())]
        }
    }

    private func frame(_ link: CADisplayLink) {
        let scenario = scenarios[current]
        let elapsed = link.timestamp - startTime
        if stripsAfterWarmUp == nil, elapsed >= Self.warmUp {
            stripsAfterWarmUp = StripCache.shared.statistics
        }
        if scenario.kind.opensReply {
            if let reply = replyToOpen, elapsed > 1.5 {
                replyToOpen = nil
                openTime = link.timestamp
                textMessages.append(reply)
                transcript?.rootView = SwiftUITranscript(messages: textMessages)
            } else if let openTime, link.timestamp - openTime > Self.secondsAfterOpening {
                finish()
            }
            return
        }
        if let message = textMessages.last {
            if message.isComplete || elapsed > scenario.seconds + 1 {
                finish()
            }
            return
        }
        if selectsLastMessage {
            selectLastMessage()
        }
        let top = -collectionView.adjustedContentInset.top
        let bottom = max(
            top,
            collectionView.contentSize.height + collectionView.adjustedContentInset.bottom
                - collectionView.bounds.height
        )
        if followsEnd {
            if abs(collectionView.contentOffset.y - bottom) > 0.5 {
                collectionView.contentOffset.y = bottom
            }
            if messages.last?.isComplete ?? true || elapsed > scenario.seconds + 1 {
                finish()
            }
            return
        }
        if scenario.kind == .flingTranscript || scenario.kind == .flingReversal {
            if scenario.kind == .flingTranscript {
                moveAlongFling(to: link.targetTimestamp, top: top, bottom: bottom)
            } else {
                moveAlongReversingFling(to: link.targetTimestamp, top: top, bottom: bottom)
            }
            prepareStripsAhead(at: link.targetTimestamp)
            if elapsed > scenario.seconds + 1 {
                finish()
            }
            return
        }
        let step = Scenario.scrollSpeed * CGFloat(link.targetTimestamp - link.timestamp)
        var offset = collectionView.contentOffset.y + scrollDirection * step
        if scrollDirection > 0, offset >= bottom, elapsed > 1 {
            offset = bottom
            scrollDirection = -1
        }
        collectionView.contentOffset.y = min(max(top, offset), bottom)
        prepareStripsAhead(at: link.targetTimestamp)
        if (scrollDirection < 0 && offset <= top) || elapsed > scenario.seconds + 1 {
            finish()
        }
    }

    /// Sets the content offset that the current fling reaches at a time, and ends the fling once
    /// it slows below ``Scenario/flingEndSpeed`` or reaches an end of the content.
    ///
    /// A scroll view that decelerates at a rate keeps that share of its speed after each
    /// millisecond, so a fling that starts at a speed covers the integral of that decay. A fling
    /// that reaches an end turns the next one around.
    private func moveAlongFling(to time: CFTimeInterval, top: CGFloat, bottom: CGFloat) {
        let current = fling ?? (start: time, offset: collectionView.contentOffset.y)
        fling = current
        let rate = Double(UIScrollView.DecelerationRate.normal.rawValue)
        let decay = pow(rate, (time - current.start) * 1_000)
        let speed = Double(Scenario.flingSpeed) * decay
        let distance = Double(Scenario.flingSpeed) / 1_000 * (decay - 1) / log(rate)
        let offset = min(max(top, current.offset + scrollDirection * CGFloat(distance)), bottom)
        collectionView.contentOffset.y = offset
        if scrollDirection > 0, offset >= bottom {
            scrollDirection = -1
            fling = nil
        } else if scrollDirection < 0, offset <= top {
            scrollDirection = 1
            fling = nil
        } else if speed < Double(Scenario.flingEndSpeed) {
            fling = nil
        }
    }

    /// Sets the content offset that the current fling of `fling-reversal` reaches at a time, and
    /// turns the fling around once it slows below ``Scenario/reversalTurnSpeed``.
    ///
    /// The offset follows the same decay as ``moveAlongFling(to:top:bottom:)``. A fling that
    /// reaches an end makes the other end the one that ``reversalGoal`` points to.
    private func moveAlongReversingFling(to time: CFTimeInterval, top: CGFloat, bottom: CGFloat) {
        let current = fling ?? (start: time, offset: collectionView.contentOffset.y)
        fling = current
        let initial = Double(
            scrollDirection == reversalGoal ? Scenario.flingSpeed : Scenario.reversalSpeed
        )
        let rate = Double(UIScrollView.DecelerationRate.normal.rawValue)
        let decay = pow(rate, (time - current.start) * 1_000)
        let speed = initial * decay
        let distance = initial / 1_000 * (decay - 1) / log(rate)
        let offset = min(max(top, current.offset + scrollDirection * CGFloat(distance)), bottom)
        collectionView.contentOffset.y = offset
        if scrollDirection > 0, offset >= bottom {
            reversalGoal = -1
            scrollDirection = -1
            fling = nil
        } else if scrollDirection < 0, offset <= top {
            reversalGoal = 1
            scrollDirection = 1
            fling = nil
        } else if speed < Double(Scenario.reversalTurnSpeed) {
            scrollDirection = -scrollDirection
            fling = nil
        }
    }

    /// Asks for the strips of the messages that the scroll reaches next, so that they are
    /// usually drawn before their cells show.
    ///
    /// The area starts a strip inside the edge of the screen that the scroll moves toward and
    /// reaches a screen and a half past it, plus the distance that the scroll covers in 0.15
    /// seconds. It takes the frames of the cells in that area from the collection view's layout
    /// and asks only for messages that already have a layout.
    private func prepareStripsAhead(at time: CFTimeInterval) {
        guard MarkdownSurfaceView.drawsTextWithMetalByDefault else {
            return
        }
        let offset = collectionView.contentOffset.y
        var velocity: CGFloat = 0
        if let last = lastPreparation, time > last.time {
            velocity = (offset - last.offset) / CGFloat(time - last.time)
        }
        lastPreparation = (time, offset)
        let bounds = collectionView.bounds
        let strip = StripCache.stripHeight
        let lead = bounds.height * 1.5 + abs(velocity) * 0.15
        let area = CGRect(
            x: 0,
            y: velocity >= 0 ? bounds.maxY - strip : bounds.minY - lead,
            width: bounds.width,
            height: lead + strip
        )
        let elements = collectionView.collectionViewLayout.layoutAttributesForElements(in: area)
        for attributes in elements ?? [] where attributes.representedElementCategory == .cell {
            let item = attributes.indexPath.item
            let frame = attributes.frame
            let heights = area.intersection(frame).offsetBy(dx: 0, dy: -frame.minY)
            guard item < messages.count, !heights.isNull,
                let document = messages[item].existingDocument
            else {
                continue
            }
            MarkdownSurfaceView.prepareStrips(
                of: document.reply.layout,
                in: heights.minY...heights.maxY,
                width: frame.width,
                traits: traitCollection
            )
        }
    }

    /// Counts the stale rows of each UI update once it commits, until the run finishes.
    ///
    /// UIKit lays out the collection view in the UI update, so the commit holds the row heights
    /// that the frame shows. The frame meter's display link keeps a UI update in every frame.
    private func observeUpdates() {
        let link = UIUpdateLink(view: collectionView)
        link.addAction(to: .afterCATransactionCommit) { [weak self] _, _ in
            guard let self else {
                return
            }
            rowHeights.countFrame(showing: staleRows())
        }
        link.isEnabled = true
        updateLink = link
    }

    /// Returns whether a row's height differs from its document's exact height by half a pixel or
    /// more, or `nil` while the document's height is an estimate.
    private func isStale(_ shownHeight: CGFloat?, document: MarkdownDocument) -> Bool? {
        guard !document.isHeightEstimated else {
            return nil
        }
        guard let shownHeight else {
            return true
        }
        let scale = max(1, traitCollection.displayScale)
        return abs(shownHeight - rowHeight(of: document)) >= 0.5 / scale
    }

    /// Returns the items of the visible rows whose height differs from their document's exact
    /// height.
    private func staleRows() -> Set<Int> {
        var stale: Set<Int> = []
        for indexPath in collectionView.indexPathsForVisibleItems
        where indexPath.item < messages.count {
            guard let document = messages[indexPath.item].existingDocument,
                isStale(
                    collectionView.cellForItem(at: indexPath)?.bounds.height,
                    document: document
                ) == true
            else {
                continue
            }
            stale.insert(indexPath.item)
        }
        return stale
    }

    /// Counts the rows whose height differs from their document's exact height when the run
    /// ends, and the rows whose document still has an estimated height.
    ///
    /// The collection view first finishes any layout pass that a change handler asked for, so a
    /// row counts only if no change handler resized it.
    private func countRowsAtEnd() {
        collectionView.layoutIfNeeded()
        for (item, message) in messages.enumerated() {
            guard let document = message.existingDocument else {
                continue
            }
            let attributes = collectionView.layoutAttributesForItem(
                at: IndexPath(item: item, section: 0)
            )
            switch isStale(attributes?.size.height, document: document) {
            case nil:
                rowHeights.estimatedRowsAtEnd += 1
            case true?:
                rowHeights.staleRowsAtEnd += 1
            case false?:
                break
            }
        }
    }

    /// Selects all the text of the last message if its cell shows.
    private func selectLastMessage() {
        let last = IndexPath(item: messages.count - 1, section: 0)
        guard let cell = collectionView.cellForItem(at: last) as? MessageCell else {
            return
        }
        let surface = cell.surface
        surface.allowsTextSelection = true
        guard surface.becomeFirstResponder() else {
            return
        }
        surface.selectedTextRange = surface.textRange(
            from: surface.beginningOfDocument,
            to: surface.endOfDocument
        )
        selectedSurface = surface
        selectsLastMessage = false
    }

    /// Returns the number of UTF-16 code units in the run's selection, or zero when the run
    /// holds none.
    private func heldSelectionLength() -> Int {
        guard let surface = selectedSurface, let range = surface.selectedTextRange else {
            return 0
        }
        return surface.offset(from: range.start, to: range.end)
    }

    private func finish() {
        updateTimer?.invalidate()
        updateTimer = nil
        meter.onFrame = nil
        let result = meter.stop(
            maximumFramesPerSecond: view.window?.windowScene?.screen.maximumFramesPerSecond ?? 0
        )
        let strips = Strips(
            start: stripsAtStart,
            warmUpEnd: stripsAfterWarmUp ?? StripCache.shared.statistics
        )
        let footprint = Footprint()
        updateLink?.isEnabled = false
        updateLink = nil
        if let transcript {
            transcript.willMove(toParent: nil)
            transcript.view.removeFromSuperview()
            transcript.removeFromParent()
            self.transcript = nil
            textMessages = []
            collectionView.isHidden = false
        }
        let scenario = scenarios[current]
        let selectedLength = scenario.selectsLastMessage ? heldSelectionLength() : nil
        let streamed = messages.last
        let highlighter = highlighter
        Task { [weak self] in
            await streamed?.laidOut()
            guard let self else {
                return
            }
            var lags: [Double] = []
            if let highlighter, let streamed {
                lags = streamed.colorLags(highlighter.returns).sorted()
            }
            var rows: RowHeights?
            if !messages.isEmpty {
                countRowsAtEnd()
                rows = rowHeights
            }
            let report = Report(
                scenario: scenario.kind.rawValue,
                device: Self.deviceName,
                system: UIDevice.current.systemVersion,
                codeLines: scenario.kind == .streamCode ? scenario.codeLines : nil,
                renderer: scenario.renderer?.rawValue,
                selectedLength: selectedLength,
                layoutMilliseconds: layoutMilliseconds,
                result: result,
                strips: MarkdownSurfaceView.drawsTextWithMetalByDefault ? strips : nil,
                footprint: footprint,
                rows: rows,
                highlighter: highlighter?.calls,
                colorLag: lags.isEmpty
                    ? nil
                    : ColorLag(
                        medianMilliseconds: lags[lags.count / 2],
                        longestMilliseconds: lags[lags.count - 1]
                    )
            )
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.sortedKeys]
            if let data = try? encoder.encode(report) {
                print("BENCHMARK " + String(decoding: data, as: UTF8.self))
            }
            runNext()
        }
    }

    private struct Report: Encodable {
        var scenario: String
        var device: String
        var system: String

        /// The number of lines in the code block of `stream-code`, or `nil` for another
        /// scenario.
        var codeLines: Int?

        /// The kind of renderer that drew the run's code blocks, or `nil` for the built-in block.
        var renderer: String?

        /// The length of the last message's selection when the run ended.
        ///
        /// The length counts UTF-16 code units. It is `nil` when the run selects nothing, and zero
        /// when the run never made its selection or lost it.
        var selectedLength: Int?

        /// The time from creating the run's messages until all of them are laid out, or `nil`
        /// when the run measures while its messages lay out.
        var layoutMilliseconds: Double?

        var result: FrameMeter.Result

        /// The strips that the run rendered and showed, or `nil` when the run draws text in
        /// tiles.
        var strips: Strips?

        /// The process's memory when the run ended.
        var footprint: Footprint?

        /// The rows that showed a height other than their document's, or `nil` when the run
        /// shows its messages in SwiftUI.
        var rows: RowHeights?

        /// The calls of the run's highlighter, or `nil` when the run colors no code.
        var highlighter: BenchmarkHighlighter.Calls?

        /// How long the code lines that ended during the run waited for a highlighter call to
        /// return with them, or `nil` when the run colors no code.
        var colorLag: ColorLag?
    }

    /// The rows of a run that showed a height other than their document's exact height.
    ///
    /// A row counts only while its document's height is not an estimate.
    private struct RowHeights: Encodable {
        /// The frames that showed a stale row, counted once for each stale row in a frame.
        var staleRowFrames = 0

        /// The most frames in a row that one row stayed stale.
        var longestStaleFrames = 0

        /// The rows whose height differed from their document's exact height when the run ended.
        var staleRowsAtEnd = 0

        /// The rows whose document still had an estimated height when the run ended.
        var estimatedRowsAtEnd = 0

        /// The changes of a document's height that resized its row.
        var heightChanges = 0

        /// The number of frames in a row that each stale row has stayed stale, by item.
        private var staleFrames: [Int: Int] = [:]

        private enum CodingKeys: String, CodingKey {
            case staleRowFrames, longestStaleFrames, staleRowsAtEnd, estimatedRowsAtEnd
            case heightChanges
        }

        /// Counts a UI update that committed some stale rows.
        ///
        /// - Parameter staleRows: The items of the visible rows that the update committed stale.
        mutating func countFrame(showing staleRows: Set<Int>) {
            staleRowFrames += staleRows.count
            var frames: [Int: Int] = [:]
            for row in staleRows {
                let count = (staleFrames[row] ?? 0) + 1
                frames[row] = count
                longestStaleFrames = max(longestStaleFrames, count)
            }
            staleFrames = frames
        }
    }

    /// The strips that a run rendered, the strips it rendered before a surface asked for them,
    /// and the times a surface showed a visible area without its strip.
    private struct Strips: Encodable {
        var rendered: Int
        var prepared: Int
        var visibleMisses: Int

        /// The visible strips that had nothing to show in the first second, counted again in each
        /// layout pass that found them so.
        ///
        /// The first screen shows in that second.
        var visibleMissesInWarmUp: Int

        /// The visible strips that were not ready while their surface drew tiles in their place,
        /// counted again in each layout pass that found them so.
        var visibleWaits: Int

        /// The visible strips that were not ready in the first second while their surface drew
        /// tiles in their place, counted again in each layout pass that found them so.
        var visibleWaitsInWarmUp: Int

        /// The most bytes that the cache held at once since the app started.
        var largestBytes: Int

        /// The bytes that the cache keeps at most.
        var budget: Int

        /// The time from the start of the process to the layout pass in which a surface first
        /// showed strips in place of its tiles, or `nil` if no surface has.
        var secondsToFirstStrips: Double?

        /// Takes the counts of the warm-up from `start` to `warmUpEnd`, and the other counts from
        /// `warmUpEnd` on.
        @MainActor init(start: StripCache.Statistics, warmUpEnd: StripCache.Statistics) {
            let now = StripCache.shared.statistics
            rendered = now.stripsRendered - warmUpEnd.stripsRendered
            prepared = now.stripsPrepared - warmUpEnd.stripsPrepared
            visibleMisses = now.visibleStripMisses - warmUpEnd.visibleStripMisses
            visibleMissesInWarmUp = warmUpEnd.visibleStripMisses - start.visibleStripMisses
            visibleWaits = now.visibleStripWaits - warmUpEnd.visibleStripWaits
            visibleWaitsInWarmUp = warmUpEnd.visibleStripWaits - start.visibleStripWaits
            largestBytes = now.largestBytes
            budget = now.budget
            secondsToFirstStrips = now.firstStripsTime.flatMap(Self.secondsSinceProcessStart)
        }

        /// Returns the time from the start of the process to a value of `CACurrentMediaTime()`,
        /// or `nil` if `sysctl` does not return the start.
        private static func secondsSinceProcessStart(at time: CFTimeInterval) -> Double? {
            var process = kinfo_proc()
            var size = MemoryLayout<kinfo_proc>.size
            var name: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
            guard sysctl(&name, u_int(name.count), &process, &size, nil, 0) == 0 else {
                return nil
            }
            let start = process.kp_proc.p_un.__p_starttime
            let startSeconds = Double(start.tv_sec) + Double(start.tv_usec) / 1_000_000
            let wallTime = Date().timeIntervalSince1970 - (CACurrentMediaTime() - time)
            return wallTime - startSeconds
        }
    }

    /// The footprint of the process that the kernel's footprint ledger reports, in megabytes of
    /// 1,048,576 bytes.
    private struct Footprint: Encodable {
        var megabytes: Double

        /// The largest footprint since the process launched.
        var peakMegabytes: Double

        /// Reads the ledger, or returns `nil` if `task_info` fails.
        init?() {
            var info = task_vm_info_data_t()
            var count = mach_msg_type_number_t(
                MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size
            )
            let result = withUnsafeMutablePointer(to: &info) {
                $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                    task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
                }
            }
            guard result == KERN_SUCCESS else {
                return nil
            }
            megabytes = Double(info.phys_footprint) / 1_048_576
            peakMegabytes = Double(info.ledger_phys_footprint_peak) / 1_048_576
        }
    }

    private struct ColorLag: Encodable {
        var medianMilliseconds: Double
        var longestMilliseconds: Double
    }

    private static var deviceName: String {
        if let model = ProcessInfo.processInfo.environment["SIMULATOR_MODEL_IDENTIFIER"] {
            return "Simulator \(model)"
        }
        var info = utsname()
        uname(&info)
        return withUnsafeBytes(of: info.machine) { bytes in
            String(decoding: bytes.prefix { $0 != 0 }, as: UTF8.self)
        }
    }
}
