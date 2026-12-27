import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

/// Colors the first word of every line, and leaves the code of the language `plain` alone.
private struct FirstWordHighlighter: MarkdownCodeHighlighter {
    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        guard code.language != "plain" else {
            return []
        }
        return code.text.split(separator: "\n").compactMap { line in
            line.firstIndex(of: " ").map {
                MarkdownCodeHighlight(range: line.startIndex..<$0, color: .red)
            }
        }
    }
}

/// Gives headings and code sizes that follow the text size, as an app with a style of its own does.
private struct ScaledStyle: ViewModifier {
    @ScaledMetric(relativeTo: .body) private var lineHeight: CGFloat = 27

    func body(content: Content) -> some View {
        content
            .font(.callout)
            .lineHeight(.exact(points: lineHeight))
            .markdownBlockSpacing(lineHeight / 2)
            .markdownCodeHighlighter(FirstWordHighlighter())
    }
}

/// Tells the environment of its place in the view tree.
private struct EnvironmentReader: UIViewRepresentable {
    let onUpdate: (EnvironmentValues) -> Void

    func makeUIView(context: Context) -> UIView { UIView() }
    func updateUIView(_: UIView, context: Context) { onUpdate(context.environment) }
}

/// A document for each kind of block that could keep an estimated height.
private enum Sample: CaseIterable, CustomTestStringConvertible {
    case table, list, code, uncoloredCode, longCode, formula, image, longText

    var testDescription: String { String(describing: self) }

    /// The Markdown, which has no block of another sample, because the views of one frame share
    /// equal blocks.
    var text: String {
        switch self {
        case .table:
            """
            | Place | Water |
            | --- | --- |
            | Upper bridge | 4 cm in the morning and 11 cm in the late afternoon of the same day |
            | Mill | It stood **below** the mark, which nobody had painted since the spring flood |
            | Lock | `level = 7`, and $\\frac{a}{b}$ of the gate was under it |
            """
        case .list:
            """
            1. The first gauge was clean, and the water stood far below it for the whole morning.
               - The mark was still there, although the paint had faded a little since the spring.
               - [x] Read the gauge
            2. The second one was wet.
            """
        case .code: Self.code(language: "swift", lines: 3)
        case .uncoloredCode: Self.code(language: "plain", lines: 3)
        case .longCode: Self.code(language: "swift", lines: 900)
        case .formula: "The level is $h = \\frac{a}{b}$ here.\n\n$$\\sum_{i=1}^{n} \\frac{h_i}{n}$$"
        case .image: "The gauge\n\n![The gauge](gauge.png)\n\nand its mark."
        case .longText:
            Array(repeating: Self.table.text + "\n\n" + Self.list.text, count: 80)
                .joined(separator: "\n\n---\n\n")
                .replacing("the", with: "each")
        }
    }

    private static func code(language: String, lines: Int) -> String {
        let line = "let level = gauge.read(at: .noon) // The water stood below the mark"
        return "```\(language)\n" + Array(repeating: line, count: lines).joined(separator: "\n")
            + "\n```"
    }
}

/// A document in the first cell that shows it, and the environment that an app reads elsewhere.
@MainActor
private final class StyledCell {
    static let width: CGFloat = 340

    let environment: EnvironmentValues
    private let window: UIWindow
    private let reader: UIWindow

    init() throws {
        window = try makeWindow()
        reader = try makeWindow()
        var environment = EnvironmentValues()
        reader.rootViewController = UIHostingController(
            rootView: EnvironmentReader { environment = $0 }.modifier(ScaledStyle())
        )
        reader.isHidden = false
        reader.layoutIfNeeded()
        environment.markdownImageRenderer = BoxRenderer()
        self.environment = environment
        window.isHidden = false
    }

