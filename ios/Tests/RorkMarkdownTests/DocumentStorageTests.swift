import Foundation
import RorkMarkdown
import Testing
import UIKit

@MainActor
private func shownText(of document: DocumentStorage) async -> [String] {
    await document.layout.waitForLayout()
    return document.layout.allFragments().map {
        $0.layout.text.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

@MainActor
@Test("A document shows its latest text after it grows, changes, or grows again once complete")
func documentShowsLatestText() async {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "# Plan\n\nFirst st", isComplete: false)
    document.update(text: "# Plan\n\nFirst step\n\n- One", isComplete: false)
    let streamed = await shownText(of: document)
    #expect(streamed == ["Plan", "First step", "•\tOne"])

    document.update(text: "Another document", isComplete: false)
    let replaced = await shownText(of: document)
    #expect(replaced == ["Another document"])

    document.update(text: "Another document", isComplete: true)
    document.update(text: "Another document\n\nWith more", isComplete: true)
    let extended = await shownText(of: document)
    #expect(extended == ["Another document", "With more"])
}

@MainActor
@Test("The text of a numbered list stays in place when its tenth item streams in")
func textStaysInPlaceWhenTheTenthItemStreamsIn() async throws {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    let items = (1...10).map { "\($0). An item whose text is long enough to wrap onto two lines." }
    func places() async -> [CGRect] {
        await document.layout.waitForLayout()
        return document.layout.allFragments().flatMap { fragment in
            let text = document.layout.text(of: fragment)
            return (0..<fragment.layout.textLength).map {
                text.caretRect(at: $0).offsetBy(dx: 0, dy: fragment.top)
            }
        }
    }
    document.update(text: items.prefix(9).joined(separator: "\n"), isComplete: false)
    let before = await places()
    document.update(text: items.joined(separator: "\n"), isComplete: false)
    let after = await places()

    try #require(after.count > before.count)
    #expect(Array(after.prefix(before.count)) == before)
}

@MainActor
@Test(
    "A word stays on its line while the words after it stream in",
    arguments: [
        "A long pendulum takes its time, and the period of one swing follows from the length of the string.",
        "긴 진자는 천천히 움직이고 한 번 흔들리는 시간은 줄의 길이에 따라 정해집니다.",
        "למטוטלת ארוכה לוקח זמן, ומשך התנודה נקבע לפי אורך החוט בלבד.",
    ]
)
func streamedWordsStayOnTheirLines(text: String) async throws {
    let words = text.split(separator: " ")
    var style = TextSize.standard.style
    style.body.font = .systemFont(ofSize: 17)
    for width in stride(from: CGFloat(120), through: 360, by: 12) {
        let document = DocumentStorage(
            width: width,
            style: style
        )
        var tops: [[CGFloat]] = []
        for count in 1...words.count {
            let shown = words[..<count].joined(separator: " ")
            document.update(text: shown, isComplete: false)
            await document.layout.waitForLayout()
            let layout = try #require(document.layout.allFragments().first).layout
            try #require(layout.text == shown)
            var end = -1
            let ranges = words[..<count].map { word in
                let start = end + 1
                end = start + word.utf16.count
                return start..<end
            }
            let newTops = layout.frames(of: ranges).map { $0.map(\.minY) }
            #expect(newTops.starts(with: tops), "A word of \"\(shown)\" moved at \(width) points.")
            tops = newTops
        }
    }
}

/// Text with every kind of block that keeps records of its own.
private let finishedText = """
    # Plan with $x^2$

    First step, with **bold** text and $\\frac{a}{b}$.

    - One
    - [ ] Two

    > A quote

    | Step | Time |
    | :--- | ---: |
    | One | 2 h |

    ![Map](map.png)

    ```swift
    let a = 1
    ```
    """

/// What a host changes in a document that has ended.
enum ChangeAfterEnd: CaseIterable {
    case append, longerText, otherText, checkedTask, width, textSize, theme, highlighter
    case imageRenderer

    /// The text of the document after the change.
    var text: String {
        switch self {
        case .append, .longerText:
            finishedText + "\n\nOne more $y$"
        case .otherText:
            "Another document with $z$\n\n- One"
        case .checkedTask:
            finishedText.replacing("[ ]", with: "[x]")
        case .width, .textSize, .theme, .highlighter, .imageRenderer:
            finishedText
        }
    }

    @MainActor
    func applySetting(to layout: DocumentLayout) {
        switch self {
        case .append, .longerText, .otherText, .checkedTask:
            break
        case .width:
            layout.setWidth(LayoutSample.width / 2)
        case .textSize:
            layout.setStyle(TextSize.largest.style)
        case .theme:
            var style = TextSize.standard.style
            style.body = style.code
            layout.setStyle(style)
        case .highlighter:
            layout.codeHighlighter = CodeHighlighter(PrefixHighlighter())
        case .imageRenderer:
            layout.setImageRenderer(ImageRenderer(BoxRenderer()))
        }
    }
}

@MainActor
@Test(
    "A document that changes after its end shows what a new document with the change does",
    arguments: ChangeAfterEnd.allCases,
    [1, 40_960]
)
func finishedDocumentTakesChanges(change: ChangeAfterEnd, largeTextLength: Int) async {
    func makeDocument() -> DocumentStorage {
        DocumentStorage(
            width: LayoutSample.width,
            style: TextSize.standard.style,
            largeTextLength: largeTextLength
        )
    }
    func drawings(of storage: DocumentStorage) async -> [InkCanvas] {
        await storage.layout.waitForLayout()
        return storage.layout.allFragments().map(\.layout).map { layout in
            InkCanvas(width: layout.contentWidth, height: layout.height) { context in
                layout.draw(lines: layout.lines.indices, in: context, for: .standard)
            }
        }
    }
    let finished = makeDocument()
    finished.update(text: finishedText, isComplete: true)
    let before = await drawings(of: finished)
    change.applySetting(to: finished.layout)
    if change == .append {
        finished.append("\n\nOne more $y$")
    } else {
        finished.update(text: change.text, isComplete: true)
    }

    let new = makeDocument()
    change.applySetting(to: new.layout)
    new.update(text: change.text, isComplete: change != .append)

    let shown = await shownText(of: finished)
    let expected = await shownText(of: new)
    #expect(shown == expected)
    let drawn = await drawings(of: finished)
    #expect(drawn == (await drawings(of: new)))
    #expect(drawn != before)
}

@MainActor
@Test(
    "A checked task changes only its own layout, and the old one shows until then",
    arguments: [1, 40_960]
)
func checkedTaskKeepsOtherLayouts(largeTextLength: Int) async {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        largeTextLength: largeTextLength
    )
    let text = "# Shopping\n\n- [x] Milk\n- [ ] Bread\n- [ ] Tea\n\nThen pay $5 and"
    document.update(text: text, isComplete: true)
    await document.layout.waitForLayout()
    let before = document.layout.allFragments().map(\.serial)
    let updateCount = document.layout.updateCount

    let checked = text.replacing("[ ] Bread", with: "[x] Bread")
    document.update(text: checked, isComplete: false)
    #expect(document.layout.allFragments().map(\.serial) == before)
    await document.layout.waitForLayout()
    let after = document.layout.allFragments().map(\.serial)
    #expect(zip(before, after).map(==) == [true, true, false, true, true])
    #expect(document.layout.updateCount == updateCount)

    document.update(text: checked + " leave", isComplete: false)
    await document.layout.waitForLayout()
    #expect(document.layout.allFragments().last?.layout.text.hasPrefix("Then pay") == true)
    #expect(!document.layout.isComplete)
}

