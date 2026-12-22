import CoreGraphics
import RorkMarkdown
import SwiftUI
import Testing
import UIKit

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
private func lines(of reply: ReplyLayout) -> [CGFloat] {
    reply.allUnits().flatMap { unit in unit.layout.lines.map { unit.top + $0.baseline } }
}

/// Holds the work that a reply schedules for the next frame until a test runs it.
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

/// Holds the start of each layout job until the test lets it run.
@MainActor
final class HeldJobs {
    private var starts: [@MainActor @Sendable () -> Void] = []
    private var holdWaiters: [CheckedContinuation<Void, Never>] = []
    var isHolding = true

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

@MainActor
private func unlaidOut(
    _ document: TestDocument,
    width: CGFloat = LayoutSample.width,
    style: LayoutStyle = TextSize.standard.style,
    jobs: HeldJobs? = nil
) -> ReplyLayout {
    let reply =
        if let jobs {
            ReplyLayout(width: width, style: style, schedule: jobs.schedule)
        } else {
            ReplyLayout(width: width, style: style)
        }
    var replacement = PatchChanges()
    replacement.isFullReplacement = true
    reply.apply(replacement, blocks: document.blocks, source: document.source, plainTextFrom: nil)
    return reply
}

@MainActor
private func laidOutAtOnce(
    _ document: TestDocument,
    width: CGFloat = LayoutSample.width
) async -> ReplyLayout {
    let reply = unlaidOut(document, width: width)
    await reply.laidOut()
    return reply
}

@MainActor
@Test(
    "A reply that streams in a few characters at a time puts every line where a reply laid out at once does",
    arguments: [1, 4]
)
func streamedReplyMatchesWholeReply(patchesPerJob: Int) async {
    let streamed = ReplyLayout(width: LayoutSample.width, style: TextSize.standard.style)
    var stream = StreamedDocument(mixedDocument)
    var step = 0
    while !stream.isComplete {
        let changes = stream.reveal(upTo: stream.length + 23)
        streamed.apply(changes, blocks: stream.blocks, source: stream.source, plainTextFrom: nil)
        step += 1
        if step % patchesPerJob == 0 {
            await streamed.laidOut()
        }
    }
    await streamed.laidOut()
    let whole = await laidOutAtOnce(mixedDocument)
    #expect(streamed.allUnits().map(\.layout.text) == whole.allUnits().map(\.layout.text))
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

/// Replaces the opening paragraph and the list of a reply with those of a document.
@MainActor
private func replaceOpeningAndList(of reply: ReplyLayout, with document: TestDocument) {
    var changes = PatchChanges()
    changes.changedBlocks[1] = 1
    changes.changedBlocks[2] = 1
    reply.apply(changes, blocks: document.blocks, source: document.source, plainTextFrom: nil)
}

@MainActor
@Test("A block that grows above the anchor reports how far the content at the anchor moved")
func growthAboveAnchorMovesIt() async throws {
    let (short, long) = listUnderGrowingOpening()
    let reply = await laidOutAtOnce(short)
    let anchored = try #require(
        reply.allUnits().first { $0.layout.text.hasSuffix("Item number 20") }
    )
    reply.anchor = anchored.top + 3
    var shifts: [CGFloat] = []
    reply.onChange = { shifts.append($0) }
    replaceOpeningAndList(of: reply, with: long)
    await reply.laidOut()
    let moved = try #require(reply.allUnits().first { $0.layout.text.hasSuffix("Item number 20") })
    #expect(moved.top > anchored.top)
    #expect(shifts.reduce(0, +) == moved.top - anchored.top)
}

@MainActor
@Test("A view gets no anchor shift after the view that set the anchor stops showing the reply")
func anchorOfARemovedViewMovesNoOtherView() async throws {
    let (short, long) = listUnderGrowingOpening()
    let reply = await laidOutAtOnce(short)
    let anchored = try #require(
        reply.allUnits().first { $0.layout.text.hasSuffix("Item number 20") }
    )
    let staying = UIView()
    let leaving = UIView()
    var stayingShifts: [CGFloat] = []
    var shifts: [CGFloat] = []
    reply.addChangeObserver(staying) { stayingShifts.append($0) }
    reply.addChangeObserver(leaving) { _ in }
    reply.anchor = anchored.top + 3
    reply.anchorOwner = leaving
    reply.removeChangeObserver(leaving)
    reply.onChange = { shifts.append($0) }

    replaceOpeningAndList(of: reply, with: long)
    await reply.laidOut()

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
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    let window = try makeWindow()
    let top = UIView()
    let deep = UIView()
    window.addSubview(top)
    window.addSubview(deep)
    var changes = 0
    reply.addChangeObserver(top) { _ in changes += 1 }
    reply.addChangeObserver(deep) { _ in }
    let topArea: Range<CGFloat> = 0..<300
    let deepArea: Range<CGFloat> = 6_000..<6_300

    for _ in 0..<3 {
        for area in [topArea, deepArea] where reply.needsLayout(in: area) {
            reply.ensureLayout(in: area)
        }
    }

    #expect(!reply.needsLayout(in: topArea))
    #expect(changes == 1)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    #expect(!reply.needsLayout(in: deepArea))
    let whole = await laidOutAtOnce(document)
    #expect(lines(of: reply) == lines(of: whole))
}

@MainActor
@Test("A view outside a window leaves the items of a long list to the view that shows it")
func viewOutsideAWindowLeavesTheItemsToTheShownView() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    let window = try makeWindow()
    let shown = UIView()
    let measuring = UIView()
    window.addSubview(shown)
    reply.addChangeObserver(shown) { _ in }
    reply.addChangeObserver(measuring) { _ in }
    let deepArea: Range<CGFloat> = 6_000..<6_300

    reply.ensureLayout(in: 0..<300)
    reply.ensureLayout(in: deepArea)

    #expect(!reply.needsLayout(in: deepArea))
}

@MainActor
@Test(
    "The first screen of a long list shows its visible items at once and keeps them when the rest arrive",
    arguments: [false, true]
)
func firstScreenKeepsItsUnits(afterTheJobStarts: Bool) async throws {
    let document = TestDocument([
        .paragraph([.text("An opening line.")]),
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) })),
    ])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    if afterTheJobStarts {
        jobs.startNext()
    }
    try #require(reply.needsFirstLayout)
    reply.ensureLayout(in: 0..<300)
    jobs.isHolding = false
    jobs.startNext()
    let firstScreen = reply.allUnits()
    let bottom = try #require(firstScreen.last.map { $0.top + $0.layout.height })
    #expect(bottom >= 300)
    #expect(firstScreen.count < 50)
    await reply.laidOut()
    #expect(reply.allUnits().prefix(firstScreen.count).map(\.serial) == firstScreen.map(\.serial))
    let whole = await laidOutAtOnce(document)
    #expect(reply.allUnits().map(\.layout.text) == whole.allUnits().map(\.layout.text))
    #expect(lines(of: reply) == lines(of: whole))
    #expect(reply.height == whole.height)
}

@MainActor
@Test("A first screen deep inside a long list lays out only the items near it")
func firstScreenDeepInsideABlockStartsNearIt() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let reply = unlaidOut(document)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 6_000..<6_300)
    let firstScreen = reply.allUnits()
    let first = try #require(firstScreen.first)
    let last = try #require(firstScreen.last)
    #expect(firstScreen.count < 50)
    #expect(first.top <= 6_000)
    #expect(last.top + last.layout.height >= 6_300)
    await reply.laidOut()
    let whole = await laidOutAtOnce(document)
    #expect(lines(of: reply) == lines(of: whole))
    #expect(reply.height == whole.height)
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
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<300)
    try #require(reply.needsLayout(in: visible))
    reply.ensureLayout(in: visible)
    #expect(!reply.needsLayout(in: visible))
    let area = CGRect(x: 0, y: visible.lowerBound, width: LayoutSample.width, height: 1)
    let first = try #require(reply.units(in: area).first)
    let last = try #require(reply.allUnits().last)
    #expect(first.top <= visible.lowerBound)
    #expect(last.top + last.layout.height >= visible.upperBound)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    let whole = await laidOutAtOnce(document)
    #expect(lines(of: reply) == lines(of: whole))
    #expect(reply.height == whole.height)
}

@MainActor
@Test("A scroll back above the items that a scroll laid out keeps the reader's place")
func scrollBackAboveLaidOutItemsKeepsThePlace() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<300)
    reply.anchor = 6_000
    reply.ensureLayout(in: 6_000..<6_300)
    var shifts: [CGFloat] = []
    reply.onChange = { shifts.append($0) }
    reply.anchor = 2_000
    try #require(reply.needsLayout(in: 2_000..<2_300))
    reply.ensureLayout(in: 2_000..<2_300)
    #expect(shifts.allSatisfy { abs($0) < 1 }, "The content at the anchor moved by \(shifts).")
    let area = CGRect(x: 0, y: 2_000, width: LayoutSample.width, height: 300)
    #expect(!reply.units(in: area).isEmpty)
}

@MainActor
@Test("A scroll just above the items that a scroll laid out keeps their text in place")
func scrollJustAboveLaidOutItemsKeepsTheirText() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<300)
    reply.anchor = 6_000
    reply.ensureLayout(in: 6_000..<6_300)
    let firstTop = try #require(reply.allUnits().first).top
    let area = CGRect(x: 0, y: firstTop + 100, width: LayoutSample.width, height: 1)
    let before = try #require(reply.units(in: area).first)
    var shift: CGFloat = 0
    reply.onChange = { shift += $0 }
    let visible = (firstTop - 5)..<(firstTop + 295)
    reply.anchor = visible.lowerBound
    try #require(reply.needsLayout(in: visible))
    reply.ensureLayout(in: visible)
    let after = try #require(reply.allUnits().first { $0.layout.text == before.layout.text })
    #expect(
        abs(after.top - shift - before.top) < 1,
        "The text moved from \(before.top) to \(after.top) and the reply reported \(shift)."
    )
}

@MainActor
@Test("A short scroll down within the items that a scroll laid out keeps those items")
func shortScrollWithinLaidOutItemsKeepsThem() async throws {
    let document = TestDocument([
        .list(TestList(items: (1...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }))
    ])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<300)
    reply.anchor = 6_000
    reply.ensureLayout(in: 6_000..<6_300)
    let firstTop = try #require(reply.allUnits().first).top
    let area = CGRect(x: 0, y: firstTop + 100, width: LayoutSample.width, height: 1)
    let before = try #require(reply.units(in: area).first)
    let visible = (firstTop + 10)..<(firstTop + 400)
    reply.anchor = visible.lowerBound
    try #require(reply.needsLayout(in: visible))
    reply.ensureLayout(in: visible)
    let after = try #require(reply.units(in: area).first)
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
    let reply = unlaidOut(long, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<300)
    reply.anchor = 6_000
    reply.ensureLayout(in: 6_000..<6_300)
    var replacement = PatchChanges()
    replacement.isFullReplacement = true
    reply.apply(replacement, blocks: short.blocks, source: short.source, plainTextFrom: nil)
    reply.anchor = 0
    reply.ensureLayout(in: 0..<300)
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 300)
    let texts = reply.units(in: area).map(\.layout.text)
    #expect(texts.first?.contains("Entry 1") == true, "The reply shows \(texts).")
}

@MainActor
@Test("A scroll to a paragraph too long to lay out within a frame reports no change until the job")
func scrollToLongParagraphReportsNoChange() async throws {
    let long = String(repeating: "A sentence that keeps the paragraph going. ", count: 200)
    let document = TestDocument([
        .paragraph([.text("Short opening.")]), .paragraph([.text(long)]),
    ])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<100)
    var changes = 0
    reply.onChange = { _ in changes += 1 }
    try #require(reply.needsLayout(in: 200..<500))
    reply.ensureLayout(in: 200..<500)
    #expect(changes == 0)
}

@MainActor
@Test("A reply lays out again when its width changes")
func newWidthLaysOutAgain() async {
    let reply = await laidOutAtOnce(mixedDocument)
    reply.setWidth(LayoutSample.width / 2)
    await reply.laidOut()
    let narrow = await laidOutAtOnce(mixedDocument, width: LayoutSample.width / 2)
    #expect(lines(of: reply) == lines(of: narrow))
    #expect(reply.height == narrow.height)
}

@MainActor
@Test("A reply measured at another width before a view draws it lays out its first screen anew")
func firstScreenUsesTheDrawnWidth() async throws {
    let document = TestDocument(
        (1...6).map { .paragraph([.text("Paragraph \($0) wraps onto more lines when narrow.")]) }
    )
    let jobs = HeldJobs()
    jobs.isHolding = false
    let reply = unlaidOut(document, width: 76, jobs: jobs)
    await reply.laidOut()
    jobs.isHolding = true
    reply.setWidth(LayoutSample.width)
    try #require(reply.needsFirstLayout)
    reply.ensureLayout(in: 0..<300)
    let firstScreen = lines(of: reply)
    let whole = await laidOutAtOnce(document)
    #expect(!firstScreen.isEmpty)
    #expect(firstScreen == Array(lines(of: whole).prefix(firstScreen.count)))
}

@MainActor
@Test("A reply that a view drew keeps its layout when a parent measures it at another width")
func drawnReplyKeepsLayoutAtProposedWidth() async {
    let document = TestDocument(
        (1...6).map { .paragraph([.text("Paragraph \($0) wraps onto more lines when narrow.")]) }
    )
    let jobs = HeldJobs()
    jobs.isHolding = false
    let reply = unlaidOut(document, jobs: jobs)
    await reply.laidOut()
    reply.didDraw()
    let serials = reply.allUnits().map(\.serial)
    let height = reply.height
    jobs.isHolding = true
    #expect(reply.height(forProposedWidth: 76) == height)
    #expect(reply.width == LayoutSample.width)
    #expect(!jobs.isHoldingAJob)
    #expect(reply.allUnits().map(\.serial) == serials)
}