    /// Measures a document in a new cell once, and then shows it at that height.
    ///
    /// - Returns: The height, which UIKit rounds up to a whole pixel or point, and the identifiers of
    ///   the layouts that the cell shows.
    func measure(_ text: String) throws -> (height: CGFloat, layouts: [ObjectIdentifier]) {
        let cell = UICollectionViewCell(
            frame: CGRect(x: 0, y: 0, width: Self.width, height: 100)
        )
        cell.contentConfiguration = UIHostingConfiguration {
            Markdown(text)
                .modifier(ScaledStyle())
                .markdownImageRenderer(BoxRenderer())
        }
        .margins(.all, 0)
        window.addSubview(cell)
        let height = cell.contentView.systemLayoutSizeFitting(
            CGSize(width: Self.width, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        ).height
        cell.frame.size.height = height
        cell.layoutIfNeeded()
        let layout = try #require(surfaces(in: cell).first?.layout)
        return (height, layout.layouts)
    }

    /// Returns a document whose every block is laid out.
    func makeLayout(_ text: String) async -> DocumentLayout {
        let document = makeDocument()
        document.update(text: text, isComplete: true)
        await document.layout.waitForLayout()
        return document.layout
    }

    /// Returns the layouts that ``Markdown`` made ahead for a document, or none if there are no
    /// such.
    func preparedLayouts(of text: String) -> [ObjectIdentifier] {
        let document = makeDocument()
        document.layout.recentBlockLayouts = .shared
        document.layout.recentCodeColors = .shared
        document.layout.synchronousBudget = .zero
        document.update(text: text, isComplete: true)
        _ = document.layout.height(forProposedWidth: Self.width)
        return document.hasLayout ? document.layout.layouts : []
    }

    private func makeDocument() -> DocumentStorage {
        let document = DocumentStorage(
            width: Self.width,
            style: SharedLayoutStyle.of(MarkdownTheme(environment: environment)).style,
            mathDelimiters: environment.markdownMathDelimiters
        )
        document.layout.codeHighlighter = environment.markdownCodeHighlighter
        document.layout.setImageRenderer(environment.imageRenderer)
        return document
    }
}

extension DocumentLayout {
    /// The identifiers of the layouts of all elements.
    fileprivate var layouts: [ObjectIdentifier] {
        allFragments().map { ObjectIdentifier($0.layout) }
    }
}

@MainActor
@Test(
    "The first measurement of a cell takes a text that was laid out ahead and lays out nothing",
    arguments: [Sample.table, .list, .code, .longCode, .formula, .image, .longText]
)
private func firstMeasurementTakesAPreparedText(sample: Sample) async throws {
    let cell = try StyledCell()
    await Markdown.prepareForDisplay(
        sample.text,
        width: StyledCell.width,
        environment: cell.environment
    )
    let prepared = cell.preparedLayouts(of: sample.text)
    let measured = try cell.measure(sample.text)
    #expect(!prepared.isEmpty)
    #expect(measured.layouts == prepared)
    let exact = await cell.makeLayout(sample.text).height
    #expect(abs(measured.height - exact) < 1)
}

/// Holds waits until the test ends them.
@MainActor
private final class HeldWaits {
    private var waits: [CheckedContinuation<Void, Never>] = []

    func wait(_: Duration) async {
        await withCheckedContinuation { waits.append($0) }
    }

    func end() {
        let ended = waits
        waits = []
        for wait in ended {
            wait.resume()
        }
    }
}

/// Lays out text ahead and shows it in documents that have no time for a layout of their own.
@MainActor
private final class PreparedTexts {
    let store: RecentBlockLayouts
    let memoryWarnings = NotificationCenter()

    /// Holds the work of the next frame.
    let frames = HeldJobs()

    /// Holds the time that each layout waits for a view.
    let lifetimes = HeldWaits()
    private let style = TextSize.standard.style
    private let codeColors = RecentCodeColors(byteLimit: 1 << 20)
    private let highlighter = CodeHighlighter(FirstWordHighlighter())

    init(byteLimit: Int = .max) {
        store = RecentBlockLayouts(
            byteLimit: byteLimit,
            notificationCenter: memoryWarnings,
            wait: lifetimes.wait,
            nextFrame: { [frames] in frames.schedule($0) }
        )
    }

