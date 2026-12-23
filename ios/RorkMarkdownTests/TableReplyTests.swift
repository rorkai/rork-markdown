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

@MainActor
private func document(engine: TextEngine) -> ReplyDocument {
    ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: engine.laysOutTextWithCore
    )
}

@MainActor
private func rows(of reply: ReplyLayout) -> [(row: TableRowLayout, top: CGFloat)] {
    reply.allUnits().compactMap { unit in
        (unit.layout as? TableRowLayout).map { ($0, unit.top) }
    }
}

@MainActor
private func laidOut(_ text: String, engine: TextEngine) async -> ReplyLayout {
    let document = document(engine: engine)
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    return document.layout
}

@MainActor
@Test(
    "A table that streams in gets shorter only where it starts to scroll and ends as a whole one",
    arguments: TextEngine.allCases
)
func streamingTableOnlyGrows(engine: TextEngine) async throws {
    let document = document(engine: engine)
    let reply = document.layout
    var heights: [CGFloat] = []
    var scrolls = false
    for length in stride(from: 1, to: gauges.count, by: 3) {
        let text = String(gauges.prefix(length))
        document.update(text: text, isComplete: false)
        await reply.laidOut()
        let table = rows(of: reply)
        #expect(table.allSatisfy { $0.row.columns == table[0].row.columns }, "\(length)")
        let shown = table.map(\.row.height)
        let startsToScroll = !scrolls && table.contains { $0.row.columns.scrolls }
        if startsToScroll {
            let whole = rows(of: await laidOut(text, engine: engine)).map(\.row.height)
            #expect(shown == whole, "at \(length)")
            #expect(heights[0] > shown[0])
            scrolls = true
        } else {
            let grows = zip(heights, shown).allSatisfy { $0 <= $1 }
            #expect(grows, "\(heights) to \(shown) at \(length)")
        }
        #expect(shown.count >= heights.count)
        heights = shown
    }
    #expect(scrolls)
    document.update(text: gauges, isComplete: true)
    await reply.laidOut()
    let whole = await laidOut(gauges, engine: engine)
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