@MainActor
@Test("A first screen inside a block that the first layout could not finish shows its units")
func firstScreenInsideUnfinishedBlock() async throws {
    let long = String(repeating: "A sentence that keeps the item going. ", count: 80)
    let items: [(task: Bool?, blocks: [TestBlock])] =
        (1...20).map { (nil, [.paragraph([.text("Item number \($0)")])]) }
        + [(nil, [.paragraph([.text(long)])])]
        + (21...400).map { (nil, [.paragraph([.text("Item number \($0)")])]) }
    let document = TestDocument([.list(TestList(items: items))])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .seconds(60)
    reply.layoutFromTop()
    try #require(reply.needsFirstLayout)
    reply.ensureLayout(in: 6_000..<6_300)
    let last = try #require(reply.allUnits().last)
    #expect(last.top + last.layout.height >= 6_300)
}

@MainActor
@Test(
    "A full replacement shows its own plain text when the old text had the same offset and length"
)
func fullReplacementReplacesPlainText() async {
    let reply = ReplyLayout(width: LayoutSample.width, style: TextSize.standard.style)
    var replacement = PatchChanges()
    replacement.isFullReplacement = true
    reply.apply(replacement, blocks: [], source: Array("First".utf16), plainTextFrom: 0)
    await reply.laidOut()
    reply.apply(replacement, blocks: [], source: Array("Other".utf16), plainTextFrom: 0)
    await reply.laidOut()
    #expect(reply.allUnits().map(\.layout.text) == ["Other"])
}

@MainActor
@Test("A plain text tail is estimated with a line for each line ending, a CRLF counting once")
func plainTextTailEstimateCountsLineEndings() async {
    let text = (1...8).map { "Line \($0) of a short poem" }.joined(separator: "\r\n")
    let reply = ReplyLayout(width: LayoutSample.width, style: TextSize.standard.style)
    reply.synchronousBudget = .zero
    var replacement = PatchChanges()
    replacement.isFullReplacement = true
    reply.apply(replacement, blocks: [], source: Array(text.utf16), plainTextFrom: 0)
    let estimate = reply.height
    await reply.laidOut()
    #expect(abs(estimate - reply.height) < reply.height / 10, "\(estimate) for \(reply.height)")
}

@MainActor
@Test("A first screen leaves a paragraph too long to lay out within a frame to the next job")
func firstScreenLeavesLongParagraphToTheJob() async {
    let long = String(repeating: "A sentence that keeps the paragraph going. ", count: 200)
    let document = TestDocument([
        .paragraph([.text("Short opening.")]), .paragraph([.text(long)]),
    ])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<2_000)
    #expect(reply.allUnits().map(\.layout.text) == ["Short opening."])
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    let whole = await laidOutAtOnce(document)
    #expect(lines(of: reply) == lines(of: whole))
    #expect(reply.height == whole.height)
}

/// A reply with a code block between two paragraphs.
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
    let reply = unlaidOut(document, jobs: jobs)
    await reply.laidOut()
    let card = try #require(reply.cards(in: whole).first)
    jobs.isHolding = true
    reply.setStyle(TextSize.largest.style)
    let waiting = try #require(reply.cards(in: whole).first)
    #expect(waiting.frame == card.frame)
    #expect(waiting.style.codeHeader == card.style.codeHeader)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    let larger = unlaidOut(document, style: TextSize.largest.style)
    await larger.laidOut()
    let largerCard = try #require(larger.cards(in: whole).first)
    #expect(largerCard.frame != card.frame)
    let restyled = try #require(reply.cards(in: whole).first)
    #expect(restyled.frame == largerCard.frame)
    #expect(restyled.style.codeHeader == largerCard.style.codeHeader)
}

@MainActor
@Test("A style set before the first layout places the code cards in that style at once")
func styleBeforeFirstLayoutPlacesCodeCardsInIt() async throws {
    let whole = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 10_000)
    let reply = unlaidOut(codeBetweenParagraphs, jobs: HeldJobs())
    reply.setStyle(TextSize.largest.style)
    reply.ensureLayout(in: 0..<2_000)
    let larger = unlaidOut(codeBetweenParagraphs, style: TextSize.largest.style)
    await larger.laidOut()
    let largerCard = try #require(larger.cards(in: whole).first)

    #expect(reply.cards(in: whole).first?.frame == largerCard.frame)
}

@MainActor
@Test("A block that a view lays out while a style change waits takes the padding of its layout")
func blockLaidOutDuringAStyleChangeTakesItsPadding() async throws {
    let whole = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 10_000)
    let reply = unlaidOut(codeBetweenParagraphs, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<1)
    try #require(reply.allUnits().count == 1)
    reply.setStyle(TextSize.largest.style)
    reply.ensureLayout(in: 0..<2_000)
    let larger = unlaidOut(codeBetweenParagraphs, style: TextSize.largest.style)
    await larger.laidOut()
    let code = try #require(reply.allUnits().first { $0.card != nil })
    let largerCode = try #require(larger.allUnits().first { $0.card != nil })
    let card = try #require(reply.cards(in: whole).first)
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
    let reference = unlaidOut(codeBetweenParagraphs, style: style)
    await reference.laidOut()
    let closing = try #require(reference.allUnits().last)
    let reply = unlaidOut(codeBetweenParagraphs, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<1)
    try #require(reply.allUnits().count == 1)
    reply.setStyle(style)
    reply.ensureLayout(in: 0..<(closing.top + 1))

    #expect(reply.allUnits().count == 3)
}

@MainActor
@Test("Text that a view lays out while a style job waits takes the style of the text around it")
func textLaidOutWhileAStyleJobWaitsKeepsTheStyleOfItsBlock() async throws {
    var taller = TextSize.standard.style
    taller.code.lineHeight = .exact(points: 48)
    let document = TestDocument([
        .code(info: "swift", lines: (0..<96).map { "let value\($0) = \($0)" })
    ])
    let reference = unlaidOut(document)
    await reference.laidOut()
    let reply = unlaidOut(document, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<200)
    let first = try #require(reply.allUnits().first)
    try #require(reply.allUnits().count == 1)
    reply.setStyle(taller)
    reply.ensureLayout(in: 0..<(first.top + first.layout.height + 100))

    #expect(
        reply.allUnits().map(\.layout.height)
            == reference.allUnits().prefix(2).map(\.layout.height)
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
    let reference = unlaidOut(document, style: taller)
    await reference.laidOut()
    let jobs = HeldJobs()
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<200)
    let first = try #require(reply.allUnits().first)
    try #require(reply.allUnits().count == 1)
    reply.setStyle(taller)
    jobs.isHolding = false
    jobs.startNext()
    reply.ensureLayout(in: 0..<(first.top + first.layout.height + 100))
    try #require(reply.allUnits().count == 2)
    await reply.laidOut()

    #expect(reply.allUnits().map(\.layout.height) == reference.allUnits().map(\.layout.height))
}

@MainActor
@Test("Text in view stays laid out when the visible area moves up while a style job waits")
func textInViewStaysWhenTheAreaMovesUpWhileAStyleJobWaits() throws {
    var taller = TextSize.standard.style
    taller.body.lineHeight = .exact(points: 64)
    let document = TestDocument([
        .list(TestList(items: (0..<40).map { (nil, [.paragraph([.text("Item \($0)")])]) }))
    ])
    let reply = unlaidOut(document, style: taller, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 627..<877)
    let shown = reply.allUnits().map(\.layout.text)
    try #require(shown.count == 4)
    reply.anchor = 617
    reply.setStyle(TextSize.standard.style)
    reply.ensureLayout(in: 617..<867)

    #expect(Set(shown).isSubset(of: Set(reply.allUnits().map(\.layout.text))))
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
    let reference = unlaidOut(document, jobs: HeldJobs())
    reference.synchronousBudget = .zero
    reference.ensureLayout(in: 0..<200)
    reference.ensureLayout(in: 0..<900)
    let reply = unlaidOut(document, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<200)
    try #require(reply.allUnits().count == 1)
    reply.setStyle(taller)
    reply.ensureLayout(in: 0..<900)

    #expect(reply.height == reference.height)
}

@MainActor
@Test("Text in view stays in place when the visible area moves up into a tall estimated unit")
func textInViewStaysWhenTheAreaMovesUpIntoATallUnit() throws {
    let reply = unlaidOut(listWithATallItem(), width: 340, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 272..<457)
    let shown = reply.allUnits().map(\.id.index)
    let first = try #require(reply.allUnits().first)
    ensureLayoutAsAView(reply, in: (first.top - 1)..<(first.top + 184))
    let units = reply.allUnits()

    #expect(Set(shown).isSubset(of: Set(units.map(\.id.index))))
    let moved = units.first { $0.id.index == first.id.index }
    #expect(moved.map { abs($0.top - reply.anchor - 1) < 0.01 } == true)
}

@MainActor
@Test("A streamed change that makes a unit taller moves the estimated places of the units below it")
func tallerStreamedUnitMovesTheEstimatedPlacesBelowIt() throws {
    func list(tallItem: Bool) -> TestDocument {
        let words = String(repeating: "word ", count: 400)
        let items = (0..<200).map { index -> (task: Bool?, blocks: [TestBlock]) in
            let text = index == 100 && tallItem ? words : ""
            return (nil, [.paragraph([.text(text + "Item \(1_000 + index)")])])
        }
        return TestDocument([.list(TestList(items: items))])
    }
    func firstUnitLaidOut(afterStreaming document: TestDocument) throws -> Int {
        let reply = unlaidOut(list(tallItem: false), width: 340, jobs: HeldJobs())
        reply.synchronousBudget = .zero
        reply.ensureLayout(in: 0..<600)
        var changes = PatchChanges()
        changes.changedBlocks[1] = 1
        reply.apply(changes, blocks: document.blocks, source: document.source, plainTextFrom: nil)
        reply.ensureLayout(in: (reply.height - 1_200)..<(reply.height - 600))
        return try #require(reply.allUnits().first).id.index
    }

    let unchanged = try firstUnitLaidOut(afterStreaming: list(tallItem: false))
    let taller = try firstUnitLaidOut(afterStreaming: list(tallItem: true))

    #expect(taller < unchanged)
}

@MainActor
@Test("Units that a view adds below laid-out units reach the end of the visible area")
func addedUnitsReachTheEndOfTheVisibleArea() throws {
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
    let reply = unlaidOut(document, style: style, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<10)
    let first = try #require(reply.allUnits().first)
    let visible = CGFloat.zero..<(first.layout.height + 20)
    reply.ensureLayout(in: visible)

    #expect(reply.needsLayout(in: visible) == false)
}

@MainActor
@Test("Text in view stays laid out when a unit above it is too long to lay out on the main actor")
func textInViewStaysWhenAUnitAboveIsTooLong() throws {
    let document = TestDocument([
        .list(
            TestList(
                items: (0..<40).map { item in
                    (nil, [.paragraph(item == 5 ? longLink() : [.text("Item \(item)")])])
                }
            )
        )
    ])
    let reply = unlaidOut(document, width: 340, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 236..<421)
    let shown = reply.allUnits().map(\.id.index)
    let first = try #require(reply.allUnits().first)
    try #require(first.id.index == 8)
    ensureLayoutAsAView(reply, in: (first.top - 130)..<(first.top + 55))

    #expect(Set(shown).isSubset(of: Set(reply.allUnits().map(\.id.index))))
}

@MainActor
@Test("A visible area that grows above and below laid-out units is laid out in one call")
func visibleAreaThatGrowsAroundLaidOutUnitsIsLaidOut() throws {
    let reply = unlaidOut(listWithATallItem(), width: 340, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 272..<457)
    let first = try #require(reply.allUnits().first)
    ensureLayoutAsAView(reply, in: (first.top - 1)..<(first.top + 349))

    #expect(reply.needsLayout(in: reply.anchor..<(reply.anchor + 350)) == false)
}

@MainActor
@Test("Units laid out above laid-out units stop once they fill the visible space above them")
func unitsAboveLaidOutUnitsStopAtTheVisibleSpace() throws {
    let document = TestDocument([.list(TestList(items: (0..<3_000).map { _ in (nil, []) }))])
    let reply = unlaidOut(document, width: 340, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 17..<817)
    ensureLayoutAsAView(reply, in: 2..<802)
    let first = try #require(reply.allUnits().first)
    let last = try #require(reply.allUnits().last)

    #expect(last.top + last.layout.height - first.top < 1_600)
}

@MainActor
@Test(
    "Text in view stays in place when the units above it end before the visible area does",
    arguments: [false, true]
)
func textInViewStaysWhenTheUnitsAboveEndFirst(opensWithALongLink: Bool) async throws {
    let jobs = HeldJobs()
    let document = paragraphAboveItems(endingInALongLink: opensWithALongLink)
    let reply = unlaidOut(document, width: 340, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 626..<1226)
    let distance = try distanceAfterScrollingUp(reply, to: "Item 20", by: 470)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    let after = try #require(reply.allUnits().first { $0.layout.text.hasSuffix("Item 20") })

    #expect(abs(after.top - reply.anchor - distance) < 0.5)
}