@MainActor
@Test(
    "Text after the end of a complete document keeps the layouts above its last block",
    arguments: [1, 40_960]
)
func textAfterTheEndKeepsOtherLayouts(largeTextLength: Int) async {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        largeTextLength: largeTextLength
    )
    document.update(text: "# Plan\n\nFirst step\n\nThen pay", isComplete: true)
    _ = await shownText(of: document)
    let earlier = document.layout.allFragments().map(\.layout)

    document.update(text: "# Plan\n\nFirst step\n\nThen pay\n\nDone", isComplete: false)
    #expect(document.layout.allFragments().first?.layout === earlier.first)
    document.append(" at last")
    let shown = await shownText(of: document)
    #expect(shown == ["Plan", "First step", "Then pay", "Done at last"])
    #expect(!document.isComplete)
    let layouts = document.layout.allFragments().map(\.layout)
    #expect(zip(layouts, earlier).prefix(2).allSatisfy { $0 === $1 })
}

@MainActor
@Test("Other text that arrives while a checked task is parsed shows no old text")
func textAfterACheckedTaskShowsNoOldText() async {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        largeTextLength: 1
    )
    document.update(text: "- [ ] Pay\n\nOrder 1042", isComplete: true)
    let old = await shownText(of: document)
    document.update(text: "- [x] Pay\n\nOrder 1042", isComplete: true)
    #expect(document.layout.allFragments().count == old.count)
    document.update(text: "- [x] Pay\n\nOrder 1043", isComplete: true)
    #expect(document.layout.allFragments().isEmpty)
    #expect(await shownText(of: document).last == "Order 1043")
}