    /// Lays out text ahead.
    ///
    /// - Returns: The identifiers of the layouts of its elements, which are empty if the task was
    ///   canceled.
    @discardableResult
    func prepare(_ text: String) async -> [ObjectIdentifier] {
        let layout = DocumentLayout(width: LayoutSample.width, style: style, pause: { _ in })
        layout.recentCodeColors = codeColors
        layout.highlightsLongCode = false
        layout.codeHighlighter = highlighter
        layout.setImageRenderer(ImageRenderer(BoxRenderer()))
        guard
            let prepared = await DocumentStorage.prepare(text, mathDelimiters: .all, in: layout)
        else {
            return []
        }
        store.keep(prepared)
        return layout.layouts
    }

    /// Shows text in a new document.
    func show(
        _ text: String,
        isComplete: Bool = true,
        jobs: HeldJobs = HeldJobs()
    ) -> DocumentStorage {
        let document = DocumentStorage(width: 0, style: style, schedule: jobs.schedule)
        document.layout.recentCodeColors = codeColors
        document.layout.recentBlockLayouts = store
        document.layout.codeHighlighter = highlighter
        document.layout.setImageRenderer(ImageRenderer(BoxRenderer()))
        document.layout.synchronousBudget = .zero
        document.update(text: text, isComplete: isComplete)
        _ = document.layout.height(forProposedWidth: LayoutSample.width)
        return document
    }
}

extension DocumentStorage {
    /// Whether every block has its layout, so that nothing is left for the main thread.
    fileprivate var hasLayout: Bool {
        !layout.needsFirstLayout && !layout.isHeightEstimated
    }

    /// Returns a view of the first part of the text.
    @MainActor
    fileprivate func makeView() -> MarkdownSurfaceView {
        let view = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 400)
        )
        view.layout = layout
        return view
    }
}

extension UIWindow {
    /// Shows a view on the screen.
    fileprivate func putOnScreen(_ view: UIView) {
        addSubview(view)
        isHidden = false
        view.setNeedsLayout()
        view.layoutIfNeeded()
    }
}

@MainActor
@Test(
    "A view takes every layout of a text that was laid out ahead and makes none itself",
    arguments: Sample.allCases
)
private func viewTakesEveryPreparedLayout(sample: Sample) async {
    let texts = PreparedTexts()
    let prepared = await texts.prepare(sample.text)
    let document = texts.show(sample.text)
    #expect(!prepared.isEmpty)
    #expect(document.layout.layouts == prepared)
}

@MainActor
@Test("A text that was laid out ahead waits until the frame after a view in a window showed it")
func preparedTextWaitsUntilAViewShowsIt() async throws {
    let texts = PreparedTexts()
    let text = Sample.longText.text
    await texts.prepare(text)
    #expect(texts.show(text).hasLayout)
    texts.frames.startNext()
    let document = texts.show(text)
    #expect(document.hasLayout)
    let view = document.makeView()
    view.layoutIfNeeded()
    texts.frames.startNext()
    #expect(texts.show(text).hasLayout)
    let window = try makeWindow()
    view.isHidden = true
    window.putOnScreen(view)
    texts.frames.startNext()
    #expect(texts.show(text).hasLayout)
    view.isHidden = false
    window.putOnScreen(view)
    #expect(texts.show(text).hasLayout)
    texts.frames.startNext()
    #expect(!texts.show(text).hasLayout)
    #expect(texts.store.byteCount == 0)
}

@MainActor
@Test("A text goes on waiting if the view that took it shows another text on screen")
func preparedTextOutlastsAViewThatShowsAnother() async throws {
    let texts = PreparedTexts()
    let text = Sample.longText.text
    await texts.prepare(text)
    let document = texts.show(text)
    document.update(text: "The water stood low.", isComplete: true)
    let window = try makeWindow()
    window.putOnScreen(document.makeView())
    texts.frames.startNext()
    #expect(texts.show(text).hasLayout)
}