@MainActor
@Test("Text below a block without layout stays in place, and the area above it is laid out")
func textBelowABlockWithoutLayoutStays() throws {
    let reply = unlaidOut(paragraphAboveItems(), width: 340, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 220..<540)
    ensureLayoutAsAView(reply, in: 70..<390)
    #expect(reply.needsLayout(in: reply.anchor..<(reply.anchor + 320)) == false)
    let item = try #require(reply.allUnits().first { $0.layout.text.hasSuffix("Item 4") })
    let distance = item.top - reply.anchor
    ensureLayoutAsAView(reply, in: reply.anchor..<(reply.anchor + 320))
    let after = try #require(reply.allUnits().first { $0.id == item.id })

    #expect(abs(after.top - reply.anchor - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when the block above it ends in a unit too long to lay out")
func textInViewStaysWhenTheBlockAboveEndsInALongUnit() async throws {
    let steps = TestList(
        isOrdered: true,
        items: (0..<12).map { (nil, [.paragraph($0 == 11 ? longLink() : [.text("Step \($0)")])]) }
    )
    let document = TestDocument([
        .list(steps),
        .list(TestList(items: (0..<120).map { (nil, [.paragraph([.text("Item \($0)")])]) })),
    ])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, width: 340, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<120)
    reply.ensureLayout(in: 700..<1300)
    let distance = try distanceAfterScrollingUp(reply, to: "Item 20", by: 470)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    let after = try #require(reply.allUnits().first { $0.layout.text.hasSuffix("Item 20") })

    #expect(abs(after.top - reply.anchor - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when two blocks above it get their heights at once")
func textInViewStaysWhenTwoBlocksAboveItGetTheirHeights() throws {
    let reply = unlaidOut(paragraphAboveItems(withANote: true), width: 340, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    ensureLayoutAsAView(reply, in: 130..<310)
    let item = try #require(reply.allUnits().first { $0.layout.text.hasSuffix("Item 0") })
    let distance = item.top - 10
    ensureLayoutAsAView(reply, in: 10..<190)
    let after = try #require(reply.allUnits().first { $0.id == item.id })

    #expect(abs(after.top - reply.anchor - distance) < 0.5)
    #expect(reply.needsLayout(in: reply.anchor..<(reply.anchor + 180)) == false)
}

@MainActor
@Test("A fixed area lays out only its own units while a view anchors the reply far below it")
func fixedAreaLaysOutOnlyItsOwnUnits() throws {
    let items = TestList(items: (0..<800).map { (nil, [.paragraph([.text("Item \($0)")])]) })
    let document = TestDocument([.list(items), .paragraph([.text("Closing")])])
    let reply = unlaidOut(document, width: 340, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    let view = UIView()
    reply.anchorOwner = view
    reply.visibleHeight = 300
    try withExtendedLifetime(view) {
        reply.anchor = reply.height - 300
        reply.ensureLayout(in: reply.anchor..<reply.height, followsAnchor: true)
        reply.anchor = try #require(reply.lastUnit).top
        reply.ensureLayout(in: 0..<300)
    }

    #expect(reply.allUnits().contains { $0.layout.text.hasSuffix("Item 400") } == false)
}

@MainActor
@Test("A visible area below the end of a reply lays out the reply")
func visibleAreaBelowTheEndOfAReply() {
    let reply = unlaidOut(TestDocument([.paragraph([.text("Short")])]), width: 340)
    reply.ensureLayout(in: 100..<300)

    #expect(reply.height < 100)
}

@MainActor
@Test("The anchor stays on the text in view while the host has not yet resized the view")
func anchorStaysOnTheTextUntilTheHostResizes() async throws {
    let narrow = String(repeating: "i", count: 1_800)
    let items = TestList(
        items: (0..<120).map { (nil, [.paragraph([.text($0 == 50 ? narrow : "Item \($0)")])]) }
    )
    let jobs = HeldJobs()
    let reply = unlaidOut(TestDocument([.list(items)]), jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: (reply.height - 1_400)..<(reply.height - 1_399))
    for _ in items.items.indices {
        guard let first = reply.firstUnit, !first.layout.text.hasSuffix("Item 51") else {
            break
        }
        ensureLayoutAsAView(reply, in: (first.top - 1)..<first.top)
    }
    let item = try #require(reply.firstUnit)
    try #require(item.layout.text.hasSuffix("Item 51"))
    let window = try makeWindow()
    let scrollView = UIScrollView(frame: window.bounds)
    scrollView.contentInsetAdjustmentBehavior = .never
    window.addSubview(scrollView)
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: CGRect(origin: .zero, size: window.bounds.size))
    surface.keepsVisibleContentInPlace = true
    surface.drawsTextWithMetal = false
    surface.reply = reply
    scrollView.addSubview(surface)
    func resize() {
        surface.frame.size.height = surface.intrinsicContentSize.height
        scrollView.contentSize = surface.frame.size
        surface.layoutIfNeeded()
    }
    scrollView.contentOffset.y = item.top - 1
    resize()
    let moved = try #require(reply.allUnits().first { $0.id == item.id })
    #expect(abs(moved.top - reply.anchor - 1) < 0.5)
    resize()
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    resize()
    let after = try #require(reply.allUnits().first { $0.id == item.id })

    #expect(abs(after.top - scrollView.contentOffset.y - 1) < 0.5)
}

@MainActor
@Test("A scroll that keeps text in view in place stops at the top of the scroll view")
func scrollThatKeepsTextInPlaceStopsAtTheTop() throws {
    let items = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Item \($0)")])]) })
    let document = TestDocument([
        .paragraph([.text(String(repeating: "i", count: 1_000))]), .list(items),
    ])
    let reply = unlaidOut(document, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: (reply.height - 1)..<reply.height)
    for _ in items.items.indices {
        guard let first = reply.firstUnit, !first.layout.text.hasSuffix("Item 0") else {
            break
        }
        ensureLayoutAsAView(reply, in: (first.top - 1)..<first.top)
    }
    let item = try #require(reply.firstUnit)
    try #require(item.layout.text.hasSuffix("Item 0"))
    let window = try makeWindow()
    let scrollView = UIScrollView(frame: window.bounds)
    scrollView.contentInsetAdjustmentBehavior = .never
    window.addSubview(scrollView)
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: CGRect(origin: .zero, size: window.bounds.size))
    surface.keepsVisibleContentInPlace = true
    surface.drawsTextWithMetal = false
    surface.reply = reply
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
@Test("Text in view stays in place when the units above it stop at a long unit and are shorter")
func textInViewStaysWhenShorterUnitsAboveItStopAtALongUnit() async throws {
    let breaks: [TestInline] = (0..<20).flatMap { _ -> [TestInline] in
        [.text("x"), .lineSeparator]
    }
    let jobs = HeldJobs()
    let document = paragraphAboveItems(firstItem: breaks + longLink())
    let reply = unlaidOut(document, width: 340, jobs: jobs)
    reply.synchronousBudget = .zero
    ensureLayoutAsAView(reply, in: 0..<600)
    ensureLayoutAsAView(reply, in: 800..<1400)
    ensureLayoutAsAView(reply, in: 452..<1052)
    let item = try #require(reply.allUnits().first { $0.layout.text.hasSuffix("Item 12") })
    let distance = item.top - reply.anchor
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    let after = try #require(reply.allUnits().first { $0.id == item.id })

    #expect(abs(after.top - reply.anchor - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when the first unit of its block is too long to lay out")
func textInViewStaysWhenTheFirstUnitIsTooLong() async throws {
    let items = TestList(
        items: (0..<120).map { (nil, [.paragraph($0 == 0 ? longLink() : [.text("Item \($0)")])]) }
    )
    let document = TestDocument([.paragraph([.text("Opening")]), .list(items)])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, width: 340, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 629..<1229)
    let distance = try distanceAfterScrollingUp(reply, to: "Item 20", by: 470)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    let after = try #require(reply.allUnits().first { $0.layout.text.hasSuffix("Item 20") })

    #expect(abs(after.top - reply.anchor - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when the units above it reach a block too long to lay out")
func textInViewStaysWhenUnitsAboveItReachABlockTooLongToLayOut() async throws {
    let opening: [TestInline] = (0..<6).flatMap { line -> [TestInline] in
        line < 5 ? [.text("x"), .lineSeparator] : [.text("x")]
    }
    let lines: [TestInline] = (0..<18).flatMap { _ -> [TestInline] in [.text("x"), .lineSeparator] }
    let items = TestList(
        items: (0..<120).map { (nil, [.paragraph([.text("Item number \($0) in the list")])]) }
    )
    let document = TestDocument([.paragraph(opening), .paragraph(lines + longLink()), .list(items)])
    let jobs = HeldJobs()
    let reply = unlaidOut(document, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<120)
    ensureLayoutAsAView(reply, in: 850..<1450)
    ensureLayoutAsAView(reply, in: 410..<1010)
    let item = try #require(reply.allUnits().first { $0.layout.text.contains("number 16 ") })
    let distance = item.top - reply.anchor
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    let after = try #require(reply.allUnits().first { $0.id == item.id })

    #expect(abs(after.top - reply.anchor - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when the units above it reach a block with an estimated end")
func textInViewStaysWhenUnitsAboveItReachABlockWithAnEstimatedEnd() async throws {
    let breaks: [TestInline] = (0..<18).flatMap { _ -> [TestInline] in
        [.text("x"), .lineSeparator]
    }
    let firstList = TestList(
        items: (0..<7).map {
            (nil, [.paragraph(($0 == 6 ? breaks + longLink() : []) + [.text("Item \($0)")])])
        }
    )
    let items = TestList(
        items: (0..<120).map { (nil, [.paragraph([.text("Item number \($0) in the list")])]) }
    )
    let jobs = HeldJobs()
    let reply = unlaidOut(TestDocument([.list(firstList), .list(items)]), jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<120)
    reply.ensureLayout(in: 850..<1450)
    let item = try #require(reply.allUnits().first { $0.top > 790 })
    ensureLayoutAsAView(reply, in: 400..<1000)
    let shown = try #require(reply.allUnits().first { $0.id == item.id })
    let distance = shown.top - reply.anchor
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    let after = try #require(reply.allUnits().first { $0.id == item.id })

    #expect(abs(after.top - reply.anchor - distance) < 0.5)
}

@MainActor
@Test("Paragraphs drawn at an earlier width keep their spacing when the units above them shrink")
func paragraphsAtAnEarlierWidthKeepTheirSpacing() throws {
    let first = TestBlock.paragraph([.text(String(repeating: "i", count: 900))])
    let rows = TestList(items: (0..<90).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let firstHeight = unlaidOut(TestDocument([first]), jobs: HeldJobs()).height
    let document = TestDocument([
        first, .paragraph([.text("B")]), .paragraph([.text("C")]), .list(rows),
    ])
    let reply = unlaidOut(document, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    ensureLayoutAsAView(reply, in: (firstHeight + 1)..<(firstHeight + 201))
    let spacing =
        try #require(reply.allUnits().first { $0.layout.text == "C" }).top
        - (try #require(reply.allUnits().first { $0.layout.text == "B" })).top
    reply.didDraw()
    reply.setWidth(345)
    ensureLayoutAsAView(reply, in: (firstHeight - 80)..<(firstHeight + 250))
    let b = try #require(reply.allUnits().first { $0.layout.text == "B" })
    let c = try #require(reply.allUnits().first { $0.layout.text == "C" })

    #expect(abs(c.top - b.top - spacing) < 0.5)
}

/// Returns a document of paragraphs that each wrap across several lines.
///
/// - Parameter addition: Text that the paragraph at index 200 ends with.
/// - Returns: A document of 400 paragraphs, each starting with its index.
private func longReplyDocument(addition: String = "") -> TestDocument {
    let words = String(repeating: "Words that wrap across several lines. ", count: 6)
    return TestDocument(
        (0..<400).map { .paragraph([.text("\($0) " + words + ($0 == 200 ? addition : ""))]) }
    )
}

/// Returns a reply of 400 paragraphs that a view drew and shows in the middle, after every job
/// for it ended, and the area that the view shows.
@MainActor
private func drawnLongReply(jobs: HeldJobs) async -> (ReplyLayout, Range<CGFloat>) {
    let document = longReplyDocument()
    jobs.isHolding = false
    let reply = unlaidOut(document, jobs: jobs)
    await reply.laidOut()
    reply.didDraw()
    let middle = (reply.height / 2).rounded()
    let visible = middle..<(middle + 600)
    ensureLayoutAsAView(reply, in: visible)
    jobs.isHolding = true
    return (reply, visible)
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

/// Returns after the reply reports its next change.
@MainActor
private func nextChange(of reply: ReplyLayout) async {
    await withCheckedContinuation { continuation in
        reply.onChange = { [weak reply] _ in
            reply?.onChange = nil
            continuation.resume()
        }
    }
}

@MainActor
@Test("A new width lays out the blocks around the visible area before the rest of the reply")
func newWidthLaysOutTheVisibleBlocksFirst() async throws {
    let jobs = HeldJobs()
    let (reply, visible) = await drawnLongReply(jobs: jobs)
    reply.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: reply)

    #expect(reply.hasCurrentLayout(in: visible))
    #expect(!reply.hasCurrentLayout(in: 0..<600))
}

@MainActor
@Test("Blocks that a scroll shows while a new width lays out go into the next job")
func blocksThatAScrollShowsGoIntoTheNextJob() async throws {
    let jobs = HeldJobs()
    let (reply, _) = await drawnLongReply(jobs: jobs)
    reply.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: reply)
    let top: Range<CGFloat> = 0..<600
    try #require(!reply.hasCurrentLayout(in: top))
    ensureLayoutAsAView(reply, in: top)
    try startNextJob(jobs)
    await nextChange(of: reply)

    #expect(reply.hasCurrentLayout(in: top))
}

@MainActor
@Test("Blocks away from the visible area lay out after a new width while a visible block changes")
func farBlocksLayOutWhileAVisibleBlockChanges() async throws {
    let jobs = HeldJobs()
    let (reply, _) = await drawnLongReply(jobs: jobs)
    reply.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: reply)
    let changed = longReplyDocument(addition: "More words.")
    var changes = PatchChanges()
    changes.changedBlocks[201] = 1
    reply.apply(changes, blocks: changed.blocks, source: changed.source, plainTextFrom: nil)
    let below = (reply.anchor + 2_500)..<(reply.anchor + 2_800)
    try #require(!reply.hasCurrentLayout(in: below))
    try startNextJob(jobs)
    await nextChange(of: reply)

    #expect(reply.hasCurrentLayout(in: (reply.anchor + 2_500)..<(reply.anchor + 2_800)))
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
    let reply = unlaidOut(documentWithALongParagraph(version: 0), jobs: jobs)
    await reply.laidOut()
    reply.didDraw()
    ensureLayoutAsAView(reply, in: 0..<600)
    jobs.isHolding = true
    reply.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: reply)
    try startNextJob(jobs)
    await nextChange(of: reply)
    let changed = documentWithALongParagraph(version: 1)
    var changes = PatchChanges()
    changes.changedBlocks[31] = 1
    reply.apply(changes, blocks: changed.blocks, source: changed.source, plainTextFrom: nil)
    try startNextJob(jobs)
    await nextChange(of: reply)

    let next = try #require(reply.allUnits().first { $0.layout.text.hasPrefix("31 ") })
    #expect(reply.hasCurrentLayout(in: next.top..<(next.top + 1)))
}

@MainActor
@Test(
    "A block below the view and a visible block that change after each job do not hold back the blocks between"
)
func changingNearAndFarBlocksDoNotHoldBackTheOthers() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let reply = unlaidOut(documentWithALongParagraph(version: 0), jobs: jobs)
    await reply.laidOut()
    reply.didDraw()
    ensureLayoutAsAView(reply, in: 0..<600)
    jobs.isHolding = true
    reply.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: reply)
    for version in 1...3 {
        let changed = documentWithALongParagraph(version: version, visibleVersion: version)
        var changes = PatchChanges()
        changes.changedBlocks[2] = 0
        changes.changedBlocks[31] = 0
        reply.apply(changes, blocks: changed.blocks, source: changed.source, plainTextFrom: nil)
        try startNextJob(jobs)
        await nextChange(of: reply)
    }

    let next = try #require(reply.allUnits().first { $0.layout.text.hasPrefix("31 ") })
    #expect(reply.hasCurrentLayout(in: next.top..<(next.top + 1)))
}

@MainActor
@Test("Two blocks below the view that change after each job do not hold back the blocks after them")
func twoChangingFarBlocksDoNotHoldBackTheOthers() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let reply = unlaidOut(documentWithALongParagraph(version: 0, long: [30, 31]), jobs: jobs)
    await reply.laidOut()
    reply.didDraw()
    ensureLayoutAsAView(reply, in: 0..<600)
    jobs.isHolding = true
    reply.setWidth(300)
    try startNextJob(jobs)
    await nextChange(of: reply)
    try startNextJob(jobs)
    await nextChange(of: reply)
    for version in 1...2 {
        let changed = documentWithALongParagraph(version: version, long: [30, 31])
        var changes = PatchChanges()
        changes.changedBlocks[31] = 0
        changes.changedBlocks[32] = 0
        reply.apply(changes, blocks: changed.blocks, source: changed.source, plainTextFrom: nil)
        try startNextJob(jobs)
        await nextChange(of: reply)
    }

    let next = try #require(reply.allUnits().first { $0.layout.text.hasPrefix("32 ") })
    #expect(reply.hasCurrentLayout(in: next.top..<(next.top + 1)))
}

@MainActor
@Test(
    "Two blocks below the view that change after each job get their turns while new blocks arrive"
)
func changingFarBlocksGetTheirTurnsWhileNewBlocksArrive() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let reply = unlaidOut(documentWithALongParagraph(version: 0, long: [30, 60]), jobs: jobs)
    await reply.laidOut()
    reply.didDraw()
    ensureLayoutAsAView(reply, in: 0..<600)
    jobs.isHolding = true
    reply.setWidth(300)
    for _ in 0..<40 where !reply.hasCurrentLayout(in: 0..<reply.height) {
        try startNextJob(jobs)
        await nextChange(of: reply)
    }
    try #require(reply.hasCurrentLayout(in: 0..<reply.height))
    var fartherBlockWasLaidOut = false
    for version in 1...3 {
        let count = 200 + version
        let changed = documentWithALongParagraph(version: version, long: [30, 60], count: count)
        var changes = PatchChanges()
        changes.changedBlocks[31] = 0
        changes.changedBlocks[61] = 0
        changes.changedBlocks[UInt64(count)] = 0
        reply.apply(changes, blocks: changed.blocks, source: changed.source, plainTextFrom: nil)
        try startNextJob(jobs)
        await nextChange(of: reply)
        let long = reply.allUnits().filter {
            $0.layout.text.firstMatch(of: /^[0-9]+ Long/) != nil
        }
        try #require(long.count == 2)
        fartherBlockWasLaidOut =
            fartherBlockWasLaidOut || reply.hasCurrentLayout(in: long[1].top..<(long[1].top + 1))
    }

    #expect(fartherBlockWasLaidOut)
}