@MainActor
@Test("A list that a changed box turns into a paragraph takes no late layout of its first items")
func lateLayoutOfAnEditedListIsDropped() async {
    let frames = Frames()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) },
        largeTextLength: 1
    )
    document.layout.visibleHeight = 100
    let text = "[x]: /url\n" + String(repeating: "1. Item\n", count: 100)
    document.update(text: text, isComplete: true)
    await frames.held()
    let edited = text.replacing("[x]", with: "[ ]")
    document.update(text: edited, isComplete: true)
    await document.layout.nextChange()
    #expect(document.text == edited)
    frames.run()
    let shown = await shownText(of: document)
    #expect(shown.first == "[ ]: /url")
    #expect(shown.count == 101)
}

/// Checks both orders in which the pause that hides the text and the parse of the checked task can
/// end.
///
/// A pause that has ended reaches the main actor by way of another thread, so a short parse that
/// starts after it can end first. To keep the parse behind the pause, the test checks the task in
/// the turn in which the pause returns.
@MainActor
@Test(
    "The pause that hides text after a dollar sign can end before or after a checked task is parsed",
    arguments: [true, false]
)
func waitingTextShowsAfterACheckedTask(pauseEndsFirst: Bool) async throws {
    let text = "- [ ] Pay\n\nIt costs $5 and"
    let checked = text.replacing("[ ]", with: "[x]")
    let (ends, end) = AsyncStream.makeStream(of: Void.self)
    var pauseCount = 0
    var atFirstEnd: (() -> Void)?
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        pause: { _ in
            pauseCount += 1
            for await _ in ends {
                break
            }
            atFirstEnd?()
            atFirstEnd = nil
        },
        largeTextLength: 1
    )
    document.update(text: text, isComplete: false)
    let start = await shownText(of: document)
    #expect(start.last == "It costs")
    try #require(pauseCount == 1)

    if pauseEndsFirst {
        atFirstEnd = { document.update(text: checked, isComplete: false) }
        end.yield()
    } else {
        document.update(text: checked, isComplete: false)
    }
    await document.layout.nextChange()
    #expect(document.text == checked)
    #expect(await shownText(of: document) == start)
    try #require(pauseCount == (pauseEndsFirst ? 2 : 1))

    end.yield()
    await document.layout.nextChange()
    #expect(await shownText(of: document).last == "It costs $5 and")
}

