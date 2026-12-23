import CoreGraphics
import RorkMarkdown
import Testing
import UIKit

private let gauges = """
    | Gauge | What to know before you buy it | Price |
    | --- | --- | --: |
    | Tipping bucket | Counts each tip of a **small bucket**, so it needs a level base | 40 € |
    | Optical | Has no moving parts and hardly needs `care`.<br>It costs *twice* as much | 80 € |
    | Regenmengenmessgerät | Works on its own | 1,200 € |
    | Manual | | 5 € |

    Pick the one that suits your garden.
    """

/// A table whose first column grows twice for a formula after its cells wrapped, the second time
/// past the width of the reply.
private let bodies = #"""
    | What to look for in the notes | What to know before you work it out |
    | --- | --- |
    | Speed $v$ of the body from start to end | How far it gets in every single second |
    | $\sqrt{a^2 + b^2 + c^2 + d^2}$ | The length of $v$ from its four parts |
    | Work done | $W = Fs$ along the road |
    | $\frac{m_1 v_1 + m_2 v_2 + m_3 v_3 + m_4 v_4}{m_1 + m_2}$ | Four bodies |

    Write the units down first.
    """#

@MainActor
private func document(engine: TextEngine) -> ReplyDocument {
    ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: engine.laysOutTextWithCore,
        mathDelimiters: .all
    )
}

@MainActor
private func rows(of reply: ReplyLayout) -> [(row: TableRowLayout, top: CGFloat)] {
    reply.allUnits().compactMap { unit in
        (unit.layout as? TableRowLayout).map { ($0, unit.top) }
    }
}

@MainActor
private func laidOut(
    _ text: String,
    engine: TextEngine,
    isComplete: Bool = true
) async -> ReplyLayout {
    let document = document(engine: engine)
    document.update(text: text, isComplete: isComplete)
    await document.layout.laidOut()
    return document.layout
}

@MainActor
@Test(
    "A table that streams in gets shorter only where it starts to scroll and ends as a whole one",
    arguments: [(TextEngine.textKit, gauges), (.core, gauges), (.core, bodies)]
)
func streamingTableOnlyGrows(engine: TextEngine, source: String) async throws {
    let document = document(engine: engine)
    let reply = document.layout
    var heights: [CGFloat] = []
    var firstWidth = CGFloat.infinity
    var widensAfterWrapping = false
    var scrolls = false
    for length in stride(from: 1, to: source.count, by: 3) {
        let text = String(source.prefix(length))
        document.update(text: text, isComplete: false)
        await reply.laidOut()
        let table = rows(of: reply)
        #expect(table.allSatisfy { $0.row.columns == table[0].row.columns }, "\(length)")
        let shown = table.map(\.row.height)
        let startsToScroll = !scrolls && table.contains { $0.row.columns.scrolls }
        if startsToScroll {
            let whole = rows(of: await laidOut(text, engine: engine, isComplete: false))
            #expect(shown == whole.map(\.row.height), "at \(length)")
            #expect(try #require(heights.first) > shown[0])
            scrolls = true
        } else {
            let grows = zip(heights, shown).allSatisfy { $0 <= $1 }
            #expect(grows, "\(heights) to \(shown) at \(length)")
            if let header = table.first?.row, header.lines.count > header.cellCount {
                let width = header.columns.widths[0]
                widensAfterWrapping = widensAfterWrapping || (!scrolls && width > firstWidth)
                firstWidth = width
            }
        }
        #expect(shown.count >= heights.count)
        heights = shown
    }
    #expect(widensAfterWrapping)
    #expect(scrolls)
    document.update(text: source, isComplete: true)
    await reply.laidOut()
    let whole = await laidOut(source, engine: engine)
    let expected = rows(of: whole)
    let streamed = rows(of: reply)
    try #require(expected.count == 5)
    #expect(streamed.map(\.row.text) == expected.map(\.row.text))
    #expect(streamed.map(\.row.columns) == expected.map(\.row.columns))
}

@MainActor
@Test("Text that arrives while a job lays out its table still widens its column")
func tableMeasuresTextThatArrivesDuringAJob() async throws {
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let start = "| A | B |\n|---|---|\n| x | y"
    document.update(text: start, isComplete: false)
    await jobs.held()
    jobs.start(at: 0)
    document.update(text: start + "ellowstone valley |", isComplete: true)
    jobs.isHolding = false
    await document.layout.laidOut()
    let streamed = rows(of: document.layout)
    let whole = rows(of: await laidOut(start + "ellowstone valley |", engine: .core))
    try #require(streamed.count == 2)
    #expect(streamed.map(\.row.columns) == whole.map(\.row.columns))
}

@MainActor
@Test("A selection's start handle stays at the start when only the other cells show it")
func startHandleStaysInItsCell() async throws {
    let lines = (1...80).map { "Line \($0)" }.joined(separator: "<br>")
    let reply = await laidOut("| \(lines) | \(lines) |\n|---|---|", engine: .core)
    let unit = try #require(reply.allUnits().first)
    #expect(unit.lineRuns == [unit.layout.lines.indices])
    let start = ReplyTextPosition(unit: unit.id, offset: 0)
    let end = try #require(reply.textEnd)
    let bottom = CGRect(x: 0, y: reply.height - 100, width: reply.width, height: 100)
    let below = reply.selectionRects(from: start, to: end, in: bottom)
    let first = try #require(below.first?.rect)
    #expect(first.width == 0 && first.minY < 50)
    let last = try #require(reply.selectionRects(from: start, to: end).last?.rect)
    #expect(below.last?.rect == last)
    let late = ReplyTextPosition(unit: unit.id, offset: unit.layout.start(ofLine: 70))
    let top = CGRect(x: 0, y: 0, width: reply.width, height: 100)
    let above = reply.selectionRects(from: late, to: end, in: top)
    let handle = try #require(above.first?.rect)
    #expect(handle.width == 0)
    #expect(handle.midY == reply.caretRect(at: late)?.midY)
}

@MainActor
@Test("A selection that starts at the end of a cell has its start handle there")
func startHandleStaysAtTheEndOfItsCell() async throws {
    let reply = await laidOut("| a<br>b | c |\n|---|---|", engine: .core)
    let unit = try #require(reply.allUnits().first)
    let start = ReplyTextPosition(unit: unit.id, offset: 3)
    let end = try #require(reply.textEnd)
    let area = CGRect(x: 0, y: 0, width: reply.width, height: reply.height)
    let handle = try #require(reply.selectionRects(from: start, to: end, in: area).first?.rect)
    let caret = try #require(reply.caretRect(at: start))
    #expect(handle.width == 0)
    #expect(handle.minX == caret.minX && handle.midY == caret.midY)
}

@MainActor
@Test("A table takes a new width and a new text as if it were new", arguments: TextEngine.allCases)
func tableFollowsWidthAndText(engine: TextEngine) async throws {
    let document = document(engine: engine)
    let reply = document.layout
    document.update(text: gauges, isComplete: true)
    await reply.laidOut()
    reply.didDraw()
    let first = rows(of: reply).map(\.row.height)
    reply.setWidth(LayoutSample.width * 2)
    await reply.laidOut()
    #expect(rows(of: reply).map(\.row.height).reduce(0, +) < first.reduce(0, +))
    reply.setWidth(LayoutSample.width)
    await reply.laidOut()
    #expect(rows(of: reply).map(\.row.height) == first)
    let short = "| A | B |\n|---|---|\n| 1 | 2 |"
    document.update(text: short, isComplete: true)
    await reply.laidOut()
    let expected = rows(of: await laidOut(short, engine: engine))
    #expect(rows(of: reply).map(\.row.height) == expected.map(\.row.height))
    #expect(rows(of: reply).map(\.row.columns) == expected.map(\.row.columns))
}

@MainActor
@Test("A new width fits the columns to the text of a link whose definition arrived late")
func resizedTableForgetsWiderText() async throws {
    let start = """
        | A | B |
        |---|---|
        | [A][every-gauge-in-the-shop] | It counts each tip of a small bucket and needs a level base |


        """
    let text = start + "[every-gauge-in-the-shop]: https://example.com"
    let document = document(engine: .core)
    let reply = document.layout
    document.update(text: start, isComplete: false)
    await reply.laidOut()
    document.update(text: text, isComplete: true)
    await reply.laidOut()
    let whole = rows(of: await laidOut(text, engine: .core))
    #expect(rows(of: reply).map(\.row.columns) != whole.map(\.row.columns))
    reply.setWidth(LayoutSample.width + 50)
    await reply.laidOut()
    reply.setWidth(LayoutSample.width)
    await reply.laidOut()
    #expect(rows(of: reply).map(\.row.columns) == whole.map(\.row.columns))
}

@MainActor
@Test("The rows of a table meet, also where marks rise far above their letters")
func rowsMeetBelowTallMarks() async throws {
    let marks = "Z" + String(repeating: "\u{0301}", count: 40)
    let text = "| A | B |\n|---|---|\n| one | \(marks) |\n| two | \(marks) |"
    let shown = rows(of: await laidOut(text, engine: .core))
    try #require(shown.count == 3)
    #expect(shown[1].row.height > shown[0].row.height)
    for (upper, lower) in zip(shown, shown.dropFirst()) {
        #expect(lower.top == upper.top + upper.row.height)
    }
}

@MainActor
@Test(
    "A table wider than the reply keeps its selection inside its card",
    arguments: TextEngine.allCases,
    ["Prices", "מחירים"]
)
func scrolledTableKeepsSelectionInsideItsCard(engine: TextEngine, word: String) async throws {
    let row = "|" + String(repeating: " \(word) |", count: 8)
    let separator = "|" + String(repeating: " --- |", count: 8)
    let reply = await laidOut("\(row)\n\(separator)\n\(row)", engine: engine)
    let bounds = CGRect(x: 0, y: 0, width: reply.width, height: reply.height)
    let card = try #require(reply.cards(in: bounds).first)
    let isRightToLeft = card.content.lowerBound < 0
    #expect(isRightToLeft == (word != "Prices"))
    let hidden = card.content.upperBound - card.content.lowerBound - reply.width
    try #require(hidden > 100)
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    let border = TextSize.standard.style.table.card.borderWidth
    var columns: Set<Int> = []
    for distance in [0, hidden / 2, hidden] {
        let offsets = [card.id: isRightToLeft ? -distance : distance]
        let rects = reply.selectionRects(from: start, to: end, scrolledBy: offsets).map(\.rect)
        #expect(rects.contains { $0.width > 0 })
        for rect in rects {
            #expect(rect.minX >= border && rect.maxX <= reply.width - border)
        }
        let point = CGPoint(x: isRightToLeft ? reply.width - 20 : 20, y: 20)
        let position = try #require(reply.closestPosition(to: point, scrolledBy: offsets))
        columns.insert(reply.distance(from: start, to: position))
    }
    #expect(columns.count == 3)
}

@MainActor
@Test("The visible rows of a table that fits a synchronous layout show in the first frame")
func firstFrameShowsTable() throws {
    let document = document(engine: .textKit)
    document.update(text: gauges, isComplete: true)
    document.layout.ensureLayout(in: 0..<600)
    let shown = rows(of: document.layout)
    #expect(shown.count == 5)
    for (upper, lower) in zip(shown, shown.dropFirst()) {
        #expect(lower.top == upper.top + upper.row.height)
    }
}

@MainActor
@Test(
    "A table's card keeps its place and hides links until its rows get a new width",
    arguments: ["Prices", "מחירים"],
    [(1, -100), (8, 100)] as [(Int, CGFloat)]
)
func cardWaitsForItsRows(word: String, size: (columns: Int, change: CGFloat)) async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let cell = " [\(word)](https://example.com) |"
    let row = "|" + String(repeating: cell, count: size.columns)
    let separator = "|" + String(repeating: " --- |", count: size.columns)
    document.update(text: "\(row)\n\(separator)", isComplete: true)
    let reply = document.layout
    await reply.laidOut()
    reply.didDraw()
    func card() -> PlacedCard? {
        reply.cards(in: CGRect(x: 0, y: 0, width: 2_000, height: reply.height)).first
    }
    let first = try #require(card())
    jobs.isHolding = true
    reply.setWidth(LayoutSample.width + size.change)
    #expect(card()?.frame == first.frame)
    let tapped = stride(from: 0, to: 2 * LayoutSample.width, by: 2).filter {
        reply.link(at: CGPoint(x: $0, y: first.frame.midY)) != nil
    }
    #expect(!tapped.isEmpty)
    #expect(tapped.allSatisfy { first.frame.minX <= $0 && $0 <= first.frame.maxX })
    jobs.isHolding = false
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    await reply.laidOut()
    let isLeftToRight = word == "Prices"
    #expect((card()?.frame == first.frame) == (size.columns == 1 && isLeftToRight))
}

@MainActor
@Test("A reply without room has cards of no width")
func negativeWidthHasCards() async {
    let document = ReplyDocument(width: -20, style: TextSize.standard.style)
    document.update(text: gauges + "\n\n```\ncode\n```", isComplete: true)
    await document.layout.laidOut()
    let area = CGRect(x: 0, y: 0, width: 100, height: document.layout.height)
    #expect(document.layout.cards(in: area).map(\.frame.width) == [0, 0])
}

/// A table of four short columns and many rows, in which a cell deep inside is the widest one of
/// its column although cells with narrower letters are longer.
private let longTable: String = {
    let rows = (1...500).map { row in
        let name =
            switch row {
            case 300: "WWWWWWWWWW"
            case 201...205: "iiiiiiiiiiii"
            default: "Row \(row)"
            }
        return "| \(row) | \(name) | \(row * 7) mm | yes |"
    }
    return (["| No | Name | Rain | Dry |", "| --: | --- | --: | --- |"] + rows)
        .joined(separator: "\n")
}()

@MainActor
@Test(
    "The first frame of a long table shows rows before a job measures the others",
    arguments: [false, true]
)
func longTableShowsRowsAtOnce(startsAtTheEnd: Bool) async throws {
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        largeTextLength: .max
    )
    let reply = document.layout
    reply.synchronousBudget = .zero
    document.update(text: longTable, isComplete: true)
    reply.visibleHeight = 600
    let top = startsAtTheEnd ? reply.height - 600 : 0
    reply.ensureLayout(in: top..<top + 600)
    let first = rows(of: reply)
    #expect(first.count > 10 && first.count < 40)
    #expect((first.last?.row.text.hasPrefix("500") ?? false) == startsAtTheEnd)
    let estimate = try #require(first.first?.row.columns)
    #expect(first.allSatisfy { $0.row.columns == estimate })

    reply.ensureLayout(in: (top - 300)..<(top + 900))
    let more = rows(of: reply)
    #expect(more.count > first.count)
    #expect(more.allSatisfy { $0.row.columns == estimate })

    jobs.isHolding = false
    jobs.start(at: 0)
    await reply.laidOut()
    let final = rows(of: reply)
    let expected = rows(of: await laidOut(longTable, engine: .core))
    try #require(final.count == 501)
    #expect(final.map(\.row.columns) == expected.map(\.row.columns))
    #expect(final[0].row.columns != estimate)
    #expect(final.map(\.top) == expected.map(\.top))
}

@MainActor
@Test("Rows that a first frame laid out too tall get their final height from the job")
func estimatedRowsKeepNoHeight() async throws {
    let source = (1...300).map { row in
        let name =
            switch row {
            case 100: "Several short words that wrap"
            case 201...204: String(repeating: "Lilli", count: 9)
            default: "Row \(row)"
            }
        let note = String(repeating: "A note on several lines. ", count: 1 + row % 5)
        return "| \(name) | \(note) |"
    }
    let table = (["| Name | Notes |", "| --- | --- |"] + source).joined(separator: "\n")
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: 440,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        largeTextLength: .max
    )
    let whole = ReplyDocument(width: 440, style: TextSize.standard.style)
    whole.update(text: table, isComplete: true)
    await whole.layout.laidOut()
    let expected = rows(of: whole.layout)
    let reply = document.layout
    reply.synchronousBudget = .zero
    document.update(text: table, isComplete: true)
    reply.ensureLayout(in: 0..<600)
    #expect(zip(rows(of: reply), expected).contains { $0.row.height > $1.row.height })
    jobs.isHolding = false
    jobs.start(at: 0)
    await reply.laidOut()
    #expect(rows(of: reply).map(\.row.height) == expected.map(\.row.height))
}

@MainActor
@Test("Text does not run out of a column that an estimate made too narrow for it")
func narrowColumnsGetNoTextBeforeTheJob() async throws {
    let table =
        (["| Day | | Rain |", "| --- | --- | --- |"]
        + (1...300).map { "| \($0) | \($0 > 38 ? "🌻" : "iii") | Dry |" })
        .joined(separator: "\n")
    var style = TextSize.standard.style
    style.table.cellPadding = BlockPadding(top: 1, left: 12, bottom: 1, right: 12)
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: style,
        schedule: jobs.schedule,
        largeTextLength: .max
    )
    let reply = document.layout
    reply.synchronousBudget = .zero
    document.update(text: table, isComplete: true)
    reply.ensureLayout(in: 0..<300)
    reply.ensureLayout(in: 0..<1_500)
    let narrow = try #require(rows(of: reply).last?.row.columns.widths[1])
    #expect(reply.allUnits().last?.id.index == 38)
    jobs.isHolding = false
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    await reply.laidOut()
    #expect(rows(of: reply).count == 301)
    #expect((rows(of: reply).last?.row.columns.widths[1] ?? 0) > narrow)
}

@MainActor
@Test("A table that gets long before its first job keeps the rows that show")
func growingTableKeepsTheRowsThatShow() async throws {
    func table(rows: Int) -> String {
        (["| Day | Note |", "| --- | --- |"] + (1...rows).map { "| \($0) | Dry |" })
            .joined(separator: "\n")
    }
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        largeTextLength: .max
    )
    let reply = document.layout
    reply.synchronousBudget = .zero
    document.update(text: table(rows: 30), isComplete: false)
    reply.ensureLayout(in: 0..<300)
    let shown = rows(of: reply).map(\.row.text)
    #expect(shown.count < 31)
    jobs.start(at: 0)
    document.update(text: table(rows: 300), isComplete: false)
    reply.ensureLayout(in: 80..<680)
    #expect(rows(of: reply).map(\.row.text) == shown)
    await jobs.held()
    #expect(rows(of: reply).count == 31)
}

@MainActor
@Test("A frame lays out only a few rows of a table with many columns")
func frameLaysOutAFewWideRows() async throws {
    func line(_ cell: String) -> String {
        "|" + String(repeating: " \(cell) |", count: 100)
    }
    let table = ([line("a"), line("---")] + Array(repeating: line("b"), count: 30))
        .joined(separator: "\n")
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let reply = document.layout
    document.update(text: table, isComplete: true)
    await reply.laidOut()
    jobs.isHolding = true
    reply.setWidth(LayoutSample.width + 50)
    reply.ensureLayout(in: 0..<600)
    #expect(rows(of: reply).count == 2)
    reply.ensureLayout(in: 0..<600)
    #expect(rows(of: reply).count == 4)
    jobs.isHolding = false
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    await reply.laidOut()
    #expect(rows(of: reply).count == 31)
}

@MainActor
@Test("A scroll up in a long table lays out no more rows at once than any other frame")
func scrollUpLaysOutAFewWideRows() throws {
    func line(_ cell: String) -> String {
        "|" + String(repeating: " \(cell) |", count: 64)
    }
    let table = ([line("a"), line("---")] + Array(repeating: line("b"), count: 150))
        .joined(separator: "\n")
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let reply = document.layout
    document.update(text: table, isComplete: true)
    let top = reply.height / 2
    reply.anchor = top
    for _ in 0..<8 {
        reply.ensureLayout(in: top..<(top + 800), followsAnchor: true)
    }
    let shown = rows(of: reply).count
    let columnCount = try #require(rows(of: reply).first?.row.columns.widths.count)
    reply.anchor = top - 300
    reply.ensureLayout(in: (top - 300)..<(top + 500), followsAnchor: true)
    let added = rows(of: reply).count - shown
    #expect(added > 0)
    #expect(added * columnCount <= 256)
}

@MainActor
@Test(
    "Text that turns into a table leaves no gap while the table waits for its layout",
    arguments: [
        "Text\n\nDay | Rain\n--- | ---\nOne | 4.2",
        "Text\n\n- Day | Rain\n  --- | ---\n  One | 4.2",
        "Text\n\n- | Day | Rain |\n  | --- | --- |\n  | One | 4.2 |",
    ]
)
func tableKeepsThePlaceOfItsText(text: String) async {
    let document = document(engine: .core)
    document.update(text: "Text", isComplete: false)
    await document.layout.laidOut()
    var heights = [document.layout.height]
    document.layout.onChange = { [weak document] _ in
        heights.append(document?.layout.height ?? 0)
    }
    for end in text.indices.dropFirst(5) {
        document.update(text: String(text[..<end]), isComplete: false)
        await document.layout.laidOut()
    }
    #expect(rows(of: document.layout).count == 2)
    #expect(heights == heights.sorted())
}

@MainActor
@Test(
    "A copied table row stays on one line, and a copied cell keeps its lines",
    arguments: [
        ("care.\u{2028}It costs twice", "care.\nIt costs twice"),
        (
            "care.\u{2028}It costs twice as much\t80 €\nReg",
            "care. It costs twice as much\t80 €\nReg"
        ),
    ]
)
func copiedRowStaysOnOneLine(selection: String, copy: String) async throws {
    let reply = await laidOut(gauges, engine: .core)
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    let range = (reply.text(from: start, to: end) as NSString).range(of: selection)
    try #require(range.location != NSNotFound)
    let lower = try #require(reply.position(start, movedBy: range.location))
    let upper = try #require(reply.position(lower, movedBy: range.length))
    #expect(reply.copiedText(from: lower, to: upper) == copy)
}