@MainActor
@Test("Items of a list before the item that changes stay current while a job waits for the rest")
func listItemsBeforeAChangeStayCurrent() async throws {
    func list(lastItem: String) -> TestDocument {
        TestDocument([
            .list(
                TestList(
                    items: (1...30).map {
                        (nil, [.paragraph([.text($0 == 30 ? lastItem : "Item number \($0)")])])
                    }
                )
            )
        ])
    }
    let jobs = HeldJobs()
    jobs.isHolding = false
    let reply = unlaidOut(list(lastItem: "Item number 30"), jobs: jobs)
    await reply.laidOut()
    jobs.isHolding = true
    reply.synchronousBudget = .zero
    let changed = list(lastItem: "Item number 30, which grows as it streams")
    var changes = PatchChanges()
    changes.changedBlocks[1] = changed.blocks[0].records.count - 1
    reply.apply(changes, blocks: changed.blocks, source: changed.source, plainTextFrom: nil)
    try #require(jobs.isHoldingAJob)
    let units = reply.allUnits()
    try #require(units.count == 30)

    #expect(reply.hasCurrentLayout(units[0]))
    #expect(reply.hasCurrentLayout(units[28]))
    #expect(!reply.hasCurrentLayout(units[29]))
    reply.setWidth(300)
    #expect(!reply.hasCurrentLayout(units[0]))
}