@MainActor
@Test(
    "A document replaced by other text shows none of the old text before its first screen",
    arguments: [
        ("# Plan\n\nFirst step", "Another document\n\nWith a second paragraph"),
        ("Your order 1042 has shipped.", "Your order 1043 has shipped."),
        ("- [ ] Buy milk", "- [x] Buy eggs"),
    ]
)
func replacedDocumentShowsNoOldText(old: String, new: String) async {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    document.update(text: old, isComplete: true)
    await document.layout.waitForLayout()
    document.layout.didDraw()
    jobs.isHolding = true
    document.update(text: new, isComplete: true)
    #expect(document.layout.allFragments().isEmpty)
    document.layout.ensureLayout(in: 0..<800)
    let newDocument = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    newDocument.update(text: new, isComplete: true)
    await newDocument.layout.waitForLayout()
    #expect(
        document.layout.allFragments().map(\.layout.text)
            == newDocument.layout.allFragments().map(\.layout.text)
    )
}

@MainActor
@Test("A complete document given the same text again keeps its layouts")
func sameCompleteTextKeepsLayouts() async {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "# Plan\n\nFirst step", isComplete: true)
    await document.layout.waitForLayout()
    let serials = document.layout.allFragments().map(\.serial)
    document.update(text: "# Plan\n\nFirst step", isComplete: true)
    await document.layout.waitForLayout()
    #expect(document.layout.allFragments().map(\.serial) == serials)
}

@MainActor
@Test(
    "An inline construct that spans lines shows none of the markers and indentation between them",
    arguments: [
        ("> a <span\n> title=\"x\">b", "a <span\u{2028}title=\"x\">b"),
        ("- a <span\n  title=\"x\">b", "•\ta <span\u{2028}title=\"x\">b"),
        ("> a `b\n> c` d", "a b c d"),
        ("> a\\\n> b", "a\u{2028}b"),
    ]
)
func inlinesAcrossLinesShowOnlyTheirText(source: String, shown: String) async {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: source, isComplete: true)
    #expect(await shownText(of: document) == [shown])
}

@MainActor
private func paragraphs(_ count: Int) -> String {
    (0..<count).map { "Paragraph \($0) holds a sentence long enough to wrap once." }
        .joined(separator: "\n\n")
}

@MainActor
@Test("A long text parses off the main actor, and the document keeps its height when blocks arrive")
func longTextKeepsItsHeightWhenBlocksArrive() async {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        largeTextLength: 64
    )
    let text = paragraphs(20)
    document.update(text: text, isComplete: true)
    let waiting = document.layout.height
    #expect(document.text.isEmpty)
    #expect(document.layout.allFragments().isEmpty)
    #expect(waiting > 0)
    await jobs.held()
    #expect(document.text == text)
    document.layout.layoutFromTop()
    #expect(document.layout.allFragments().isEmpty)
    #expect(abs(document.layout.height - waiting) < 0.5)
    jobs.isHolding = false
    jobs.startNext()
    let shown = await shownText(of: document)
    #expect(shown == (0..<20).map { "Paragraph \($0) holds a sentence long enough to wrap once." })
}

@MainActor
@Test(
    "A long text keeps its height when its blocks arrive, whatever ends its lines",
    arguments: ["\n", "\r", "\r\n"]
)
func longTextKeepsItsHeightWithAnyLineEnding(lineEnding: String) async {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        largeTextLength: 64
    )
    document.update(text: String(repeating: "# Step\(lineEnding)", count: 400), isComplete: true)
    let waiting = document.layout.height
    await jobs.held()
    #expect(abs(document.layout.height - waiting) < 0.5)
}

/// The estimate of this code is too tall.
///
/// With 2,002 lines, the elements at its estimated end are 29 points shorter than the view.
@MainActor
@Test(
    "A long code block from a parse fills a view at its end when it is shorter than its estimate",
    arguments: [2_000, 2_002]
)
func longCodeBlockFillsAViewAtItsEnd(lineCount: Int) async throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        largeTextLength: 64
    )
    let code = (0..<lineCount).map { "let value\($0) = \($0)" }.joined(separator: "\n")
    document.update(text: "```\n\(code)\n```", isComplete: true)
    let estimate = document.layout.height
    document.layout.visibleHeight = 400
    document.layout.anchor = estimate - 400
    await jobs.held()
    document.layout.ensureLayout(in: (estimate - 400)..<estimate)
    let end = document.layout.height
    try #require(end < estimate)
    let first = try #require(document.layout.allFragments().first)
    #expect(first.top <= end - 400)
    #expect(first.top + first.layout.height > end - 400)
}

