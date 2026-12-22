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
    "A table that streams in never gets shorter and ends with the columns of a whole table",
    arguments: TextEngine.allCases
)
func streamingTableOnlyGrows(engine: TextEngine) async throws {
    let document = document(engine: engine)
    let reply = document.layout
    var heights: [CGFloat] = []
    for length in stride(from: 1, to: gauges.count, by: 3) {
        document.update(text: String(gauges.prefix(length)), isComplete: false)
        await reply.laidOut()
        let rows = rows(of: reply)
        #expect(rows.allSatisfy { $0.row.columns == rows[0].row.columns }, "\(length)")
        let shown = rows.map(\.row.height)
        #expect(zip(heights, shown).allSatisfy { $0 <= $1 }, "\(heights) to \(shown) at \(length)")
        #expect(shown.count >= heights.count)
        heights = shown
    }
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