@MainActor
@Test("Text in view stays laid out when a block above it changes its padding with the style")
func textInViewStaysLaidOutWhenTheStyleChangesThePaddingAbove() throws {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.bottom += 136
    let code = TestBlock.code(info: "swift", lines: (0..<96).map { "let value\($0) = \($0)" })
    let rows = TestList(items: (0..<90).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let codeHeight = unlaidOut(TestDocument([code]), style: padded, jobs: HeldJobs()).height
    let document = TestDocument([code, .paragraph([.text("B")]), .list(rows)])
    let reply = unlaidOut(document, style: padded, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    ensureLayoutAsAView(reply, in: (codeHeight + 4)..<(codeHeight + 204))
    reply.didDraw()
    reply.setStyle(TextSize.standard.style)
    let top = codeHeight - padded.codeBlockPadding.bottom - 600
    ensureLayoutAsAView(reply, in: top..<(top + 600 + padded.codeBlockPadding.bottom + 150))
    let first = try #require(reply.firstUnit)

    #expect(first.top <= reply.anchor + 0.5)
}

@MainActor
@Test("Blocks below a block without units move when a style change grows its padding")
func blocksBelowMoveWhenAStyleGrowsThePaddingOfABlockWithoutUnits() throws {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.bottom += 300
    let code = TestBlock.code(info: "swift", lines: (0..<96).map { "let value\($0) = \($0)" })
    let rows = TestList(items: (0..<90).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let codeHeight = unlaidOut(TestDocument([code]), jobs: HeldJobs()).height
    let document = TestDocument([code, .paragraph([.text("B")]), .list(rows)])
    let reply = unlaidOut(document, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    ensureLayoutAsAView(reply, in: (codeHeight + 4)..<(codeHeight + 204))
    reply.didDraw()
    let paragraph = try #require(reply.allUnits().first { $0.layout.text == "B" })
    let distance = paragraph.top - reply.anchor
    reply.setStyle(padded)
    let whole = CGRect(x: 0, y: 0, width: reply.width, height: reply.height)
    let card = try #require(reply.cards(in: whole).first)
    let moved = try #require(reply.allUnits().first { $0.id == paragraph.id })

    #expect(card.frame.maxY < moved.top)
    #expect(abs(moved.top - reply.anchor - distance) < 0.5)
}

@MainActor
@Test("A style change that grows the top padding of a block without units keeps the anchor in it")
func anchorInThePaddingOfABlockWithoutUnitsStaysWhenAStyleGrowsIt() {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.top += 100
    let code = TestBlock.code(info: "swift", lines: (0..<8).map { "let value\($0) = \($0)" })
    let reply = unlaidOut(TestDocument([code]), jobs: HeldJobs())
    reply.anchor = 1
    reply.setStyle(padded)

    #expect(reply.anchor == 1)
}

@MainActor
@Test("A reader whom UIKit moves to the end of shorter content returns to their text when it grows")
func readerMovedToTheEndOfShorterContentReturnsWhenItGrows() async throws {
    let jobs = HeldJobs()
    let (reply, tall) = rowsAndCode(jobs: jobs)
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    let place = host.scrollView.contentOffset.y
    let row = try host.firstVisibleUnit()
    let distance = try host.distance(to: row)
    reply.setStyle(tall)
    host.resize()
    try #require(host.scrollView.contentOffset.y < place - 1)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    host.resize()
    let after = try host.distance(to: row)

    #expect(host.scrollView.contentOffset.y == place)
    #expect(abs(after - distance) < 0.5)
}

@MainActor
@Test("A reader stays where they are when the end of shorter content lands on their offset")
func readerStaysWhenTheEndOfShorterContentLandsOnTheirOffset() async throws {
    let jobs = HeldJobs()
    let (reply, tall) = rowsAndCode(jobs: jobs)
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 100)
    let place = host.scrollView.contentOffset.y
    reply.setStyle(tall)
    host.resize()
    try #require(abs(host.scrollView.contentOffset.y - host.end) < 0.5)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    host.resize()

    #expect(host.scrollView.contentOffset.y == place)
}

@MainActor
@Test("A view added to a scroll view that the reader already scrolled keeps their place")
func viewAddedAfterTheReaderScrolledKeepsTheirPlace() async throws {
    let jobs = HeldJobs()
    let (reply, tall) = rowsAndCode(jobs: jobs)
    let host = try ScrolledReply(reply)
    host.scrollView.contentSize = CGSize(width: reply.width, height: reply.height)
    host.scrollView.contentOffset.y = host.end - 60
    host.attach()
    host.resize()
    let place = host.scrollView.contentOffset.y
    reply.setStyle(tall)
    host.resize()
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    host.resize()

    #expect(host.scrollView.contentOffset.y == place)
}

@MainActor
@Test("A view that joins the scroll view after its content got shorter keeps the reader's place")
func viewJoiningAfterTheContentGotShorterKeepsTheReadersPlace() async throws {
    let jobs = HeldJobs()
    let (reply, tall) = rowsAndCode(jobs: jobs)
    let next = ReplyDocument(width: reply.width, style: TextSize.standard.style)
    next.update(text: "First\n\n", isComplete: false)
    await next.layout.laidOut()
    let host = try ScrolledReply(reply)
    host.attach()
    host.viewBelow = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: reply.width, height: 1))
    host.viewBelow?.keepsVisibleContentInPlace = true
    host.viewBelow?.drawsTextWithMetal = false
    host.viewBelow?.reply = next.layout
    host.resize()
    host.scroll(to: host.end - 60)
    let place = host.scrollView.contentOffset.y
    reply.setStyle(tall)
    host.resize()
    try #require(host.scrollView.contentOffset.y < place - 1)
    host.scrollView.addSubview(try #require(host.viewBelow))
    next.append("Second\n\n")
    await next.layout.laidOut()
    host.resize()
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    host.resize()

    #expect(host.scrollView.contentOffset.y == place)
}

@MainActor
@Test("A scroll that keeps text in view in place stops at the end of the scroll view")
func scrollThatKeepsTextInPlaceStopsAtTheEnd() throws {
    let (reply, tall) = rowsAndCode(codeAbove: true, jobs: HeldJobs())
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    reply.setStyle(tall)
    host.resize()

    #expect(host.scrollView.contentOffset.y <= host.end)
}

@MainActor
@Test("Text in view stays in place when a change moves it past the end of shorter content")
func textInViewStaysWhenAChangeMovesItPastTheEndOfShorterContent() async throws {
    let jobs = HeldJobs()
    let (reply, tall) = rowsAndCode(codeAbove: true, jobs: jobs)
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    let row = try host.firstVisibleUnit()
    let distance = try host.distance(to: row)
    reply.setStyle(tall)
    host.resize()
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    host.resize()
    let after = try host.distance(to: row)

    #expect(abs(after - distance) < 0.5)
}

@MainActor
@Test("A style change and a reset to an empty reply in the same update leave the offset at the top")
func styleChangeAndResetToAnEmptyReplyLeaveTheOffsetAtTheTop() throws {
    let (reply, tall) = rowsAndCode(codeAbove: true, jobs: HeldJobs())
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    reply.setStyle(tall)
    var reset = PatchChanges()
    reset.isFullReplacement = true
    reset.startsNewGeneration = true
    reply.apply(reset, blocks: [], source: [], plainTextFrom: nil)
    host.resize()

    #expect(host.scrollView.contentOffset.y == 0)
}

@MainActor
@Test("A reset of a reply above the visible area moves the offset by its height once")
func resetOfAReplyAboveTheVisibleAreaMovesTheOffsetOnce() throws {
    let rows = TestList(items: (0..<70).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let notes = TestList(items: (0..<8).map { (nil, [.paragraph([.text("Note \($0)")])]) })
    let above = unlaidOut(TestDocument([.list(notes)]), jobs: HeldJobs())
    let below = unlaidOut(TestDocument([.list(rows)]), jobs: HeldJobs())
    above.ensureLayout(in: 0..<1_000)
    below.ensureLayout(in: 0..<4_000)
    let host = try ScrolledReply(above)
    let view = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: below.width, height: 1))
    view.keepsVisibleContentInPlace = true
    view.drawsTextWithMetal = false
    view.reply = below
    host.viewBelow = view
    host.attach()
    host.scrollView.addSubview(view)
    host.resize()
    host.scroll(to: host.end)
    func top(of unit: PlacedUnit) throws -> CGFloat {
        let latest = try #require(below.allUnits().first { $0.id == unit.id })
        return view.frame.minY + latest.top - host.scrollView.contentOffset.y
    }
    let offset = host.scrollView.contentOffset.y
    let row = try #require(below.allUnits().first { view.frame.minY + $0.top > offset })
    let distance = try top(of: row)
    var reset = PatchChanges()
    reset.isFullReplacement = true
    reset.startsNewGeneration = true
    above.apply(reset, blocks: [], source: [], plainTextFrom: nil)
    host.resize()
    let after = try top(of: row)

    #expect(abs(after - distance) < 0.5)
}

@MainActor
@Test(
    "Replacing a reply above the visible area with a taller one moves the offset by the difference"
)
func replacingAReplyAboveTheVisibleAreaMovesTheOffsetByTheDifference() throws {
    let (host, view, rows) = try notesAboveRows()
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    host.surface.reply = notes(14)
    host.resize()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

/// A reply of short notes above a reply of 70 rows, each in its own Markdown view, scrolled so
/// that a row of the lower reply is at the top.
///
/// If `rows` is not `nil`, the lower view shows it in place of the 70 rows.
@MainActor
private func notesAboveRows(
    notes count: Int = 4,
    rows: ReplyLayout? = nil
) throws -> (host: ScrolledReply, view: MarkdownSurfaceView, rows: ReplyLayout) {
    let list = TestList(items: (0..<70).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let below = rows ?? unlaidOut(TestDocument([.list(list)]), jobs: HeldJobs())
    below.ensureLayout(in: 0..<4_000)
    let host = try ScrolledReply(notes(count))
    let view = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: below.width, height: 1))
    view.keepsVisibleContentInPlace = true
    view.drawsTextWithMetal = false
    view.reply = below
    host.viewBelow = view
    host.attach()
    host.scrollView.addSubview(view)
    host.resize()
    host.scroll(to: view.frame.minY + 300)
    return (host, view, below)
}

/// Returns a laid-out reply of short notes.
@MainActor
private func notes(_ count: Int, laidOut: Bool = true) -> ReplyLayout {
    let list = TestList(items: (0..<count).map { (nil, [.paragraph([.text("Note \($0)")])]) })
    let reply = unlaidOut(TestDocument([.list(list)]), jobs: HeldJobs())
    if laidOut {
        reply.ensureLayout(in: 0..<1_000)
    }
    return reply
}

/// Returns the distance from the top of the visible area to the first row below it.
@MainActor
private func rowDistance(
    in host: ScrolledReply,
    view: MarkdownSurfaceView,
    rows: ReplyLayout
) throws -> (id: ReplyUnitID, distance: CGFloat) {
    let offset = host.scrollView.contentOffset.y
    let row = try #require(rows.allUnits().first { view.frame.minY + $0.top > offset })
    return (row.id, view.frame.minY + row.top - offset)
}

/// Returns the distance from the top of the visible area to a row of `rows`.
@MainActor
private func rowDistance(
    of id: ReplyUnitID,
    in host: ScrolledReply,
    view: MarkdownSurfaceView,
    rows: ReplyLayout
) throws -> CGFloat {
    let row = try #require(rows.allUnits().first { $0.id == id })
    return view.frame.minY + row.top - host.scrollView.contentOffset.y
}

@MainActor
@Test("A replacement measured before the host resizes moves the offset by the height it shows")
func replacementMeasuredBeforeTheResizeMovesTheOffsetByTheShownHeight() throws {
    let (host, view, rows) = try notesAboveRows()
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    let replacement = notes(14, laidOut: false)
    let estimate = replacement.height
    host.surface.reply = replacement
    replacement.ensureLayout(in: 0..<1_000)
    try #require(abs(replacement.height - estimate) > 1)
    host.resize()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when a pass runs before the reply above it gets its new height")
func textStaysInPlaceWhenAPassRunsBeforeTheResize() throws {
    let (host, view, rows) = try notesAboveRows()
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    host.surface.reply = notes(14)
    let height = host.surface.intrinsicContentSize.height
    host.scrollView.contentSize.height += height - host.surface.frame.height
    host.surface.layoutIfNeeded()
    host.surface.frame.size.height = height
    view.frame.origin.y = height
    host.surface.layoutIfNeeded()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

@MainActor
@Test("Text in view stays in place when the host moves its view after it laid out the one above")
func textStaysInPlaceWhenItsViewMovesAfterThePassOfTheOneAbove() throws {
    let (host, view, rows) = try notesAboveRows()
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    host.surface.reply = notes(14)
    let height = host.surface.intrinsicContentSize.height
    let growth = height - host.surface.frame.height
    host.scrollView.contentSize.height += growth
    host.surface.frame.size.height = height
    host.surface.layoutIfNeeded()
    view.frame.origin.y += growth
    view.layoutIfNeeded()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

@MainActor
@Test("A replacement created at width 0 keeps the offset once the host measures it at its width")
func replacementCreatedAtWidthZeroKeepsTheOffsetOnceMeasured() throws {
    let (host, view, rows) = try notesAboveRows()
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    let list = TestList(items: (0..<14).map { (nil, [.paragraph([.text("Note \($0)")])]) })
    let replacement = unlaidOut(TestDocument([.list(list)]), width: 0, jobs: HeldJobs())
    host.surface.reply = replacement
    _ = replacement.height(forProposedWidth: host.reply.width)
    host.resize()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

@MainActor
@Test("A reset to an empty reply and a replacement before the host resizes keep the offset")
func resetAndReplacementBeforeTheResizeKeepTheOffset() throws {
    let (host, view, rows) = try notesAboveRows()
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    var reset = PatchChanges()
    reset.isFullReplacement = true
    reset.startsNewGeneration = true
    host.reply.apply(reset, blocks: [], source: [], plainTextFrom: nil)
    host.surface.reply = notes(4)
    host.resize()

    #expect(abs(try rowDistance(of: row, in: host, view: view, rows: rows) - distance) < 0.5)
}

@MainActor
@Test("Replacing the first reply after a scroll that set the bounds to it keeps the offset")
func replacingTheFirstReplyAfterABoundsScrollToItKeepsTheOffset() throws {
    let (host, _, _) = try notesAboveRows()
    host.scrollView.bounds.origin.y = 0
    host.surface.reply = notes(14)
    host.resize()

    #expect(host.scrollView.contentOffset.y == 0)
}

@MainActor
@Test("A row below a reply that a reset empties stays when its own reply changes before the layout")
func rowBelowAnEmptiedReplyStaysWhenItsReplyChangesBeforeTheLayout() throws {
    let (below, _) = rowsAndCode(jobs: HeldJobs())
    let (host, view, rows) = try notesAboveRows(notes: 30, rows: below)
    host.footer = 900
    host.resize()
    host.scroll(to: host.end - 560)
    let (row, distance) = try rowDistance(in: host, view: view, rows: rows)
    var reset = PatchChanges()
    reset.isFullReplacement = true
    reset.startsNewGeneration = true
    host.reply.apply(reset, blocks: [], source: [], plainTextFrom: nil)
    let offset = host.scrollView.contentOffset.y
    host.resize(laysOut: false)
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
    let reply = unlaidOut(document, style: padded, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<4_000)
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    let heading = try #require(reply.allUnits().first { $0.layout.text == "Title" })
    host.scroll(to: heading.top + 20)
    let distance = try host.distance(to: heading)
    reply.setStyle(tall)
    host.resize()
    try #require(host.scrollView.contentOffset.y < heading.top)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    host.resize()
    let after = try host.distance(to: heading)

    #expect(abs(after - distance) < 0.5)
}

@MainActor
@Test("A drag that starts after UIKit moved the offset to a shorter end keeps the offset")
func dragAfterUIKitMovedTheOffsetToAShorterEndKeepsTheOffset() async throws {
    let jobs = HeldJobs()
    let (reply, tall) = rowsAndCode(jobs: jobs)
    let scrollView = DraggedScrollView()
    scrollView.isDragged = false
    let host = try ScrolledReply(reply, in: scrollView)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    reply.setStyle(tall)
    host.resize()
    let offset = host.scrollView.contentOffset.y
    try #require(abs(offset - host.end) < 0.5)
    try scrollView.touchDown()
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    host.resize()

    #expect(host.scrollView.contentOffset.y == offset)
}

@MainActor
@Test("A drag that starts after a change and before the host resizes keeps the offset")
func dragThatStartsBeforeTheResizeKeepsTheOffset() async throws {
    let jobs = HeldJobs()
    let (reply, tall) = rowsAndCode(jobs: jobs)
    let scrollView = DraggedScrollView()
    scrollView.isDragged = false
    let host = try ScrolledReply(reply, in: scrollView)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 60)
    reply.setStyle(tall)
    host.resize()
    let offset = host.scrollView.contentOffset.y
    try #require(abs(offset - host.end) < 0.5)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    try scrollView.touchDown()
    host.resize()

    #expect(host.scrollView.contentOffset.y == offset)
}

@MainActor
@Test(
    "A drag moves the text also if the content grows by the same distance before the next frame",
    arguments: [20, -20]
)
func dragMovesTheTextIfTheContentGrowsAsFar(distance: CGFloat) throws {
    let (reply, _) = rowsAndCode(jobs: HeldJobs())
    let scrollView = DraggedScrollView()
    scrollView.isDragged = false
    let host = try ScrolledReply(reply, in: scrollView)
    host.attach()
    host.resize()
    host.scroll(to: 100)
    try scrollView.touchDown()
    scrollView.drag(by: distance)
    scrollView.contentSize.height += distance
    host.surface.layoutIfNeeded()

    #expect(scrollView.contentOffset.y == 100 + distance)
}

@MainActor
@Test("A view that leaves the scroll view no longer keeps its text in place")
func viewThatLeavesTheScrollViewKeepsNoPlace() throws {
    let (host, view, _) = try notesAboveRows()
    let offset = host.scrollView.contentOffset.y
    view.removeFromSuperview()
    host.scrollView.contentSize.height += 200
    host.scrollView.contentOffset.y += 200
    host.surface.layoutIfNeeded()

    #expect(host.scrollView.contentOffset.y == offset + 200)
}

@MainActor
@Test("A scroll that undoes the host's move during a drag stops at the end of the content")
func scrollDuringADragStopsAtTheEnd() throws {
    let (reply, _) = rowsAndCode(jobs: HeldJobs())
    let scrollView = DraggedScrollView()
    scrollView.isDragged = false
    let host = try ScrolledReply(reply, in: scrollView)
    host.attach()
    host.resize()
    scrollView.contentSize.height += 300
    host.scroll(to: host.end - 20)
    try scrollView.touchDown()
    scrollView.contentOffset.y -= 100
    scrollView.contentSize.height -= 100
    host.surface.layoutIfNeeded()

    #expect(scrollView.contentOffset.y == host.end)
}

@MainActor
@Test("A scroll that sets the bounds of the scroll view moves the reader's place")
func scrollThatSetsTheBoundsMovesTheReadersPlace() async throws {
    let jobs = HeldJobs()
    let (reply, tall) = rowsAndCode(jobs: jobs)
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    host.scroll(to: host.end)
    host.scrollView.bounds.origin.y = 100
    try #require(host.scrollView.contentOffset.y == 100)
    reply.setStyle(tall)
    host.resize()
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    host.resize()

    #expect(host.scrollView.contentOffset.y == 100)
}

@MainActor
@Test("A scroll that sets the bounds after a change and before the host resizes moves the place")
func scrollThatSetsTheBoundsBeforeTheResizeMovesThePlace() throws {
    let (reply, tall) = rowsAndCode(jobs: HeldJobs())
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    host.scroll(to: 300)
    reply.setStyle(tall)
    host.scrollView.bounds.origin.y = 100
    host.resize()

    #expect(host.scrollView.contentOffset.y == 100)
}

@MainActor
@Test("A row stays in place when the padding around it returns before the view lays out")
func rowStaysWhenThePaddingAroundItReturnsBeforeTheViewLaysOut() throws {
    let (reply, _) = rowsAndCode(codeAbove: true, padding: 600, jobs: HeldJobs())
    let padded = reply.style
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 300)
    let row = try host.firstVisibleUnit()
    try #require(row.layout.text.contains("Row"))
    let distance = try host.distance(to: row)
    reply.setStyle(TextSize.standard.style)
    let offset = host.scrollView.contentOffset.y
    host.resize(laysOut: false)
    try #require(host.scrollView.contentOffset.y < offset)
    reply.setStyle(padded)
    host.resize()

    #expect(abs(try host.distance(to: row) - distance) < 0.5)
}

@MainActor
@Test(
    "A scroll that sets the bounds before UIKit moves the offset to a shorter end moves the place"
)
func scrollThatSetsTheBoundsBeforeUIKitMovesTheOffsetToAShorterEndMovesThePlace() throws {
    let (reply, _) = rowsAndCode(jobs: HeldJobs())
    let padded = reply.style
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    let end = host.end
    host.scroll(to: end)
    reply.setStyle(TextSize.standard.style)
    host.scrollView.bounds.origin.y = end - 60
    host.resize()
    try #require(host.scrollView.contentOffset.y < end - 60)
    reply.setStyle(padded)
    host.resize()

    #expect(host.scrollView.contentOffset.y == end - 60)
}

@MainActor
@Test("The first change after a view joins an empty scroll view keeps the offset at the top")
func firstChangeAfterAViewJoinsAnEmptyScrollViewKeepsTheOffset() throws {
    let (reply, _) = rowsAndCode(jobs: HeldJobs())
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    reply.setStyle(TextSize.standard.style)
    host.resize()

    #expect(host.end > 0)
    #expect(host.scrollView.contentOffset.y == 0)
}

@MainActor
@Test("A reader at the top stays there when the reply fits the scroll view for a moment")
func readerAtTheTopStaysWhenTheReplyFitsForAMoment() async throws {
    let jobs = HeldJobs()
    let (reply, tall) = rowsAndCode(rows: 18, jobs: jobs)
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    host.scroll(to: host.end - 20)
    host.scroll(to: 0)
    reply.setStyle(tall)
    host.resize()
    try #require(host.scrollView.contentSize.height <= host.scrollView.bounds.height)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    host.resize()
    try #require(host.end > 0)

    #expect(host.scrollView.contentOffset.y == 0)
}

extension SelectionTests {
    @Test(
        "A selection held at the end of the scroll view stays in place when the text above it moves"
    )
    func selectionHeldAtTheEndStaysWhenTheTextAboveItMoves() async throws {
        let style = TextSize.standard.style
        let document = ReplyDocument(width: LayoutSample.width, style: style)
        let reply = document.layout
        let paragraphs = String(repeating: "Hello hello\n\n", count: 45)
        document.update(text: "# Title\n\n" + paragraphs, isComplete: false)
        await reply.laidOut()
        let host = try ScrolledReply(reply)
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
        await reply.laidOut()
        host.resize()
        var tall = style
        tall.headingPadding = style.headingPadding.map { _ in BlockPadding(top: 200, bottom: 0) }
        reply.setStyle(tall)
        await reply.laidOut()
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
        let reply = unlaidOut(document, style: padded, jobs: HeldJobs())
        reply.synchronousBudget = .zero
        reply.ensureLayout(in: 0..<4_000)
        let host = try ScrolledReply(reply)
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
        reply.setStyle(TextSize.standard.style)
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
        let reply = unlaidOut(document, style: padded, jobs: HeldJobs())
        reply.synchronousBudget = .zero
        reply.ensureLayout(in: 0..<4_000)
        let host = try ScrolledReply(reply)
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
        reply.setStyle(TextSize.standard.style)
        host.surface.frame.size.height = host.surface.intrinsicContentSize.height
        host.scrollView.contentSize.height = host.surface.frame.maxY
        try #require(host.scrollView.contentOffset.y < offset - 50)
        reply.setStyle(padded)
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
        let reply = unlaidOut(document, style: padded, jobs: HeldJobs())
        reply.synchronousBudget = .zero
        reply.ensureLayout(in: 0..<4_000)
        let host = try ScrolledReply(reply)
        host.attach()
        host.resize()
        let heading = try #require(reply.allUnits().first { $0.layout.text == "Title" })
        host.scroll(to: heading.top + 20)
        reply.setStyle(TextSize.standard.style)
        host.resize()
        try #require(reply.anchor > host.scrollView.contentOffset.y + 100)
        let point = CGPoint(x: 2, y: host.scrollView.contentOffset.y + 10)
        let start = try #require(host.surface.closestPosition(to: point))
        let end = try #require(host.surface.position(from: start, offset: 3))
        host.surface.selectedTextRange = host.surface.textRange(from: start, to: end)

        #expect(reply.anchor == host.scrollView.contentOffset.y)
    }
}

@MainActor
@Test("A view at the end of a scroll view that the reader drags lays out only its visible area")
func viewAtTheEndOfADraggedScrollViewLaysOutItsVisibleArea() throws {
    let lines: [TestInline] = (0..<20).flatMap { _ -> [TestInline] in [.text("x"), .lineSeparator] }
    let items = TestList(items: (0..<50).map { (nil, [.paragraph(lines + [.text("Item \($0)")])]) })
    let top = unlaidOut(TestDocument([.list(items)]), jobs: HeldJobs()).height + 10
    let document = TestDocument([.list(items), .paragraph([.text("Closing")])])
    let reply = unlaidOut(document, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: top..<(top + 1))
    let host = try ScrolledReply(reply, in: DraggedScrollView())
    host.attach()
    host.scrollView.contentSize = CGSize(width: reply.width, height: reply.height)
    host.surface.frame.size.height = reply.height
    host.scrollView.contentOffset.y = host.end
    host.surface.layoutIfNeeded()
    host.resize()
    let offset = host.scrollView.contentOffset.y
    let visible = offset..<(offset + host.scrollView.bounds.height)
    let laidOut = reply.allUnits().filter { $0.layout.text.contains("Item") }

    #expect(!laidOut.isEmpty)
    #expect(laidOut.allSatisfy { visible.overlaps($0.top..<($0.top + $0.layout.height)) })
}

private final class DraggedScrollView: UIScrollView {
    var isDragged = true

    private let pan = FingerPan()

    override var isTracking: Bool { isDragged }

    override var panGestureRecognizer: UIPanGestureRecognizer { pan }

    /// Starts a drag with a touch that lands in the scroll view, as the reader's finger does.
    func touchDown() throws {
        let recognizer = try #require(gestureRecognizers?.first { $0 is TouchDownRecognizer })
        isDragged = true
        recognizer.touchesBegan([], with: UIEvent())
    }

    /// Moves the content with the finger, so that the offset grows by `distance`.
    func drag(by distance: CGFloat) {
        pan.distance -= distance
        contentOffset.y += distance
    }
}

/// A pan whose finger moves as far as a test says.
private final class FingerPan: UIPanGestureRecognizer {
    var distance: CGFloat = 0

    override func translation(in view: UIView?) -> CGPoint {
        CGPoint(x: 0, y: distance)
    }
}

/// Where the row at the top of a collection view grows, measured from the text that the reader
/// sees at the top of the visible area.
enum CollectionRowGrowth: String, CaseIterable, CustomTestStringConvertible {
    /// Paragraphs arrive after the text, so the text keeps its place in the row.
    case belowText

    /// The first paragraph of the row gets longer, so the text moves down in the row.
    case aboveText

    var testDescription: String { rawValue }
}

@MainActor
@Test(
    "Text in view stays in place when the collection view row that holds it grows",
    arguments: CollectionRowGrowth.allCases
)
func textStaysInPlaceWhenItsCollectionViewRowGrows(_ growth: CollectionRowGrowth) async throws {
    let noteBlocks: [TestBlock] = (0..<8).map { .paragraph([.text("Note \($0) of the reply.")]) }
    let rows = TestList(items: (0..<40).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let replies = [
        await laidOutAtOnce(TestDocument(noteBlocks)),
        await laidOutAtOnce(TestDocument(noteBlocks)),
        await laidOutAtOnce(TestDocument([.list(rows)])),
    ]
    let host = try CollectionRows(replies)
    host.collectionView.contentOffset.y = try #require(host.top(of: 1)) + 60
    host.layOut()
    try await nextTurn()
    let before = try host.top(ofTextWithPrefix: "Note 2", in: 1)
    var changes = PatchChanges()
    let grown: TestDocument
    switch growth {
    case .belowText:
        grown = TestDocument(noteBlocks + (0..<10).map { .paragraph([.text("More \($0).")]) })
        for id in 9...18 {
            changes.changedBlocks[UInt64(id)] = 0
        }
    case .aboveText:
        let opening = String(repeating: "A much longer opening that wraps. ", count: 40)
        grown = TestDocument([.paragraph([.text(opening)])] + noteBlocks.dropFirst())
        changes.changedBlocks[1] = 0
    }
    replies[1].apply(changes, blocks: grown.blocks, source: grown.source, plainTextFrom: nil)
    await nextChange(of: replies[1])
    host.reconfigure(1)
    let after = try host.top(ofTextWithPrefix: "Note 2", in: 1)

    #expect(replies[1].height > 400)
    #expect(abs(after - before) < 0.5)
}

@MainActor
@Test("Content above the first Markdown view grows without moving a reader at the top")
func headerAboveTheFirstViewGrowsWithoutMovingTheReader() async throws {
    let host = try ScrolledReply(await laidOutAtOnce(TestDocument(plainNotes(60))))
    host.attach()
    host.surface.frame.origin.y = 100
    host.resize()
    await host.reply.appendNotes(10, after: 60)
    host.resize()
    #expect(host.scrollView.contentOffset.y == 0)
    host.surface.frame.origin.y = 400
    host.resize()

    #expect(host.scrollView.contentOffset.y == 0)
}

@MainActor
@Test(
    "A reader who jumps to the end keeps following it once the last row has its height",
    arguments: [0, 40]
)
func readerWhoJumpsToTheEndFollowsItOnceTheLastRowIsSized(spaceBelow: CGFloat) async throws {
    let replies = [
        await laidOutAtOnce(TestDocument([.list(plainRows(40))])),
        await laidOutAtOnce(TestDocument([.list(plainRows(40))])),
        await laidOutAtOnce(TestDocument(plainNotes(8))),
    ]
    let host = try CollectionRows(replies, estimatedHeight: 900, spaceBelow: spaceBelow)
    host.collectionView.contentOffset.y = host.end
    host.layOut()
    try await nextTurn()
    #expect(host.collectionView.contentOffset.y == host.end)
    let before = host.end
    await replies[2].appendNotes(10, after: 8)
    host.reconfigure(2)

    #expect(host.end > before + 100)
    #expect(host.collectionView.contentOffset.y == host.end)
}

@MainActor
@Test("An app that scrolls to a row lands on it while the rows below have estimated heights")
func scrollToARowLandsOnItWhileTheRowsBelowAreEstimated() async throws {
    var replies: [ReplyLayout] = []
    for _ in 0..<5 {
        replies.append(await laidOutAtOnce(TestDocument([.list(plainRows(40))])))
    }
    let size = NSCollectionLayoutSize(
        widthDimension: .fractionalWidth(1),
        heightDimension: .estimated(50)
    )
    let rows = NSCollectionLayoutGroup.vertical(
        layoutSize: size,
        subitems: [NSCollectionLayoutItem(layoutSize: size)]
    )
    let layout = UICollectionViewCompositionalLayout(
        section: NSCollectionLayoutSection(group: rows)
    )
    let host = try CollectionRows([replies[0]], layout: layout)
    host.collectionView.contentOffset.y = 0
    try await nextTurn()
    host.replies = replies
    host.collectionView.insertItems(at: (1..<5).map { IndexPath(item: $0, section: 0) })
    try await nextTurn()
    let top = try #require(host.frame(ofRow: 1)?.minY)
    let estimatedEnd = host.end
    host.collectionView.scrollToItem(at: IndexPath(item: 1, section: 0), at: .top, animated: false)
    host.layOut()

    #expect(estimatedEnd < top)
    #expect(host.end > top)
    #expect(host.collectionView.contentOffset.y == top)
}

@MainActor
@Test(
    "Text in view stays in place after a jump to a row that the collection view had not loaded",
    arguments: [0, 40]
)
func textStaysInPlaceAfterAJumpToARowThatWasNotLoaded(spaceBelow: CGFloat) async throws {
    let replies = [
        await laidOutAtOnce(TestDocument([.list(plainRows(40))])),
        await laidOutAtOnce(TestDocument([.list(plainRows(40))])),
        await laidOutAtOnce(TestDocument(plainNotes(40))),
    ]
    let host = try CollectionRows(replies, estimatedHeight: 900, spaceBelow: spaceBelow)
    let row = try #require(host.frame(ofRow: 2))
    host.collectionView.contentOffset.y = row.minY + 60
    host.layOut()
    try await nextTurn()
    #expect(host.surface(of: 0) == nil)
    let before = try host.top(ofTextWithPrefix: "Note 4", in: 2)
    var after: [CGFloat] = []
    for count in stride(from: 40, to: 70, by: 10) {
        await replies[2].appendNotes(10, after: count)
        host.reconfigure(2)
        after.append(try host.top(ofTextWithPrefix: "Note 4", in: 2))
    }

    #expect(abs(before) < host.collectionView.bounds.height)
    #expect(after.allSatisfy { abs($0 - before) < 0.5 })
}

/// How a row changes height next to the row that the reader reads.
enum NeighborRowChange: String, CaseIterable, CustomTestStringConvertible {
    case growsAbove
    case shrinksAbove
    case growsBelow
    case shrinksBelow

    var testDescription: String { rawValue }
}

@MainActor
@Test(
    "Text in view stays in place when a row above or below it changes height",
    arguments: NeighborRowChange.allCases
)
func textStaysInPlaceWhenANeighborRowChanges(_ change: NeighborRowChange) async throws {
    let replies = [
        await laidOutAtOnce(TestDocument(plainNotes(16))),
        await laidOutAtOnce(TestDocument([.list(plainRows(20))])),
        await laidOutAtOnce(TestDocument(plainNotes(16))),
        await laidOutAtOnce(TestDocument([.list(plainRows(40))])),
    ]
    let changed = change == .growsAbove || change == .shrinksAbove ? 0 : 2
    let host = try CollectionRows(replies, spaceBelow: 40)
    let row = try #require(host.frame(ofRow: 1))
    host.collectionView.contentOffset.y = row.minY - 20
    host.layOut()
    try await nextTurn()
    let height = replies[changed].height
    if change == .growsAbove || change == .growsBelow {
        await replies[changed].appendNotes(10, after: 16)
    } else {
        await replies[changed].removeNotes(10, from: 16)
    }
    host.reconfigure(changed)
    let top = try #require(host.top(of: 1))

    #expect(abs(replies[changed].height - height) > 100)
    #expect(host.surface(of: changed)?.bounds.height == replies[changed].height)
    #expect(top - host.collectionView.contentOffset.y == 20)
}

@MainActor
@Test("The next row stays in place for a reader in the space above it when that space grows")
func nextRowStaysInPlaceWhenTheSpaceAboveItGrows() async throws {
    let replies = [
        await laidOutAtOnce(TestDocument(plainNotes(8))),
        await laidOutAtOnce(TestDocument([.list(plainRows(40))])),
        await laidOutAtOnce(TestDocument([.list(plainRows(40))])),
    ]
    let host = try CollectionRows(replies, spaceBelow: 40)
    host.collectionView.contentOffset.y = try #require(host.top(of: 1)) - 20
    host.layOut()
    try await nextTurn()
    let before = try #require(host.top(of: 1))
    host.spaceBelow = 100
    host.reconfigure(0)
    let after = try #require(host.top(of: 1))

    #expect(after == before + 60)
    #expect(after - host.collectionView.contentOffset.y == 20)
}

@MainActor
@Test("Rows on screen stay in place when the reader scrolls up to rows that were not loaded")
func rowsStayInPlaceWhenAScrollReachesRowsThatWereNotLoaded() async throws {
    let replies = [
        await laidOutAtOnce(TestDocument([.list(plainRows(60))])),
        await laidOutAtOnce(TestDocument(plainNotes(60))),
        await laidOutAtOnce(TestDocument([.list(plainRows(60))])),
    ]
    let host = try CollectionRows(replies, estimatedHeight: 30, spaceBelow: 40)
    host.collectionView.contentOffset.y = try #require(host.frame(ofRow: 2)).minY
    host.layOut()
    try await nextTurn()
    let before = try #require(host.top(of: 2)) - host.collectionView.contentOffset.y
    #expect(host.surface(of: 0) == nil && host.surface(of: 1) == nil)
    host.collectionView.contentOffset.y -= 50
    host.layOut()
    let after = try #require(host.top(of: 2)) - host.collectionView.contentOffset.y

    #expect(try #require(host.surface(of: 1)).bounds.height > 1_000)
    #expect(after == before + 50)
}

@MainActor
@Test(
    "Text below a reader between two rows stays in place when the host keeps the end in place",
    arguments: [1, 2]
)
func textStaysInPlaceForAReaderBetweenRowsWhenTheHostKeepsTheEnd(changed: Int) async throws {
    let replies = [
        await laidOutAtOnce(TestDocument([.list(plainRows(40))])),
        await laidOutAtOnce(TestDocument(plainNotes(8))),
        await laidOutAtOnce(TestDocument(plainNotes(40))),
    ]
    let host = try CollectionRows(
        replies,
        layout: RowKeepingLayout(estimatedHeight: 900, spaceBetween: 40, keeps: .end)
    )
    for _ in 0..<3 {
        host.collectionView.contentOffset.y = try #require(host.frame(ofRow: 1)).minY - 20
        host.layOut()
    }
    try await nextTurn()
    #expect(host.surface(of: 0) == nil)
    #expect(try #require(host.top(of: 1)) - host.collectionView.contentOffset.y == 20)
    let height = replies[changed].height
    await replies[changed].appendNotes(10, after: changed == 1 ? 8 : 40)
    host.reconfigure(changed)

    #expect(replies[changed].height > height + 100)
    #expect(host.surface(of: changed)?.bounds.height == replies[changed].height)
    #expect(try #require(host.top(of: 1)) - host.collectionView.contentOffset.y == 20)
}

@MainActor
@Test("UIKit still scrolls back from past the end if the reader has seen no row there")
func uikitScrollsBackFromPastTheEndWithoutASeenRow() async throws {
    let replies = [
        await laidOutAtOnce(TestDocument(plainNotes(60))),
        await laidOutAtOnce(TestDocument(plainNotes(60))),
        await laidOutAtOnce(TestDocument(plainNotes(15))),
    ]
    let host = try CollectionRows(
        replies,
        layout: RowKeepingLayout(estimatedHeight: 1_900, keeps: .offset)
    )
    try await nextTurn()
    host.collectionView.contentOffset.y = try #require(host.frame(ofRow: 2)).minY + 500
    host.layOut()

    #expect(host.collectionView.contentOffset.y > host.end)
    #expect(host.collectionView.isScrollAnimating)
}

@MainActor
@Test("A scroll that sets the bounds of the scroll view lays out the text that it shows")
func boundsScrollLaysOutTheTextItShows() throws {
    let reply = unlaidOut(TestDocument([.list(plainRows(400))]), jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<1_400)
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    host.scroll(to: 100)
    let area = CGRect(x: 0, y: 6_000, width: LayoutSample.width, height: 800)
    #expect(reply.units(in: area).isEmpty)
    host.scrollView.bounds.origin.y = area.minY
    host.surface.setNeedsLayout()
    host.surface.layoutIfNeeded()

    #expect(!reply.units(in: area).isEmpty)
}

@MainActor
@Test("A shorter reply in place of the one that the reader reads leaves the offset where it is")
func shorterReplyKeepsTheOffset() throws {
    let (host, _, _) = try notesAboveRows(notes: 30)
    host.scroll(to: 300)
    host.surface.reply = notes(3)
    host.resize()

    #expect(host.surface.bounds.height < 300)
    #expect(host.end > 300)
    #expect(host.scrollView.contentOffset.y == 300)
}

@MainActor
@Test("Text that gets its height under the reader's finger ends following the end")
func growthUnderAFingerEndsFollowing() async throws {
    let reply = await laidOutAtOnce(TestDocument(plainNotes(60)))
    let scrollView = DraggedScrollView()
    scrollView.isDragged = false
    let host = try ScrolledReply(reply, in: scrollView)
    host.attach()
    host.resize()
    host.scroll(to: host.end)
    let end = host.end
    await reply.appendNotes(10, after: 60)
    try scrollView.touchDown()
    host.resize()
    scrollView.isDragged = false
    await reply.appendNotes(10, after: 70)
    host.resize()

    #expect(host.end > end)
    #expect(scrollView.contentOffset.y == end)
}

@MainActor
@Test("Text in view stays in place when a shorter reply replaces the one above the space it is in")
func textStaysInPlaceWhenAShorterReplyReplacesTheOneAbove() async throws {
    let host = try CollectionRows(
        [
            await laidOutAtOnce(TestDocument(plainNotes(16))),
            await laidOutAtOnce(TestDocument(plainNotes(12))),
            await laidOutAtOnce(TestDocument([.list(plainRows(80))])),
        ],
        spaceBelow: 40
    )
    try await nextTurn()
    host.collectionView.contentOffset.y = try #require(host.frame(ofRow: 1)).minY - 20
    host.layOut()
    try await nextTurn()
    host.replies[0] = await laidOutAtOnce(TestDocument(plainNotes(6)))
    host.reconfigure(0)

    #expect(try #require(host.top(of: 1)) - host.collectionView.contentOffset.y == 20)
}

@MainActor
@Test("Text in view stays in place when a header above it in its row grows")
func textStaysInPlaceWhenAHeaderInItsRowGrows() async throws {
    let replies = [
        await laidOutAtOnce(TestDocument(plainNotes(8))),
        await laidOutAtOnce(TestDocument(plainNotes(12))),
        await laidOutAtOnce(TestDocument([.list(plainRows(80))])),
    ]
    let host = try CollectionRows(replies)
    host.collectionView.contentOffset.y = host.end
    host.layOut()
    #expect(host.surface(of: 1) == nil)
    for _ in 0..<2 {
        host.collectionView.contentOffset.y = try #require(host.frame(ofRow: 1)).minY + 60
        host.layOut()
    }
    try await nextTurn()
    host.spaceAboveSecondReply = 100
    host.reconfigure(1)

    #expect(try #require(host.frame(ofRow: 1)).height == replies[1].height + 100)
    #expect(try #require(host.top(of: 1)) - host.collectionView.contentOffset.y == -60)
}

/// Waits for the next turn of the main run loop, in which the reader has seen the last layout.
@MainActor
private func nextTurn() async throws {
    let turn = SpareTimeQueue.main.currentTurn
    while SpareTimeQueue.main.currentTurn == turn {
        try await Task.sleep(for: .milliseconds(1))
    }
}

private func plainRows(_ count: Int) -> TestList {
    TestList(items: (0..<count).map { (nil, [.paragraph([.text("Row \($0)")])]) })
}

private func plainNotes(_ count: Int) -> [TestBlock] {
    (0..<count).map { .paragraph([.text("Note \($0) of the reply.")]) }
}

extension ReplyLayout {
    /// Appends `added` paragraphs to a reply of `count` paragraphs and waits for the layout.
    fileprivate func appendNotes(_ added: Int, after count: Int) async {
        let grown = TestDocument(plainNotes(count + added))
        var changes = PatchChanges()
        for id in (count + 1)...(count + added) {
            changes.changedBlocks[UInt64(id)] = 0
        }
        apply(changes, blocks: grown.blocks, source: grown.source, plainTextFrom: nil)
        await nextChange(of: self)
    }

    /// Removes the last `removed` paragraphs from a reply of `count` paragraphs and waits for the
    /// layout.
    fileprivate func removeNotes(_ removed: Int, from count: Int) async {
        let shorter = TestDocument(plainNotes(count - removed))
        var changes = PatchChanges()
        changes.removedBlocks = Set(UInt64(count - removed + 1)...UInt64(count))
        apply(changes, blocks: shorter.blocks, source: shorter.source, plainTextFrom: nil)
        await laidOut()
    }
}

/// A collection view whose cells show Markdown views at the heights of their replies.
///
/// By default, its layout keeps the rows on screen in place when a row that starts above the
/// visible area changes height.
@MainActor
private final class CollectionRows: NSObject, UICollectionViewDataSource {
    var replies: [ReplyLayout]
    let window: UIWindow
    let collectionView: UICollectionView

    /// The space below each Markdown view in its row.
    var spaceBelow: CGFloat

    /// The space above the second Markdown view in its row.
    var spaceAboveSecondReply: CGFloat = 0

    init(
        _ replies: [ReplyLayout],
        estimatedHeight: CGFloat = 100,
        spaceBelow: CGFloat = 0,
        layout: UICollectionViewLayout? = nil
    ) throws {
        self.replies = replies
        self.spaceBelow = spaceBelow
        window = try makeWindow()
        collectionView = UICollectionView(
            frame: window.bounds,
            collectionViewLayout: layout ?? RowKeepingLayout(estimatedHeight: estimatedHeight)
        )
        super.init()
        collectionView.contentInsetAdjustmentBehavior = .never
        collectionView.selfSizingInvalidation = .enabledIncludingConstraints
        collectionView.register(MarkdownCell.self, forCellWithReuseIdentifier: "row")
        collectionView.dataSource = self
        window.addSubview(collectionView)
        window.isHidden = false
        layOut()
    }

    func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int)
        -> Int
    {
        replies.count
    }

    func collectionView(
        _ collectionView: UICollectionView,
        cellForItemAt indexPath: IndexPath
    ) -> UICollectionViewCell {
        let cell = collectionView.dequeueReusableCell(withReuseIdentifier: "row", for: indexPath)
        (cell as? MarkdownCell)?.surface.reply = replies[indexPath.item]
        (cell as? MarkdownCell)?.spaceBelow = spaceBelow
        (cell as? MarkdownCell)?.spaceAbove = indexPath.item == 1 ? spaceAboveSecondReply : 0
        return cell
    }

    /// The largest content offset at which the collection view rests.
    var end: CGFloat {
        max(0, collectionView.contentSize.height - collectionView.bounds.height)
    }

    /// Sizes a row again after its reply changed, as a host does that reconfigures the row.
    func reconfigure(_ row: Int) {
        collectionView.reconfigureItems(at: [IndexPath(item: row, section: 0)])
        layOut()
    }

    /// Lays out the window until the cells keep their sizes.
    func layOut() {
        for _ in 0..<4 {
            window.layoutIfNeeded()
        }
    }

    func surface(of row: Int) -> MarkdownSurfaceView? {
        (collectionView.cellForItem(at: IndexPath(item: row, section: 0)) as? MarkdownCell)?.surface
    }

    /// Returns the frame that the layout has for a row, also before its cell is loaded.
    func frame(ofRow row: Int) -> CGRect? {
        collectionView.layoutAttributesForItem(at: IndexPath(item: row, section: 0))?.frame
    }

    /// Returns the top of a row's Markdown view in the content of the collection view.
    func top(of row: Int) -> CGFloat? {
        surface(of: row).map { $0.convert(CGPoint.zero, to: collectionView).y }
    }

    /// Returns how far below the top of the visible area a row's first line of text with a
    /// prefix starts.
    func top(ofTextWithPrefix prefix: String, in row: Int) throws -> CGFloat {
        let unit = try #require(replies[row].allUnits().first { $0.layout.text.hasPrefix(prefix) })
        return try #require(top(of: row)) + unit.top - collectionView.contentOffset.y
    }
}

/// A layout of rows that keeps part of the content in place on screen when a row changes height,
/// through the context that invalidates the row's size.
private final class RowKeepingLayout: UICollectionViewLayout {
    /// What stays in place when a row changes height.
    enum KeptContent {
        /// The rows on screen, if the row starts above the visible area.
        case rows

        /// The end of the content.
        case end

        /// Nothing, so the content offset stays the same.
        case offset
    }

    private let estimatedHeight: CGFloat
    private let spaceBetween: CGFloat
    private let keeps: KeptContent
    private var heights: [CGFloat] = []
    private var frames: [CGRect] = []

    init(estimatedHeight: CGFloat, spaceBetween: CGFloat = 0, keeps: KeptContent = .rows) {
        self.estimatedHeight = estimatedHeight
        self.spaceBetween = spaceBetween
        self.keeps = keeps
        super.init()
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func prepare() {
        guard let collectionView else {
            return
        }
        let count = collectionView.numberOfItems(inSection: 0)
        heights += Array(repeating: estimatedHeight, count: max(0, count - heights.count))
        var top: CGFloat = 0
        frames = (0..<count).map { index in
            defer { top += heights[index] + spaceBetween }
            return CGRect(x: 0, y: top, width: collectionView.bounds.width, height: heights[index])
        }
    }

    override var collectionViewContentSize: CGSize {
        CGSize(width: collectionView?.bounds.width ?? 0, height: frames.last?.maxY ?? 0)
    }

    override func layoutAttributesForElements(in rect: CGRect)
        -> [UICollectionViewLayoutAttributes]?
    {
        frames.indices.filter { frames[$0].intersects(rect) }.map(attributes(at:))
    }

    override func layoutAttributesForItem(at indexPath: IndexPath)
        -> UICollectionViewLayoutAttributes?
    {
        frames.indices.contains(indexPath.item) ? attributes(at: indexPath.item) : nil
    }

    override func shouldInvalidateLayout(
        forPreferredLayoutAttributes preferredAttributes: UICollectionViewLayoutAttributes,
        withOriginalAttributes originalAttributes: UICollectionViewLayoutAttributes
    ) -> Bool {
        preferredAttributes.frame.height != heights[originalAttributes.indexPath.item]
    }

    override func invalidationContext(
        forPreferredLayoutAttributes preferredAttributes: UICollectionViewLayoutAttributes,
        withOriginalAttributes originalAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutInvalidationContext {
        let context = super.invalidationContext(
            forPreferredLayoutAttributes: preferredAttributes,
            withOriginalAttributes: originalAttributes
        )
        let index = originalAttributes.indexPath.item
        let growth = preferredAttributes.frame.height - heights[index]
        heights[index] = preferredAttributes.frame.height
        let startsAbove = frames[index].minY < collectionView?.contentOffset.y ?? 0
        if keeps == .end || keeps == .rows && startsAbove {
            context.contentOffsetAdjustment = CGPoint(x: 0, y: growth)
        }
        return context
    }

    private func attributes(at index: Int) -> UICollectionViewLayoutAttributes {
        let attributes = UICollectionViewLayoutAttributes(
            forCellWith: IndexPath(item: index, section: 0)
        )
        attributes.frame = frames[index]
        return attributes
    }
}

/// A cell that pins a Markdown view to its edges, with space around it, so that Auto Layout sizes
/// the cell to the reply.
private final class MarkdownCell: UICollectionViewCell {
    let surface = MarkdownSurfaceView()

    /// The space below the Markdown view.
    var spaceBelow: CGFloat = 0 {
        didSet { bottom.constant = -spaceBelow }
    }

    /// The space above the Markdown view.
    var spaceAbove: CGFloat = 0 {
        didSet { top.constant = spaceAbove }
    }

    private lazy var top = surface.topAnchor.constraint(equalTo: contentView.topAnchor)
    private lazy var bottom = surface.bottomAnchor.constraint(equalTo: contentView.bottomAnchor)

    override init(frame: CGRect) {
        super.init(frame: frame)
        surface.keepsVisibleContentInPlace = true
        surface.drawsTextWithMetal = false
        surface.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(surface)
        bottom.priority = .required - 1
        NSLayoutConstraint.activate([
            top,
            bottom,
            surface.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            surface.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func preferredLayoutAttributesFitting(
        _ layoutAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutAttributes {
        let attributes = super.preferredLayoutAttributesFitting(layoutAttributes)
        attributes.frame.size.height =
            spaceAbove + surface.intrinsicContentSize.height + spaceBelow
        return attributes
    }
}

/// A Markdown view that keeps the reader's place in a scroll view whose host gives the view the
/// reply's height in its next layout pass.
@MainActor
private final class ScrolledReply {
    let reply: ReplyLayout
    let window: UIWindow
    let scrollView: UIScrollView
    let surface: MarkdownSurfaceView

    /// A second Markdown view right below the first one, which counts in the content even
    /// before it joins the scroll view.
    var viewBelow: MarkdownSurfaceView?

    /// The height of the content below the Markdown views.
    var footer: CGFloat = 0

    init(_ reply: ReplyLayout, in scrollView: UIScrollView = UIScrollView()) throws {
        self.reply = reply
        self.scrollView = scrollView
        window = try makeWindow()
        scrollView.frame = window.bounds
        scrollView.contentInsetAdjustmentBehavior = .never
        window.addSubview(scrollView)
        window.isHidden = false
        surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: reply.width, height: 1))
        surface.keepsVisibleContentInPlace = true
        surface.drawsTextWithMetal = false
        surface.reply = reply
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
    /// If `laysOut` is `false`, the views keep their layout until the next layout pass.
    func resize(laysOut: Bool = true) {
        surface.frame.size.height = surface.intrinsicContentSize.height
        var bottom = surface.frame.maxY
        if let viewBelow {
            let height = viewBelow.intrinsicContentSize.height
            viewBelow.frame = CGRect(x: 0, y: bottom, width: reply.width, height: height)
            bottom = viewBelow.frame.maxY
        }
        scrollView.contentSize = CGSize(width: reply.width, height: bottom + footer)
        guard laysOut else {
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

    /// Returns the first unit that starts below the top of the visible area.
    func firstVisibleUnit() throws -> PlacedUnit {
        let top = scrollView.contentOffset.y
        return try #require(reply.allUnits().first { $0.top > top })
    }

    /// Returns the distance from the top of the visible area to a unit, in its latest layout.
    func distance(to unit: PlacedUnit) throws -> CGFloat {
        let latest = try #require(reply.allUnits().first { $0.id == unit.id })
        return latest.top - scrollView.contentOffset.y
    }
}

/// Returns a laid-out reply of rows and a code block in a style that pads the bottom of code
/// blocks by `padding` more points, and the standard style with code lines 64 points tall.
///
/// The reply lays out the code lines of the second style in a job of `jobs`. If `codeAbove` is
/// `true`, a second code block comes before the rows.
@MainActor
private func rowsAndCode(
    rows: Int = 60,
    codeAbove: Bool = false,
    padding: CGFloat = 100,
    jobs: HeldJobs
) -> (reply: ReplyLayout, style: LayoutStyle) {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.bottom += padding
    var tall = TextSize.standard.style
    tall.code.lineHeight = .exact(points: 64)
    let lines = (0..<12).map { String(repeating: "a", count: 200) + "\($0)" }
    let code = TestBlock.code(info: "swift", lines: lines)
    let list = TestList(items: (0..<rows).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let blocks: [TestBlock] = codeAbove ? [code, .list(list), code] : [.list(list), code]
    let reply = unlaidOut(TestDocument(blocks), style: padded, jobs: jobs)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<4_000)
    return (reply, tall)
}

@MainActor
@Test("A view that a reset moves to the end of shorter content follows the next reply")
func viewMovedToTheEndByAResetFollowsTheNextReply() throws {
    let rows = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let document = TestDocument([.list(rows)])
    let reply = unlaidOut(document, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    let window = try makeWindow()
    let scrollView = UIScrollView(frame: window.bounds)
    scrollView.contentInsetAdjustmentBehavior = .never
    window.addSubview(scrollView)
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: reply.width, height: 1))
    surface.keepsVisibleContentInPlace = true
    surface.drawsTextWithMetal = false
    surface.reply = reply
    scrollView.addSubview(surface)
    func resize() {
        surface.frame.size.height = surface.intrinsicContentSize.height
        scrollView.contentSize = surface.frame.size
        surface.layoutIfNeeded()
    }
    resize()
    scrollView.contentOffset.y = 300
    surface.layoutIfNeeded()
    var reset = PatchChanges()
    reset.isFullReplacement = true
    reset.startsNewGeneration = true
    reply.apply(reset, blocks: [], source: [], plainTextFrom: nil)
    resize()
    try #require(scrollView.contentOffset.y == 0)
    var replacement = PatchChanges()
    replacement.isFullReplacement = true
    reply.apply(replacement, blocks: document.blocks, source: document.source, plainTextFrom: nil)
    resize()

    #expect(scrollView.contentSize.height > window.bounds.height + 300)
    #expect(
        abs(scrollView.contentOffset.y + window.bounds.height - scrollView.contentSize.height) < 1
    )
}

@MainActor
@Test("A reset of a reply in two scroll views starts over only where the reader reads the reply")
func resetStartsOverOnlyInTheScrollViewThatReadsTheReply() throws {
    let rows = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let reply = unlaidOut(TestDocument([.list(rows)]), jobs: HeldJobs())
    reply.ensureLayout(in: 0..<4_000)
    let following = try ScrolledReply(reply)
    following.footer = 2_000
    following.attach()
    following.resize()
    following.scroll(to: following.end)
    let reading = try ScrolledReply(reply)
    reading.attach()
    reading.resize()
    reading.scroll(to: 300)
    let more = TestList(items: (0..<90).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let document = TestDocument([.list(more)])
    var reset = PatchChanges()
    reset.isFullReplacement = true
    reset.startsNewGeneration = true
    reply.apply(reset, blocks: document.blocks, source: document.source, plainTextFrom: nil)
    following.resize()
    reading.resize()

    #expect(following.scrollView.contentOffset.y == following.end)
}

@MainActor
@Test("A reader of the first line of a reply that a reset clears follows the next reply")
func readerOfTheFirstLineOfAClearedReplyFollowsTheNextReply() throws {
    let rows = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let document = TestDocument([.list(rows)])
    let reply = unlaidOut(document, jobs: HeldJobs())
    reply.ensureLayout(in: 0..<4_000)
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    var reset = PatchChanges()
    reset.isFullReplacement = true
    reset.startsNewGeneration = true
    reply.apply(reset, blocks: [], source: [], plainTextFrom: nil)
    host.resize()
    var replacement = PatchChanges()
    replacement.isFullReplacement = true
    reply.apply(replacement, blocks: document.blocks, source: document.source, plainTextFrom: nil)
    host.resize()

    #expect(host.end > 300)
    #expect(host.scrollView.contentOffset.y == host.end)
}

@MainActor
@Test(
    "A reader at the end of an empty reply follows the text that a parse off the main actor brings"
)
func readerAtTheEndOfAnEmptyReplyFollowsTheTextOfAParse() throws {
    let reply = unlaidOut(TestDocument([]), jobs: HeldJobs())
    let host = try ScrolledReply(reply)
    host.attach()
    host.resize()
    let rows = TestList(items: (0..<60).map { (nil, [.paragraph([.text("Row \($0)")])]) })
    let document = TestDocument([.list(rows)])
    reply.waitForBlocks(of: String(repeating: "Row\n\n", count: 60))
    var parsed = PatchChanges()
    parsed.isFullReplacement = true
    parsed.startsNewGeneration = true
    reply.apply(parsed, blocks: document.blocks, source: document.source, plainTextFrom: nil)
    host.resize()

    #expect(host.end > 0)
    #expect(host.scrollView.contentOffset.y == host.end)
}

/// Lays out a reply as a view does when it scrolls up from a laid-out unit, and returns the
/// distance from the anchor to that unit afterward.
@MainActor
private func distanceAfterScrollingUp(
    _ reply: ReplyLayout,
    to text: String,
    by distance: CGFloat
) throws -> CGFloat {
    let unit = try #require(reply.allUnits().first { $0.layout.text.hasSuffix(text) })
    ensureLayoutAsAView(reply, in: (unit.top - distance)..<(unit.top + 600 - distance))
    let shown = try #require(reply.allUnits().first { $0.id == unit.id })
    return shown.top - reply.anchor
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

/// Lays out a reply for a visible area as a view does, which sets the anchor to the top of the
/// area and the visible height, and owns the anchor during the call.
@MainActor
private func ensureLayoutAsAView(_ reply: ReplyLayout, in visible: Range<CGFloat>) {
    let view = UIView()
    reply.anchor = visible.lowerBound
    reply.anchorOwner = view
    reply.visibleHeight = visible.upperBound - visible.lowerBound
    withExtendedLifetime(view) {
        reply.ensureLayout(in: visible, followsAnchor: true)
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
    "A view that lays out the reply while a new style reports its heights lays out no block in two styles"
)
func layoutWhileANewStyleReportsHeightsKeepsOneStylePerBlock() async throws {
    let document = TestDocument([
        .code(info: "plot", lines: ["1 2 3"]),
        .code(info: "swift", lines: (0..<200).map { "let value\($0) = \($0)" }),
    ])
    let whole = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 20_000)
    let reply = unlaidOut(document, jobs: HeldJobs())
    reply.codeBlockRenderers = [CodeBlockRenderer(PlotRenderer())]
    let plot = try #require(reply.customBlocks(in: whole).first?.id)
    reply.setHeight(50, ofCustomBlock: plot)
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<300)
    try #require(reply.allUnits().count == 1)
    var style = TextSize.standard.style
    style.code.font = style.code.font.withSize(style.code.font.pointSize * 2)
    reply.onChange = { [weak reply] _ in reply?.ensureLayout(in: 0..<3_000) }
    reply.setStyle(style)
    let units = reply.allUnits()
    try #require(units.count > 2)

    #expect(Set(units.dropLast().map(\.layout.height)).count == 1)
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
    let reply = unlaidOut(document, jobs: HeldJobs())
    reply.ensureLayout(in: 0..<2_000)
    try #require(reply.allUnits().count == 2)
    var style = TextSize.standard.style
    style.codeBlockPadding.top += 70
    reply.setStyle(style)
    reply.ensureLayout(in: 0..<2_000)
    let card = try #require(reply.cards(in: whole).first)
    let closing = try #require(reply.allUnits().last)

    #expect(card.frame.maxY <= closing.top)
}

@MainActor
@Test("A heading too long to lay out within a frame stays where the reply reported it")
func headingTooLongToLayOutStaysWhereTheReplyReportedIt() throws {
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
    let reply = unlaidOut(paragraph, style: style, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<2_000)
    try #require(reply.allUnits().count == 1)
    var changes = PatchChanges()
    changes.changedBlocks[2] = 0
    reply.apply(changes, blocks: heading.blocks, source: heading.source, plainTextFrom: nil)
    reply.ensureLayout(in: 0..<2_000)
    let background = try #require(reply.backgrounds(in: whole).first)

    #expect(background.frame.maxY <= reply.height + 0.5)
}

@MainActor
@Test("A code card that a new style moves up keeps the laid-out text that the visible area shows")
func codeCardThatANewStyleMovesUpKeepsTheTextInView() throws {
    var padded = TextSize.standard.style
    padded.codeBlockPadding.top += 100
    let document = TestDocument([
        .code(info: "swift", lines: (0..<96).map { "let value\($0) = \($0)" })
    ])
    let reply = unlaidOut(document, style: padded, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.ensureLayout(in: 0..<200)
    let first = try #require(reply.allUnits().first)
    try #require(reply.allUnits().count == 1)
    let end = first.top + first.layout.height
    reply.setStyle(TextSize.standard.style)
    reply.ensureLayout(in: (end - 20)..<(end + 300))

    #expect(reply.allUnits().first?.layout.text == first.layout.text)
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
    let reference = unlaidOut(document, style: style)
    await reference.laidOut()
    let referenceUnits = reference.allUnits()
    try #require(referenceUnits.count == 3)
    let reply = unlaidOut(document, style: earlier, jobs: HeldJobs())
    reply.synchronousBudget = .zero
    reply.setStyle(style)
    reply.ensureLayout(in: (referenceUnits[1].top + 1)..<(referenceUnits[2].top + 1))

    #expect(reply.allUnits().count { $0.card == nil } == 2)
}

@MainActor
@Test("A view that stops showing a reply leaves the view that shows it now subscribed")
func reusedViewKeepsTheCurrentViewSubscribed() async throws {
    let short = TestDocument([
        .paragraph([.text("Short opening.")]),
        .list(TestList(items: (1...30).map { (nil, [.paragraph([.text("Item number \($0)")])]) })),
    ])
    let long = TestDocument([
        .paragraph([.text(String(repeating: "A much longer opening that wraps. ", count: 8))]),
        .list(TestList(items: (1...30).map { (nil, [.paragraph([.text("Item number \($0)")])]) })),
    ])
    let reply = await laidOutAtOnce(short)
    let anchored = try #require(
        reply.allUnits().first { $0.layout.text.hasSuffix("Item number 20") }
    )
    reply.anchor = anchored.top
    let reused = MarkdownSurfaceView(frame: .zero)
    let current = MarkdownSurfaceView(frame: .zero)
    reused.reply = reply
    current.reply = reply
    reused.reply = nil
    reply.anchorOwner = current
    var shifts: [CGFloat] = []
    current.onAnchorShift = { shifts.append($0) }
    var changes = PatchChanges()
    changes.changedBlocks[1] = 1
    reply.apply(changes, blocks: long.blocks, source: long.source, plainTextFrom: nil)
    await reply.laidOut()
    #expect(shifts.reduce(0, +) > 0)
}

@MainActor
@Test("A full replacement drops the layouts that a running job makes of the replaced blocks")
func fullReplacementDropsRunningLayouts() async {
    let first = TestDocument([.paragraph([.text("First version")])])
    let second = TestDocument([.paragraph([.text("Second version")])])
    let jobs = HeldJobs()
    let reply = unlaidOut(first, jobs: jobs)
    jobs.startNext()
    var replacement = PatchChanges()
    replacement.isFullReplacement = true
    reply.apply(replacement, blocks: second.blocks, source: second.source, plainTextFrom: nil)
    await jobs.held()
    #expect(reply.allUnits().isEmpty)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    #expect(reply.allUnits().map(\.layout.text) == ["Second version"])
}