@MainActor
@Test("A long text lays out the end of its scroll view in the job for its first screen")
func longTextLaysOutScrollEndFirst() async {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        largeTextLength: 64
    )
    document.layout.visibleHeight = 100
    document.update(text: paragraphs(40), isComplete: true)
    let waiting = document.layout.height
    document.layout.scrollEndArea = (waiting - 100)..<waiting
    await jobs.held()
    await withCheckedContinuation { continuation in
        document.layout.onChange = { _ in
            document.layout.onChange = nil
            continuation.resume()
        }
        jobs.startNext()
    }
    let end = document.layout.height
    #expect(!document.layout.needsLayout(in: (end - 100)..<end))
    #expect(document.layout.allFragments().count < 40)
}

@MainActor
@Test("A scroll before the first frame of a long text lays out the new area in another job")
func scrollBeforeFirstFrameLaysOutInJob() async {
    let jobs = HeldJobs()
    let frames = Frames()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        nextFrame: { frames.schedule($0) },
        largeTextLength: 64
    )
    document.layout.visibleHeight = 100
    document.update(text: paragraphs(40), isComplete: true)
    await jobs.held()
    jobs.startNext()
    await frames.held()
    frames.run()
    let end = document.layout.height
    let scrolled = (end - 100)..<end
    #expect(document.layout.needsLayout(in: scrolled))
    document.layout.ensureLayout(in: scrolled)
    #expect(document.layout.waitsForFirstScreen)
    #expect(
        !document.layout.allFragments().contains { $0.top + $0.layout.height > scrolled.lowerBound }
    )
}

@MainActor
@Test("The first screen of a newer text stays ready when the job of an older one ends later")
func newerFirstScreenStaysReady() async {
    let jobs = HeldJobs()
    let frames = Frames()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        nextFrame: { frames.schedule($0) },
        largeTextLength: 64
    )
    document.layout.visibleHeight = 100
    document.update(text: paragraphs(40), isComplete: true)
    await jobs.held()
    document.update(text: "Another text\n\n" + paragraphs(40), isComplete: true)
    while !document.layout.waitsForFirstScreen {
        await Task.yield()
    }
    jobs.start(at: jobs.heldCount - 1)
    await frames.held()
    #expect(document.layout.firstScreenIsReady)
    jobs.start(at: 0)
    while frames.scheduled < 2 {
        await Task.yield()
    }
    #expect(document.layout.firstScreenIsReady)
}

@MainActor
@Test("A document is laid out only once the text that arrived during its parse is")
func waitForLayoutWaitsForTextAfterParse() async {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        largeTextLength: 64
    )
    let blank = String(repeating: " ", count: 64)
    document.update(text: blank, isComplete: false)
    document.update(text: blank + "\n\nMore", isComplete: true)
    #expect(await shownText(of: document) == ["More"])
}

@MainActor
@Test("Text that a change handler gives while a parse lands replaces the parsed text")
func textFromChangeHandlerWinsOverParse() async {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        largeTextLength: 64
    )
    document.update(text: paragraphs(4), isComplete: true)
    var replaced = false
    document.layout.onChange = { _ in
        guard !replaced else {
            return
        }
        replaced = true
        document.update(text: "Another document", isComplete: true)
    }
    #expect(await shownText(of: document) == ["Another document"])
}

@MainActor
@Test("Text that a change handler gives while a checked task lands replaces the text after it")
func textFromChangeHandlerWinsOverCheckedTask() async {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        largeTextLength: 1
    )
    document.update(text: "- [ ] Pay", isComplete: false)
    await document.layout.waitForLayout()
    document.update(text: "- [x] Pay", isComplete: false)
    document.update(text: "- [x] Pay old", isComplete: false)
    document.layout.onChange = { _ in
        document.layout.onChange = nil
        document.update(text: "- [x] Pay new", isComplete: false)
    }
    #expect(await shownText(of: document) == ["Pay new"])
}

