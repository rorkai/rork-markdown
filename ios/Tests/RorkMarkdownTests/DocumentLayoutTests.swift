import CoreGraphics
import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

private let mixedDocument = TestDocument([
    .heading(1, [.text("Release notes")]),
    .paragraph([
        .text("The build now "), .strong([.text("caches")]), .text(" its inputs. See "),
        .link("https://example.com/notes", [.text("the notes")]), .text(" for details."),
    ]),
    .list(
        TestList(items: (1...12).map { (nil, [.paragraph([.text("Step \($0) of the guide")])]) })
    ),
    .list(
        TestList(
            isOrdered: true,
            items: (1...11).map { (nil, [.paragraph([.text("Numbered item \($0)")])]) }
        )
    ),
    .list(
        TestList(
            isLoose: true,
            items: [
                (
                    nil,
                    [.paragraph([.text("Loose first")]), .paragraph([.text("Second paragraph")])]
                ),
                (true, [.paragraph([.text("Done task")])]),
            ]
        )
    ),
    .code(info: "swift", lines: (1...70).map { "let value\($0) = scale(\($0), by: 2)" }),
    .quote([.paragraph([.text("A quoted line that wraps onto a second line at this width.")])]),
    .table(
        (0..<6).map { row in
            (0..<3).map { column in [.text(row == 0 ? "Head \(column)" : "Cell \(row).\(column)")] }
        }
    ),
    .paragraph([.text("日本語の文章は、行の折り返しが単語の区切りではなく文字の単位で行われます。")]),
    .paragraph([.text("မြန်မာဘာသာစကားသည် အပေါ်နှင့်အောက်သို့ ရောက်သော အက္ခရာများ ပါဝင်သည်။")]),
])

@MainActor
private func lines(of layout: DocumentLayout) -> [CGFloat] {
    layout.allFragments().flatMap { fragment in
        fragment.layout.lines.map { fragment.top + $0.baseline }
    }
}

/// Holds the work that a document schedules for the next frame until a test runs it.
@MainActor
final class Frames {
    private var waiting: [@MainActor () -> Void] = []
    private var workWaiters: [CheckedContinuation<Void, Never>] = []

    var scheduled: Int {
        waiting.count
    }

    func schedule(_ work: @escaping @MainActor () -> Void) {
        waiting.append(work)
        let waiters = workWaiters
        workWaiters.removeAll()
        for waiter in waiters {
            waiter.resume()
        }
    }

    func run() {
        let work = waiting
        waiting = []
        for step in work {
            step()
        }
    }

    /// Returns once work waits for the next frame.
    func held() async {
        guard waiting.isEmpty else {
            return
        }
        await withCheckedContinuation { workWaiters.append($0) }
    }
}

extension DocumentLayout {
    /// Returns once the document reports its next change, even if that change shows nothing new.
    ///
    /// Call it in the turn of the main actor that starts the work, so that no change comes before
    /// it. A test that counts turns instead can fail on a busy machine, because work on another
    /// thread can take any number of them.
    func nextChange() async {
        await withCheckedContinuation { waiter in
            onChange = { _ in
                self.onChange = nil
                waiter.resume()
            }
        }
    }
}

/// Holds the start of each layout job until the test lets it run.
@MainActor
final class HeldJobs {
    private var starts: [@MainActor @Sendable () -> Void] = []
    private var holdWaiters: [CheckedContinuation<Void, Never>] = []
    var isHolding: Bool

    init(isHolding: Bool = true) {
        self.isHolding = isHolding
    }

    func schedule(_ start: @escaping @MainActor @Sendable () -> Void) {
        if isHolding {
            starts.append(start)
            let waiters = holdWaiters
            holdWaiters.removeAll()
            for waiter in waiters {
                waiter.resume()
            }
        } else {
            Task { start() }
        }
    }

    /// Whether a job waits to start.
    var isHoldingAJob: Bool {
        !starts.isEmpty
    }

    func startNext() {
        if !starts.isEmpty {
            starts.removeFirst()()
        }
    }

    /// The number of job starts that wait to run.
    var heldCount: Int {
        starts.count
    }

    /// Starts the job that waits at a position, counted from the first.
    func start(at index: Int) {
        starts.remove(at: index)()
    }

    /// Returns once a job start waits to run.
    func held() async {
        guard starts.isEmpty else {
            return
        }
        await withCheckedContinuation { holdWaiters.append($0) }
    }
}

/// Returns the layout of a document before a job has laid out any of it.
@MainActor
func makePendingLayout(
    _ document: TestDocument,
    width: CGFloat = LayoutSample.width,
    style: LayoutStyle = TextSize.standard.style,
    jobs: HeldJobs? = nil
) -> DocumentLayout {
    let layout =
        if let jobs {
            DocumentLayout(width: width, style: style, schedule: jobs.schedule)
        } else {
            DocumentLayout(width: width, style: style)
        }
    layout.show(document)
    return layout
}

@MainActor
private func makeLayoutAtOnce(
    _ document: TestDocument,
    width: CGFloat = LayoutSample.width,
    style: LayoutStyle = TextSize.standard.style
) async -> DocumentLayout {
    let layout = makePendingLayout(document, width: width, style: style)
    await layout.waitForLayout()
    return layout
}

@MainActor
@Test(
    "A document that streams in a few characters at a time puts every line where a document laid out at once does",
    arguments: [1, 4]
)
func streamedDocumentMatchesWholeDocument(patchesPerJob: Int) async {
    let streamed = DocumentLayout(width: LayoutSample.width, style: TextSize.standard.style)
    let stream = StreamedDocument(mixedDocument)
    var step = 0
    while !stream.isComplete {
        streamed.show(stream, upTo: stream.length + 23)
        step += 1
        if step % patchesPerJob == 0 {
            await streamed.waitForLayout()
        }
    }
    await streamed.waitForLayout()
    let whole = await makeLayoutAtOnce(mixedDocument)
    #expect(streamed.allFragments().map(\.layout.text) == whole.allFragments().map(\.layout.text))
    let streamedLines = lines(of: streamed)
    let wholeLines = lines(of: whole)
    #expect(streamedLines.count == wholeLines.count)
    let largestDifference = zip(streamedLines, wholeLines).map { abs($0 - $1) }.max() ?? 0
    #expect(largestDifference < 0.01, "A streamed line sits \(largestDifference) points off.")
    #expect(abs(streamed.height - whole.height) < 0.01)
}

/// A list under an opening paragraph, before and after the opening grows to several lines.
private func listUnderGrowingOpening() -> (short: TestDocument, long: TestDocument) {
    let items = TestList(items: (1...30).map { (nil, [.paragraph([.text("Item number \($0)")])]) })
    let short = TestDocument([.paragraph([.text("Short opening.")]), .list(items)])
    let long = TestDocument([
        .paragraph([.text(String(repeating: "A much longer opening that wraps. ", count: 8))]),
        .list(items),
    ])
    return (short, long)
}

@MainActor
@Test("A block that grows above the anchor reports how far the content at the anchor moved")
func growthAboveAnchorMovesIt() async throws {
    let (short, long) = listUnderGrowingOpening()
    let layout = await makeLayoutAtOnce(short)
    let anchored = try #require(
        layout.allFragments().first { $0.layout.text.hasSuffix("Item number 20") }
    )
    layout.anchor = anchored.top + 3
    var shifts: [CGFloat] = []
    layout.onChange = { shifts.append($0) }
    layout.update(from: short, to: long)
    await layout.waitForLayout()
    let moved = try #require(
        layout.allFragments().first { $0.layout.text.hasSuffix("Item number 20") }
    )
    #expect(moved.top > anchored.top)
    #expect(shifts.reduce(0, +) == moved.top - anchored.top)
}

@MainActor
@Test("A view gets no anchor shift after the view that set the anchor stops showing the document")
func anchorOfARemovedViewMovesNoOtherView() async throws {
    let (short, long) = listUnderGrowingOpening()
    let layout = await makeLayoutAtOnce(short)
    let anchored = try #require(
        layout.allFragments().first { $0.layout.text.hasSuffix("Item number 20") }
    )
    let staying = UIView()
    let leaving = UIView()
    var stayingShifts: [CGFloat] = []
    var shifts: [CGFloat] = []
    layout.addChangeObserver(staying) { stayingShifts.append($0) }
    layout.addChangeObserver(leaving) { _ in }
    layout.anchor = anchored.top + 3
    layout.anchorOwner = leaving
    layout.removeChangeObserver(leaving)
    layout.onChange = { shifts.append($0) }

    layout.update(from: short, to: long)
    await layout.waitForLayout()

    #expect(shifts.contains { $0 != 0 })
    #expect(!stayingShifts.isEmpty)
    #expect(stayingShifts.allSatisfy { $0 == 0 })
}

@MainActor
@Test("Two views of a long list keep the items that one of them shows until the job lays it out")
func twoViewsOfALongListKeepTheItemsOneShows() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    let window = try makeWindow()
    let top = UIView()
    let deep = UIView()
    window.addSubview(top)
    window.addSubview(deep)
    var changes = 0
    layout.addChangeObserver(top) { _ in changes += 1 }
    layout.addChangeObserver(deep) { _ in }
    let topArea: Range<CGFloat> = 0..<300
    let deepArea: Range<CGFloat> = 6_000..<6_300

    for _ in 0..<3 {
        for area in [topArea, deepArea] where layout.needsLayout(in: area) {
            layout.ensureLayout(in: area)
        }
    }

    #expect(!layout.needsLayout(in: topArea))
    #expect(changes == 1)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    #expect(!layout.needsLayout(in: deepArea))
    let whole = await makeLayoutAtOnce(document)
    #expect(lines(of: layout) == lines(of: whole))
}

@MainActor
@Test("A view outside a window leaves the items of a long list to the view that shows it")
func viewOutsideAWindowLeavesTheItemsToTheShownView() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    let window = try makeWindow()
    let shown = UIView()
    let measuring = UIView()
    window.addSubview(shown)
    layout.addChangeObserver(shown) { _ in }
    layout.addChangeObserver(measuring) { _ in }
    let deepArea: Range<CGFloat> = 6_000..<6_300

    layout.ensureLayout(in: 0..<300)
    layout.ensureLayout(in: deepArea)

    #expect(!layout.needsLayout(in: deepArea))
}

@MainActor
@Test(
    "The first screen of a long list shows its visible items at once and keeps them when the rest arrive",
    arguments: [false, true]
)
func firstScreenKeepsItsFragments(afterTheJobStarts: Bool) async throws {
    let document = TestDocument([
        .paragraph([.text("An opening line.")]),
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) })),
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    if afterTheJobStarts {
        jobs.startNext()
    }
    try #require(layout.needsFirstLayout)
    layout.ensureLayout(in: 0..<300)
    jobs.isHolding = false
    jobs.startNext()
    let firstScreen = layout.allFragments()
    let bottom = try #require(firstScreen.last.map { $0.top + $0.layout.height })
    #expect(bottom >= 300)
    #expect(firstScreen.count < 50)
    await layout.waitForLayout()
    #expect(
        layout.allFragments().prefix(firstScreen.count).map(\.serial) == firstScreen.map(\.serial)
    )
    let whole = await makeLayoutAtOnce(document)
    #expect(layout.allFragments().map(\.layout.text) == whole.allFragments().map(\.layout.text))
    #expect(lines(of: layout) == lines(of: whole))
    #expect(layout.height == whole.height)
}

@MainActor
@Test("A first screen deep inside a long list lays out only the items near it")
func firstScreenDeepInsideABlockStartsNearIt() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let layout = makePendingLayout(document)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 6_000..<6_300)
    let firstScreen = layout.allFragments()
    let first = try #require(firstScreen.first)
    let last = try #require(firstScreen.last)
    #expect(firstScreen.count < 50)
    #expect(first.top <= 6_000)
    #expect(last.top + last.layout.height >= 6_300)
    await layout.waitForLayout()
    let whole = await makeLayoutAtOnce(document)
    #expect(lines(of: layout) == lines(of: whole))
    #expect(layout.height == whole.height)
}

@MainActor
@Test("A document waits for its heights until the items above the visible area are laid out")
func documentWaitsForHeightsAboveTheVisibleArea() async throws {
    let jobs = HeldJobs()
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: (layout.height - 300)..<(layout.height + 2_000))
    let fragments = layout.allFragments()
    try #require(fragments.count < 100)
    try #require(fragments.last?.layout.text.contains("Item number 400") == true)
    #expect(layout.awaitsHeightsForWidth)

    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    #expect(!layout.awaitsHeightsForWidth)

    jobs.isHolding = true
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    layout.setStyle(style)
    #expect(layout.awaitsHeightsForWidth)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    #expect(!layout.awaitsHeightsForWidth)
    layout.waitForBlocks(of: "The gauge was clean at the visit.")
    #expect(layout.awaitsHeightsForWidth)
}

@MainActor
@Test(
    "A scroll that reaches items the job has not laid out yet shows them at once",
    arguments: [200..<900, 6_000..<6_300] as [Range<CGFloat>]
)
func scrollBeforeTheJobShowsTheItemsItReaches(to visible: Range<CGFloat>) async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<300)
    try #require(layout.needsLayout(in: visible))
    layout.ensureLayout(in: visible)
    #expect(!layout.needsLayout(in: visible))
    let area = CGRect(x: 0, y: visible.lowerBound, width: LayoutSample.width, height: 1)
    let first = try #require(layout.fragments(in: area).first)
    let last = try #require(layout.allFragments().last)
    #expect(first.top <= visible.lowerBound)
    #expect(last.top + last.layout.height >= visible.upperBound)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let whole = await makeLayoutAtOnce(document)
    #expect(lines(of: layout) == lines(of: whole))
    #expect(layout.height == whole.height)
}

@MainActor
@Test("A scroll back above the items that a scroll laid out keeps the reader's place")
func scrollBackAboveLaidOutItemsKeepsThePlace() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<300)
    layout.anchor = 6_000
    layout.ensureLayout(in: 6_000..<6_300)
    var shifts: [CGFloat] = []
    layout.onChange = { shifts.append($0) }
    layout.anchor = 2_000
    try #require(layout.needsLayout(in: 2_000..<2_300))
    layout.ensureLayout(in: 2_000..<2_300)
    #expect(shifts.allSatisfy { abs($0) < 1 }, "The content at the anchor moved by \(shifts).")
    let area = CGRect(x: 0, y: 2_000, width: LayoutSample.width, height: 300)
    #expect(!layout.fragments(in: area).isEmpty)
}

@MainActor
@Test("A scroll just above the items that a scroll laid out keeps their text in place")
func scrollJustAboveLaidOutItemsKeepsTheirText() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<300)
    layout.anchor = 6_000
    layout.ensureLayout(in: 6_000..<6_300)
    let firstTop = try #require(layout.allFragments().first).top
    let area = CGRect(x: 0, y: firstTop + 100, width: LayoutSample.width, height: 1)
    let before = try #require(layout.fragments(in: area).first)
    var shift: CGFloat = 0
    layout.onChange = { shift += $0 }
    let visible = (firstTop - 5)..<(firstTop + 295)
    layout.anchor = visible.lowerBound
    try #require(layout.needsLayout(in: visible))
    layout.ensureLayout(in: visible)
    let after = try #require(layout.allFragments().first { $0.layout.text == before.layout.text })
    #expect(
        abs(after.top - shift - before.top) < 1,
        "The text moved from \(before.top) to \(after.top) and the document reported \(shift)."
    )
}

