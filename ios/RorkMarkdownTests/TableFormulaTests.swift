import RorkMarkdown
import Testing
import UIKit

private let momentum = #"\frac{m_1 v_1 + m_2 v_2 + m_3 v_3}{m_1 + m_2 + m_3}"#

/// Lays out a reply with every math delimiter on.
@MainActor
private func mathReply(
    _ text: String,
    width: CGFloat = LayoutSample.width,
    size: TextSize = .standard,
    font: UIFont? = nil,
    isComplete: Bool = true
) async -> ReplyLayout {
    var style = size.style
    if let font {
        style.table.headerFont = font
    }
    let document = ReplyDocument(
        width: width,
        style: style,
        laysOutTextWithCore: true,
        mathDelimiters: .all
    )
    document.update(text: text, isComplete: isComplete)
    await document.layout.laidOut()
    return document.layout
}

@MainActor
private func rows(of reply: ReplyLayout) -> [TableRowLayout] {
    reply.allUnits().compactMap { $0.layout as? TableRowLayout }
}

/// Returns how many glyphs a row draws.
@MainActor
private func glyphCount(of row: TableRowLayout) -> Int {
    row.glyphRuns(lines: row.lines.indices).reduce(0) { $0 + $1.glyphs.count }
}

/// Returns the caret on each side of a formula.
@MainActor
private func carets(
    around formula: LaidOutFormula,
    in row: TableRowLayout
) -> (before: CGRect, after: CGRect) {
    (row.caretRect(at: formula.range.lowerBound), row.caretRect(at: formula.range.upperBound))
}

@MainActor
@Test(
    "A column holds the widest part of its formulas, and the table scrolls when that is too wide",
    arguments: TextSize.allCases
)
func columnsHoldTheirFormulas(size: TextSize) async throws {
    let text = """
        | Quantity | What it says about the bodies after they meet |
        | --- | --- |
        | $\(momentum)$ | The speed of all of them, because they stick to each other |
        | The bodies share one speed $v$ from then on, so $v = \(momentum)$ holds | $1$ |
        """
    let whole = rows(of: await mathReply(text, width: 10_000, size: size))
    for width in [LayoutSample.width, 160] {
        let table = rows(of: await mathReply(text, width: width, size: size))
        try #require(table.count == 3)
        let column = table[0].columns.widths[0]
        let formula = try #require(table[1].formulas.first)
        let (before, after) = carets(around: formula, in: table[1])
        #expect(before.minY == after.minY)
        #expect(after.minX - before.minX > 60)
        #expect(after.minX - before.minX <= column)
        #expect(table.map(glyphCount(of:)) == whole.map(glyphCount(of:)))
        #expect(table[2].formulas.count == 3)
        #expect(table[2].lines.count > 3)
        #expect(width > 160 || table[0].columns.scrolls)
    }
}

@MainActor
@Test(
    "A formula in a header wraps between its parts and asks for no more room than they do",
    arguments: [" + ", "+"]
)
func headerFormulaWraps(separator: String) async throws {
    let sum = (1...12).map { "x_{\($0)}" }.joined(separator: separator)
    let whole = rows(of: await mathReply("| $\(sum)$ |\n| --- |", width: 2_000))
    let text = "| $\(sum)$ | What to know about this long sum of its twelve terms |\n| --- | --- |"
    let wrapped = try #require(rows(of: await mathReply(text)).first)
    let wholeWidth = try #require(whole.first).columns.widths[0]
    #expect(!wrapped.columns.scrolls)
    #expect(wrapped.columns.widths[0] < wholeWidth)
    let formula = try #require(wrapped.formulas.first)
    let (before, after) = carets(around: formula, in: wrapped)
    #expect(before.minY < after.minY)
}

@MainActor
@Test("A cell typesets a formula beside a link that starts inside a ligature")
func cellTypesetsAFormulaBesideASplitLigature() async throws {
    let word = String(repeating: "a", count: 16)
    let text = "A \(word)f[i](https://example.com) $\\sqrt{a+b+c+d+e+f}$"
    let font = try #require(UIFont(name: "HelveticaNeue", size: 17))
    var counts: [Int] = []
    for width: CGFloat in [176, 2_000] {
        let reply = await mathReply("| \(text) |\n| --- |", width: width, font: font)
        let row = try #require(rows(of: reply).first)
        #expect(row.formulas.map(\.showsSource) == [false])
        counts.append(glyphCount(of: row))
    }
    #expect(counts[0] == counts[1] && counts[0] > 30)
}

@MainActor
@Test("A cell typesets a formula beside an HTML tag")
func cellTypesetsAFormulaBesideATag() async throws {
    let reply = await mathReply("| <u>Area</u> $x^2$ |\n| --- |")
    let row = try #require(rows(of: reply).first)
    #expect(row.formulas.map(\.showsSource) == [false])
}

@MainActor
@Test("An open formula in a cell keeps the line separator at its end")
func openFormulaKeepsItsLineSeparator() async throws {
    let reply = await mathReply("| a |\n| --- |\n| b<br>\\(x\u{2028}", isComplete: false)
    let row = try #require(rows(of: reply).last)
    let formula = try #require(row.formulas.first)
    #expect(formula.range.upperBound == row.textLength)
}

