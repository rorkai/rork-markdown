import Foundation
@_spi(TextEngine) import RorkMarkdown
import RorkMarkdownScrollView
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

    /// The view that scrolls, which is the collection view unless a `MarkdownScrollView` shows the
    /// messages.
    private let scrollView: UIScrollView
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

    /// The drags of `card-sideways`, or `nil` before the run finds its card.
    private var sideways: Sideways?

    /// The direction of the end that `fling-reversal` works toward, 1 for the bottom.
    private var reversalGoal: CGFloat = 1

    private var startTime: CFTimeInterval = 0

    /// The device's thermal state and Low Power Mode when the current run started to measure.
    private var conditionsAtStart = DeviceConditions.Reading()
    private var layoutMilliseconds: Double?

    /// How long the views of ten photos took to make before a run of `scroll-images`.
    private var imageViews: ImageViewTimes?
    private var theme = MarkdownTheme(environment: EnvironmentValues())

    /// The run's rows that showed a height other than their document's exact height.
    private var rowHeights = RowHeights()

    /// The link that checks the visible rows after each UI update commits, until the run ends.
    private var updateLink: UIUpdateLink?
    private var textMessages: [TextMessage] = []
    private var transcript: UIHostingController<SwiftUITranscript>?

    /// The finished document that the run opens once it has measured for half a second, or `nil`
    /// when the run opens no document or has opened it.
    private var documentToOpen: TextMessage?

    /// When the run opened its document, or `nil` before it did.
    private var openTime: CFTimeInterval?

    /// The time between opening a document and the end of the run.
    private static let secondsAfterOpening: CFTimeInterval = 3

    /// The timestamp of the first frame after the last message streamed all of its text, or `nil`
    /// while it streams.
    private var streamEndTime: CFTimeInterval?

    /// The time in seconds that a run of `stream-math` or `stream-math-limits` measures after the
    /// last update, in which the last formulas lay out and draw.
    private static let secondsAfterMath: CFTimeInterval = 0.5

    /// The highlighter of the run's streamed document, or `nil` when the run colors no code.
    private var highlighter: BenchmarkHighlighter?

    /// The time in seconds from the start of a run until it measures.
    private static let warmUp: CFTimeInterval = 1

    /// Whether the run measures now, because its warm-up has ended.
    private var isWarmedUp = false

    /// The number of times that the run has changed its text size, its width or its appearance.
    private var restyles = 0

    /// The points by which `resize-long` narrows its rows now.
    private var narrowing: CGFloat = 0

    /// The changes of width or text size that the run made and measured.
    private var relayouts: [Relayout] = []

    /// The phase that `relayout-markers` runs, or `nil` before its first phase.
    private var markerPhase: MarkerPhase?

    /// The number of changes to the document's text in the current phase of `relayout-markers`.
    private var markerEdits = 0

    /// The section whose first paragraph `relayout-markers` made longer, or `nil` while every
    /// section is short.
    private var longSection: Int?

    /// Whether `relayout-markers` removed the last section of its document.
    private var isLastSectionRemoved = false

    /// The square that shows the phase of `relayout-markers` in its color.
    private let phaseSquare = UIView()

    /// Whether the run still has to select the text of its last message.
    private var selectsLastMessage = false

    /// Whether the run counts the moves of the text at the top of the screen.
    private var measuresReadingPlace = false

    /// Whether the rows keep the text at the top of the screen in place, as `scroll-up-transcript`
    /// describes.
    private var keepsReadingPlace = false

    /// Whether the content that a message gains fades in.
    private var fadesNewContent = false

    /// The row at the top of the screen and the distance in points from the top of that row to
    /// the top of the screen, which the run keeps while rows change, or `nil` when the rows do not
    /// keep the text at the top of the screen in place.
    ///
    /// The run sets it after each of its own scrolls. A shift of the text in that row moves the
    /// distance with the text. A change of a row's height only puts the row back where the place
    /// says, so a change that an invalidation applies before its handler runs moves nothing twice.
    private var readingPlace: (item: Int, offsetInRow: CGFloat)?

    /// The fragment at the top of the screen when the run last compared its place, or `nil` before
    /// the first comparison.
    private var reference: ScreenPlace?

    /// The distance that the run scrolled since that comparison, without the scrolls that keep
    /// text in place.
    private var scrolledSinceReference: CGFloat = 0

    /// The frames in which the text at the top of the screen moved by more than the run scrolled.
    private var jumps = VisibleJumps()

    /// The surface that holds the run's selection, or `nil` before the run selects.
    private weak var selectedSurface: MarkdownSurfaceView?

    private static let inset: CGFloat = 16

    /// What the rows show, which stays the same for all runs.
    private let rows: RowKind

    init(scenarios: [Scenario]) {
        self.scenarios = scenarios
        rows = scenarios.first?.rows ?? .surface
        collectionView = TranscriptView(
            frame: .zero,
            collectionViewLayout: rows.layout(inset: Self.inset)
        )
        scrollView = rows == .scrollView ? MarkdownScrollView(frame: .zero) : collectionView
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
        collectionView.register(rows.cellClass, forCellWithReuseIdentifier: "message")
        collectionView.dataSource = self
        collectionView.prefetchDataSource = self
        if rows.hasKnownHeights {
            collectionView.selfSizingInvalidation = .disabled
        }
        collectionView.delegate = self
        scrollView.frame = view.bounds
        scrollView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(scrollView)
        phaseSquare.isHidden = true
        view.addSubview(phaseSquare)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        phaseSquare.frame = CGRect(x: view.bounds.width - 52, y: 120, width: 36, height: 36)
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if current < 0 {
            runNext()
        }
    }

    private var documentWidth: CGFloat {
        scrollView.bounds.width - 2 * Self.inset - narrowing
    }

    /// Returns the document of a message, and creates it with a change handler that resizes the
    /// message's row.
    private func document(of message: Message, at item: Int) -> MarkdownDocument {
        if let document = message.existingDocument {
            return document
        }
        let document = message.document(width: documentWidth, theme: theme)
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
        let heightChange = abs(change.newHeight - change.oldHeight)
        rowHeights.heightChangePoints += heightChange
        rowHeights.largestHeightChangePoints = max(
            rowHeights.largestHeightChangePoints,
            heightChange
        )
        guard rows.hasKnownHeights else {
            return
        }
        let context = UICollectionViewFlowLayoutInvalidationContext()
        context.invalidateFlowLayoutDelegateMetrics = true
        collectionView.collectionViewLayout.invalidateLayout(with: context)
        if keepsReadingPlace {
            collectionView.layoutIfNeeded()
            keepReadingPlace()
        }
    }

    /// Returns the row at the top of the screen and the distance in points from the top of the
    /// row to the top of the screen, or `nil` if no row shows there.
    private func placeAtScreenTop() -> (item: Int, offsetInRow: CGFloat)? {
        let screen = collectionView.bounds
        let row = collectionView.collectionViewLayout.layoutAttributesForElements(in: screen)?
            .filter { $0.representedElementCategory == .cell && $0.frame.maxY > screen.minY }
            .min { $0.frame.minY < $1.frame.minY }
        return row.map { ($0.indexPath.item, screen.minY - $0.frame.minY) }
    }

    /// Moves the reading place with the text of its row that shifted down by `shift` points.
    private func moveReadingPlace(of item: Int, by shift: CGFloat) {
        guard var place = readingPlace, place.item == item else {
            return
        }
        place.offsetInRow += shift
        readingPlace = place
        keepReadingPlace()
    }

    /// Scrolls the collection view so that the top of the screen is at the reading place.
    private func keepReadingPlace() {
        guard let place = readingPlace,
            let row = collectionView.layoutAttributesForItem(
                at: IndexPath(item: place.item, section: 0)
            )
        else {
            return
        }
        collectionView.contentOffset.y = row.frame.minY + place.offsetInRow
    }

    func collectionView(
        _ collectionView: UICollectionView,
        layout collectionViewLayout: UICollectionViewLayout,
        sizeForItemAt indexPath: IndexPath
    ) -> CGSize {
        let document = document(of: messages[indexPath.item], at: indexPath.item)
        return CGSize(width: documentWidth, height: rowHeight(of: document))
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
        let document = document(of: messages[indexPath.item], at: indexPath.item)
        if let cell = cell as? MarkdownViewCell {
            cell.markdownView.document = document
        } else if let cell = cell as? HostingCell {
            cell.show(document)
        } else if let cell = cell as? MessageCell {
            cell.surface.fadesNewContent = fadesNewContent
            cell.surface.layout = document.storage?.layout
            let item = indexPath.item
            cell.surface.onAnchorShift =
                keepsReadingPlace
                ? { [weak self] shift in self?.moveReadingPlace(of: item, by: shift) } : nil
        }
        return cell
    }

    func collectionView(
        _ collectionView: UICollectionView,
        prefetchItemsAt indexPaths: [IndexPath]
    ) {
        let screen = CGRect(x: 0, y: 0, width: documentWidth, height: collectionView.bounds.height)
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
        theme = rows.theme(for: traitCollection)
        layoutMilliseconds = nil
        imageViews = nil
        narrowing = 0
        relayouts = []
        if scenario.kind.measuresCore {
            messages = []
            showMessages()
            Task {
                await CoreBenchmark.run(scenario.kind)
                runNext()
            }
            return
        }
        if scenario.kind == .documentGeometry {
            Task {
                await DocumentGeometry.write(
                    to: Scenario.outputFolder(ProcessInfo.processInfo.arguments)
                )
                runNext()
            }
            return
        }
        if scenario.kind.showsSwiftUI {
            messages = []
            highlighter = nil
            showMessages()
            startSwiftUI(scenario)
            return
        }
        let next = messages(for: scenario)
        let renderers = scenario.renderer.map { [$0.makeRenderer()] } ?? []
        let imageRenderer =
            scenario.kind == .scrollImages ? ImageRenderer(BenchmarkImageRenderer()) : nil
        for message in next {
            message.renderers = renderers
            message.imageRenderer = imageRenderer
        }
        guard scenario.kind.performsLayoutWhileMeasuring else {
            let layoutStart = CACurrentMediaTime()
            for (item, message) in next.enumerated() {
                _ = document(of: message, at: item)
            }
            Task {
                for message in next {
                    await message.waitForLayout()
                }
                layoutMilliseconds = (CACurrentMediaTime() - layoutStart) * 1000
                if imageRenderer != nil {
                    imageViews = next.last?.existingDocument.flatMap {
                        ImageViewTimes(of: $0, in: view)
                    }
                }
                start(scenario, with: next)
            }
            return
        }
        start(scenario, with: next)
    }

    private func start(_ scenario: Scenario, with next: [Message]) {
        if scenario.kind == .darkModeTranscript || scenario.kind == .relayoutMarkers {
            collectionView.overrideUserInterfaceStyle = .light
        }
        messages = next
        rowHeights = RowHeights()
        measuresReadingPlace = scenario.kind == .scrollUpTranscript
        fadesNewContent = scenario.fadesNewContent
        keepsReadingPlace =
            (measuresReadingPlace && scenario.keepsReadingPlace) || scenario.kind == .resizeLong
        readingPlace = nil
        reference = nil
        scrolledSinceReference = 0
        jumps = VisibleJumps()
        observeUpdates()
        showMessages()
        followsEnd = scenario.kind.rawValue.hasPrefix("stream")
        scrollDirection = followsEnd ? 0 : 1
        streamEndTime = nil
        fling = nil
        reversalGoal = 1
        selectsLastMessage = scenario.selectsLastMessage
        selectedSurface = nil
        restyles = 0
        markerPhase = nil
        longSection = nil
        isLastSectionRemoved = false
        scrollView.contentOffset.y = -scrollView.adjustedContentInset.top
        if scenario.kind == .darkModeTranscript || scenario.kind == .resizeLong {
            scrollDirection = 0
            collectionView.contentOffset.y = collectionView.contentSize.height / 3
        }
        if scenario.kind == .resizeLong {
            readingPlace = placeAtScreenTop()
        }
        sideways = nil
        if scenario.kind == .cardSideways {
            scrollDirection = 0
        }
        if scenario.kind == .scrollUpTranscript {
            scrollDirection = -1
            scrollView.contentOffset.y = max(
                scrollView.contentOffset.y,
                scrollView.contentSize.height + scrollView.adjustedContentInset.bottom
                    - scrollView.bounds.height
            )
            readingPlace = keepsReadingPlace ? placeAtScreenTop() : nil
        }
        startMeasuring(streams: followsEnd)
    }

    private func showMessages() {
        guard let list = scrollView as? MarkdownScrollView else {
            collectionView.reloadData()
            collectionView.layoutIfNeeded()
            return
        }
        let margins = NSDirectionalEdgeInsets(
            top: Self.inset,
            leading: Self.inset,
            bottom: 0,
            trailing: Self.inset
        )
        var section = MarkdownScrollView.Section(
            id: current,
            items: messages.enumerated().map { item, message in
                MarkdownScrollView.Item(
                    id: [current, item],
                    document: document(of: message, at: item),
                    margins: margins
                )
            }
        )
        section.margins.bottom = Self.inset
        list.configuration = MarkdownViewCell.configuration
        list.apply([section], animatingDifferences: false)
        list.layoutIfNeeded()
    }

    /// Shows a conversation in a SwiftUI scroll view, then streams its reply or opens one.
    ///
    /// A run that opens a reply starts with a short question, so the scroll view shows its end
    /// when the reply opens and keeps showing the end of the reply, as a chat does.
    private func startSwiftUI(_ scenario: Scenario) {
        let streamed = Int(scenario.seconds / Scenario.updateInterval) * Scenario.unitsPerUpdate
        openTime = nil
        makeTextMessages(for: scenario, streaming: streamed)
        let transcript = UIHostingController(rootView: SwiftUITranscript(messages: textMessages))
        addChild(transcript)
        transcript.view.frame = view.bounds
        transcript.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(transcript.view)
        transcript.didMove(toParent: self)
        self.transcript = transcript
        scrollView.isHidden = true
        followsEnd = true
        startMeasuring(streams: !scenario.kind.opensDocument)
    }

    /// Sets the messages of a SwiftUI run, with the reply that it streams or opens.
    private func makeTextMessages(for scenario: Scenario, streaming streamed: Int) {
        switch scenario.kind {
        case .openLongSwiftUI:
            textMessages = [
                TextMessage(id: 0, document: BenchmarkDocuments.transcript(messages: 1)[0])
            ]
            documentToOpen = TextMessage(id: 1, document: BenchmarkDocuments.longDocument())
        case .openTablesSwiftUI:
            textMessages = [
                TextMessage(id: 0, document: BenchmarkDocuments.transcript(messages: 1)[0])
            ]
            documentToOpen = TextMessage(id: 1, text: BenchmarkDocuments.releaseNotes())
        case .openLongTableSwiftUI:
            textMessages = [
                TextMessage(id: 0, document: BenchmarkDocuments.transcript(messages: 1)[0])
            ]
            documentToOpen = TextMessage(
                id: 1,
                document: BenchmarkDocuments.longTableDocument(columns: scenario.tableColumns)
            )
        default:
            let document = BenchmarkDocuments.longDocument()
            textMessages =
                BenchmarkDocuments.transcript(messages: 20).enumerated().map {
                    TextMessage(id: $0.offset, document: $0.element)
                } + [
                    TextMessage(
                        id: 20,
                        document: document,
                        streamingFrom: max(0, document.source.count - streamed)
                    )
                ]
        }
    }

    private func startMeasuring(streams: Bool) {
        meter = FrameMeter()
        meter.onFrame = { [weak self] link in
            self?.frame(link)
        }
        startTime = CACurrentMediaTime()
        conditionsAtStart = DeviceConditions.Reading()
        isWarmedUp = false
        meter.start(warmUp: Self.warmUp)
        guard streams else {
            return
        }
        let delay = scenarios[current].kind.readsMath ? Self.warmUp : 0
        updateTimer = Timer(
            fire: Date(timeIntervalSinceNow: delay + Scenario.updateInterval),
            interval: Scenario.updateInterval,
            repeats: true
        ) { [weak self] _ in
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
        let mathDelimiters: MarkdownMathDelimiters = scenario.typesetsMath ? .all : []
        func earlier() -> [Message] {
            BenchmarkDocuments.transcript(messages: 20).map(Message.init)
        }
        switch scenario.kind {
        case .streamLong:
            let document = BenchmarkDocuments.longDocument()
            return earlier()
                + [Message(document, streamingFrom: max(0, document.source.count - streamed))]
        case .streamLongSwiftUI, .openLongSwiftUI, .openTablesSwiftUI, .openLongTableSwiftUI,
            .coreAppends, .coreFormulas, .coreLayout, .documentGeometry:
            return []
        case .streamCode:
            return earlier() + [
                Message(
                    BenchmarkDocuments.codeDocument(lines: scenario.codeLines),
                    streamingFrom: 0,
                    highlighter: highlighter
                )
            ]
        case .streamLongCode:
            let document = BenchmarkDocuments.longCodeDocument()
            return earlier() + [
                Message(
                    document,
                    streamingFrom: max(0, document.source.count - streamed),
                    highlighter: highlighter
                )
            ]
        case .streamLongHTML:
            let document = BenchmarkDocuments.longHTMLDocument()
            return earlier()
                + [Message(document, streamingFrom: max(0, document.source.count - streamed))]
        case .streamScripts:
            return earlier() + [Message(BenchmarkDocuments.scriptsDocument(), streamingFrom: 0)]
        case .streamTable:
            return earlier() + [Message(BenchmarkDocuments.tableDocument(), streamingFrom: 0)]
        case .streamMath, .streamMathLimits:
            let text =
                scenario.kind == .streamMath
                ? BenchmarkDocuments.mathText() : BenchmarkDocuments.mathAtLimits()
            return earlier() + [
                Message(markdown: text, mathDelimiters: mathDelimiters, streams: true)
            ]
        case .scrollMath:
            return [
                Message(
                    markdown: BenchmarkDocuments.mathDocument(),
                    mathDelimiters: mathDelimiters,
                    streams: false
                )
            ]
        case .scrollMathChat:
            return BenchmarkDocuments.mathChat().map {
                Message(markdown: $0, mathDelimiters: mathDelimiters, streams: false)
            }
        case .streamLongTable:
            let document = BenchmarkDocuments.longTableDocument(columns: scenario.tableColumns)
            return earlier()
                + [Message(document, streamingFrom: max(0, document.source.count - streamed))]
        case .scrollTranscript, .scrollTranscriptCold, .flingTranscript, .darkModeTranscript:
            return BenchmarkDocuments.transcript().map(Message.init)
        case .scrollUpTranscript:
            return BenchmarkDocuments.scrollUpTranscript().map(Message.init)
        case .flingReversal:
            return BenchmarkDocuments.reversalTranscript().map(Message.init)
        case .scrollLong, .restyleLong, .resizeLong:
            return [Message(BenchmarkDocuments.longDocument())]
        case .scrollLongTable:
            return [
                Message(BenchmarkDocuments.longTableDocument(columns: scenario.tableColumns))
            ]
        case .scrollParagraph:
            return [Message(BenchmarkDocuments.longParagraph())]
        case .relayoutMarkers:
            return [Message(BenchmarkDocuments.markers())]
        case .cardSideways, .scrollCards:
            return BenchmarkDocuments.cardTranscript(lines: scenario.cardLines).map(Message.init)
        case .scrollImages:
            return BenchmarkDocuments.imageTranscript().map(Message.init)
        }
    }

    private func frame(_ link: CADisplayLink) {
        let scenario = scenarios[current]
        let elapsed = link.timestamp - startTime
        isWarmedUp = elapsed >= Self.warmUp
        if scenario.kind.opensDocument {
            if let document = documentToOpen, elapsed > 1.5 {
                documentToOpen = nil
                openTime = link.timestamp
                textMessages.append(document)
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
        if scenario.kind == .relayoutMarkers {
            moveThroughMarkerPhases(link, elapsed: elapsed, seconds: scenario.seconds)
            return
        }
        if scenario.kind == .restyleLong || scenario.kind == .darkModeTranscript
            || scenario.kind == .resizeLong
        {
            let step = Int(elapsed / Scenario.restyleInterval)
            if step > restyles, step <= Int(scenario.seconds / Scenario.restyleInterval) {
                restyles = step
                if scenario.kind == .darkModeTranscript {
                    restyle(scenario.kind, step: step)
                } else {
                    relayout(scenario.kind, step: step)
                }
            }
        }
        if scenario.kind == .darkModeTranscript || scenario.kind == .resizeLong {
            if elapsed > scenario.seconds + 1 {
                finish()
            }
            return
        }
        if scenario.kind == .cardSideways {
            if isWarmedUp {
                if sideways == nil {
                    sideways = findCard().map { Sideways(surface: $0.surface, card: $0.card) }
                }
                sideways?.step(at: link.targetTimestamp)
            }
            if elapsed > scenario.seconds + 1 {
                finish()
            }
            return
        }
        let top = -scrollView.adjustedContentInset.top
        let bottom = max(
            top,
            scrollView.contentSize.height + scrollView.adjustedContentInset.bottom
                - scrollView.bounds.height
        )
        if followsEnd {
            if abs(scrollView.contentOffset.y - bottom) > 0.5 {
                scrollView.contentOffset.y = bottom
            }
            if messages.last?.isComplete ?? true, streamEndTime == nil {
                streamEndTime = link.timestamp
                updateTimer?.invalidate()
            }
            let rest = scenario.kind.readsMath ? Self.secondsAfterMath : 0
            let isOver = streamEndTime.map { link.timestamp - $0 >= rest } ?? false
            if isOver || elapsed > scenario.seconds + 1 {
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
            if elapsed > scenario.seconds + 1 {
                finish()
            }
            return
        }
        let step = Scenario.scrollSpeed * CGFloat(link.targetTimestamp - link.timestamp)
        var offset = scrollView.contentOffset.y + scrollDirection * step
        if scrollDirection > 0, offset >= bottom, elapsed > 1 {
            offset = bottom
            scrollDirection = -1
        }
        let start = scrollView.contentOffset.y
        scrollView.contentOffset.y = min(max(top, offset), bottom)
        let scrolled = scrollView.contentOffset.y - start
        scrolledSinceReference += scrolled
        if keepsReadingPlace {
            readingPlace =
                placeAtScreenTop() ?? readingPlace.map { ($0.item, $0.offsetInRow + scrolled) }
        }
        if (scrollDirection < 0 && offset <= top) || elapsed > scenario.seconds + 1 {
            finish()
        }
    }

    /// A phase of `relayout-markers`.
    private enum MarkerPhase: Int, CaseIterable {
        case restyle, edit, shrink, darkMode

        /// The color of the square that shows the phase to a screen recording.
        var color: UIColor {
            switch self {
            case .restyle: UIColor(red: 1, green: 1, blue: 0, alpha: 1)
            case .edit: UIColor(red: 1, green: 0, blue: 1, alpha: 1)
            case .shrink: UIColor(red: 0, green: 1, blue: 1, alpha: 1)
            case .darkMode: UIColor(red: 1, green: 0.5, blue: 0, alpha: 1)
            }
        }
    }

    /// Runs the phase of `relayout-markers` that the time since the start falls in, and finishes
    /// the run after the last one.
    private func moveThroughMarkerPhases(
        _ link: CADisplayLink,
        elapsed: CFTimeInterval,
        seconds: Double
    ) {
        let length = seconds / Double(MarkerPhase.allCases.count)
        guard let phase = MarkerPhase(rawValue: Int(elapsed / length)) else {
            finish()
            return
        }
        let top = -collectionView.adjustedContentInset.top
        let bottom = max(
            top,
            collectionView.contentSize.height + collectionView.adjustedContentInset.bottom
                - collectionView.bounds.height
        )
        if phase != markerPhase {
            begin(phase, top: top, bottom: bottom)
        }
        let time = elapsed - Double(phase.rawValue) * length
        let frame = CGFloat(link.targetTimestamp - link.timestamp)
        switch phase {
        case .restyle:
            let step = Int(time / Scenario.restyleInterval)
            if step > restyles {
                restyles = step
                restyle(.restyleLong, step: step)
            }
            let turn = time.truncatingRemainder(dividingBy: Scenario.markerScrollPeriod)
            let direction: CGFloat =
                turn < Scenario.markerScrollPeriod - Scenario.markerScrollUpTime ? 1 : -1
            let offset = collectionView.contentOffset.y + direction * Scenario.scrollSpeed * frame
            collectionView.contentOffset.y = min(max(top, offset), bottom)
        case .edit:
            let step = Int(time / Scenario.editInterval)
            if step > markerEdits {
                markerEdits = step
                editSectionOnScreen()
            }
            if time > length / 2 {
                let offset = collectionView.contentOffset.y + Scenario.slowScrollSpeed * frame
                collectionView.contentOffset.y = min(offset, bottom)
            }
        case .shrink:
            if abs(collectionView.contentOffset.y - bottom) > 0.5 {
                collectionView.contentOffset.y = bottom
            }
            let step = Int(time / Scenario.editInterval)
            if step > markerEdits {
                markerEdits = step
                setLastSectionRemoved(!isLastSectionRemoved)
            }
        case .darkMode:
            let step = Int(time / Scenario.restyleInterval)
            if step > restyles {
                restyles = step
                restyle(.darkModeTranscript, step: step)
            }
        }
    }

    /// Prints the phase, undoes the changes of the phase before, and moves to where the phase
    /// starts.
    private func begin(_ phase: MarkerPhase, top: CGFloat, bottom: CGFloat) {
        print("MARKERS phase=\(phase)")
        markerPhase = phase
        phaseSquare.backgroundColor = phase.color
        phaseSquare.isHidden = false
        markerEdits = 0
        if !restyles.isMultiple(of: 2) {
            restyle(.restyleLong, step: 0)
        }
        restyles = 0
        if longSection != nil {
            editSectionOnScreen()
        }
        if isLastSectionRemoved {
            setLastSectionRemoved(false)
        }
        switch phase {
        case .restyle, .edit:
            break
        case .shrink:
            collectionView.contentOffset.y = bottom
        case .darkMode:
            collectionView.contentOffset.y = top
        }
    }

    /// Makes the first paragraph of a section below the top quarter of the screen longer, or
    /// makes the section that the run made longer short again.
    private func editSectionOnScreen() {
        guard let message = messages.first,
            let layout = message.existingDocument?.storage?.layout
        else {
            return
        }
        if longSection != nil {
            longSection = nil
            message.replace(with: BenchmarkDocuments.markers())
            return
        }
        let rowTop =
            collectionView.layoutAttributesForItem(at: IndexPath(item: 0, section: 0))?
            .frame.minY ?? 0
        let visible = collectionView.bounds.offsetBy(dx: 0, dy: -rowTop)
        let target = visible.minY + visible.height / 4
        let area = CGRect(x: 0, y: target, width: documentWidth, height: visible.maxY - target)
        let prefix = "Section "
        guard
            let fragment = layout.fragments(in: area).first(where: {
                $0.top >= target && $0.layout.text.hasPrefix(prefix)
            }),
            let section = Int(fragment.layout.text.dropFirst(prefix.count).prefix { $0.isNumber })
        else {
            return
        }
        longSection = section
        message.replace(with: BenchmarkDocuments.markers(longSection: section))
    }

    /// Removes the last section of the marked document or adds it again.
    private func setLastSectionRemoved(_ isRemoved: Bool) {
        guard let message = messages.first else {
            return
        }
        let sections = BenchmarkDocuments.markerSections
        message.replace(
            with: BenchmarkDocuments.markers(sections: isRemoved ? sections - 1 : sections)
        )
        isLastSectionRemoved = isRemoved
    }

    /// Switches the text size of `restyle-long` or the width of `resize-long`, and measures how
    /// long the document takes to show the change and to lay out again.
    ///
    /// A switch to the width and text size that the document already has adds no sample.
    private func relayout(_ kind: Scenario.Kind, step: Int) {
        let documents = messages.compactMap(\.existingDocument)
        let before = documents.map { ($0.width, $0.appearance?.theme) }
        let start = CACurrentMediaTime()
        restyle(kind, step: step)
        guard zip(before, documents).contains(where: { $0 != ($1.width, $1.appearance?.theme) })
        else {
            return
        }
        relayouts.append(Relayout(start: start))
        let index = relayouts.count - 1
        let run = current
        let changed = messages
        Task { [weak self] in
            for message in changed {
                await message.waitForLayout()
            }
            guard let self, current == run, index == relayouts.count - 1 else {
                return
            }
            relayouts[index].wholeMilliseconds = (CACurrentMediaTime() - start) * 1_000
        }
    }

    /// Records the time of the latest change of width or text size once every visible row shows
    /// the change.
    ///
    /// A row shows it once every block in its visible part has fragments of its current revision in
    /// the current style.
    private func recordShownRelayout() {
        guard let latest = relayouts.last, latest.visibleMilliseconds == nil else {
            return
        }
        let screen = collectionView.bounds
        let showsChange = collectionView.indexPathsForVisibleItems.allSatisfy { indexPath in
            guard indexPath.item < messages.count,
                let layout = messages[indexPath.item].existingDocument?.storage?.layout,
                let row = collectionView.layoutAttributesForItem(at: indexPath)?.frame
            else {
                return true
            }
            let top = max(0, screen.minY - row.minY)
            let bottom = max(top, min(row.height, screen.maxY - row.minY))
            return layout.hasCurrentLayout(in: top..<bottom)
        }
        if showsChange {
            relayouts[relayouts.count - 1].visibleMilliseconds =
                (CACurrentMediaTime() - latest.start) * 1_000
        }
    }

    /// Switches the text size of `restyle-long`, the width of `resize-long` or the appearance of
    /// `dark-mode-transcript`.
    ///
    /// An odd step shows the larger text, the narrower width or dark mode, and an even step goes
    /// back.
    private func restyle(_ kind: Scenario.Kind, step: Int) {
        if kind == .resizeLong {
            narrowing = step.isMultiple(of: 2) ? 0 : Scenario.resizeNarrowing
            for message in messages {
                message.existingDocument?.width = documentWidth
            }
            let context = UICollectionViewFlowLayoutInvalidationContext()
            context.invalidateFlowLayoutDelegateMetrics = true
            collectionView.collectionViewLayout.invalidateLayout(with: context)
            return
        }
        if kind == .darkModeTranscript {
            collectionView.overrideUserInterfaceStyle = step.isMultiple(of: 2) ? .light : .dark
            return
        }
        var environment = EnvironmentValues()
        environment.dynamicTypeSize = step.isMultiple(of: 2) ? .large : .xLarge
        let theme = MarkdownTheme(environment: environment)
        for message in messages {
            message.setTheme(theme)
        }
    }

    /// Sets the content offset that the current fling reaches at a time, and ends the fling once
    /// it slows below ``Scenario/flingEndSpeed`` or reaches an end of the content.
    ///
    /// A scroll view that decelerates at a rate keeps that share of its speed after each
    /// millisecond, so a fling that starts at a speed covers the integral of that decay. A fling
    /// that reaches an end turns the next one around.
    private func moveAlongFling(to time: CFTimeInterval, top: CGFloat, bottom: CGFloat) {
        let current = fling ?? (start: time, offset: scrollView.contentOffset.y)
        fling = current
        let rate = Double(UIScrollView.DecelerationRate.normal.rawValue)
        let decay = pow(rate, (time - current.start) * 1_000)
        let speed = Double(Scenario.flingSpeed) * decay
        let distance = Double(Scenario.flingSpeed) / 1_000 * (decay - 1) / log(rate)
        let offset = min(max(top, current.offset + scrollDirection * CGFloat(distance)), bottom)
        scrollView.contentOffset.y = offset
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
        let current = fling ?? (start: time, offset: scrollView.contentOffset.y)
        fling = current
        let initial = Double(
            scrollDirection == reversalGoal ? Scenario.flingSpeed : Scenario.reversalSpeed
        )
        let rate = Double(UIScrollView.DecelerationRate.normal.rawValue)
        let decay = pow(rate, (time - current.start) * 1_000)
        let speed = initial * decay
        let distance = initial / 1_000 * (decay - 1) / log(rate)
        let offset = min(max(top, current.offset + scrollDirection * CGFloat(distance)), bottom)
        scrollView.contentOffset.y = offset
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

    /// Counts the stale rows of each UI update once it commits, until the run finishes.
    ///
    /// UIKit lays out the collection view in the UI update, so the commit holds the row heights
    /// that the frame shows. The frame meter's display link keeps a UI update in every frame.
    private func observeUpdates() {
        let link = UIUpdateLink(view: view)
        link.addAction(to: .afterCATransactionCommit) { [weak self] _, _ in
            guard let self else {
                return
            }
            rowHeights.countFrame(showing: staleRows())
            if measuresReadingPlace {
                compareReadingPlace()
            }
            recordShownRelayout()
            sideways?.countCommit()
        }
        link.isEnabled = true
        updateLink = link
    }

    /// Compares where the fragment at the top of the screen is now with where the run's own scroll
    /// alone would have put it, then takes the fragment at the top of the screen for the next
    /// comparison.
    private func compareReadingPlace() {
        if let reference {
            if let place = place(of: reference.fragment, in: reference.item) {
                jumps.count(
                    from: reference,
                    to: place,
                    scrolled: scrolledSinceReference,
                    inWarmUp: !isWarmedUp
                )
            } else {
                jumps.lostUnits += 1
            }
        }
        reference = placeAtTopOfScreen()
        scrolledSinceReference = 0
    }

    /// Returns the place of the first laid-out fragment that shows at the top of the screen, or
    /// `nil` if no visible row has one.
    private func placeAtTopOfScreen() -> ScreenPlace? {
        let top = scrollView.bounds.minY
        for item in visibleRows() {
            guard let layout = messages[item].existingDocument?.storage?.layout,
                let row = frameOfRow(item), row.maxY > top
            else {
                continue
            }
            let area = CGRect(
                x: 0,
                y: max(0, top - row.minY),
                width: row.width,
                height: scrollView.bounds.maxY - max(top, row.minY)
            )
            if let fragment = layout.fragments(in: area).first {
                return place(of: fragment.id, in: item)
            }
        }
        return nil
    }

    /// Returns the items of the visible rows from top to bottom.
    private func visibleRows() -> [Int] {
        let rows =
            if let list = scrollView as? MarkdownScrollView {
                list.visibleItems.compactMap { ($0.id as? [Int])?.last }
            } else {
                collectionView.indexPathsForVisibleItems.map(\.item).sorted()
            }
        return rows.filter(messages.indices.contains)
    }

    /// Returns the frame of a row in the scroll view, or `nil` if there is no such row.
    private func frameOfRow(_ item: Int) -> CGRect? {
        if let list = scrollView as? MarkdownScrollView {
            return list.frame(ofItem: [current, item])
        }
        return collectionView.layoutAttributesForItem(at: IndexPath(item: item, section: 0))?.frame
    }

    /// Returns the place of a fragment of a row's document, or `nil` if the document has no such
    /// laid-out fragment.
    private func place(of fragment: LayoutFragmentID, in item: Int) -> ScreenPlace? {
        guard item < messages.count,
            let layout = messages[item].existingDocument?.storage?.layout,
            let row = frameOfRow(item),
            let placed = layout.allFragments().first(where: { $0.id == fragment })
        else {
            return nil
        }
        return ScreenPlace(
            item: item,
            fragment: fragment,
            fragmentTop: placed.top,
            screenTop: row.minY + placed.top - scrollView.contentOffset.y
        )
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
        for item in visibleRows() {
            let shownHeight =
                scrollView === collectionView
                ? collectionView.cellForItem(at: IndexPath(item: item, section: 0))?.bounds.height
                : frameOfRow(item)?.height
            if let document = messages[item].existingDocument,
                isStale(shownHeight, document: document) == true
            {
                stale.insert(item)
            }
        }
        return stale
    }

    /// Counts the rows whose height differs from their document's exact height when the run
    /// ends, and the rows whose document still has an estimated height.
    ///
    /// The collection view first finishes any layout pass that a change handler asked for, so a
    /// row counts only if no change handler resized it.
    private func countRowsAtEnd() {
        scrollView.layoutIfNeeded()
        for (item, message) in messages.enumerated() {
            guard let document = message.existingDocument else {
                continue
            }
            switch isStale(frameOfRow(item)?.height, document: document) {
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
        let cards = sideways?.finish()
        sideways = nil
        updateTimer?.invalidate()
        updateTimer = nil
        meter.onFrame = nil
        let framesPerSecond = view.window?.windowScene?.screen.maximumFramesPerSecond ?? 0
        let result = meter.stop(maximumFramesPerSecond: framesPerSecond)
        collectionView.overrideUserInterfaceStyle = .unspecified
        if markerPhase != nil {
            print("MARKERS phase=end")
            markerPhase = nil
            phaseSquare.isHidden = true
        }
        let footprint = Footprint()
        var heap = malloc_statistics_t()
        malloc_zone_statistics(nil, &heap)
        let conditions = DeviceConditions(start: conditionsAtStart, end: DeviceConditions.Reading())
        updateLink?.isEnabled = false
        updateLink = nil
        if let transcript {
            transcript.willMove(toParent: nil)
            transcript.view.removeFromSuperview()
            transcript.removeFromParent()
            self.transcript = nil
            textMessages = []
            scrollView.isHidden = false
        }
        let scenario = scenarios[current]
        let relayoutTimes = relayouts.isEmpty ? nil : RelayoutTimes(relayouts)
        let selectedLength = scenario.selectsLastMessage ? heldSelectionLength() : nil
        let streamed = messages.last
        let highlighter = highlighter
        Task { [weak self] in
            await streamed?.waitForLayout()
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
                cardLines: scenario.kind == .cardSideways || scenario.kind == .scrollCards
                    ? scenario.cardLines : nil,
                tableColumns: scenario.kind.showsLongTable ? scenario.tableColumns : nil,
                renderer: scenario.renderer?.rawValue,
                typesetsMath: scenario.kind.readsMath ? scenario.typesetsMath : nil,
                fadesNewContent: scenario.fadesNewContent,
                selectedLength: selectedLength,
                layoutMilliseconds: layoutMilliseconds,
                result: result,
                cards: cards,
                imageViews: imageViews,
                footprint: footprint,
                heapBytes: heap.size_in_use,
                conditions: conditions,
                rows: rows,
                highlighter: highlighter?.calls,
                jumps: measuresReadingPlace ? jumps : nil,
                relayouts: relayoutTimes,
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

        /// The number of lines in each code card of `card-sideways` and `scroll-cards`, or `nil`
        /// for another scenario.
        var cardLines: Int?

        /// The number of columns in the table of 1,000 rows, or `nil` for a scenario without it.
        var tableColumns: Int?

        /// The kind of renderer that drew the run's code blocks, or `nil` for the built-in block.
        var renderer: String?

        /// Whether the run typeset the formulas of its document, or `nil` when the document holds
        /// none.
        var typesetsMath: Bool?

        /// Whether the content that a message gained faded in.
        var fadesNewContent: Bool

        /// The length of the last message's selection when the run ended.
        ///
        /// The length counts UTF-16 code units. It is `nil` when the run selects nothing, and zero
        /// when the run never made its selection or lost it.
        var selectedLength: Int?

        /// The time from creating the run's messages until all of them are laid out, or `nil`
        /// when the run measures while its messages lay out.
        var layoutMilliseconds: Double?

        var result: FrameMeter.Result

        /// What the drags of `card-sideways` showed, or `nil` for another scenario.
        var cards: CardDrags?

        /// How long the views of ten photos took to make, or `nil` for a scenario other than
        /// `scroll-images`.
        var imageViews: ImageViewTimes?

        /// The process's memory when the run ended.
        var footprint: Footprint?

        /// The bytes that `malloc` had handed out when the run ended, which leave out the pixels of
        /// tiles.
        var heapBytes: Int

        var conditions: DeviceConditions

        /// The rows that showed a height other than their document's, or `nil` when the run
        /// shows its messages in SwiftUI.
        var rows: RowHeights?

        /// The calls of the run's highlighter, or `nil` when the run colors no code.
        var highlighter: BenchmarkHighlighter.Calls?

        /// The frames in which the text at the top of the screen moved by more than the run
        /// scrolled, or `nil` when the run does not count them.
        var jumps: VisibleJumps?

        /// How long the run's changes of width or text size took to show and to lay out the whole
        /// document, or `nil` for a scenario other than `restyle-long` and `resize-long`.
        var relayouts: RelayoutTimes?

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

        /// The sum of those changes in points, each counted without its sign.
        var heightChangePoints: CGFloat = 0

        /// The largest of those changes in points, without its sign.
        var largestHeightChangePoints: CGFloat = 0

        /// The number of frames in a row that each stale row has stayed stale, by item.
        private var staleFrames: [Int: Int] = [:]

        private enum CodingKeys: String, CodingKey {
            case staleRowFrames, longestStaleFrames, staleRowsAtEnd, estimatedRowsAtEnd
            case heightChanges, heightChangePoints, largestHeightChangePoints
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

    /// Where a laid-out fragment of a row was when a UI update committed.
    private struct ScreenPlace {
        var item: Int
        var fragment: LayoutFragmentID

        /// The distance in points from the top of the row's document to the top of the fragment.
        var fragmentTop: CGFloat

        /// The distance in points from the top of the collection view's bounds to the top of the
        /// fragment.
        var screenTop: CGFloat
    }

    /// The frames in which the text at the top of the screen moved by more than the run scrolled.
    private struct VisibleJumps: Encodable {
        /// The comparisons, from the start of the run.
        ///
        /// They include the first second, because the rows of a conversation that opens settle
        /// their heights mostly then.
        var comparisons = 0

        /// The comparisons in which the text moved by more than a point.
        var frames = 0

        /// Those of the frames in which the text moved inside its row and not only with the row.
        var framesInRow = 0

        /// Those of the frames in the first second of the run.
        var framesInWarmUp = 0

        /// The largest of the moves, in points.
        var largestPoints: CGFloat = 0

        /// The sum of the moves, in points.
        var totalPoints: CGFloat = 0

        /// The comparisons that found the fragment no longer laid out.
        var lostUnits = 0

        /// Counts a comparison.
        ///
        /// - Parameters:
        ///   - reference: Where the fragment was at the comparison before.
        ///   - place: Where the fragment is now.
        ///   - scrolled: The distance that the run scrolled since the comparison before.
        ///   - inWarmUp: Whether the run's warm-up has not ended yet.
        mutating func count(
            from reference: ScreenPlace,
            to place: ScreenPlace,
            scrolled: CGFloat,
            inWarmUp: Bool
        ) {
            comparisons += 1
            let move = abs(place.screenTop - (reference.screenTop - scrolled))
            guard move > 1 else {
                return
            }
            frames += 1
            framesInWarmUp += inWarmUp ? 1 : 0
            largestPoints = max(largestPoints, move)
            totalPoints += move
            if abs(place.fragmentTop - reference.fragmentTop) > 1 {
                framesInRow += 1
            }
        }
    }

    /// Returns the card of `card-sideways` with the most of it on screen, and the view that shows
    /// it, or `nil` while no card with code wider than itself is on screen.
    private func findCard() -> (surface: MarkdownSurfaceView, card: CardView)? {
        var best: (surface: MarkdownSurfaceView, card: CardView, height: CGFloat)?
        for surface in collectionView.visibleCells.compactMap({ ($0 as? MessageCell)?.surface }) {
            for card in surface.cards where !card.isHidden {
                let scroll = card.scrollView
                guard scroll.contentSize.width > scroll.bounds.width else {
                    continue
                }
                let height = card.convert(card.bounds, to: view).intersection(view.bounds).height
                if height > best?.height ?? 0 {
                    best = (surface, card, height)
                }
            }
        }
        return best.map { ($0.surface, $0.card) }
    }

    /// What the drags of `card-sideways` showed.
    ///
    /// The counts cover the commits of Core Animation from the first drag on, each read from the
    /// layers' state right after the commit.
    private struct CardDrags: Encodable {
        /// The drags.
        var drags = 0

        /// The commits counted.
        var frames = 0

        /// The frames that showed nothing in some of the card's code that the screen shows.
        var uncoveredFrames = 0

        /// The process's footprint when the first drag started, in megabytes.
        var footprintAtStartMegabytes = 0.0

        /// The largest footprint of a counted frame, in megabytes.
        var peakFootprintMegabytes = 0.0
    }

    /// The drags of `card-sideways`, one after another in alternating directions.
    ///
    /// The update link that counts the frames reads how the view shows the card's code after each
    /// commit of Core Animation.
    @MainActor
    private final class Sideways {
        private enum Phase {
            case resting(since: CFTimeInterval?)
            case touched(at: CFTimeInterval, pulls: Bool)
            case dragging(since: CFTimeInterval)
            case decelerating(speed: CGFloat)
            case pulling(since: CFTimeInterval, distance: CGFloat)
            case bouncing(since: CFTimeInterval, from: CGFloat)
        }

        private let surface: MarkdownSurfaceView
        private let card: CardView
        private var drags = CardDrags()
        private var phase = Phase.resting(since: nil)
        private var direction: CGFloat = 1
        private var hasPulled = false
        private var lastTime: CFTimeInterval?
        private var isCounting = false

        init(surface: MarkdownSurfaceView, card: CardView) {
            self.surface = surface
            self.card = card
        }

        /// Moves the drag to the time of the next frame.
        func step(at time: CFTimeInterval) {
            let elapsed = lastTime.map { time - $0 } ?? 0
            lastTime = time
            let scroll = card.scrollView
            let largest = max(0, scroll.contentSize.width - scroll.bounds.width)
            switch phase {
            case .resting(let since):
                guard let since else {
                    phase = .resting(since: time)
                    return
                }
                guard time - since >= Scenario.cardRestTime else {
                    return
                }
                let pulls = scroll.contentOffset.x <= 1 && !hasPulled
                hasPulled = pulls
                if direction > 0, scroll.contentOffset.x >= largest - 1 {
                    direction = -1
                } else if direction < 0, scroll.contentOffset.x <= 1 {
                    direction = 1
                }
                card.touchDown()
                phase = .touched(at: time, pulls: pulls)
            case .touched(let at, let pulls):
                guard time - at >= Scenario.cardTouchLead else {
                    return
                }
                if !isCounting {
                    isCounting = true
                    drags.footprintAtStartMegabytes = Footprint()?.megabytes ?? 0
                }
                drags.drags += 1
                phase = pulls ? .pulling(since: time, distance: 0) : .dragging(since: time)
            case .pulling(let since, let distance):
                let distance = distance + Scenario.cardDragSpeed * CGFloat(elapsed)
                let width = scroll.bounds.width
                let pulled = (1 - 1 / (distance * 0.55 / width + 1)) * width
                place(at: -pulled)
                phase =
                    time - since >= Scenario.cardDragTime
                    ? .bouncing(since: time, from: -pulled)
                    : .pulling(since: since, distance: distance)
            case .bouncing(let since, let from):
                let progress = CGFloat((time - since) / Scenario.cardBounceTime)
                let offset = from * (1 + progress) * exp(-progress)
                guard abs(offset) < 0.5 else {
                    place(at: offset)
                    return
                }
                place(at: 0)
                lift(at: time)
            case .dragging(let since):
                move(by: direction * Scenario.cardDragSpeed * CGFloat(elapsed), largest: largest)
                if time - since >= Scenario.cardDragTime {
                    phase = .decelerating(speed: Scenario.cardDragSpeed)
                }
            case .decelerating(let speed):
                let next = speed * CGFloat(pow(0.998, elapsed * 1_000))
                move(by: direction * (speed + next) / 2 * CGFloat(elapsed), largest: largest)
                let isAtEnd =
                    (direction > 0 && scroll.contentOffset.x >= largest)
                    || (direction < 0 && scroll.contentOffset.x <= 0)
                guard next < 20 || isAtEnd else {
                    phase = .decelerating(speed: next)
                    return
                }
                lift(at: time)
                direction = -direction
            }
        }

        private func lift(at time: CFTimeInterval) {
            card.touchUp()
            phase = .resting(since: time)
        }

        /// Stops counting and returns what the drags showed.
        func finish() -> CardDrags {
            isCounting = false
            card.touchUp()
            return drags
        }

        private func move(by distance: CGFloat, largest: CGFloat) {
            place(at: min(max(0, card.scrollView.contentOffset.x + distance), largest))
        }

        private func place(at offset: CGFloat) {
            let scale = max(1, card.traitCollection.displayScale)
            card.scrollView.contentOffset.x = (offset * scale).rounded() / scale
        }

        /// Counts how the view shows the card's code in the commit that just ended, once the first
        /// drag started.
        func countCommit() {
            guard isCounting, let isCovered = surface.tilesCoverContent(of: card) else {
                return
            }
            drags.frames += 1
            drags.uncoveredFrames += isCovered ? 0 : 1
            drags.peakFootprintMegabytes = max(
                drags.peakFootprintMegabytes,
                Footprint()?.megabytes ?? 0
            )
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

    /// The device's thermal state and Low Power Mode when a run started to measure and when it
    /// ended.
    ///
    /// The system can slow the device as its thermal state rises and in Low Power Mode, so compare
    /// runs only when they started and ended in the same states.
    struct DeviceConditions: Encodable {
        var start: Reading
        var end: Reading

        struct Reading: Encodable {
            /// The case of `ProcessInfo.ThermalState`, from `nominal` to `critical`.
            var thermalState: String

            var isLowPowerModeEnabled: Bool

            init() {
                let info = ProcessInfo.processInfo
                switch info.thermalState {
                case .nominal: thermalState = "nominal"
                case .fair: thermalState = "fair"
                case .serious: thermalState = "serious"
                case .critical: thermalState = "critical"
                @unknown default: thermalState = "unknown"
                }
                isLowPowerModeEnabled = info.isLowPowerModeEnabled
            }
        }
    }

    /// A change of the document's width or text size, and how long the document took to follow it.
    private struct Relayout {
        /// When the change came, as `CACurrentMediaTime()` returns it.
        var start: CFTimeInterval

        /// The time until a UI update first committed with every visible row showing the change,
        /// or `nil` before then.
        var visibleMilliseconds: Double?

        /// The time until the whole document was laid out again, or `nil` before then and if
        /// another change came first.
        var wholeMilliseconds: Double?
    }

    /// The median and longest times of a run's changes of width or text size.
    private struct RelayoutTimes: Encodable {
        var changes: Int

        /// The changes that the screen did not show, or that did not lay out the whole document,
        /// before the next change or the end of the run.
        var unfinished: Int

        var medianVisibleMilliseconds: Double?
        var longestVisibleMilliseconds: Double?
        var medianWholeMilliseconds: Double?
        var longestWholeMilliseconds: Double?

        init(_ relayouts: [Relayout]) {
            changes = relayouts.count
            unfinished = relayouts.count {
                $0.visibleMilliseconds == nil || $0.wholeMilliseconds == nil
            }
            let visible = relayouts.compactMap(\.visibleMilliseconds).sorted()
            let whole = relayouts.compactMap(\.wholeMilliseconds).sorted()
            medianVisibleMilliseconds = visible.isEmpty ? nil : visible[visible.count / 2]
            longestVisibleMilliseconds = visible.last
            medianWholeMilliseconds = whole.isEmpty ? nil : whole[whole.count / 2]
            longestWholeMilliseconds = whole.last
        }
    }

    private struct ColorLag: Encodable {
        var medianMilliseconds: Double
        var longestMilliseconds: Double
    }

    static var deviceName: String {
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