@MainActor
@Test("A short scroll down within the items that a scroll laid out keeps those items")
func shortScrollWithinLaidOutItemsKeepsThem() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<300)
    layout.anchor = 6_000
    layout.ensureLayout(in: 6_000..<6_300)
    let firstTop = try #require(layout.allFragments().first).top
    let area = CGRect(x: 0, y: firstTop + 100, width: LayoutSample.width, height: 1)
    let before = try #require(layout.fragments(in: area).first)
    let visible = (firstTop + 10)..<(firstTop + 400)
    layout.anchor = visible.lowerBound
    try #require(layout.needsLayout(in: visible))
    layout.ensureLayout(in: visible)
    let after = try #require(layout.fragments(in: area).first)
    #expect(after.serial == before.serial, "\(after.layout.text) replaced \(before.layout.text).")
}

@MainActor
@Test("A list that new text shortens lays out after a scroll laid out items deep inside it")
func shortenedListLaysOutAfterDeepScroll() async throws {
    let long = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let short = TestDocument([
        .list(TestList(items: (1...10).map { (nil, [.paragraph([.text("Entry \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(long, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<300)
    layout.anchor = 6_000
    layout.ensureLayout(in: 6_000..<6_300)
    layout.update(from: long, to: short)
    layout.anchor = 0
    layout.ensureLayout(in: 0..<300)
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 300)
    let texts = layout.fragments(in: area).map(\.layout.text)
    #expect(texts.first?.contains("Entry 1") == true, "The document shows \(texts).")
}

@MainActor
@Test("A scroll to a paragraph too long to lay out within a frame reports no change until the job")
func scrollToLongParagraphReportsNoChange() async throws {
    let long = String(repeating: "A sentence that keeps the paragraph going. ", count: 200)
    let document = TestDocument([
        .paragraph([.text("Short opening.")]), .paragraph([.text(long)]),
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<100)
    var changes = 0
    layout.onChange = { _ in changes += 1 }
    try #require(layout.needsLayout(in: 200..<500))
    layout.ensureLayout(in: 200..<500)
    #expect(changes == 0)
}

@MainActor
@Test("A document lays out again when its width changes")
func newWidthLaysOutAgain() async {
    let layout = await makeLayoutAtOnce(mixedDocument)
    layout.setWidth(LayoutSample.width / 2)
    await layout.waitForLayout()
    let narrow = await makeLayoutAtOnce(mixedDocument, width: LayoutSample.width / 2)
    #expect(lines(of: layout) == lines(of: narrow))
    #expect(layout.height == narrow.height)
}

@MainActor
@Test("A document measured at another width before a view draws it lays out its first screen anew")
func firstScreenUsesTheDrawnWidth() async throws {
    let document = TestDocument(
        (1...6).map { .paragraph([.text("Paragraph \($0) wraps onto more lines when narrow.")]) }
    )
    let jobs = HeldJobs()
    jobs.isHolding = false
    let layout = makePendingLayout(document, width: 76, jobs: jobs)
    await layout.waitForLayout()
    jobs.isHolding = true
    layout.setWidth(LayoutSample.width)
    try #require(layout.needsFirstLayout)
    layout.ensureLayout(in: 0..<300)
    let firstScreen = lines(of: layout)
    let whole = await makeLayoutAtOnce(document)
    #expect(!firstScreen.isEmpty)
    #expect(firstScreen == Array(lines(of: whole).prefix(firstScreen.count)))
}

@MainActor
@Test("A document that a view drew keeps its layout when a parent measures it at another width")
func drawnDocumentKeepsLayoutAtProposedWidth() async {
    let document = TestDocument(
        (1...6).map { .paragraph([.text("Paragraph \($0) wraps onto more lines when narrow.")]) }
    )
    let jobs = HeldJobs()
    jobs.isHolding = false
    let layout = makePendingLayout(document, jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    let serials = layout.allFragments().map(\.serial)
    let height = layout.height
    jobs.isHolding = true
    #expect(layout.height(forProposedWidth: 76) == height)
    #expect(layout.width == LayoutSample.width)
    #expect(!jobs.isHoldingAJob)
    #expect(layout.allFragments().map(\.serial) == serials)
}

@MainActor
@Test("A drawn document that estimates new widths takes the height it answered and keeps the place")
func drawnDocumentEstimatesItsHeightAtANewWidth() async throws {
    let jobs = HeldJobs()
    let (layout, visible) = await drawnLongDocument(jobs: jobs)
    let fragment = try #require(layout.allFragments().first { $0.top > visible.lowerBound })
    layout.anchor = fragment.top + fragment.layout.height / 2
    layout.estimatesNewWidths = true
    let height = layout.height(forProposedWidth: 150)
    #expect(layout.width == LayoutSample.width)

    layout.setWidth(150)
    #expect(abs(layout.height - height) < 1)
    layout.ensureLayout(in: layout.anchor..<(layout.anchor + 600), followsAnchor: true)
    func fragmentAtPlace() -> LayoutFragmentID? {
        layout.fragments(in: CGRect(x: 0, y: layout.anchor, width: 1, height: 1)).first?.id
    }
    #expect(fragmentAtPlace() == fragment.id)

    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    #expect(fragmentAtPlace() == fragment.id)
}

/// Where the anchor is in a paragraph with several lines, or above it.
private enum AnchorPlace: CaseIterable {
    case aboveParagraph
    case inMiddleLine
    case inLastLine

    /// Returns the distance of the place below the top of the paragraph.
    func distance(in paragraph: any LayoutFragment) -> CGFloat {
        let lines = paragraph.lines
        return switch self {
        case .aboveParagraph: -4
        case .inMiddleLine: lines[lines.count / 2].bounds.midY
        case .inLastLine: lines[lines.count - 1].bounds.midY
        }
    }
}

/// The reader reads on from the first line that starts below the anchor, or from the text after the
/// paragraph if none does.
@MainActor
@Test(
    "A new width keeps the line below the anchor in place once its paragraph has its exact height",
    arguments: AnchorPlace.allCases
)
private func newWidthKeepsTheLineBelowTheAnchor(place: AnchorPlace) async throws {
    let sentence = "A sentence that takes other lines at another width. "
    let text = [TestBlock.paragraph([.text(String(repeating: sentence, count: 20))])]
    let jobs = HeldJobs()
    jobs.isHolding = false
    let layout = makePendingLayout(TestDocument(text + text + text), jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    let wide = layout.allFragments()[1]
    let distance = place.distance(in: wide.layout)
    let line = wide.layout.lines.firstIndex { $0.bounds.minY >= distance }
    let lineStart = line.map { wide.layout.start(ofLine: $0) }
    func textTop(in paragraph: PlacedFragment) -> CGFloat {
        lineStart.map { layout.text(of: paragraph).caretRect(at: $0).minY }
            ?? paragraph.layout.height
    }
    let wideTop = textTop(in: wide)
    let anchor = wide.top + distance
    ensureLayoutAsAView(layout, in: anchor..<(anchor + 400))
    jobs.isHolding = true
    layout.estimatesNewWidths = true

    layout.setWidth(150)
    layout.ensureLayout(in: layout.anchor..<(layout.anchor + 400), followsAnchor: true)
    let narrow = try #require(layout.allFragments().first { $0.id == wide.id })
    try #require(narrow.layout.height > wide.layout.height * 1.5)
    let newDistance = narrow.top + textTop(in: narrow) - layout.anchor
    #expect(abs(newDistance - (wideTop - distance)) < 1)
}

/// The caret of a line starts below the ink that reaches into it from above, its box does not.
@MainActor
@Test("A new width keeps a line in place whose upper neighbor had ink that reached into it")
func newWidthKeepsALineBelowLowInk() async throws {
    let lowMarks = String(repeating: "\u{0331}", count: 6)
    let sentence = "Words before a g\(lowMarks) with low marks go on in the same line. "
    let paragraph = TestBlock.paragraph([.text(String(repeating: sentence, count: 20))])
    let document = TestDocument([paragraph, paragraph])
    let narrowLayout = makePendingLayout(document, width: 150)
    await narrowLayout.waitForLayout()
    let narrow = narrowLayout.allFragments()[1].layout
    let layout = makePendingLayout(document)
    await layout.waitForLayout()
    layout.didDraw()
    let wide = layout.allFragments()[1]
    func newLine(ofLine line: Int) -> Int {
        let start = wide.layout.start(ofLine: line)
        return narrow.lines.indices.last { narrow.start(ofLine: $0) <= start } ?? 0
    }
    func reach(intoLine line: Int, of layout: any LayoutFragment) -> CGFloat {
        layout.heights(ofLine: line).lowerBound - layout.lines[line].bounds.minY
    }
    let line = try #require(
        wide.layout.lines.indices.first {
            reach(intoLine: $0, of: wide.layout) > 2
                && reach(intoLine: newLine(ofLine: $0), of: narrow) < 1
        }
    )
    let anchor = wide.top + wide.layout.lines[line].bounds.minY
    ensureLayoutAsAView(layout, in: anchor..<(anchor + 400))
    layout.estimatesNewWidths = true

    layout.setWidth(150)
    layout.ensureLayout(in: layout.anchor..<(layout.anchor + 400), followsAnchor: true)
    let top = try #require(layout.allFragments().first { $0.id == wide.id }).top
    let moved = top + narrow.lines[newLine(ofLine: line)].bounds.minY - layout.anchor
    #expect(abs(moved) < 1, "The line moved by \(moved)")
}

/// The words after the formula get a shorter line of their own at the smaller width.
@MainActor
@Test("A reader in the last line of a paragraph is back at their place after a second new width")
func readerInTheLastLineIsBackAfterASecondNewWidth() async throws {
    let words = String(repeating: "Words that fill the lines above it. ", count: 9)
    let paragraph = words + "\\\nHere $\\dfrac{\\dfrac{a}{b}}{\\dfrac{c}{d}}$ and a few words more"
    let document = TestDocument(
        markdown: [paragraph, paragraph, paragraph].joined(separator: "\n\n"),
        mathDelimiters: .dollar
    )
    let layout = makePendingLayout(document)
    await layout.waitForLayout()
    layout.didDraw()
    let wide = layout.allFragments()[1]
    let lastLine = try #require(wide.layout.lines.last).bounds
    let anchor = wide.top + lastLine.minY + 10
    ensureLayoutAsAView(layout, in: anchor..<(anchor + 400))
    layout.estimatesNewWidths = true

    layout.setWidth(150)
    layout.ensureLayout(in: layout.anchor..<(layout.anchor + 400), followsAnchor: true)
    await layout.waitForLayout()
    let narrow = try #require(layout.allFragments().first { $0.id == wide.id })
    try #require(narrow.layout.lines.last!.bounds.height < lastLine.height - 20)
    layout.setWidth(LayoutSample.width)
    layout.ensureLayout(in: layout.anchor..<(layout.anchor + 400), followsAnchor: true)
    await layout.waitForLayout()
    let moved = layout.anchor - anchor
    #expect(abs(moved) < 1, "The anchor moved by \(moved)")
}

/// The paragraph is too long to lay out within a frame, so it keeps its earlier layout until a job
/// has the new one.
@MainActor
@Test("A new text size that comes with two new widths keeps the reader's line in place")
func newTextSizeWithTwoNewWidthsKeepsTheLine() async throws {
    let sentence = "A sentence that takes other lines in another size. "
    let jobs = HeldJobs()
    jobs.isHolding = false
    let long = String(repeating: sentence, count: 60)
    let layout = makePendingLayout(TestDocument.paragraph(long), jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    let small = layout.allFragments()[0].layout
    let line = small.lines.count / 2
    let start = small.start(ofLine: line)
    let anchor = small.lines[line].bounds.minY
    ensureLayoutAsAView(layout, in: anchor..<(anchor + 400))
    jobs.isHolding = true
    layout.estimatesNewWidths = true

    layout.setStyle(TextSize.largest.style)
    layout.setWidth(150)
    layout.setWidth(LayoutSample.width)
    jobs.isHolding = false
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    await layout.waitForLayout()
    let large = layout.allFragments()[0]
    try #require(large.layout.height > small.height * 1.5)
    let newLine = try #require(
        large.layout.lines.indices.last { large.layout.start(ofLine: $0) <= start }
    )
    let moved = large.top + large.layout.lines[newLine].bounds.minY - layout.anchor
    #expect(abs(moved) < 1, "The line moved by \(moved)")
}

/// A scroll view rounds its offset to pixels, so the anchor can come back a little off its place.
@MainActor
@Test("A rounded offset keeps the reader's line while its paragraph waits for a job")
func roundedOffsetKeepsTheLineOfAWaitingParagraph() async throws {
    let sentence = "A sentence that takes other lines at another width. "
    let jobs = HeldJobs()
    jobs.isHolding = false
    let long = String(repeating: sentence, count: 60)
    let layout = makePendingLayout(TestDocument.paragraph(long), jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    let wide = layout.allFragments()[0].layout
    let line = wide.lines.count / 2
    let start = wide.start(ofLine: line)
    let anchor = wide.lines[line].bounds.minY
    ensureLayoutAsAView(layout, in: anchor..<(anchor + 400))
    jobs.isHolding = true
    layout.estimatesNewWidths = true

    layout.setWidth(150)
    layout.anchor += 1.0 / 3
    jobs.isHolding = false
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    await layout.waitForLayout()
    let narrow = layout.allFragments()[0]
    let newLine = try #require(
        narrow.layout.lines.indices.last { narrow.layout.start(ofLine: $0) <= start }
    )
    let moved = narrow.top + narrow.layout.lines[newLine].bounds.minY - layout.anchor
    #expect(abs(moved) < 1, "The line moved by \(moved)")
}

/// A finger can move a list by less than a point between two frames of a turn.
///
/// A paragraph of 80 sentences keeps its earlier layout until a job has the new one, after all of
/// the widths.
@MainActor
@Test(
    "Many small scrolls between new widths choose another line as one long scroll does",
    arguments: [(sentences: 20, turns: 40), (sentences: 80, turns: 1)]
)
func smallScrollsBetweenNewWidthsAddUp(sentences: Int, turns: Int) async throws {
    let sentence = "A sentence that takes other lines at another width. "
    let text = [TestBlock.paragraph([.text(String(repeating: sentence, count: sentences))])]
    let layout = makePendingLayout(TestDocument(text + text + text))
    await layout.waitForLayout()
    layout.didDraw()
    let id = layout.allFragments()[1].id
    func showAtAnchor(movedBy distance: CGFloat) {
        let anchor = layout.anchor + distance
        ensureLayoutAsAView(layout, in: anchor..<(anchor + 400))
    }
    let paragraph = layout.allFragments()[1]
    showAtAnchor(movedBy: paragraph.top + paragraph.layout.lines[3].bounds.minY)
    layout.estimatesNewWidths = true
    for width: CGFloat in Array(repeating: [260, 300], count: turns).joined() {
        layout.setWidth(width)
        showAtAnchor(movedBy: 0)
        showAtAnchor(movedBy: 0.75)
    }

    let wide = try #require(layout.allFragments().first { $0.id == id })
    let line = try #require(
        wide.layout.lines.indices.first {
            wide.top + wide.layout.lines[$0].bounds.minY > layout.anchor - 1
        }
    )
    let start = wide.layout.start(ofLine: line)
    let distance = wide.top + wide.layout.lines[line].bounds.minY - layout.anchor
    layout.setWidth(150)
    showAtAnchor(movedBy: 0)
    await layout.waitForLayout()
    let narrow = try #require(layout.allFragments().first { $0.id == id })
    let lines = narrow.layout.lines
    let newLine = try #require(lines.indices.last { narrow.layout.start(ofLine: $0) <= start })
    let newDistance = narrow.top + lines[newLine].bounds.minY - layout.anchor
    #expect(abs(newDistance - distance) < 1, "The line moved by \(newDistance - distance)")
}

/// A paragraph longer than a frame lays out keeps its earlier layout until a job has the new one.
@MainActor
@Test("A long paragraph above the reader's line takes its new height without moving the line")
func paragraphAboveTheReadersLineTakesItsNewHeight() async throws {
    let sentence = "A sentence that takes other lines at another width. "
    let long = TestBlock.paragraph([.text(String(repeating: sentence, count: 60))])
    let read = TestBlock.paragraph([.text(String(repeating: sentence, count: 10))])
    let jobs = HeldJobs()
    jobs.isHolding = false
    let layout = makePendingLayout(TestDocument([long, read, read]), jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    let narrow = layout.allFragments()[1]
    let lineStart = narrow.layout.start(ofLine: 1)
    let anchor = narrow.top + 2
    func distance() throws -> CGFloat {
        let paragraph = try #require(layout.allFragments().first { $0.id == narrow.id })
        let caret = layout.text(of: paragraph).caretRect(at: lineStart)
        return paragraph.top + caret.minY - layout.anchor
    }
    ensureLayoutAsAView(layout, in: anchor..<(anchor + 400))
    let expected = try distance()
    jobs.isHolding = true
    layout.estimatesNewWidths = true

    layout.setWidth(700)
    layout.ensureLayout(in: layout.anchor..<(layout.anchor + 400), followsAnchor: true)
    #expect(abs(try distance() - expected) < 1)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let moved = try distance() - expected
    #expect(abs(moved) < 1, "The line moved by \(moved)")
}

@MainActor
@Test(
    "A new width keeps a paragraph on screen that is too long to lay out within a frame",
    arguments: [false, true]
)
func newWidthKeepsALongParagraphOnScreen(isLongLink: Bool) async {
    let long = String(repeating: "A sentence that keeps the paragraph going. ", count: 200) + "End."
    let jobs = HeldJobs()
    jobs.isHolding = false
    let paragraph = isLongLink ? longLink() : [.text(long)]
    let layout = makePendingLayout(TestDocument([.paragraph(paragraph)]), jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    jobs.isHolding = true
    layout.estimatesNewWidths = true

    layout.setWidth(150)
    layout.ensureLayout(in: 0..<600)
    #expect(layout.allFragments().map(\.layout.text) == [isLongLink ? "Link" : long])
}

@MainActor
@Test("The selected text is complete while the document lays out at a new width")
func selectedTextIsCompleteWhileTheDocumentLaysOutAtANewWidth() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let paragraphs = ["First", "Second", "Third"].map { TestBlock.paragraph([.text($0)]) }
    let layout = makePendingLayout(TestDocument(paragraphs), jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    let text = layout.text(from: start, to: end)
    layout.selectedFragments = (start.fragment, end.fragment)
    jobs.isHolding = true
    layout.estimatesNewWidths = true

    layout.setWidth(150)
    #expect(layout.text(from: start, to: end) == text)
}

@MainActor
@Test("A new width after a new style gives about the height of a document made with both")
func newStyleAndWidthGiveTheHeightInBoth() async {
    let style = TextSize.largest.style
    let final = await makeLayoutAtOnce(longDocument(), width: 300, style: style)
    let (layout, _) = await drawnLongDocument(jobs: HeldJobs())
    layout.estimatesNewWidths = true
    layout.setStyle(style)
    layout.setWidth(300)
    #expect(abs(layout.height - final.height) < final.height / 10)
}

@MainActor
@Test(
    "A document has its height again when its width comes back before the layout at another one",
    arguments: [false, true]
)
func widthThatComesBackGivesTheHeightAgain(keepsHeightsOffScreen: Bool) async throws {
    let (layout, _) = await drawnLongDocument(jobs: HeldJobs())
    let height = layout.height
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    layout.selectedFragments = (start.fragment, end.fragment)
    layout.estimatesNewWidths = true
    layout.setWidth(150)
    layout.selectedFragments = nil
    if keepsHeightsOffScreen {
        layout.keepHeightsOffScreen()
    }
    layout.setWidth(LayoutSample.width)
    layout.updateHeightsOffScreen()
    #expect(abs(layout.height - height) < height / 100)
}

@MainActor
@Test("Selected text that waits for its first layout takes a new height at a new width")
func selectedTextWithoutALayoutTakesANewHeight() async throws {
    let estimated = makePendingLayout(longDocument(), width: 150, jobs: HeldJobs()).height
    let layout = makePendingLayout(longDocument(), jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<600)
    let end = layout.height
    layout.ensureLayout(in: (end - 600)..<end)
    layout.didDraw()
    let first = try #require(layout.textStart)
    let last = try #require(layout.textEnd)
    layout.selectedFragments = (first.fragment, last.fragment)
    layout.estimatesNewWidths = true
    layout.setWidth(150)
    #expect(abs(layout.height - estimated) < estimated / 10)
}

@MainActor
@Test("A document whose blocks are unknown takes the height it answered at a new width")
func documentWithUnknownBlocksTakesTheHeightItAnswered() async {
    let layout = await makeLayoutAtOnce(TestDocument([.paragraph([.text("Row")])]))
    layout.didDraw()
    layout.estimatesNewWidths = true
    layout.waitForBlocks(of: String(repeating: "Words that wrap across lines. ", count: 60))
    let height = layout.height(forProposedWidth: 150)
    layout.setWidth(150)
    #expect(layout.height == height)
}

@MainActor
@Test("A first screen inside a block that the first layout could not finish shows its fragments")
func firstScreenInsideUnfinishedBlock() async throws {
    let long = String(repeating: "A sentence that keeps the item going. ", count: 80)
    let items: [(task: Bool?, blocks: [TestBlock])] =
        (1...20).map { (nil, [.paragraph([.text("Item number \($0)")])]) }
        + [(nil, [.paragraph([.text(long)])])]
        + (21...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }
    let document = TestDocument([.list(TestList(items: items))])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .seconds(60)
    layout.layoutFromTop()
    try #require(layout.needsFirstLayout)
    layout.ensureLayout(in: 6_000..<6_300)
    let last = try #require(layout.allFragments().last)
    #expect(last.top + last.layout.height >= 6_300)
}

@MainActor
@Test("Text that arrives while the first screen is laid out shows after an older job ends")
func textThatArrivesDuringTheFirstScreenShows() async throws {
    let start = String(repeating: "A paragraph above the list.\n\n", count: 120) + "- One"
    let stream = StreamedDocument(start + " more\n- Two more", endsDocument: false)
    let jobs = HeldJobs()
    let frames = Frames()
    let layout = DocumentLayout(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        nextFrame: frames.schedule
    )
    layout.visibleHeight = 600
    layout.waitForBlocks(of: start)
    layout.apply(stream.reveal(upTo: start.utf16.count), startsOver: true)
    try #require(layout.waitsForFirstScreen && jobs.heldCount == 2)
    jobs.startNext()
    await frames.held()
    jobs.startNext()
    frames.run()

    layout.apply(stream.reveal(upTo: (start + " more\n- Two").utf16.count), startsOver: false)
    ensureLayoutAsAView(layout, in: (layout.height - 600)..<layout.height)
    try #require(layout.waitsForFirstScreen && jobs.heldCount == 1)
    jobs.startNext()
    frames.run()
    await layout.nextChange()
    layout.apply(stream.reveal(upTo: stream.length + 5), startsOver: false)
    jobs.startNext()
    await layout.nextChange()
    await frames.held()
    jobs.isHolding = false
    jobs.startNext()
    frames.run()
    await layout.waitForLayout()
    #expect(layout.allFragments().suffix(2).map(\.layout.text) == ["•\tOne more", "•\tTwo more"])
}

@MainActor
@Test(
    "A full replacement shows its own plain text when the old text had the same offset and length"
)
func fullReplacementReplacesPlainText() async throws {
    let layout = DocumentLayout(width: LayoutSample.width, style: TextSize.standard.style)
    try layout.showPlainText("First")
    await layout.waitForLayout()
    try layout.showPlainText("Other")
    await layout.waitForLayout()
    #expect(layout.allFragments().map(\.layout.text) == ["Other"])
}

@MainActor
@Test("A plain text tail is estimated with a line for each line ending, a CRLF counting once")
func plainTextTailEstimateCountsLineEndings() async throws {
    let text = (1...8).map { "Line \($0) of a short poem" }.joined(separator: "\r\n")
    let layout = DocumentLayout(width: LayoutSample.width, style: TextSize.standard.style)
    layout.synchronousBudget = .zero
    try layout.showPlainText(text)
    let estimate = layout.height
    await layout.waitForLayout()
    #expect(abs(estimate - layout.height) < layout.height / 10, "\(estimate) for \(layout.height)")
}

@MainActor
@Test("A paragraph of short lines is estimated near its height while its blocks are unknown")
func shortLineEstimateNearHeight() async {
    let text = (1...30).map { "Line \($0) of a long poem" }.joined(separator: "\n")
    let layout = await makeLayoutAtOnce(TestDocument([.paragraph([.text(text)])]))
    let height = layout.height
    layout.waitForBlocks(of: text)
    #expect(abs(layout.height - height) < height / 10, "\(layout.height) for \(height)")
}

@MainActor
@Test("A first screen leaves a paragraph too long to lay out within a frame to the next job")
func firstScreenLeavesLongParagraphToTheJob() async {
    let long = String(repeating: "A sentence that keeps the paragraph going. ", count: 200)
    let document = TestDocument([
        .paragraph([.text("Short opening.")]), .paragraph([.text(long)]),
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<2_000)
    #expect(layout.allFragments().map(\.layout.text) == ["Short opening."])
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let whole = await makeLayoutAtOnce(document)
    #expect(lines(of: layout) == lines(of: whole))
    #expect(layout.height == whole.height)
}

@MainActor
@Test("Code scrolls as far as its widest line after the lines at its end get shorter or longer")
func codeScrollsAsFarAsItsWidestLine() async throws {
    let whole = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 10_000)
    func code(lastLineLength: Int) -> TestDocument {
        let lines = [String(repeating: "a", count: 100)] + Array(repeating: "let x = 1", count: 98)
        return TestDocument([
            .code(info: "swift", lines: lines + [String(repeating: "b", count: lastLineLength)])
        ])
    }
    let jobs = HeldJobs()
    jobs.isHolding = false
    var shown = code(lastLineLength: 200)
    let layout = makePendingLayout(shown, jobs: jobs)
    await layout.waitForLayout()
    let unchanged = layout.allFragments().dropLast().map(\.serial)
    try #require(unchanged.count > 1)
    for length in [60, 80, 150, 120, 200] {
        let changed = code(lastLineLength: length)
        layout.update(from: shown, to: changed)
        shown = changed
        await layout.waitForLayout()
        #expect(layout.allFragments().dropLast().map(\.serial) == unchanged)
        let fresh = makePendingLayout(changed)
        await fresh.waitForLayout()
        let expected = try #require(fresh.cards(in: whole).first)
        #expect(layout.cards(in: whole).first?.content == expected.content, "\(length)")
    }
}

/// A document with a code block between two paragraphs.
private let codeBetweenParagraphs = TestDocument([
    .paragraph([.text("Opening paragraph.")]),
    .code(info: "swift", lines: ["let x = 1"]),
    .paragraph([.text("Closing paragraph.")]),
])

@MainActor
@Test("A code card keeps the earlier style until the job lays out the text in the new one")
func codeCardKeepsEarlierStyleUntilTheTextChanges() async throws {
    let document = codeBetweenParagraphs
    let whole = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 10_000)
    let jobs = HeldJobs()
    jobs.isHolding = false
    let layout = makePendingLayout(document, jobs: jobs)
    await layout.waitForLayout()
    let card = try #require(layout.cards(in: whole).first)
    jobs.isHolding = true
    layout.setStyle(TextSize.largest.style)
    let waiting = try #require(layout.cards(in: whole).first)
    #expect(waiting.frame == card.frame)
    #expect(waiting.style.codeHeader == card.style.codeHeader)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let larger = makePendingLayout(document, style: TextSize.largest.style)
    await larger.waitForLayout()
    let largerCard = try #require(larger.cards(in: whole).first)
    #expect(largerCard.frame != card.frame)
    let restyled = try #require(layout.cards(in: whole).first)
    #expect(restyled.frame == largerCard.frame)
    #expect(restyled.style.codeHeader == largerCard.style.codeHeader)
}

@MainActor
@Test("A card shorter than twice its corner radius rounds its corners by half its height")
func shortCardRoundsItsCornersByHalfItsHeight() async throws {
    var style = TextSize.standard.style
    style.codeHeader = nil
    style.codeBlockPadding = LayoutStyle.codeBlockInsets
    let layout = makePendingLayout(codeBetweenParagraphs, style: style)
    await layout.waitForLayout()
    let card = try #require(layout.cards(in: .infinite).first)
    let radius = try #require(style.codeBlockBackground?.cornerRadius)
    try #require(card.frame.height < 2 * radius)

    #expect(card.background?.cornerRadius == card.frame.height / 2)
}

@MainActor
@Test("A style set before the first layout places the code cards in that style at once")
func styleBeforeFirstLayoutPlacesCodeCardsInIt() async throws {
    let whole = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 10_000)
    let layout = makePendingLayout(codeBetweenParagraphs, jobs: HeldJobs())
    layout.setStyle(TextSize.largest.style)
    layout.ensureLayout(in: 0..<2_000)
    let larger = makePendingLayout(codeBetweenParagraphs, style: TextSize.largest.style)
    await larger.waitForLayout()
    let largerCard = try #require(larger.cards(in: whole).first)

    #expect(layout.cards(in: whole).first?.frame == largerCard.frame)
}

@MainActor
@Test("A block that a view lays out while a style change waits takes the padding of its layout")
func blockLaidOutDuringAStyleChangeTakesItsPadding() async throws {
    let whole = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 10_000)
    let layout = makePendingLayout(codeBetweenParagraphs, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<1)
    try #require(layout.allFragments().count == 1)
    layout.setStyle(TextSize.largest.style)
    layout.ensureLayout(in: 0..<2_000)
    let larger = makePendingLayout(codeBetweenParagraphs, style: TextSize.largest.style)
    await larger.waitForLayout()
    let code = try #require(layout.allFragments().first { $0.card != nil })
    let largerCode = try #require(larger.allFragments().first { $0.card != nil })
    let card = try #require(layout.cards(in: whole).first)
    let largerCard = try #require(larger.cards(in: whole).first)

    #expect(code.layout.height == largerCode.layout.height)
    #expect(code.top - card.frame.minY == largerCode.top - largerCard.frame.minY)
    #expect(card.frame.height == largerCard.frame.height)
}

@MainActor
@Test("Text below a block that a view lays out in a new style is laid out if it shows")
func textBelowABlockLaidOutInANewStyleIsLaidOut() async throws {
    var style = TextSize.standard.style
    try #require(style.codeBlockPadding.bottom > 1)
    style.codeBlockPadding.bottom = 0
    let reference = makePendingLayout(codeBetweenParagraphs, style: style)
    await reference.waitForLayout()
    let closing = try #require(reference.allFragments().last)
    let layout = makePendingLayout(codeBetweenParagraphs, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<1)
    try #require(layout.allFragments().count == 1)
    layout.setStyle(style)
    layout.ensureLayout(in: 0..<(closing.top + 1))

    #expect(layout.allFragments().count == 3)
}

@MainActor
@Test("Text that a view lays out while a style job waits takes the style of the text around it")
func textLaidOutWhileAStyleJobWaitsKeepsTheStyleOfItsBlock() async throws {
    var taller = TextSize.standard.style
    taller.code.lineHeight = .exact(points: 48)
    let document = TestDocument([
        .code(info: "swift", lines: (0..<96).map { "let value\($0) = \($0)" })
    ])
    let reference = makePendingLayout(document)
    await reference.waitForLayout()
    let layout = makePendingLayout(document, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<200)
    let first = try #require(layout.allFragments().first)
    try #require(layout.allFragments().count == 1)
    layout.setStyle(taller)
    layout.ensureLayout(in: 0..<(first.top + first.layout.height + 100))

    #expect(
        layout.allFragments().map(\.layout.height)
            == reference.allFragments().prefix(2).map(\.layout.height)
    )
}

@MainActor
@Test("A job's results replace the text that a view laid out in the earlier style while it ran")
func jobReplacesTextLaidOutInTheEarlierStyleWhileItRan() async throws {
    var taller = TextSize.standard.style
    taller.code.lineHeight = .exact(points: 48)
    let document = TestDocument([
        .code(info: "swift", lines: (0..<96).map { "let value\($0) = \($0)" })
    ])
    let reference = makePendingLayout(document, style: taller)
    await reference.waitForLayout()
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<200)
    let first = try #require(layout.allFragments().first)
    try #require(layout.allFragments().count == 1)
    layout.setStyle(taller)
    jobs.isHolding = false
    jobs.startNext()
    layout.ensureLayout(in: 0..<(first.top + first.layout.height + 100))
    try #require(layout.allFragments().count == 2)
    await layout.waitForLayout()

    #expect(
        layout.allFragments().map(\.layout.height) == reference.allFragments().map(\.layout.height)
    )
}

@MainActor
@Test("Text in view stays laid out when the visible area moves up while a style job waits")
func textInViewStaysWhenTheAreaMovesUpWhileAStyleJobWaits() throws {
    var taller = TextSize.standard.style
    taller.body.lineHeight = .exact(points: 64)
    let document = TestDocument([
        .list(TestList(items: (0..<40).map { (nil, [.paragraph([.text("Item \($0)")])]) }))
    ])
    let layout = makePendingLayout(document, style: taller, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 1_413..<1_663)
    let shown = layout.allFragments().map(\.layout.text)
    try #require(shown.count == 4)
    layout.anchor = 1_403
    layout.setStyle(TextSize.standard.style)
    layout.ensureLayout(in: 1_403..<1_653)

    #expect(Set(shown).isSubset(of: Set(layout.allFragments().map(\.layout.text))))
}

@MainActor
@Test("A block that a view lays out while a style job waits has the height of its earlier style")
func blockLaidOutWhileAStyleJobWaitsKeepsTheHeight() throws {
    var taller = TextSize.standard.style
    taller.code.lineHeight = .exact(points: 48)
    let document = TestDocument([
        .code(info: "swift", lines: (0..<96).map { "let value\($0) = \($0)" }),
        .paragraph([.text("Closing paragraph.")]),
    ])
    let reference = makePendingLayout(document, jobs: HeldJobs())
    reference.synchronousBudget = .zero
    reference.ensureLayout(in: 0..<200)
    reference.ensureLayout(in: 0..<900)
    let layout = makePendingLayout(document, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<200)
    try #require(layout.allFragments().count == 1)
    layout.setStyle(taller)
    layout.ensureLayout(in: 0..<900)

    #expect(layout.height == reference.height)
}

@MainActor
@Test("Text in view stays in place when the visible area moves up into a tall estimated fragment")
func textInViewStaysWhenTheAreaMovesUpIntoATallFragment() throws {
    let layout = makePendingLayout(listWithATallItem(), width: 340, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 215..<400)
    let shown = layout.allFragments().map(\.id.index)
    let first = try #require(layout.allFragments().first)
    ensureLayoutAsAView(layout, in: (first.top - 1)..<(first.top + 184))
    let fragments = layout.allFragments()

    #expect(Set(shown).isSubset(of: Set(fragments.map(\.id.index))))
    let moved = fragments.first { $0.id.index == first.id.index }
    #expect(moved.map { abs($0.top - layout.anchor - 1) < 0.01 } == true)
}

@MainActor
@Test(
    "A streamed change that makes a fragment taller moves the estimated places of the fragments below it"
)
func tallerStreamedFragmentMovesTheEstimatedPlacesBelowIt() throws {
    func list(tallItem: Bool) -> TestDocument {
        let words = String(repeating: "word ", count: 400)
        let items = (0..<200).map { index -> (task: Bool?, blocks: [TestBlock]) in
            let text = index == 100 && tallItem ? words : ""
            return (nil, [.paragraph([.text(text + "Item \(1_000 + index)")])])
        }
        return TestDocument([.list(TestList(items: items))])
    }
    func firstElementWithNewLayout(afterStreaming document: TestDocument) throws -> Int {
        let earlier = list(tallItem: false)
        let layout = makePendingLayout(earlier, width: 340, jobs: HeldJobs())
        layout.synchronousBudget = .zero
        layout.ensureLayout(in: 0..<600)
        layout.update(from: earlier, to: document)
        layout.ensureLayout(in: (layout.height - 1_200)..<(layout.height - 600))
        return try #require(layout.allFragments().first).id.index
    }

    let unchanged = try firstElementWithNewLayout(afterStreaming: list(tallItem: false))
    let taller = try firstElementWithNewLayout(afterStreaming: list(tallItem: true))

    #expect(taller < unchanged)
}

@MainActor
@Test("Fragments that a view adds below laid-out fragments reach the end of the visible area")
func addedFragmentsReachTheEndOfTheVisibleArea() throws {
    var style = TextSize.standard.style
    style.headings[0].lineHeight = .exact(points: 64)
    let document = TestDocument([
        .list(
            TestList(
                items: [(nil, [.heading(1, [.text("Overview")])])]
                    + (1..<10).map { (nil, [.paragraph([.text("Item \($0)")])]) }
            )
        )
    ])
    let layout = makePendingLayout(document, style: style, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<10)
    let first = try #require(layout.allFragments().first)
    let visible = CGFloat.zero..<(first.layout.height + 20)
    layout.ensureLayout(in: visible)

    #expect(layout.needsLayout(in: visible) == false)
}

@MainActor
@Test(
    "Text in view stays laid out when a fragment above it is too long to lay out on the main actor"
)
func textInViewStaysWhenAFragmentAboveIsTooLong() throws {
    let document = TestDocument([
        .list(
            TestList(
                items: (0..<40).map { item in
                    (nil, [.paragraph(item == 5 ? longLink() : narrow("Item \(item)"))])
                }
            )
        )
    ])
    let layout = makePendingLayout(document, width: 340, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 331..<516)
    let shown = layout.allFragments().map(\.id.index)
    let first = try #require(layout.allFragments().first)
    try #require(first.id.index == 8)
    ensureLayoutAsAView(layout, in: (first.top - 130)..<(first.top + 55))

    #expect(Set(shown).isSubset(of: Set(layout.allFragments().map(\.id.index))))
}

@MainActor
@Test("A visible area that grows above and below laid-out fragments is laid out in one call")
func visibleAreaThatGrowsAroundLaidOutFragmentsIsLaidOut() throws {
    let layout = makePendingLayout(listWithATallItem(), width: 340, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 215..<400)
    let first = try #require(layout.allFragments().first)
    ensureLayoutAsAView(layout, in: (first.top - 1)..<(first.top + 349))

    #expect(layout.needsLayout(in: layout.anchor..<(layout.anchor + 350)) == false)
}

@MainActor
@Test(
    "Fragments laid out above laid-out fragments stop once they fill the visible space above them"
)
func fragmentsAboveLaidOutFragmentsStopAtTheVisibleSpace() throws {
    let document = TestDocument([.list(TestList(items: (0..<3_000).map { _ in (nil, []) }))])
    let layout = makePendingLayout(document, width: 340, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 17..<817)
    ensureLayoutAsAView(layout, in: 2..<802)
    let first = try #require(layout.allFragments().first)
    let last = try #require(layout.allFragments().last)

    #expect(last.top + last.layout.height - first.top < 1_600)
}

@MainActor
@Test(
    "Text in view stays in place when the fragments above it end before the visible area does",
    arguments: [false, true]
)
func textInViewStaysWhenTheFragmentsAboveEndFirst(opensWithALongLink: Bool) async throws {
    let jobs = HeldJobs()
    let document = paragraphAboveItems(endingInALongLink: opensWithALongLink)
    let layout = makePendingLayout(document, width: 340, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 501..<1_101)
    let distance = try distanceAfterScrollingUp(layout, to: "Item 20", by: 470)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let after = try #require(layout.allFragments().first { $0.layout.text.hasSuffix("Item 20") })

    #expect(abs(after.top - layout.anchor - distance) < 0.5)
}

@MainActor
@Test("Text below a block without layout stays in place, and the area above it is laid out")
func textBelowABlockWithoutLayoutStays() throws {
    let layout = makePendingLayout(paragraphAboveItems(), width: 340, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 185..<505)
    ensureLayoutAsAView(layout, in: 67..<387)
    #expect(layout.needsLayout(in: layout.anchor..<(layout.anchor + 320)) == false)
    let item = try #require(layout.allFragments().first { $0.layout.text.hasSuffix("Item 4") })
    let distance = item.top - layout.anchor
    ensureLayoutAsAView(layout, in: layout.anchor..<(layout.anchor + 320))
    let after = try #require(layout.allFragments().first { $0.id == item.id })

    #expect(abs(after.top - layout.anchor - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when the block above it ends in a fragment too long to lay out")
func textInViewStaysWhenTheBlockAboveEndsInALongFragment() async throws {
    let steps = TestList(
        isOrdered: true,
        items: (0..<12).map { (nil, [.paragraph($0 == 11 ? longLink() : narrow("Step \($0)"))]) }
    )
    let document = TestDocument([
        .list(steps),
        .list(TestList(items: (0..<120).map { (nil, [.paragraph(narrow("Item \($0)"))]) })),
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, width: 340, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<120)
    layout.ensureLayout(in: 961..<1_561)
    let distance = try distanceAfterScrollingUp(layout, to: "Item 20", by: 470)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let after = try #require(layout.allFragments().first { $0.layout.text.hasSuffix("Item 20") })

    #expect(abs(after.top - layout.anchor - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when two blocks above it get their heights at once")
func textInViewStaysWhenTwoBlocksAboveItGetTheirHeights() throws {
    let layout = makePendingLayout(
        paragraphAboveItems(withANote: true),
        width: 340,
        jobs: HeldJobs()
    )
    layout.synchronousBudget = .zero
    ensureLayoutAsAView(layout, in: 116..<296)
    let item = try #require(layout.allFragments().first { $0.layout.text.hasSuffix("Item 0") })
    let distance = item.top - 10
    ensureLayoutAsAView(layout, in: 10..<190)
    let after = try #require(layout.allFragments().first { $0.id == item.id })

    #expect(abs(after.top - layout.anchor - distance) < 0.5)
    #expect(layout.needsLayout(in: layout.anchor..<(layout.anchor + 180)) == false)
}

@MainActor
@Test("A fixed area lays out only its own fragments while a view anchors the document far below it")
func fixedAreaLaysOutOnlyItsOwnFragments() throws {
    let items = TestList(items: (0..<800).map { (nil, [.paragraph([.text("Item \($0)")])]) })
    let document = TestDocument([.list(items), .paragraph([.text("Closing")])])
    let layout = makePendingLayout(document, width: 340, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    let view = UIView()
    layout.anchorOwner = view
    layout.visibleHeight = 300
    try withExtendedLifetime(view) {
        layout.anchor = layout.height - 300
        layout.ensureLayout(in: layout.anchor..<layout.height, followsAnchor: true)
        layout.anchor = try #require(layout.lastFragment).top
        layout.ensureLayout(in: 0..<300)
    }

    #expect(layout.allFragments().contains { $0.layout.text.hasSuffix("Item 400") } == false)
}

@MainActor
@Test("A visible area below the end of a document lays out the document")
func visibleAreaBelowTheEndOfADocument() {
    let layout = makePendingLayout(TestDocument([.paragraph([.text("Short")])]), width: 340)
    layout.ensureLayout(in: 100..<300)

    #expect(layout.height < 100)
}

@MainActor
@Test("The anchor stays on the text in view while the host has not yet resized the view")
func anchorStaysOnTheTextUntilTheHostResizes() async throws {
    let narrow = String(repeating: "i", count: 1_800)
    let items = TestList(
        items: (0..<120).map { (nil, [.paragraph([.text($0 == 50 ? narrow : "Item \($0)")])]) }
    )
    let jobs = HeldJobs()
    let layout = makePendingLayout(TestDocument([.list(items)]), jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: (layout.height - 1_015)..<(layout.height - 1_014))
    for _ in items.items.indices {
        guard let first = layout.firstFragment, !first.layout.text.hasSuffix("Item 51") else {
            break
        }
        ensureLayoutAsAView(layout, in: (first.top - 1)..<first.top)
    }
    let item = try #require(layout.firstFragment)
    try #require(item.layout.text.hasSuffix("Item 51"))
    let window = try makeWindow()
    let scrollView = UIScrollView(frame: window.bounds)
    scrollView.contentInsetAdjustmentBehavior = .never
    window.addSubview(scrollView)
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: CGRect(origin: .zero, size: window.bounds.size))
    surface.keepsVisibleContentInPlace = true
    surface.layout = layout
    scrollView.addSubview(surface)
    func resize() {
        surface.frame.size.height = surface.intrinsicContentSize.height
        scrollView.contentSize = surface.frame.size
        surface.layoutIfNeeded()
    }
    scrollView.contentOffset.y = item.top - 1
    resize()
    let moved = try #require(layout.allFragments().first { $0.id == item.id })
    #expect(abs(moved.top - layout.anchor - 1) < 0.5)
    resize()
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    resize()
    let after = try #require(layout.allFragments().first { $0.id == item.id })

    #expect(abs(after.top - scrollView.contentOffset.y - 1) < 0.5)
}

@MainActor
@Test("A scroll that keeps text in view in place stops at the top of the scroll view")
func scrollThatKeepsTextInPlaceStopsAtTheTop() throws {
    let items = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Item \($0)")])]) })
    let document = TestDocument([
        .paragraph([.text(String(repeating: "i", count: 1_000))]), .list(items),
    ])
    let layout = makePendingLayout(document, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: (layout.height - 1)..<layout.height)
    for _ in items.items.indices {
        guard let first = layout.firstFragment, !first.layout.text.hasSuffix("Item 0") else {
            break
        }
        ensureLayoutAsAView(layout, in: (first.top - 1)..<first.top)
    }
    let item = try #require(layout.firstFragment)
    try #require(item.layout.text.hasSuffix("Item 0"))
    let window = try makeWindow()
    let scrollView = UIScrollView(frame: window.bounds)
    scrollView.contentInsetAdjustmentBehavior = .never
    window.addSubview(scrollView)
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: CGRect(origin: .zero, size: window.bounds.size))
    surface.keepsVisibleContentInPlace = true
    surface.layout = layout
    scrollView.addSubview(surface)
    func resize() {
        surface.frame.size.height = surface.intrinsicContentSize.height
        scrollView.contentSize = surface.frame.size
        surface.layoutIfNeeded()
    }
    try #require(item.top < 100 + window.bounds.height)
    scrollView.contentOffset.y = 100
    resize()
    resize()

    #expect(scrollView.contentOffset.y == 0)
}

@MainActor
@Test(
    "Text in view stays in place when the fragments above it stop at a long fragment and are shorter"
)
func textInViewStaysWhenShorterFragmentsAboveItStopAtALongFragment() async throws {
    let breaks: [TestInline] = (0..<20).flatMap { _ -> [TestInline] in
        [.text("x"), .lineSeparator]
    }
    let jobs = HeldJobs()
    let document = paragraphAboveItems(firstItem: breaks + longLink())
    let layout = makePendingLayout(document, width: 340, jobs: jobs)
    layout.synchronousBudget = .zero
    ensureLayoutAsAView(layout, in: 0..<600)
    ensureLayoutAsAView(layout, in: 727..<1_327)
    ensureLayoutAsAView(layout, in: 452..<1052)
    let item = try #require(layout.allFragments().first { $0.layout.text.hasSuffix("Item 12") })
    let distance = item.top - layout.anchor
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let after = try #require(layout.allFragments().first { $0.id == item.id })

    #expect(abs(after.top - layout.anchor - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when the first fragment of its block is too long to lay out")
func textInViewStaysWhenTheFirstFragmentIsTooLong() async throws {
    let items = TestList(
        items: (0..<120).map { (nil, [.paragraph($0 == 0 ? longLink() : narrow("Item \($0)"))]) }
    )
    let document = TestDocument([.paragraph([.text("Opening")]), .list(items)])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, width: 340, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 890..<1_490)
    let distance = try distanceAfterScrollingUp(layout, to: "Item 20", by: 470)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let after = try #require(layout.allFragments().first { $0.layout.text.hasSuffix("Item 20") })

    #expect(abs(after.top - layout.anchor - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when the fragments above it reach a block too long to lay out")
func textInViewStaysWhenFragmentsAboveItReachABlockTooLongToLayOut() async throws {
    let opening: [TestInline] = (0..<6).flatMap { line -> [TestInline] in
        line < 5 ? [.text("x"), .lineSeparator] : [.text("x")]
    }
    let lines: [TestInline] = (0..<18).flatMap { _ -> [TestInline] in [.text("x"), .lineSeparator] }
    let items = TestList(
        items: (0..<120).map { (nil, [.paragraph([.text("Item number \($0) in the list")])]) }
    )
    let document = TestDocument([.paragraph(opening), .paragraph(lines + longLink()), .list(items)])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<120)
    ensureLayoutAsAView(layout, in: 717..<1_317)
    ensureLayoutAsAView(layout, in: 362..<962)
    let item = try #require(layout.allFragments().first { $0.layout.text.contains("number 16 ") })
    let distance = item.top - layout.anchor
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let after = try #require(layout.allFragments().first { $0.id == item.id })

    #expect(abs(after.top - layout.anchor - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when the fragments above it reach a block with an estimated end")
func textInViewStaysWhenFragmentsAboveItReachABlockWithAnEstimatedEnd() async throws {
    let breaks: [TestInline] = (0..<18).flatMap { _ -> [TestInline] in
        [.text("x"), .lineSeparator]
    }
    let firstList = TestList(
        items: (0..<7).map {
            (nil, [.paragraph(($0 == 6 ? breaks + longLink() : []) + [.text("Item \($0)")])])
        }
    )
    let items = TestList(
        isOrdered: true,
        items: (0..<120).map { (nil, [.paragraph([.text("Item number \($0) in the list")])]) }
    )
    let jobs = HeldJobs()
    let layout = makePendingLayout(TestDocument([.list(firstList), .list(items)]), jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<120)
    layout.ensureLayout(in: 720..<1_320)
    let item = try #require(layout.allFragments().first { $0.top > 660 })
    ensureLayoutAsAView(layout, in: 355..<955)
    let shown = try #require(layout.allFragments().first { $0.id == item.id })
    let distance = shown.top - layout.anchor
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    let after = try #require(layout.allFragments().first { $0.id == item.id })

    #expect(abs(after.top - layout.anchor - distance) < 0.5)
}

@MainActor
@Test(
    "Paragraphs drawn at an earlier width keep their spacing when the fragments above them shrink"
)
func paragraphsAtAnEarlierWidthKeepTheirSpacing() throws {
    let first = TestBlock.paragraph([.text(String(repeating: "i", count: 900))])
    let rows = TestList(items: (0..<90).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let firstHeight = makePendingLayout(TestDocument([first]), jobs: HeldJobs()).height
    let document = TestDocument([
        first, .paragraph([.text("B")]), .paragraph([.text("C")]), .list(rows),
    ])
    let layout = makePendingLayout(document, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    ensureLayoutAsAView(layout, in: (firstHeight + 1)..<(firstHeight + 201))
    let spacing =
        try #require(layout.allFragments().first { $0.layout.text == "C" }).top
        - (try #require(layout.allFragments().first { $0.layout.text == "B" })).top
    layout.didDraw()
    layout.setWidth(345)
    ensureLayoutAsAView(layout, in: (firstHeight - 80)..<(firstHeight + 250))
    let b = try #require(layout.allFragments().first { $0.layout.text == "B" })
    let c = try #require(layout.allFragments().first { $0.layout.text == "C" })

    #expect(abs(c.top - b.top - spacing) < 0.5)
}

/// Returns a document of paragraphs that each wrap across several lines.
///
/// - Parameter addition: Text that the paragraph at index 200 ends with.
/// - Returns: A document of 400 paragraphs, each starting with its index.
private func longDocument(addition: String = "") -> TestDocument {
    let words = String(repeating: "Words that wrap across several lines. ", count: 6)
    return TestDocument(
        (0..<400).map { .paragraph([.text("\($0) " + words + ($0 == 200 ? addition : ""))]) }
    )
}

/// Returns a document of 400 paragraphs that a view drew and shows in the middle, after every job
/// for it ended, and the area that the view shows.
@MainActor
private func drawnLongDocument(jobs: HeldJobs) async -> (DocumentLayout, Range<CGFloat>) {
    let document = longDocument()
    jobs.isHolding = false
    let layout = makePendingLayout(document, jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    let middle = (layout.height / 2).rounded()
    let visible = middle..<(middle + 600)
    ensureLayoutAsAView(layout, in: visible)
    jobs.isHolding = true
    return (layout, visible)
}

/// Starts the layout job that waits to run.
///
/// - Throws: An error that fails the test if no job waits, so that a test that expects one more
///   job does not wait forever for its change.
@MainActor
private func startNextJob(_ jobs: HeldJobs) throws {
    try #require(jobs.isHoldingAJob)
    jobs.startNext()
}

/// Returns after the document reports its next change.
@MainActor
func nextChange(of layout: DocumentLayout) async {
    await withCheckedContinuation { continuation in
        layout.onChange = { [weak layout] _ in
            layout?.onChange = nil
            continuation.resume()
        }
    }
}

@MainActor
@Test("A new width lays out the blocks around the visible area before the rest of the document")
func newWidthLaysOutTheVisibleBlocksFirst() async throws {
    let jobs = HeldJobs()
    let (layout, visible) = await drawnLongDocument(jobs: jobs)
    layout.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: layout)

    #expect(layout.hasCurrentLayout(in: visible))
    #expect(!layout.hasCurrentLayout(in: 0..<600))
}

@MainActor
@Test("Blocks that a scroll shows while a new width lays out go into the next job")
func blocksThatAScrollShowsGoIntoTheNextJob() async throws {
    let jobs = HeldJobs()
    let (layout, _) = await drawnLongDocument(jobs: jobs)
    layout.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: layout)
    let top: Range<CGFloat> = 0..<600
    try #require(!layout.hasCurrentLayout(in: top))
    ensureLayoutAsAView(layout, in: top)
    try startNextJob(jobs)
    await nextChange(of: layout)

    #expect(layout.hasCurrentLayout(in: top))
}

@MainActor
@Test("Blocks that wait off screen at a new width take the heights of that width afterwards")
func blocksOffScreenWaitWithTheirHeightsAtANewWidth() async throws {
    let jobs = HeldJobs()
    let (layout, visible) = await drawnLongDocument(jobs: jobs)
    let narrow = await makeLayoutAtOnce(longDocument(), width: 150)
    let height = layout.height
    layout.estimatesNewWidths = true
    layout.keepHeightsOffScreen()

    layout.setWidth(150)
    ensureLayoutAsAView(layout, in: visible)
    #expect(layout.height - height < (narrow.height - height) / 10)

    layout.updateHeightsOffScreen()
    #expect(narrow.height - layout.height < (narrow.height - height) / 2)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    #expect(abs(layout.height - narrow.height) < 1)
}

@MainActor
@Test(
    "A document whose blocks off screen wait takes the height it answered in a shorter visible area"
)
func documentWithWaitingBlocksTakesTheHeightItAnswered() async throws {
    let (layout, _) = await drawnLongDocument(jobs: HeldJobs())
    layout.estimatesNewWidths = true
    layout.keepHeightsOffScreen()
    let height = layout.height(forProposedWidth: 150)
    layout.visibleHeight /= 2
    layout.setWidth(150)
    #expect(abs(layout.height - height) < 1)
}

/// Where a view shows a document before it gets a larger width.
private enum PlaceInDocument: CaseIterable {
    /// The document begins in the middle of the visible area.
    case aroundTheStart

    /// The visible area is in the middle of the document.
    case middle

    /// The visible area ends with the document, where the scroll view shows the end of its content.
    case end
}

@MainActor
@Test(
    "A document counts the blocks that come on screen at a larger width in the height it answers",
    arguments: PlaceInDocument.allCases
)
private func documentAnswersWithTheBlocksThatComeOnScreen(place: PlaceInDocument) async {
    let (layout, middle) = await drawnLongDocument(jobs: HeldJobs())
    let earlierHeight = layout.height
    switch place {
    case .aroundTheStart:
        ensureLayoutAsAView(layout, in: -300..<300)
    case .middle:
        break
    case .end:
        layout.scrollEndArea = (earlierHeight - 600)..<earlierHeight
        ensureLayoutAsAView(layout, in: (earlierHeight - 600)..<earlierHeight)
    }
    layout.estimatesNewWidths = true
    layout.keepHeightsOffScreen()
    let height = layout.height(forProposedWidth: 3 * LayoutSample.width)
    layout.setWidth(3 * LayoutSample.width)
    let visible: Range<CGFloat> =
        switch place {
        case .aroundTheStart: 0..<600
        case .middle: middle
        case .end: (layout.height - 600)..<layout.height
        }
    ensureLayoutAsAView(layout, in: visible)
    #expect(abs(layout.height - height) < (earlierHeight - height) / 2)
}

@MainActor
@Test(
    "Text that a document gets while its blocks off screen wait for their heights goes into a job"
)
func textArrivesWhileBlocksOffScreenWait() async throws {
    let jobs = HeldJobs()
    let (layout, visible) = await drawnLongDocument(jobs: jobs)
    let first = try #require(layout.allFragments().first)
    layout.selectedFragments = (first.id, first.id)
    layout.estimatesNewWidths = true
    layout.keepHeightsOffScreen()
    layout.setWidth(150)
    ensureLayoutAsAView(layout, in: visible)
    let shown = try #require(layout.allFragments().first { $0.layout.text.hasPrefix("200 ") })
    let area = shown.top..<(shown.top + 1)
    layout.update(from: longDocument(), to: longDocument(addition: "More words."))
    try #require(!layout.hasCurrentLayout(in: area))

    try startNextJob(jobs)
    await nextChange(of: layout)
    #expect(layout.hasCurrentLayout(in: area))
    for _ in 0..<2 where jobs.isHoldingAJob {
        jobs.startNext()
        await nextChange(of: layout)
    }
    #expect(!jobs.isHoldingAJob)
    #expect(!layout.hasCurrentLayout(in: (layout.anchor - 300)..<(layout.anchor - 299)))
    #expect(!layout.hasCurrentLayout(in: 0..<1))
}

@MainActor
@Test(
    "Blocks that wait off screen have their exact heights again at the width they were laid out at"
)
func waitingBlocksKeepTheirHeightsWhenTheWidthComesBack() async {
    let (layout, visible) = await drawnLongDocument(jobs: HeldJobs())
    let height = layout.height
    layout.estimatesNewWidths = true
    layout.keepHeightsOffScreen()
    layout.setWidth(150)
    ensureLayoutAsAView(layout, in: visible)
    layout.setWidth(LayoutSample.width)
    layout.updateHeightsOffScreen()
    #expect(abs(layout.height - height) < height / 100)
}

@MainActor
@Test("The time that a first screen may take does not go to blocks that wait off screen")
func firstScreenLeavesWaitingBlocksAlone() {
    DocumentLayout.sharedFirstLayoutDeadline = nil
    defer { DocumentLayout.sharedFirstLayoutDeadline = nil }
    let jobs = HeldJobs()
    let layout = makePendingLayout(longDocument(), jobs: jobs)
    layout.synchronousBudget = .seconds(60)
    layout.layoutFromTop()
    layout.didDraw()
    layout.visibleHeight = 600
    layout.estimatesNewWidths = true
    layout.keepHeightsOffScreen()
    layout.setWidth(150)
    layout.ensureLayout(in: 0..<600)
    #expect(layout.hasCurrentLayout(in: 0..<600))
    #expect(!layout.hasCurrentLayout(in: 10_000..<10_001))
}

@MainActor
@Test("Blocks away from the visible area lay out after a new width while a visible block changes")
func farBlocksLayOutWhileAVisibleBlockChanges() async throws {
    let jobs = HeldJobs()
    let (layout, _) = await drawnLongDocument(jobs: jobs)
    layout.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: layout)
    let changed = longDocument(addition: "More words.")
    layout.update(from: longDocument(), to: changed)
    let below = (layout.anchor + 2_500)..<(layout.anchor + 2_800)
    try #require(!layout.hasCurrentLayout(in: below))
    try startNextJob(jobs)
    await nextChange(of: layout)

    #expect(layout.hasCurrentLayout(in: (layout.anchor + 2_500)..<(layout.anchor + 2_800)))
}

/// Returns a document of paragraphs in which the paragraph at index 30 has more text than a
/// layout job takes.
///
/// - Parameters:
///   - version: The number that the long paragraph starts with.
///   - visibleVersion: The number that the paragraph at index 1 ends with.
///   - long: The indices of the paragraphs that are as long as the one at index 30.
///   - count: The number of paragraphs.
/// - Returns: The document, in which every other paragraph starts with its index.
private func documentWithALongParagraph(
    version: Int,
    visibleVersion: Int = 0,
    long: Set<Int> = [30],
    count: Int = 200
) -> TestDocument {
    let words = String(repeating: "Words that wrap across several lines. ", count: 6)
    let longText = String(repeating: "Long ", count: 9_000)
    return TestDocument(
        (0..<count).map { index in
            if long.contains(index) {
                return .paragraph([.text("\(version) " + longText)])
            }
            return .paragraph([.text("\(index) " + words + (index == 1 ? "\(visibleVersion)" : ""))]
            )
        }
    )
}

@MainActor
@Test("A block below the view that changes after each job does not hold back the blocks after it")
func aChangingFarBlockDoesNotHoldBackTheOthers() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let layout = makePendingLayout(documentWithALongParagraph(version: 0), jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    ensureLayoutAsAView(layout, in: 0..<600)
    jobs.isHolding = true
    layout.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: layout)
    try startNextJob(jobs)
    await nextChange(of: layout)
    let changed = documentWithALongParagraph(version: 1)
    layout.update(from: documentWithALongParagraph(version: 0), to: changed)
    try startNextJob(jobs)
    await nextChange(of: layout)

    let next = try #require(layout.allFragments().first { $0.layout.text.hasPrefix("31 ") })
    #expect(layout.hasCurrentLayout(in: next.top..<(next.top + 1)))
}

@MainActor
@Test(
    "A block below the view and a visible block that change after each job do not hold back the blocks between"
)
func changingNearAndFarBlocksDoNotHoldBackTheOthers() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    var shown = documentWithALongParagraph(version: 0)
    let layout = makePendingLayout(shown, jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    ensureLayoutAsAView(layout, in: 0..<600)
    jobs.isHolding = true
    layout.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: layout)
    for version in 1...3 {
        let changed = documentWithALongParagraph(version: version, visibleVersion: version)
        layout.update(from: shown, to: changed)
        shown = changed
        try startNextJob(jobs)
        await nextChange(of: layout)
    }

    let next = try #require(layout.allFragments().first { $0.layout.text.hasPrefix("31 ") })
    #expect(layout.hasCurrentLayout(in: next.top..<(next.top + 1)))
}

@MainActor
@Test("Two blocks below the view that change after each job do not hold back the blocks after them")
func twoChangingFarBlocksDoNotHoldBackTheOthers() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    var shown = documentWithALongParagraph(version: 0, long: [30, 31])
    let layout = makePendingLayout(shown, jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    ensureLayoutAsAView(layout, in: 0..<600)
    jobs.isHolding = true
    layout.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: layout)
    try startNextJob(jobs)
    await nextChange(of: layout)
    for version in 1...2 {
        let changed = documentWithALongParagraph(version: version, long: [30, 31])
        layout.update(from: shown, to: changed)
        shown = changed
        try startNextJob(jobs)
        await nextChange(of: layout)
    }

    let next = try #require(layout.allFragments().first { $0.layout.text.hasPrefix("32 ") })
    #expect(layout.hasCurrentLayout(in: next.top..<(next.top + 1)))
}

@MainActor
@Test(
    "Two blocks below the view that change after each job get their turns while new blocks arrive"
)
func changingFarBlocksGetTheirTurnsWhileNewBlocksArrive() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    var shown = documentWithALongParagraph(version: 0, long: [30, 60])
    let layout = makePendingLayout(shown, jobs: jobs)
    await layout.waitForLayout()
    layout.didDraw()
    ensureLayoutAsAView(layout, in: 0..<600)
    jobs.isHolding = true
    layout.setWidth(300)
    for _ in 0..<40 where !layout.hasCurrentLayout(in: 0..<layout.height) {
        try startNextJob(jobs)
        await nextChange(of: layout)
    }
    try #require(layout.hasCurrentLayout(in: 0..<layout.height))
    var fartherBlockHadLayout = false
    for version in 1...3 {
        let changed = documentWithALongParagraph(
            version: version,
            long: [30, 60],
            count: 200 + version
        )
        layout.update(from: shown, to: changed)
        shown = changed
        try startNextJob(jobs)
        await nextChange(of: layout)
        let long = layout.allFragments().filter {
            $0.layout.text.firstMatch(of: /^[0-9]+ Long/) != nil
        }
        try #require(long.count == 2)
        fartherBlockHadLayout =
            fartherBlockHadLayout || layout.hasCurrentLayout(in: long[1].top..<(long[1].top + 1))
    }

    #expect(fartherBlockHadLayout)
}

@MainActor
@Test("Text in view stays laid out when a block above it changes its padding with the style")
func textInViewStaysLaidOutWhenTheStyleChangesThePaddingAbove() throws {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.bottom += 136
    let code = TestBlock.code(info: "swift", lines: (0..<96).map { "let value\($0) = \($0)" })
    let rows = TestList(items: (0..<90).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let codeHeight = makePendingLayout(TestDocument([code]), style: padded, jobs: HeldJobs()).height
    let document = TestDocument([code, .paragraph([.text("B")]), .list(rows)])
    let layout = makePendingLayout(document, style: padded, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    ensureLayoutAsAView(layout, in: (codeHeight + 4)..<(codeHeight + 204))
    layout.didDraw()
    layout.setStyle(TextSize.standard.style)
    let top = codeHeight - padded.codeBlockPadding.bottom - 600
    ensureLayoutAsAView(layout, in: top..<(top + 600 + padded.codeBlockPadding.bottom + 150))
    let first = try #require(layout.firstFragment)

    #expect(first.top <= layout.anchor + 0.5)
}

@MainActor
@Test("Blocks below a block without fragments move when a style change grows its padding")
func blocksBelowMoveWhenAStyleGrowsThePaddingOfABlockWithoutFragments() throws {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.bottom += 300
    let code = TestBlock.code(info: "swift", lines: (0..<96).map { "let value\($0) = \($0)" })
    let rows = TestList(items: (0..<90).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let codeHeight = makePendingLayout(TestDocument([code]), jobs: HeldJobs()).height
    let document = TestDocument([code, .paragraph([.text("B")]), .list(rows)])
    let layout = makePendingLayout(document, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    ensureLayoutAsAView(layout, in: (codeHeight + 4)..<(codeHeight + 204))
    layout.didDraw()
    let paragraph = try #require(layout.allFragments().first { $0.layout.text == "B" })
    let distance = paragraph.top - layout.anchor
    layout.setStyle(padded)
    let whole = CGRect(x: 0, y: 0, width: layout.width, height: layout.height)
    let card = try #require(layout.cards(in: whole).first)
    let moved = try #require(layout.allFragments().first { $0.id == paragraph.id })

    #expect(card.frame.maxY < moved.top)
    #expect(abs(moved.top - layout.anchor - distance) < 0.5)
}

@MainActor
@Test(
    "A style change that grows the top padding of a block without fragments keeps the anchor in it"
)
func anchorInThePaddingOfABlockWithoutFragmentsStaysWhenAStyleGrowsIt() {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.top += 100
    let code = TestBlock.code(info: "swift", lines: (0..<8).map { "let value\($0) = \($0)" })
    let layout = makePendingLayout(TestDocument([code]), jobs: HeldJobs())
    layout.anchor = 1
    layout.setStyle(padded)

    #expect(layout.anchor == 1)
}

@MainActor
@Test("A reader whom UIKit moves to the end of shorter content returns to their text when it grows")
func readerMovedToTheEndOfShorterContentReturnsWhenItGrows() async throws {
    let jobs = HeldJobs()
    let (layout, tall) = rowsAndCode(jobs: jobs)
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    let place = host.scrollView.contentOffset.y
    let row = try host.firstVisibleFragment()
    let distance = try host.distance(to: row)
    layout.setStyle(tall)
    host.resize()
    try #require(host.scrollView.contentOffset.y < place - 1)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    host.resize()
    let after = try host.distance(to: row)

    #expect(host.scrollView.contentOffset.y == place)
    #expect(abs(after - distance) < 0.5)
}

@MainActor
@Test("A reader stays where they are when the end of shorter content lands on their offset")
func readerStaysWhenTheEndOfShorterContentLandsOnTheirOffset() async throws {
    let jobs = HeldJobs()
    let (layout, tall) = rowsAndCode(jobs: jobs)
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 100)
    let place = host.scrollView.contentOffset.y
    layout.setStyle(tall)
    host.resize()
    try #require(abs(host.scrollView.contentOffset.y - host.end) < 0.5)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    host.resize()

    #expect(host.scrollView.contentOffset.y == place)
}

@MainActor
@Test("A view added to a scroll view that the reader already scrolled keeps their place")
func viewAddedAfterTheReaderScrolledKeepsTheirPlace() async throws {
    let jobs = HeldJobs()
    let (layout, tall) = rowsAndCode(jobs: jobs)
    let host = try ScrolledDocument(layout)
    host.scrollView.contentSize = CGSize(width: layout.width, height: layout.height)
    host.scrollView.contentOffset.y = host.end - 60
    host.attach()
    host.resize()
    let place = host.scrollView.contentOffset.y
    layout.setStyle(tall)
    host.resize()
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    host.resize()

    #expect(host.scrollView.contentOffset.y == place)
}

@MainActor
@Test("A view that joins the scroll view after its content got shorter keeps the reader's place")
func viewJoiningAfterTheContentGotShorterKeepsTheReadersPlace() async throws {
    let jobs = HeldJobs()
    let (layout, tall) = rowsAndCode(jobs: jobs)
    let next = DocumentStorage(width: layout.width, style: TextSize.standard.style)
    next.update(text: "First\n\n", isComplete: false)
    await next.layout.waitForLayout()
    let host = try ScrolledDocument(layout)
    host.attach()
    host.viewBelow = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: layout.width, height: 1))
    host.viewBelow?.keepsVisibleContentInPlace = true
    host.viewBelow?.layout = next.layout
    host.resize()
    host.scroll(to: host.end - 60)
    let place = host.scrollView.contentOffset.y
    layout.setStyle(tall)
    host.resize()
    try #require(host.scrollView.contentOffset.y < place - 1)
    host.scrollView.addSubview(try #require(host.viewBelow))
    next.append("Second\n\n")
    await next.layout.waitForLayout()
    host.resize()
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    host.resize()

    #expect(host.scrollView.contentOffset.y == place)
}

@MainActor
@Test("A scroll that keeps text in view in place stops at the end of the scroll view")
func scrollThatKeepsTextInPlaceStopsAtTheEnd() throws {
    let (layout, tall) = rowsAndCode(codeAbove: true, jobs: HeldJobs())
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    layout.setStyle(tall)
    host.resize()

    #expect(host.scrollView.contentOffset.y <= host.end)
}

@MainActor
@Test("Text in view stays in place when a change moves it past the end of shorter content")
func textInViewStaysWhenAChangeMovesItPastTheEndOfShorterContent() async throws {
    let jobs = HeldJobs()
    let (layout, tall) = rowsAndCode(codeAbove: true, jobs: jobs)
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    let row = try host.firstVisibleFragment()
    let distance = try host.distance(to: row)
    layout.setStyle(tall)
    host.resize()
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    host.resize()
    let after = try host.distance(to: row)

    #expect(abs(after - distance) < 0.5)
}

@MainActor
@Test(
    "A style change and a reset to an empty document in the same update leave the offset at the top"
)
func styleChangeAndResetToAnEmptyDocumentLeaveTheOffsetAtTheTop() throws {
    let (layout, tall) = rowsAndCode(codeAbove: true, jobs: HeldJobs())
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    layout.setStyle(tall)
    layout.restart(with: TestDocument([]))
    host.resize()

    #expect(host.scrollView.contentOffset.y == 0)
}

@MainActor
@Test("A reset of a document above the visible area moves the offset by its height once")
func resetOfADocumentAboveTheVisibleAreaMovesTheOffsetOnce() throws {
    let rows = TestList(items: (0..<70).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let notes = TestList(items: (0..<8).map { (nil, [.paragraph([.text("Note \($0)")])]) })
    let above = makePendingLayout(TestDocument([.list(notes)]), jobs: HeldJobs())
    let below = makePendingLayout(TestDocument([.list(rows)]), jobs: HeldJobs())
    above.ensureLayout(in: 0..<1_000)
    below.ensureLayout(in: 0..<4_000)
    let host = try ScrolledDocument(above)
    let view = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: below.width, height: 1))
    view.keepsVisibleContentInPlace = true
    view.layout = below
    host.viewBelow = view
    host.attach()
    host.scrollView.addSubview(view)
    host.resize()
    host.scroll(to: host.end)
    func top(of fragment: PlacedFragment) throws -> CGFloat {
        let latest = try #require(below.allFragments().first { $0.id == fragment.id })
        return view.frame.minY + latest.top - host.scrollView.contentOffset.y
    }
    let offset = host.scrollView.contentOffset.y
    let row = try #require(below.allFragments().first { view.frame.minY + $0.top > offset })
    let distance = try top(of: row)
    above.restart(with: TestDocument([]))
    host.resize()
    let after = try top(of: row)

    #expect(abs(after - distance) < 0.5)
}

@MainActor
@Test(
    "Replacing a document above the visible area with a taller one moves the offset by the difference"
)
func replacingADocumentAboveTheVisibleAreaMovesTheOffsetByTheDifference() throws {
    let (host, view, rows) = try notesAboveRows()
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    host.surface.layout = notes(14)
    host.resize()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

/// A document of short notes above a document of 70 rows, each in its own Markdown view, scrolled
/// so that a row of the lower document is at the top.
///
/// If `rows` is not `nil`, the lower view shows it in place of the 70 rows.
@MainActor
private func notesAboveRows(
    notes count: Int = 4,
    rows: DocumentLayout? = nil
) throws -> (host: ScrolledDocument, view: MarkdownSurfaceView, rows: DocumentLayout) {
    let list = TestList(items: (0..<70).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let below = rows ?? makePendingLayout(TestDocument([.list(list)]), jobs: HeldJobs())
    below.ensureLayout(in: 0..<4_000)
    let host = try ScrolledDocument(notes(count))
    let view = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: below.width, height: 1))
    view.keepsVisibleContentInPlace = true
    view.layout = below
    host.viewBelow = view
    host.attach()
    host.scrollView.addSubview(view)
    host.resize()
    host.scroll(to: view.frame.minY + 300)
    return (host, view, below)
}

/// Returns a laid-out document of short notes.
@MainActor
private func notes(_ count: Int) -> DocumentLayout {
    let list = TestList(items: (0..<count).map { (nil, [.paragraph([.text("Note \($0)")])]) })
    let layout = makePendingLayout(TestDocument([.list(list)]), jobs: HeldJobs())
    layout.ensureLayout(in: 0..<1_000)
    return layout
}

/// Returns the distance from the top of the visible area to the first row below it.
@MainActor
private func rowDistance(
    in host: ScrolledDocument,
    view: MarkdownSurfaceView,
    rows: DocumentLayout
) throws -> (id: LayoutFragmentID, distance: CGFloat) {
    let offset = host.scrollView.contentOffset.y
    let row = try #require(rows.allFragments().first { view.frame.minY + $0.top > offset })
    return (row.id, view.frame.minY + row.top - offset)
}

/// Returns the distance from the top of the visible area to a row of `rows`.
@MainActor
private func rowDistance(
    of id: LayoutFragmentID,
    in host: ScrolledDocument,
    view: MarkdownSurfaceView,
    rows: DocumentLayout
) throws -> CGFloat {
    let row = try #require(rows.allFragments().first { $0.id == id })
    return view.frame.minY + row.top - host.scrollView.contentOffset.y
}

@MainActor
@Test("A replacement measured before the host resizes moves the offset by the height it shows")
func replacementMeasuredBeforeTheResizeMovesTheOffsetByTheShownHeight() throws {
    let (host, view, rows) = try notesAboveRows()
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    let list = TestList(items: (0..<14).map { (nil, [.paragraph(narrow("Note \($0)"))]) })
    let replacement = makePendingLayout(TestDocument([.list(list)]), jobs: HeldJobs())
    let estimate = replacement.height
    host.surface.layout = replacement
    replacement.ensureLayout(in: 0..<1_000)
    try #require(abs(replacement.height - estimate) > 1)
    host.resize()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

@MainActor
@Test("A replacement created at width 0 keeps the offset once the host measures it at its width")
func replacementCreatedAtWidthZeroKeepsTheOffsetOnceMeasured() throws {
    let (host, view, rows) = try notesAboveRows()
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    let list = TestList(items: (0..<14).map { (nil, [.paragraph([.text("Note \($0)")])]) })
    let replacement = makePendingLayout(TestDocument([.list(list)]), width: 0, jobs: HeldJobs())
    host.surface.layout = replacement
    _ = replacement.height(forProposedWidth: host.layout.width)
    host.resize()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

@MainActor
@Test("A reset to an empty document and a replacement before the host resizes keep the offset")
func resetAndReplacementBeforeTheResizeKeepTheOffset() throws {
    let (host, view, rows) = try notesAboveRows()
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    host.layout.restart(with: TestDocument([]))
    host.surface.layout = notes(4)
    host.resize()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

@MainActor
@Test("Replacing the first document after a scroll that set the bounds to it keeps the offset")
func replacingTheFirstDocumentAfterABoundsScrollToItKeepsTheOffset() throws {
    let (host, _, _) = try notesAboveRows()
    host.scrollView.bounds.origin.y = 0
    host.surface.layout = notes(14)
    host.resize()

    #expect(host.scrollView.contentOffset.y == 0)
}

@MainActor
@Test(
    "A row below a document that a reset empties stays when its own document changes before the layout"
)
func rowBelowAnEmptiedDocumentStaysWhenItsDocumentChangesBeforeTheLayout() throws {
    let (below, _) = rowsAndCode(jobs: HeldJobs())
    let (host, view, rows) = try notesAboveRows(notes: 30, rows: below)
    host.footer = 900
    host.resize()
    host.scroll(to: host.end - 560)
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    host.layout.restart(with: TestDocument([]))
    let offset = host.scrollView.contentOffset.y
    host.resize(performsLayout: false)
    try #require(host.scrollView.contentOffset.y < offset)
    rows.setStyle(TextSize.standard.style)
    host.resize()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

@MainActor
@Test("A reader returns to their text when the text above it moves while the content is shorter")
func readerReturnsToTheirTextWhenTheTextAboveItMovesWhileTheContentIsShorter() async throws {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.bottom += 600
    padded.headingPadding[0].top += 40
    var tall = TextSize.standard.style
    tall.code.lineHeight = .exact(points: 64)
    let lines = (0..<12).map { String(repeating: "a", count: 200) + "\($0)" }
    let rows = TestList(items: (0..<40).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let document = TestDocument([
        .list(rows), .heading(1, [.text("Title")]), .code(info: "swift", lines: lines),
    ])
    let jobs = HeldJobs()
    let layout = makePendingLayout(document, style: padded, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<4_000)
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    let heading = try #require(layout.allFragments().first { $0.layout.text == "Title" })
    host.scroll(to: heading.top + 20)
    let distance = try host.distance(to: heading)
    layout.setStyle(tall)
    host.resize()
    try #require(host.scrollView.contentOffset.y < heading.top)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    host.resize()
    let after = try host.distance(to: heading)

    #expect(abs(after - distance) < 0.5)
}

@MainActor
@Test("A drag that starts after UIKit moved the offset to a shorter end keeps the offset")
func dragAfterUIKitMovedTheOffsetToAShorterEndKeepsTheOffset() async throws {
    let jobs = HeldJobs()
    let (layout, tall) = rowsAndCode(jobs: jobs)
    let scrollView = DraggedScrollView()
    scrollView.isDragged = false
    let host = try ScrolledDocument(layout, in: scrollView)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    layout.setStyle(tall)
    host.resize()
    let offset = host.scrollView.contentOffset.y
    try #require(abs(offset - host.end) < 0.5)
    try scrollView.touchDown()
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    host.resize()

    #expect(host.scrollView.contentOffset.y == offset)
}

@MainActor
@Test("A drag that starts after a change and before the host resizes keeps the offset")
func dragThatStartsBeforeTheResizeKeepsTheOffset() async throws {
    let jobs = HeldJobs()
    let (layout, tall) = rowsAndCode(jobs: jobs)
    let scrollView = DraggedScrollView()
    scrollView.isDragged = false
    let host = try ScrolledDocument(layout, in: scrollView)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    layout.setStyle(tall)
    host.resize()
    let offset = host.scrollView.contentOffset.y
    try #require(abs(offset - host.end) < 0.5)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    try scrollView.touchDown()
    host.resize()

    #expect(host.scrollView.contentOffset.y == offset)
}

@MainActor
@Test("A scroll that sets the bounds of the scroll view moves the reader's place")
func scrollThatSetsTheBoundsMovesTheReadersPlace() async throws {
    let jobs = HeldJobs()
    let (layout, tall) = rowsAndCode(jobs: jobs)
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    host.scroll(to: host.end)
    host.scrollView.bounds.origin.y = 100
    try #require(host.scrollView.contentOffset.y == 100)
    layout.setStyle(tall)
    host.resize()
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    host.resize()

    #expect(host.scrollView.contentOffset.y == 100)
}

@MainActor
@Test("A scroll that sets the bounds after a change and before the host resizes moves the place")
func scrollThatSetsTheBoundsBeforeTheResizeMovesThePlace() throws {
    let (layout, tall) = rowsAndCode(jobs: HeldJobs())
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    host.scroll(to: 300)
    layout.setStyle(tall)
    host.scrollView.bounds.origin.y = 100
    host.resize()

    #expect(host.scrollView.contentOffset.y == 100)
}

@MainActor
@Test("A row stays in place when the padding around it returns before the view lays out")
func rowStaysWhenThePaddingAroundItReturnsBeforeTheViewLaysOut() throws {
    let (layout, _) = rowsAndCode(codeAbove: true, padding: 600, jobs: HeldJobs())
    let padded = layout.style
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 300)
    let row = try host.firstVisibleFragment()
    try #require(row.layout.text.contains("Row"))
    let distance = try host.distance(to: row)
    layout.setStyle(TextSize.standard.style)
    let offset = host.scrollView.contentOffset.y
    host.resize(performsLayout: false)
    try #require(host.scrollView.contentOffset.y < offset)
    layout.setStyle(padded)
    host.resize()

    #expect(abs(try host.distance(to: row) - distance) < 0.5)
}

@MainActor
@Test(
    "A scroll that sets the bounds before UIKit moves the offset to a shorter end moves the place"
)
func scrollThatSetsTheBoundsBeforeUIKitMovesTheOffsetToAShorterEndMovesThePlace() throws {
    let (layout, _) = rowsAndCode(jobs: HeldJobs())
    let padded = layout.style
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    let end = host.end
    host.scroll(to: end)
    layout.setStyle(TextSize.standard.style)
    host.scrollView.bounds.origin.y = end - 60
    host.resize()
    try #require(host.scrollView.contentOffset.y < end - 60)
    layout.setStyle(padded)
    host.resize()

    #expect(host.scrollView.contentOffset.y == end - 60)
}

@MainActor
@Test("The first change after a view joins an empty scroll view keeps the offset at the top")
func firstChangeAfterAViewJoinsAnEmptyScrollViewKeepsTheOffset() throws {
    let (layout, _) = rowsAndCode(jobs: HeldJobs())
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    layout.setStyle(TextSize.standard.style)
    host.resize()

    #expect(host.end > 0)
    #expect(host.scrollView.contentOffset.y == 0)
}

@MainActor
@Test(
    "A reader at the top or below it stays there when the document fits the scroll view for a moment",
    arguments: [0, 40] as [CGFloat]
)
func readerStaysWhenTheDocumentFitsForAMoment(place: CGFloat) async throws {
    let jobs = HeldJobs()
    let (layout, tall) = rowsAndCode(rows: 18, jobs: jobs)
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 20)
    host.scroll(to: place)
    layout.setStyle(tall)
    host.resize()
    try #require(host.scrollView.contentSize.height <= host.scrollView.bounds.height)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    host.resize()
    try #require(host.end > place)

    #expect(host.scrollView.contentOffset.y == place)
}

extension SelectionTests {
    @Test(
        "A selection held at the end of the scroll view stays in place when the text above it moves"
    )
    func selectionHeldAtTheEndStaysWhenTheTextAboveItMoves() async throws {
        let style = TextSize.standard.style
        let document = DocumentStorage(width: LayoutSample.width, style: style)
        let layout = document.layout
        let paragraphs = String(repeating: "Hello hello\n\n", count: 45)
        document.update(text: "# Title\n\n" + paragraphs, isComplete: false)
        await layout.waitForLayout()
        let host = try ScrolledDocument(layout)
        host.attach()
        host.footer = 100
        host.resize()
        host.scroll(to: host.end)
        host.footer = 0
        host.resize()
        let point = CGPoint(x: 2, y: host.scrollView.contentOffset.y + 100)
        let start = try #require(host.surface.closestPosition(to: point))
        let end = try #require(host.surface.position(from: start, offset: 5))
        host.surface.selectedTextRange = host.surface.textRange(from: start, to: end)
        func selectionTop() throws -> CGFloat {
            let range = try #require(host.surface.selectedTextRange)
            return host.surface.firstRect(for: range).minY - host.scrollView.contentOffset.y
        }
        let top = try selectionTop()
        document.append(String(repeating: "Some more\n\n", count: 10))
        await layout.waitForLayout()
        host.resize()
        var tall = style
        tall.headingPadding = style.headingPadding.map { _ in BlockPadding(top: 200, bottom: 0) }
        layout.setStyle(tall)
        await layout.waitForLayout()
        host.resize()
        let after = try selectionTop()

        #expect(abs(after - top) < 0.5)
    }

    @Test("A selection held at the end stays in place when a block above it gets shorter")
    func selectionHeldAtTheEndStaysWhenABlockAboveItGetsShorter() throws {
        var padded = TextSize.standard.style
        padded.codeBlockPadding.bottom += 100
        let lines = (0..<12).map { String(repeating: "a", count: 200) + "\($0)" }
        let rows = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Row \($0)")])]) })
        let document = TestDocument([.code(info: "swift", lines: lines), .list(rows)])
        let layout = makePendingLayout(document, style: padded, jobs: HeldJobs())
        layout.synchronousBudget = .zero
        layout.ensureLayout(in: 0..<4_000)
        let host = try ScrolledDocument(layout)
        host.attach()
        host.resize()
        host.scroll(to: host.end)
        let point = CGPoint(x: 2, y: host.scrollView.contentOffset.y + 100)
        let start = try #require(host.surface.closestPosition(to: point))
        let end = try #require(host.surface.position(from: start, offset: 3))
        host.surface.selectedTextRange = host.surface.textRange(from: start, to: end)
        func selectionTop() throws -> CGFloat {
            let range = try #require(host.surface.selectedTextRange)
            return host.surface.firstRect(for: range).minY - host.scrollView.contentOffset.y
        }
        let top = try selectionTop()
        layout.setStyle(TextSize.standard.style)
        host.resize()
        let after = try selectionTop()

        #expect(abs(after - top) < 0.5)
    }

    @Test("A selection held at the end moves once for two changes that arrive before the scroll")
    func selectionHeldAtTheEndMovesOnceForTwoChangesBeforeTheScroll() throws {
        var padded = TextSize.standard.style
        padded.codeBlockPadding.bottom += 100
        let lines = (0..<12).map { String(repeating: "a", count: 200) + "\($0)" }
        let rows = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Row \($0)")])]) })
        let document = TestDocument([.code(info: "swift", lines: lines), .list(rows)])
        let layout = makePendingLayout(document, style: padded, jobs: HeldJobs())
        layout.synchronousBudget = .zero
        layout.ensureLayout(in: 0..<4_000)
        let host = try ScrolledDocument(layout)
        host.attach()
        host.resize()
        host.scroll(to: host.end)
        let point = CGPoint(x: 2, y: host.scrollView.contentOffset.y + 100)
        let start = try #require(host.surface.closestPosition(to: point))
        let end = try #require(host.surface.position(from: start, offset: 3))
        host.surface.selectedTextRange = host.surface.textRange(from: start, to: end)
        func selectionTop() throws -> CGFloat {
            let range = try #require(host.surface.selectedTextRange)
            return host.surface.firstRect(for: range).minY - host.scrollView.contentOffset.y
        }
        let top = try selectionTop()
        let offset = host.scrollView.contentOffset.y
        layout.setStyle(TextSize.standard.style)
        host.surface.frame.size.height = host.surface.intrinsicContentSize.height
        host.scrollView.contentSize.height = host.surface.frame.maxY
        try #require(host.scrollView.contentOffset.y < offset - 50)
        layout.setStyle(padded)
        host.resize()
        let after = try selectionTop()

        #expect(abs(after - top) < 0.5)
    }

    @Test("A selection that starts while the end keeps the offset above the place moves the anchor")
    func selectionStartedAboveThePlaceMovesTheAnchorToTheTextInView() throws {
        var padded = TextSize.standard.style
        padded.codeBlockPadding.bottom += 300
        let lines = (0..<12).map { String(repeating: "a", count: 200) + "\($0)" }
        let rows = TestList(items: (0..<40).map { (nil, [.paragraph([.text("Row \($0)")])]) })
        let document = TestDocument([
            .list(rows), .heading(1, [.text("Title")]), .code(info: "swift", lines: lines),
        ])
        let layout = makePendingLayout(document, style: padded, jobs: HeldJobs())
        layout.synchronousBudget = .zero
        layout.ensureLayout(in: 0..<4_000)
        let host = try ScrolledDocument(layout)
        host.attach()
        host.resize()
        let heading = try #require(layout.allFragments().first { $0.layout.text == "Title" })
        host.scroll(to: heading.top + 20)
        layout.setStyle(TextSize.standard.style)
        host.resize()
        try #require(layout.anchor > host.scrollView.contentOffset.y + 100)
        let point = CGPoint(x: 2, y: host.scrollView.contentOffset.y + 10)
        let start = try #require(host.surface.closestPosition(to: point))
        let end = try #require(host.surface.position(from: start, offset: 3))
        host.surface.selectedTextRange = host.surface.textRange(from: start, to: end)

        #expect(layout.anchor == host.scrollView.contentOffset.y)
    }
}

@MainActor
@Test("A view at the end of a scroll view that the reader drags lays out only its visible area")
func viewAtTheEndOfADraggedScrollViewLaysOutItsVisibleArea() throws {
    let lines: [TestInline] = (0..<20).flatMap { _ -> [TestInline] in [.text("x"), .lineSeparator] }
    let items = TestList(items: (0..<50).map { (nil, [.paragraph(lines + [.text("Item \($0)")])]) })
    let top = makePendingLayout(TestDocument([.list(items)]), jobs: HeldJobs()).height + 10
    let document = TestDocument([.list(items), .paragraph([.text("Closing")])])
    let layout = makePendingLayout(document, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: top..<(top + 1))
    let host = try ScrolledDocument(layout, in: DraggedScrollView())
    host.attach()
    host.scrollView.contentSize = CGSize(width: layout.width, height: layout.height)
    host.surface.frame.size.height = layout.height
    host.scrollView.contentOffset.y = host.end
    host.surface.layoutIfNeeded()
    host.resize()
    let offset = host.scrollView.contentOffset.y
    let visible = offset..<(offset + host.scrollView.bounds.height)
    let fragments = layout.allFragments().filter { $0.layout.text.contains("Item") }

    #expect(!fragments.isEmpty)
    #expect(fragments.allSatisfy { visible.overlaps($0.top..<($0.top + $0.layout.height)) })
}

private final class DraggedScrollView: UIScrollView {
    var isDragged = true

    override var isTracking: Bool { isDragged }

    /// Starts a drag with a touch that lands in the scroll view, as the reader's finger does.
    func touchDown() throws {
        let recognizer = try #require(gestureRecognizers?.first { $0 is TouchDownRecognizer })
        isDragged = true
        recognizer.touchesBegan([], with: UIEvent())
    }
}

/// A Markdown view that keeps the reader's place in a scroll view whose host gives the view the
/// document's height in its next layout pass.
@MainActor
private final class ScrolledDocument {
    let layout: DocumentLayout
    let window: UIWindow
    let scrollView: UIScrollView
    let surface: MarkdownSurfaceView

    /// A second Markdown view right below the first one, which counts in the content even
    /// before it joins the scroll view.
    var viewBelow: MarkdownSurfaceView?

    /// The height of the content below the Markdown views.
    var footer: CGFloat = 0

    init(_ layout: DocumentLayout, in scrollView: UIScrollView = UIScrollView()) throws {
        self.layout = layout
        self.scrollView = scrollView
        window = try makeWindow()
        scrollView.frame = window.bounds
        scrollView.contentInsetAdjustmentBehavior = .never
        window.addSubview(scrollView)
        window.isHidden = false
        surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: layout.width, height: 1))
        surface.keepsVisibleContentInPlace = true
        surface.layout = layout
    }

    /// The largest content offset at which the scroll view rests.
    var end: CGFloat {
        max(0, scrollView.contentSize.height - scrollView.bounds.height)
    }

    /// Adds the Markdown view to the scroll view.
    func attach() {
        scrollView.addSubview(surface)
    }

    /// Gives the Markdown views their heights and lays them out, as the host does.
    ///
    /// If `performsLayout` is `false`, the views keep their layout until the next layout pass.
    func resize(performsLayout: Bool = true) {
        surface.frame.size.height = surface.intrinsicContentSize.height
        var bottom = surface.frame.maxY
        if let viewBelow {
            let height = viewBelow.intrinsicContentSize.height
            viewBelow.frame = CGRect(x: 0, y: bottom, width: layout.width, height: height)
            bottom = viewBelow.frame.maxY
        }
        scrollView.contentSize = CGSize(width: layout.width, height: bottom + footer)
        guard performsLayout else {
            return
        }
        surface.layoutIfNeeded()
        viewBelow?.layoutIfNeeded()
    }

    /// Scrolls the scroll view as the reader does and lays out the Markdown view.
    func scroll(to offset: CGFloat) {
        scrollView.contentOffset.y = offset
        surface.layoutIfNeeded()
    }

    /// Returns the first fragment that starts below the top of the visible area.
    func firstVisibleFragment() throws -> PlacedFragment {
        let top = scrollView.contentOffset.y
        return try #require(layout.allFragments().first { $0.top > top })
    }

    /// Returns the distance from the top of the visible area to a fragment, in its latest layout.
    func distance(to fragment: PlacedFragment) throws -> CGFloat {
        let latest = try #require(layout.allFragments().first { $0.id == fragment.id })
        return latest.top - scrollView.contentOffset.y
    }
}

/// Returns a laid-out document of rows and a code block in a style that pads the bottom of code
/// blocks by `padding` more points, and the standard style with code lines 64 points tall.
///
/// The document lays out the code lines of the second style in a job of `jobs`. If `codeAbove` is
/// `true`, a second code block comes before the rows.
@MainActor
private func rowsAndCode(
    rows: Int = 60,
    codeAbove: Bool = false,
    padding: CGFloat = 100,
    jobs: HeldJobs
) -> (layout: DocumentLayout, style: LayoutStyle) {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.bottom += padding
    var tall = TextSize.standard.style
    tall.code.lineHeight = .exact(points: 64)
    let lines = (0..<12).map { String(repeating: "a", count: 200) + "\($0)" }
    let code = TestBlock.code(info: "swift", lines: lines)
    let list = TestList(items: (0..<rows).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let blocks: [TestBlock] = codeAbove ? [code, .list(list), code] : [.list(list), code]
    let layout = makePendingLayout(TestDocument(blocks), style: padded, jobs: jobs)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<4_000)
    return (layout, tall)
}

@MainActor
@Test("A view that a reset moves to the end of shorter content follows the next document")
func viewMovedToTheEndByAResetFollowsTheNextDocument() throws {
    let rows = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let document = TestDocument([.list(rows)])
    let layout = makePendingLayout(document, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    let window = try makeWindow()
    let scrollView = UIScrollView(frame: window.bounds)
    scrollView.contentInsetAdjustmentBehavior = .never
    window.addSubview(scrollView)
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: layout.width, height: 1))
    surface.keepsVisibleContentInPlace = true
    surface.layout = layout
    scrollView.addSubview(surface)
    func resize() {
        surface.frame.size.height = surface.intrinsicContentSize.height
        scrollView.contentSize = surface.frame.size
        surface.layoutIfNeeded()
    }
    resize()
    scrollView.contentOffset.y = 300
    surface.layoutIfNeeded()
    layout.restart(with: TestDocument([]))
    resize()
    try #require(scrollView.contentOffset.y == 0)
    layout.show(document)
    resize()

    #expect(scrollView.contentSize.height > window.bounds.height + 300)
    #expect(
        abs(scrollView.contentOffset.y + window.bounds.height - scrollView.contentSize.height) < 1
    )
}

@MainActor
@Test(
    "A reset of a document in two scroll views starts over only where the reader reads the document"
)
func resetStartsOverOnlyInTheScrollViewThatReadsTheDocument() throws {
    let rows = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let layout = makePendingLayout(TestDocument([.list(rows)]), jobs: HeldJobs())
    layout.ensureLayout(in: 0..<4_000)
    let following = try ScrolledDocument(layout)
    following.footer = 2_000
    following.attach()
    following.resize()
    following.scroll(to: following.end)
    let reading = try ScrolledDocument(layout)
    reading.attach()
    reading.resize()
    reading.scroll(to: 300)
    let more = TestList(items: (0..<90).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let document = TestDocument([.list(more)])
    layout.restart(with: document)
    following.resize()
    reading.resize()

    #expect(following.scrollView.contentOffset.y == following.end)
}

@MainActor
@Test("A reader of the first line of a document that a reset clears follows the next document")
func readerOfTheFirstLineOfAClearedDocumentFollowsTheNextDocument() throws {
    let rows = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let document = TestDocument([.list(rows)])
    let layout = makePendingLayout(document, jobs: HeldJobs())
    layout.ensureLayout(in: 0..<4_000)
    let host = try ScrolledDocument(layout)
    host.attach()
    host.resize()
    layout.restart(with: TestDocument([]))
    host.resize()
    layout.show(document)
    host.resize()

    #expect(host.end > 300)
    #expect(host.scrollView.contentOffset.y == host.end)
}

@MainActor
@Test(
    "A reader of an empty document follows the text of a parse only if another text has grown",
    arguments: [true, false]
)
func readerOfAnEmptyDocumentFollowsTheTextOfAParse(hasGrowingText: Bool) async throws {
    let layout = makePendingLayout(TestDocument([]), jobs: HeldJobs())
    let host = try ScrolledDocument(layout)
    host.attach()
    let next = DocumentStorage(width: layout.width, style: TextSize.standard.style)
    next.update(text: "First\n\n", isComplete: false)
    await next.layout.waitForLayout()
    let view = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: layout.width, height: 1))
    view.keepsVisibleContentInPlace = true
    view.layout = next.layout
    host.viewBelow = view
    host.scrollView.addSubview(view)
    host.resize()
    if hasGrowingText {
        next.append("Second\n\n")
        await next.layout.waitForLayout()
        host.resize()
    }
    let rows = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let document = TestDocument([.list(rows)])
    layout.waitForBlocks(of: String(repeating: "Row\n\n", count: 60))
    layout.restart(with: document)
    host.resize()

    #expect(host.end > 0)
    #expect(host.scrollView.contentOffset.y == (hasGrowingText ? host.end : 0))
}

/// Lays out a document as a view does when it scrolls up from a laid-out fragment, and returns the
/// distance from the anchor to that fragment afterward.
@MainActor
private func distanceAfterScrollingUp(
    _ layout: DocumentLayout,
    to text: String,
    by distance: CGFloat
) throws -> CGFloat {
    let fragment = try #require(layout.allFragments().first { $0.layout.text.hasSuffix(text) })
    ensureLayoutAsAView(layout, in: (fragment.top - distance)..<(fragment.top + 600 - distance))
    let shown = try #require(layout.allFragments().first { $0.id == fragment.id })
    return shown.top - layout.anchor
}

/// Returns a 20-line paragraph followed by a list of 120 short items.
///
/// If `endingInALongLink` is `true`, the paragraph ends in a link too long to lay out on the
/// main actor. If `withANote` is `true`, a one-line paragraph comes between it and the list.
/// If `firstItem` is not `nil`, the first item has that text.
private func paragraphAboveItems(
    endingInALongLink: Bool = false,
    withANote: Bool = false,
    firstItem: [TestInline]? = nil
) -> TestDocument {
    let lines: [TestInline] = (0..<20).flatMap { line -> [TestInline] in
        line < 19 ? [.text("Line"), .lineSeparator] : [.text("Line")]
    }
    let paragraph = TestBlock.paragraph(
        endingInALongLink ? lines + [.lineSeparator] + longLink() : lines
    )
    let note = withANote ? [TestBlock.paragraph([.text("Note")])] : []
    let items = TestList(
        items: (0..<120).map { item in
            let text = item == 0 ? firstItem ?? [.text("Item 0")] : [.text("Item \(item)")]
            return (nil, [.paragraph(text)])
        }
    )
    return TestDocument([paragraph] + note + [.list(items)])
}

/// Returns a link whose destination is too long to lay out on the main actor.
private func longLink() -> [TestInline] {
    [.link("https://example.com/" + String(repeating: "a", count: 2_100), [.text("Link")])]
}

/// Returns a text whose narrow letters fit on one line, although its estimated height is that of two.
private func narrow(_ text: String) -> [TestInline] {
    [.text(String(repeating: "i", count: 50) + " " + text)]
}

/// Lays out a document for a visible area as a view does, which sets the anchor to the top of the
/// area and the visible height, and owns the anchor during the call.
@MainActor
private func ensureLayoutAsAView(_ layout: DocumentLayout, in visible: Range<CGFloat>) {
    let view = UIView()
    layout.anchor = visible.lowerBound
    layout.anchorOwner = view
    layout.visibleHeight = visible.upperBound - visible.lowerBound
    withExtendedLifetime(view) {
        layout.ensureLayout(in: visible, followsAnchor: true)
    }
}

/// Returns a list of 120 short items in which item 7 has 20 lines.
private func listWithATallItem() -> TestDocument {
    let tallItem: [TestInline] = (0..<20).flatMap { line -> [TestInline] in
        line < 19 ? [.text("x"), .lineSeparator] : [.text("x")]
    }
    return TestDocument([
        .list(
            TestList(
                items: (0..<120).map { item in
                    (nil, [.paragraph(item == 7 ? tallItem : [.text("Item \(item)")])])
                }
            )
        )
    ])
}

/// Draws the code blocks in the plot language with a view that shows their language.
private struct PlotRenderer: MarkdownStreamingCodeBlockRenderer {
    func drawsBlocks(in language: String?) -> Bool {
        language == "plot"
    }

    func makeBody(code: MarkdownStreamingCode) -> some View {
        Text(code.language ?? "")
    }
}

@MainActor
@Test(
    "A view that lays out the document while a new style reports its heights lays out no block in two styles"
)
func layoutWhileANewStyleReportsHeightsKeepsOneStylePerBlock() async throws {
    let document = TestDocument([
        .code(info: "plot", lines: ["1 2 3"]),
        .code(info: "swift", lines: (0..<200).map { "let value\($0) = \($0)" }),
    ])
    let whole = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 20_000)
    let layout = makePendingLayout(document, jobs: HeldJobs())
    layout.codeBlockRenderers = [CodeBlockRenderer(PlotRenderer())]
    let plot = try #require(layout.customBlocks(in: whole).first?.id)
    layout.setHeight(50, ofCustomBlock: plot)
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<300)
    try #require(layout.allFragments().count == 1)
    var style = TextSize.standard.style
    style.code.font = style.code.font.withSize(style.code.font.pointSize * 2)
    layout.onChange = { [weak layout] _ in layout?.ensureLayout(in: 0..<3_000) }
    layout.setStyle(style)
    let fragments = layout.allFragments()
    try #require(fragments.count > 2)

    #expect(Set(fragments.dropLast().map(\.layout.height)).count == 1)
}

@MainActor
@Test("A block that a view cannot lay out in a new style stays where the blocks after it expect")
func blockThatCannotBeLaidOutInANewStyleStaysInPlace() async throws {
    let whole = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 20_000)
    let document = TestDocument([
        .paragraph([.text("Opening paragraph.")]),
        .code(info: "swift", lines: [String(repeating: "x", count: 3_000)]),
        .paragraph([.text("Closing paragraph.")]),
    ])
    let layout = makePendingLayout(document, jobs: HeldJobs())
    layout.ensureLayout(in: 0..<2_000)
    try #require(layout.allFragments().count == 2)
    var style = TextSize.standard.style
    style.codeBlockPadding.top += 70
    layout.setStyle(style)
    layout.ensureLayout(in: 0..<2_000)
    let card = try #require(layout.cards(in: whole).first)
    let closing = try #require(layout.allFragments().last)

    #expect(card.frame.maxY <= closing.top)
}

@MainActor
@Test("A heading too long to lay out within a frame stays where the document reported it")
func headingTooLongToLayOutStaysWhereTheDocumentReportedIt() throws {
    let whole = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 20_000)
    var style = TextSize.standard.style
    style.headingPadding = style.headingPadding.map { _ in BlockPadding(top: 100, bottom: 0) }
    style.headingBackgrounds = style.headingPadding.map { _ in
        BlockBackground(color: .systemRed, cornerRadius: 4)
    }
    let title = String(repeating: "A title that goes on. ", count: 110)
    let paragraph = TestDocument([
        .paragraph([.text("Opening paragraph.")]), .paragraph([.text(title)]),
    ])
    let heading = TestDocument([
        .paragraph([.text("Opening paragraph.")]), .heading(1, [.text(title)]),
    ])
    let layout = makePendingLayout(paragraph, style: style, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<2_000)
    try #require(layout.allFragments().count == 1)
    layout.update(from: paragraph, to: heading)
    layout.ensureLayout(in: 0..<2_000)
    let background = try #require(layout.backgrounds(in: whole).first)

    #expect(background.frame.maxY <= layout.height + 0.5)
}

@MainActor
@Test("A code card that a new style moves up keeps the laid-out text that the visible area shows")
func codeCardThatANewStyleMovesUpKeepsTheTextInView() throws {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.top += 100
    let document = TestDocument([
        .code(info: "swift", lines: (0..<96).map { "let value\($0) = \($0)" })
    ])
    let layout = makePendingLayout(document, style: padded, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.ensureLayout(in: 0..<200)
    let first = try #require(layout.allFragments().first)
    try #require(layout.allFragments().count == 1)
    let end = first.top + first.layout.height
    layout.setStyle(TextSize.standard.style)
    layout.ensureLayout(in: (end - 20)..<(end + 300))

    #expect(layout.allFragments().first?.layout.text == first.layout.text)
}

@MainActor
@Test("The first screen after a style change lays out the text that the new style puts in view")
func firstScreenAfterAStyleChangeLaysOutTextInView() async throws {
    let style = TextSize.standard.style
    var earlier = style
    earlier.codeBlockPadding.bottom += 100
    let document = TestDocument([
        .code(info: "swift", lines: ["let x = 1"]),
        .paragraph([.text("First paragraph.")]),
        .paragraph([.text("Second paragraph.")]),
    ])
    let reference = makePendingLayout(document, style: style)
    await reference.waitForLayout()
    let referenceFragments = reference.allFragments()
    try #require(referenceFragments.count == 3)
    let layout = makePendingLayout(document, style: earlier, jobs: HeldJobs())
    layout.synchronousBudget = .zero
    layout.setStyle(style)
    layout.ensureLayout(in: (referenceFragments[1].top + 1)..<(referenceFragments[2].top + 1))

    #expect(layout.allFragments().count { $0.card == nil } == 2)
}

@MainActor
@Test("A view that stops showing a document leaves the view that shows it now subscribed")
func reusedViewKeepsTheCurrentViewSubscribed() async throws {
    let short = TestDocument([
        .paragraph([.text("Short opening.")]),
        .list(TestList(items: (1...30).map { (nil, [.paragraph([.text("Item number \($0)")])]) })),
    ])
    let long = TestDocument([
        .paragraph([.text(String(repeating: "A much longer opening that wraps. ", count: 8))]),
        .list(TestList(items: (1...30).map { (nil, [.paragraph([.text("Item number \($0)")])]) })),
    ])
    let layout = await makeLayoutAtOnce(short)
    let anchored = try #require(
        layout.allFragments().first { $0.layout.text.hasSuffix("Item number 20") }
    )
    layout.anchor = anchored.top
    let reused = MarkdownSurfaceView(frame: .zero)
    let current = MarkdownSurfaceView(frame: .zero)
    reused.layout = layout
    current.layout = layout
    reused.layout = nil
    layout.anchorOwner = current
    var shifts: [CGFloat] = []
    current.onAnchorShift = { shifts.append($0) }
    layout.update(from: short, to: long)
    await layout.waitForLayout()
    #expect(shifts.reduce(0, +) > 0)
}

@MainActor
@Test("A full replacement drops the layouts that a running job makes of the replaced blocks")
func fullReplacementDropsRunningLayouts() async {
    let first = TestDocument([.paragraph([.text("First version")])])
    let second = TestDocument([.paragraph([.text("Second version")])])
    let jobs = HeldJobs()
    let layout = makePendingLayout(first, jobs: jobs)
    jobs.startNext()
    layout.restart(with: second)
    await jobs.held()
    #expect(layout.allFragments().isEmpty)
    jobs.isHolding = false
    jobs.startNext()
    await layout.waitForLayout()
    #expect(layout.allFragments().map(\.layout.text) == ["Second version"])
}