@MainActor
@Test(
    "A view that turns while a prepared text waits lays the text out itself",
    arguments: [false, true]
)
func viewAtAnotherWidthTakesNoPreparedLayout(isOnScreen: Bool) async throws {
    let texts = PreparedTexts()
    let text = Sample.longText.text
    let prepared = await texts.prepare(text)
    let jobs = HeldJobs()
    let document = texts.show(text, jobs: jobs)
    let layout = document.layout
    let view = document.makeView()
    let window = try makeWindow()
    if isOnScreen {
        window.putOnScreen(view)
    }
    #expect(layout.layouts == prepared)
    layout.estimatesNewWidths = true
    layout.keepHeightsOffScreen()
    let width = LayoutSample.width * 2
    _ = layout.height(forProposedWidth: width)
    layout.setWidth(width)
    view.frame.size.width = width
    window.putOnScreen(view)
    #expect(!layout.layouts.isEmpty)
    #expect(Set(layout.layouts).isDisjoint(with: prepared))
    #expect(texts.show(text).layout.layouts == prepared)

    layout.updateHeightsOffScreen()
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let exact = DocumentStorage(width: width, style: TextSize.standard.style)
    exact.update(text: text, isComplete: true)
    await exact.layout.waitForLayout()
    #expect(abs(layout.height - exact.layout.height) < 1)
    #expect(Set(layout.layouts).isDisjoint(with: prepared))
}

@MainActor
@Test("Two views that share a text each change their own task boxes")
func viewsOfAPreparedTextEditItAlone() async {
    let texts = PreparedTexts()
    let text = "- [ ] Read the gauge\n- [ ] Write it down\n\nThe water was low."
    await texts.prepare(text)
    let edited = text.replacing("[ ] Read", with: "[x] Read")
    for view in [texts.show(text), texts.show(text)] {
        let resets = view.layout.resets
        view.update(text: edited, isComplete: true)
        #expect(view.layout.resets == resets)
        #expect(view.layout.isHeightEstimated)
    }
}

@MainActor
@Test("A text that still grows does not take the layout of a finished one")
func growingTextTakesNoPreparedLayout() async {
    let texts = PreparedTexts()
    await texts.prepare(Sample.table.text)
    #expect(!texts.show(Sample.table.text, isComplete: false).hasLayout)
    #expect(texts.show(Sample.table.text).hasLayout)
}

@MainActor
@Test("The oldest texts go once the texts that wait for a view take too much memory")
func waitingTextsKeepToTheirLimit() async {
    let samples = [Sample.table, .list, .formula].map(\.text)
    let sizes = PreparedTexts()
    var sums: [Int] = []
    for sample in samples {
        await sizes.prepare(sample)
        sums.append(sizes.store.byteCount)
    }
    let texts = PreparedTexts(byteLimit: sums[2] - 1)
    for sample in samples {
        await texts.prepare(sample)
    }
    #expect(texts.store.byteCount == sums[2] - sums[0])
    #expect(samples.map { texts.show($0).hasLayout } == [false, true, true])
}

@MainActor
@Test("A text goes when no view takes it in time, and a memory warning drops all texts")
func waitingTextsGo() async {
    let texts = PreparedTexts()
    await texts.prepare(Sample.table.text)
    while texts.store.byteCount > 0 {
        texts.lifetimes.end()
        await Task.yield()
    }
    #expect(!texts.show(Sample.table.text).hasLayout)
    await texts.prepare(Sample.list.text)
    texts.memoryWarnings.post(
        name: UIApplication.didReceiveMemoryWarningNotification,
        object: nil
    )
    #expect(texts.store.byteCount == 0)
}

@MainActor
@Test("A canceled task keeps no text")
func canceledTaskKeepsNoText() async {
    let texts = PreparedTexts()
    let task = Task { await texts.prepare(Sample.longText.text) }
    task.cancel()
    #expect(await task.value.isEmpty)
    #expect(texts.store.byteCount == 0)
}