@MainActor
@Test("Text that arrives while a long text parses shows once the parse ends")
func textDuringParseShowsAfterIt() async {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        largeTextLength: 64
    )
    let text = paragraphs(3)
    document.update(text: text, isComplete: false)
    document.update(text: text + "\n\nMore", isComplete: true)
    let shown = await shownText(of: document)
    #expect(shown.last == "More")
    #expect(shown.count == 4)

    document.update(text: paragraphs(4), isComplete: true)
    document.update(text: "Another document", isComplete: true)
    #expect(await shownText(of: document) == ["Another document"])
}

@MainActor
@Test(
    "A long text lays out its visible blocks in a job ahead of the rest, and draws nothing until then"
)
func longTextLaysOutVisibleBlocksFirst() async {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        largeTextLength: 64
    )
    document.layout.visibleHeight = 100
    document.update(text: paragraphs(40), isComplete: true)
    await jobs.held()
    #expect(document.layout.waitsForFirstScreen)
    #expect(!document.layout.needsLayout(in: 0..<100))
    #expect(document.layout.allFragments().isEmpty)
    await withCheckedContinuation { continuation in
        document.layout.onChange = { _ in
            document.layout.onChange = nil
            continuation.resume()
        }
        jobs.startNext()
    }
    let fragments = document.layout.allFragments()
    #expect(!document.layout.waitsForFirstScreen)
    #expect(fragments.first?.top == 0)
    #expect((fragments.last.map { $0.top + $0.layout.height } ?? 0) >= 100)
    #expect(fragments.count < 40)
    #expect(!document.layout.needsLayout(in: 0..<100))
    jobs.isHolding = false
    jobs.startNext()
    #expect(await shownText(of: document).count == 40)
}

@MainActor
private func japaneseParagraph() throws -> String {
    let japanese = try #require(LayoutSamples.corpus().first { $0.name == "japanese" }).text
    return Array(repeating: japanese, count: 6).joined(separator: " ")
}

@MainActor
@Test("Wide characters and hard line breaks are estimated within a tenth of their height")
func wideTextEstimatesMatchLayout() async throws {
    let lineBreaks = (1...8).map { "第\($0)行の短い詩です" }.joined(separator: "  \n")
    for text in [try japaneseParagraph(), lineBreaks] {
        let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
        document.layout.synchronousBudget = .zero
        document.update(text: text, isComplete: true)
        let estimate = document.layout.height
        await document.layout.waitForLayout()
        let height = document.layout.height
        #expect(
            abs(estimate - height) < height / 10,
            "\(estimate) for \(height) of \(text.prefix(9))"
        )
    }
}

@MainActor
@Test("Soft line breaks, which the renderer starts a line at, are estimated near their height")
func softLineBreakEstimatesMatchLayout() async throws {
    let lines = (1...8).map { "Line \($0) of a short poem" }
    let japanese = (1...8).map { "第\($0)行の短い詩です" }
    let texts = [
        lines.joined(separator: "\n"),
        lines.joined(separator: "\r\n"),
        japanese.joined(separator: "\n"),
    ]
    for text in texts {
        let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
        document.layout.synchronousBudget = .zero
        document.update(text: text, isComplete: true)
        let estimate = document.layout.height
        await document.layout.waitForLayout()
        let height = document.layout.height
        #expect(
            abs(estimate - height) < height / 10,
            "\(estimate) for \(height) of \(text.prefix(9).debugDescription)"
        )
    }
}

@MainActor
@Test("A long Japanese text waits for its parse at a height within a tenth of its layout")
func longWideTextWaitsNearItsHeight() async throws {
    let text = Array(repeating: try japaneseParagraph(), count: 60).joined(separator: "\n\n")
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    try #require(text.utf8.count >= document.largeTextLength)
    document.update(text: text, isComplete: true)
    let waiting = document.layout.height
    await document.layout.waitForLayout()
    let height = document.layout.height
    #expect(abs(waiting - height) < height / 10, "\(waiting) for \(height)")
}