@MainActor
@Test("A row of a long table waits for the job when a part of its formula is wider than its column")
func rowWaitsForRoomForItsFormula() async throws {
    let root = "\\sqrt{a^2 + b^2 + c^2 + d^2 + e^2 + f^2}"
    let words = "The speed of the body while it moves along the road between both houses"
    let lines = (1...300).map { row in
        "| \(row == 12 ? "$\(root)$" : words) | \(words) $v_{\(row)}$ |"
    }
    let table = (["| Quantity | Notes |", "| --- | --- |"] + lines).joined(separator: "\n")
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true,
        mathDelimiters: .all,
        schedule: jobs.schedule,
        largeTextLength: .max
    )
    let reply = document.layout
    reply.synchronousBudget = .zero
    document.update(text: table, isComplete: true)
    reply.ensureLayout(in: 0..<300)
    reply.ensureLayout(in: 0..<3_000)
    #expect(reply.allUnits().last?.id.index == 11)
    let estimated = try #require(rows(of: reply).last).columns.widths[0]
    jobs.isHolding = false
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    await reply.laidOut()
    let shown = rows(of: reply)
    try #require(shown.count == 301)
    #expect(shown[12].columns.widths[0] > estimated)
    let whole = rows(of: await mathReply(table, width: 10_000))
    #expect(shown.map(glyphCount(of:)) == whole.map(glyphCount(of:)))
}

@MainActor
@Test("A selection in a table takes in whole formulas and copies them as TeX")
func tableSelectionTakesInWholeFormulas() async throws {
    let text = """
        | Name | Law |
        | --- | --- |
        | Mean $\\bar{x}$ | $a + b$ and $\\frac{1}{2}$ |
        """
    let reply = await mathReply(text)
    let unit = try #require(reply.allUnits().last)
    let formulas = unit.layout.formulas
    let characters = unit.layout.text as NSString
    #expect(
        formulas.map { $0.source(in: characters) } == ["$\\bar{x}$", "$a + b$", "$\\frac{1}{2}$"]
    )
    for formula in formulas {
        let middle = (formula.range.lowerBound + formula.range.upperBound) / 2
        let selected = try #require(
            reply.characterAlignedRange(
                from: ReplyTextPosition(unit: unit.id, offset: middle),
                to: ReplyTextPosition(unit: unit.id, offset: middle + 1)
            )
        )
        #expect(selected.start.offset == formula.range.lowerBound)
        #expect(selected.end.offset == formula.range.upperBound)
        #expect(
            reply.copiedText(from: selected.start, to: selected.end)
                == formula.source(in: characters)
        )
        #expect(reply.position(selected.start, movedByCharacters: 1) == selected.end)
    }
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    #expect(
        reply.copiedText(from: start, to: end)
            == "Name\tLaw\nMean $\\bar{x}$\t$a + b$ and $\\frac{1}{2}$"
    )
}

@MainActor
@Test("An open formula too deep to typeset shows its source in its cell and is named by its row")
func deepFormulaInACellShowsItsSource() async throws {
    let start = "| 🧭 | B |\n| --- | --- |\n| $x$ | "
    let deep = "\\(" + String(repeating: "{", count: 200) + "x"
    let reply = await mathReply(start + deep, isComplete: false)
    let row = try #require(rows(of: reply).last)
    #expect(row.formulas.map(\.showsSource) == [false, true])
    #expect(row.openFormulasShownAsSource == [UInt32(start.utf16.count)])
}

@MainActor
@Test("VoiceOver reads the formulas of a table in words, in the language of the text near it")
func cellsReadTheirFormulasInWords() async throws {
    let hosted = try await HostedSurface(
        text: """
            $$c$$

            | Энергия $E$ | $s$ |
            | --- | --- |
            | Сила $F = m a$ | [$x^2$](https://example.com/1) |
            | $c$ | См. [страницу $z$](https://example.com/2) |

            Вот величины, которые понадобятся для задачи.
            """,
        drawsTextWithMetal: false,
        laysOutTextWithCore: true,
        mathDelimiters: .all
    )
    let table = try #require(
        (hosted.surface.accessibilityElements ?? []).lazy.compactMap { $0 as? TableElement }.first
    )
    let elements = (0..<table.accessibilityElementCount())
        .compactMap { table.accessibilityElement(at: $0) as? UIAccessibilityElement }
    #expect(
        elements.map(\.accessibilityLabel) == [
            "Энергия заглавная е", "эс",
            "Сила заглавная эф равно эм а", "икс верхний индекс 2 конец индекса",
            "цэ", "См. страницу зэт", "страницу зэт",
        ]
    )
    #expect(elements.map(\.accessibilityLanguage) == [nil, "ru", nil, "ru", "ru", nil, nil])
    let links = elements.filter { $0.accessibilityTraits.contains(.link) }
    #expect(links == [elements[3], elements[6]])
}

extension StripTests {
    @Test("Strips draw the formulas of a table as its tiles do")
    func stripsDrawTableFormulasLikeTiles() async throws {
        try await loadStripRenderer()
        let text = """
            | Quantity | How to get it |
            | --- | --: |
            | Speed $v$ | $\(momentum)$ |
            | Side **c** | The root $\\sqrt{a^2 + b^2}$ of both squares, so $5$ for $3$ and $4$ |
            """
        func hosted(drawsTextWithMetal: Bool) async throws -> HostedSurface {
            try await HostedSurface(
                text: text,
                drawsTextWithMetal: drawsTextWithMetal,
                laysOutTextWithCore: true,
                mathDelimiters: .all
            )
        }
        let tiles = try await hosted(drawsTextWithMetal: false)
        let strips = try await hosted(drawsTextWithMetal: true)
        #expect(!strips.surface.stripFrames.isEmpty)
        #expect(strips.tileCount == 0)
        let expected = tiles.renderedPixels()
        let ink = stride(from: 0, to: expected.count, by: 4).count { expected[$0 + 3] >= 24 }
        #expect(ink > 5_000)
        #expect(differentPixels(strips.renderedPixels(), expected) == 0)
    }
}
